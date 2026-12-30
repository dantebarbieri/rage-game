//! Games survive restarts, including the server being killed outright.

mod common;

use std::process::{Child, Command, Stdio};
use std::time::Duration;

use common::*;
use rage_core::game::Phase;
use rage_server::bundle::{ReplayBundle, state_hash};
use rage_server::room::{Role, RoomPhase};
use rage_server::{resume, store};
use serde_json::{Value, json};

#[tokio::test]
async fn game_resumes_after_restart_and_finishes_with_replay() {
    for rules in rulesets() {
        let dir = tempfile::tempdir().unwrap();
        let (code, session, hash, view, n) = {
            let lobby = persistent_lobby(dir.path());
            let (code, session) = start_game(&lobby, rules, &["Counter", "Random"]).await;
            let room = lobby.get_room(&code).unwrap();
            steps(&room, 60).await;
            let g = room.lock().await;
            let game = g.game.as_ref().unwrap();
            (
                code,
                session,
                state_hash(game),
                game.view(Some(0)),
                g.action_log.len(),
            )
        };

        let lobby = persistent_lobby(dir.path());
        assert_eq!(resume::restore_rooms(&lobby).len(), 1);
        let room = lobby.get_room(&code).expect("same code");
        {
            let g = room.lock().await;
            let game = g.game.as_ref().unwrap();
            assert_eq!(g.action_log.len(), n);
            assert_eq!(state_hash(game), hash);
            assert_eq!(game.view(Some(0)), view);
            assert!(g.everyone_gone());
            assert_eq!(g.role_of(&session), Some(Role::Seat(0)));
        }
        assert!(lobby.session_room(&session, &code).is_some());

        play_to_end(&room).await;
        let g = room.lock().await;
        assert_eq!(g.phase, RoomPhase::GameOver);
        let local_ref = g.local_ref.clone().unwrap();
        assert_eq!(
            lobby.store.status(&local_ref).unwrap().as_deref(),
            Some(store::STATUS_FINISHED)
        );
        let bytes = lobby.store.replay_bundle(&local_ref).unwrap().unwrap();
        let bundle: ReplayBundle = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(bundle.save.actions, g.action_log);
        assert_eq!(bundle.seats.len(), 3);
        assert!(bundle.finished);
        // The bundle alone replays to the same end.
        let replayed = bundle.save.game().unwrap();
        assert_eq!(state_hash(&replayed), state_hash(g.game.as_ref().unwrap()));
        let text = String::from_utf8(bytes).unwrap();
        assert!(!text.contains(&session), "no way back into a seat");
        drop(g);

        assert!(resume::restore_rooms(&persistent_lobby(dir.path())).is_empty());
    }
}

#[tokio::test]
async fn a_log_that_does_not_replay_is_not_resumed() {
    for (sql, status) in [
        (
            "UPDATE game_actions SET state_hash = 'bogus' WHERE idx = 4",
            store::STATUS_UNRECOVERABLE,
        ),
        (
            "UPDATE game_rooms SET rules_rev = rules_rev + 1",
            store::STATUS_UNRECOVERABLE,
        ),
        (
            "DELETE FROM game_actions WHERE idx = 5",
            store::STATUS_UNRECOVERABLE,
        ),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let local_ref = {
            let lobby = persistent_lobby(dir.path());
            let (code, _) = start_game(&lobby, fair(), &["Counter"]).await;
            let room = lobby.get_room(&code).unwrap();
            steps(&room, 10).await;
            room.lock().await.local_ref.clone().unwrap()
        };
        let conn = rusqlite::Connection::open(dir.path().join("game.db")).unwrap();
        conn.execute(sql, []).unwrap();
        let lobby = persistent_lobby(dir.path());
        assert!(resume::restore_rooms(&lobby).is_empty());
        assert!(lobby.rooms.is_empty());
        assert_eq!(
            lobby.store.status(&local_ref).unwrap().as_deref(),
            Some(status)
        );
    }
}

#[tokio::test]
async fn a_failed_write_undoes_the_move() {
    let dir = tempfile::tempdir().unwrap();
    let lobby = persistent_lobby(dir.path());
    let (code, _) = start_game(&lobby, fair(), &["Counter"]).await;
    let room = lobby.get_room(&code).unwrap();
    until_turn(&room, 0, Phase::Play).await;
    let conn = rusqlite::Connection::open(dir.path().join("game.db")).unwrap();
    conn.execute("ALTER TABLE game_actions RENAME TO elsewhere", [])
        .unwrap();
    let mut g = room.lock().await;
    let before = state_hash(g.game.as_ref().unwrap());
    let (seq, action) = (g.action_log.len() as u64, good_move(game(&g), 0));
    assert!(g.act(0, seq, action).is_err());
    assert_eq!(state_hash(g.game.as_ref().unwrap()), before);
    conn.execute("ALTER TABLE elsewhere RENAME TO game_actions", [])
        .unwrap();
    g.act(0, seq, action).unwrap();
}

#[tokio::test]
async fn shutdown_closes_sockets_with_1012() {
    let state = new_state(persistent_lobby(tempfile::tempdir().unwrap().path()));
    let (code, session) = start_game(&state.lobby, fair(), &["Counter"]).await;
    let addr = serve(state.clone()).await;
    let mut c = Client::connect(addr, &code, &session).await;
    c.wait_for("GameState").await;
    state.shutdown.send(true).unwrap();
    assert_eq!(c.closed().await, 1012);
}

struct Server(Child);

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

async fn launch(dir: &std::path::Path, port: u16) -> Server {
    let server = Server(
        Command::new(env!("CARGO_BIN_EXE_rage-server"))
            .env("STATE_DIR", dir)
            .env("RAGE_PORT", port.to_string())
            .env("ADMIN_ADDR", "")
            .env_remove("ACCOUNTS_INTERNAL_URL")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    for _ in 0..200 {
        if reqwest::get(format!("http://127.0.0.1:{port}/api/meta"))
            .await
            .is_ok()
        {
            return server;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("the server never came up");
}

/// The real program, killed with no warning after a bid and before the next.
#[tokio::test]
async fn a_server_killed_mid_turn_comes_back_to_the_same_state() {
    for rules in rulesets() {
        let dir = tempfile::tempdir().unwrap();
        let port = {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            l.local_addr().unwrap().port()
        };
        let addr = format!("127.0.0.1:{port}").parse().unwrap();
        let server = launch(dir.path(), port).await;
        let new = json!({ "player_name": "Alice", "num_players": 2, "rules": rules });
        let (_, created) = post(addr, "/rooms", new).await;
        let code = text(&created, "room_code");
        let (_, joined) = post(
            addr,
            &format!("/rooms/{code}/join"),
            json!({ "player_name": "Bob" }),
        )
        .await;
        let sessions = [&created, &joined].map(|v| text(v, "session_token"));
        let mut players = [
            Client::connect(addr, &code, &sessions[0]).await,
            Client::connect(addr, &code, &sessions[1]).await,
        ];
        players[0].send(json!({ "type": "StartGame" })).await;
        for p in &mut players {
            p.wait_for("GameState").await;
        }
        let up = players[0].game["state"]["current_player"].as_u64().unwrap() as usize;
        let bid = |seq: u64, player: usize| json!({ "type": "Action", "seq": seq, "action": { "type": "bid", "player": player, "tricks": 1 } });
        players[up].send(bid(0, up)).await;
        for p in &mut players {
            p.until("the bid", |v| v["seq"] == 1).await;
        }
        let before: Vec<Value> = players.iter().map(|p| p.game["state"].clone()).collect();

        drop(server); // SIGKILL
        let _server = launch(dir.path(), port).await;
        let mut back = [
            Client::connect(addr, &code, &sessions[0]).await,
            Client::connect(addr, &code, &sessions[1]).await,
        ];
        for (p, before) in back.iter_mut().zip(&before) {
            let v = p.wait_for("GameState").await;
            assert_eq!(&v["state"], before);
            assert_eq!(v["seq"], 1);
            assert!(v["deadline_ms"].as_u64().unwrap() > 50_000);
        }
        back[1 - up].send(bid(1, 1 - up)).await;
        for p in &mut back {
            p.until("the other bid", |v| v["seq"] == 2).await;
        }
    }
}
