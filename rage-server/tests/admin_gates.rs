//! Deploy-gate admin commands:
//! `check-compat`, `export-replays` and `drain`.

mod common;

use std::path::Path;
use std::process::Command;

use common::*;
use rage_server::lobby::{Lobby, UPDATING};
use rage_server::room::SharedRoom;
use rage_server::store::Store;
use rage_server::{admin, compat};
use serde_json::{Value, json};
use tokio::net::TcpListener;

/// Alice (human) against two bots; returns the room.
async fn start(lobby: &Lobby) -> SharedRoom {
    let (code, _) = start_game(lobby, challenges(), &["Counter", "Random"]).await;
    lobby.get_room(&code).unwrap()
}

async fn local_ref(room: &SharedRoom) -> String {
    room.lock().await.local_ref.clone().unwrap()
}

fn sql(dir: &Path, stmt: &str, local_ref: &str) {
    let conn = rusqlite::Connection::open(dir.join("game.db")).unwrap();
    conn.execute(stmt, [local_ref]).unwrap();
}

fn game_admin(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_game-admin"))
        .args(args)
        .env_remove("STATE_DIR")
        .output()
        .unwrap()
}

#[tokio::test]
async fn check_compat_flags_rules_rev_and_hash_mismatches() {
    let dir = tempfile::tempdir().unwrap();
    let lobby = persistent_lobby(dir.path());
    let (a, b, c) = (
        start(&lobby).await,
        start(&lobby).await,
        start(&lobby).await,
    );
    for r in [&a, &b, &c] {
        steps(r, 30).await;
    }
    let (ra, rb, rc) = (
        local_ref(&a).await,
        local_ref(&b).await,
        local_ref(&c).await,
    );
    let state_dir = dir.path().to_str().unwrap();

    let report = compat::check_compat(&Store::open_read_only(dir.path()).unwrap()).unwrap();
    assert_eq!(report.active, 3);
    assert!(report.is_compatible(), "{report:?}");
    let out = game_admin(&["check-compat", "--state-dir", state_dir]);
    assert!(out.status.success(), "{out:?}");

    sql(
        dir.path(),
        "UPDATE game_rooms SET rules_rev = rules_rev + 1 WHERE local_ref = ?1",
        &rb,
    );
    sql(
        dir.path(),
        "UPDATE game_actions SET state_hash = 'tampered' WHERE local_ref = ?1 AND idx = 7",
        &rc,
    );

    let report = compat::check_compat(&Store::open_read_only(dir.path()).unwrap()).unwrap();
    assert_eq!(report.active, 3);
    let bad: Vec<_> = report
        .incompatible
        .iter()
        .map(|g| g.local_ref.as_str())
        .collect();
    assert_eq!(bad.len(), 2, "{report:?}");
    assert!(bad.contains(&rb.as_str()) && bad.contains(&rc.as_str()));
    assert!(!bad.contains(&ra.as_str()));
    let reasons: Vec<_> = report
        .incompatible
        .iter()
        .map(|g| g.reason.as_str())
        .collect();
    assert!(reasons.iter().any(|r| r.contains("rules_rev")));
    assert!(
        reasons
            .iter()
            .any(|r| r.contains("state hash mismatch after action 7"))
    );

    let out = game_admin(&["check-compat", "--state-dir", state_dir]);
    assert_eq!(out.status.code(), Some(1));
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains(&rb) && stdout.contains(&rc) && !stdout.contains(&ra));

    let out = game_admin(&["check-compat", "--state-dir", state_dir, "--json"]);
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["incompatible"].as_array().unwrap().len(), 2);

    // Read-only: the live store is untouched and its games still resume.
    assert_eq!(lobby.store.status(&ra).unwrap().as_deref(), Some("active"));
    assert!(game_admin(&["check-compat"]).status.code() == Some(2));
}

#[tokio::test]
async fn export_replays_writes_stored_and_rebuilt_bundles() {
    let dir = tempfile::tempdir().unwrap();
    let lobby = persistent_lobby(dir.path());
    let (a, b, live) = (
        start(&lobby).await,
        start(&lobby).await,
        start(&lobby).await,
    );
    play_to_end(&a).await;
    play_to_end(&b).await;
    steps(&live, 10).await;
    let (ra, rb, rl) = (
        local_ref(&a).await,
        local_ref(&b).await,
        local_ref(&live).await,
    );
    let stored_b = lobby.store.replay_bundle(&rb).unwrap().unwrap();
    // Simulate a finished game that predates replay recording.
    sql(
        dir.path(),
        "DELETE FROM game_replays WHERE local_ref = ?1",
        &rb,
    );

    let out_dir = tempfile::tempdir().unwrap();
    let report =
        compat::export_replays(&Store::open_read_only(dir.path()).unwrap(), out_dir.path())
            .unwrap();
    assert_eq!((report.stored, report.rebuilt), (1, 1), "{report:?}");
    assert!(report.failed.is_empty());
    let read = |r: &str| std::fs::read(out_dir.path().join(format!("{r}.json"))).unwrap();
    assert_eq!(read(&ra), lobby.store.replay_bundle(&ra).unwrap().unwrap());
    assert_eq!(
        read(&rb),
        stored_b,
        "rebuilt bundle matches what the room recorded"
    );
    assert!(!out_dir.path().join(format!("{rl}.json")).exists());

    let cli_out = tempfile::tempdir().unwrap();
    let out = game_admin(&[
        "export-replays",
        cli_out.path().to_str().unwrap(),
        "--state-dir",
        dir.path().to_str().unwrap(),
    ]);
    assert!(out.status.success(), "{out:?}");
    assert_eq!(std::fs::read_dir(cli_out.path()).unwrap().count(), 2);
}

#[tokio::test]
async fn read_only_open_never_creates_a_store() {
    let dir = tempfile::tempdir().unwrap();
    assert!(Store::open_read_only(dir.path()).is_err());
    assert!(!dir.path().join("game.db").exists());
}

#[tokio::test]
async fn drain_refuses_new_rooms_but_live_games_continue() {
    let state = new_state(instant(Lobby::new(10)));
    let room = start(&state.lobby).await;
    let app = admin::admin_router(state.clone());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let c = reqwest::Client::new();
    let drain = |on: bool| {
        let c = c.clone();
        async move {
            c.post(format!("http://{addr}/admin/drain"))
                .json(&json!({ "on": on }))
                .send()
                .await
                .unwrap()
                .json::<Value>()
                .await
                .unwrap()
        }
    };

    let v = drain(true).await;
    assert_eq!(
        (v["draining"].as_bool(), v["paused"].as_bool()),
        (Some(true), Some(false))
    );
    let err = state.lobby.create_room("Bob", 2, fair(), None).unwrap_err();
    assert_eq!(err, UPDATING);
    let n = room.lock().await.action_log.len();
    steps(&room, 5).await;
    assert_eq!(room.lock().await.action_log.len(), n + 5);
    assert!(admin::status(&state).draining);

    let v = drain(false).await;
    assert_eq!(v["draining"], false);
    state.lobby.create_room("Bob", 2, fair(), None).unwrap();

    let r = c
        .post(format!("http://{addr}/admin/drain"))
        .body("{}")
        .header("content-type", "application/json")
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 400);
}

/// `deploy-games.sh` treats 2 as "nothing is listening" and 1 as a failure.
#[test]
fn an_absent_listener_and_a_broken_one_have_different_exit_codes() {
    use std::io::{Read, Write};
    let run = |addr: &str| {
        Command::new(env!("CARGO_BIN_EXE_game-admin"))
            .args(["drain", "on"])
            .env("ADMIN_ADDR", addr)
            .output()
            .unwrap()
            .status
            .code()
    };
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let server = std::thread::spawn(move || {
        for reply in ["", "HTTP/1.1 500 Oops\r\n\r\n", "HTTP/1.1 200 OK\r\n\r\n{}"] {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = stream.read(&mut [0; 1024]);
            stream.write_all(reply.as_bytes()).unwrap();
        }
    });
    assert_eq!(run(&addr), Some(1), "closed without an answer");
    assert_eq!(run(&addr), Some(1), "HTTP 500");
    assert_eq!(run(&addr), Some(0));
    server.join().unwrap();
    assert_eq!(run(&addr), Some(2), "nothing listening");
}
