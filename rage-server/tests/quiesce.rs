//! The deploy quiesce barrier: nothing is saved, no clock runs, and nothing is
//! lost.

mod common;

use std::time::Duration;

use common::*;
use rage_core::game::Phase;
use rage_server::bundle::state_hash;
use rage_server::lobby::{Lobby, UPDATING};
use rage_server::room::{SharedRoom, Tick};
use rage_server::{AppState, admin, ws};
use serde_json::{Value, json};
use tokio::net::TcpListener;

fn state() -> AppState {
    let mut lobby = instant(Lobby::new(10));
    lobby.timing.bot_delay = Duration::from_millis(300);
    new_state(lobby)
}

/// Alice against a bot, waiting for Alice to play.
async fn start(state: &AppState, turn_timer: Option<u64>) -> (String, String, SharedRoom) {
    let (code, session) = start_game(&state.lobby, fair(), &["Counter"]).await;
    let room = state.lobby.get_room(&code).unwrap();
    let mut g = room.lock().await;
    g.timing.bot_delay = Duration::ZERO;
    drop(g);
    until_turn(&room, 0, Phase::Play).await;
    let mut g = room.lock().await;
    g.timing = state.lobby.timing;
    g.turn_timer_secs = turn_timer;
    g.players[0].conn = Some(1);
    g.step_start = std::time::Instant::now();
    drop(g);
    (code, session, room)
}

/// While quiesced, room creation and every action (human over
/// WebSocket, bot) are refused with nothing committed; after release (e.g.
/// the deploy's health check failed) play resumes and the resent action lands.
#[tokio::test]
async fn quiesce_refuses_creation_and_actions_then_release_resumes() {
    let state = state();
    let (code, session, room) = start(&state, None).await;
    let addr = serve(state.clone()).await;
    let mut alice = Client::connect(addr, &code, &session).await;
    alice.wait_for("GameState").await;
    let (n_before, hash_before) = {
        let g = room.lock().await;
        (g.action_log.len(), state_hash(g.game.as_ref().unwrap()))
    };

    let st = admin::quiesce(&state, Duration::from_secs(30)).await;
    assert!(st.paused);

    // Room creation: lobby API and HTTP 503.
    assert_eq!(
        state.lobby.create_room("Bob", 2, fair(), None).unwrap_err(),
        UPDATING
    );
    let resp = reqwest::Client::new()
        .post(format!("http://{addr}/api/rooms"))
        .json(&json!({ "player_name": "Bob", "num_players": 2 }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 503);

    // Human action over the socket is answered with Paused.
    let msg = json!({
        "type": "Action",
        "seq": n_before,
        "action": good_move(game(&*room.lock().await), 0),
    });
    alice.send(msg.clone()).await;
    let paused = alice.wait_for("Paused").await;
    assert!(paused["retry_after_ms"].as_u64().unwrap() > 0);
    {
        let g = room.lock().await;
        assert_eq!(g.action_log.len(), n_before);
        assert_eq!(state_hash(g.game.as_ref().unwrap()), hash_before);
    }
    assert_eq!(state.lobby.rooms.len(), 1);

    // Deploy check failed → release; the client's resend now commits.
    let st = admin::release(&state).await;
    assert!(!st.paused);
    assert!(st.paused_ms.is_some());
    alice.send(msg).await;
    alice
        .until("the play", |v| v["seq"] == n_before as u64 + 1)
        .await;
    assert_eq!(room.lock().await.action_log.len(), n_before + 1);
    assert!(state.lobby.create_room("Bob", 2, fair(), None).is_ok());
}

/// If the deploy script dies while quiesced, the TTL releases.
#[tokio::test]
async fn ttl_auto_releases() {
    let state = state();
    let (_, _, room) = start(&state, None).await;
    admin::quiesce(&state, Duration::from_millis(300)).await;
    assert!(admin::status(&state).paused);
    let refused = state.lobby.create_room("Bob", 2, fair(), None);
    assert_eq!(refused.unwrap_err(), UPDATING);

    tokio::time::sleep(Duration::from_millis(700)).await;
    assert!(!admin::status(&state).paused);
    assert!(
        state.lobby.store.unreleased_quiesce().is_none(),
        "TTL task released and credited"
    );
    assert!(step(&room).await);
}

/// A running turn timer freezes during the quiesce (no timeout fires even
/// though wall-clock time exceeds it) and resumes with its remaining time.
#[tokio::test]
async fn turn_timer_pauses_and_resumes_with_remaining_time() {
    let state = state();
    let (_, _, room) = start(&state, Some(2)).await;
    let n = room.lock().await.action_log.len();
    ws::drive(room.clone());
    admin::quiesce(&state, Duration::from_secs(30)).await;
    tokio::time::sleep(Duration::from_millis(3000)).await;
    {
        let mut g = room.lock().await;
        assert_eq!(g.action_log.len(), n, "timer fired during quiesce");
        assert!(matches!(g.tick(), Ok(Tick::Wait(_))));
        let left = g.time_left().unwrap();
        assert!(left > Duration::from_millis(1500), "remaining {left:?}");
    }

    admin::release(&state).await;
    let left = room.lock().await.time_left().unwrap();
    assert!(
        left > Duration::from_millis(1500) && left <= Duration::from_secs(2),
        "remaining after release {left:?}"
    );
    tokio::time::sleep(Duration::from_millis(1000)).await;
    assert_eq!(room.lock().await.action_log.len(), n, "fired too early");
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert!(
        room.lock().await.action_log.len() > n,
        "timer never fired after release"
    );
}

/// Bot moves are held during the quiesce and continue after release.
#[tokio::test]
async fn bot_turns_wait_out_the_quiesce() {
    let state = state();
    let (_, _, room) = start(&state, None).await;
    while room.lock().await.current_player() == Some(0) {
        step(&room).await;
    }
    let n = room.lock().await.action_log.len();
    admin::quiesce(&state, Duration::from_secs(30)).await;
    ws::drive(room.clone());
    tokio::time::sleep(Duration::from_millis(1000)).await;
    assert_eq!(room.lock().await.action_log.len(), n);

    admin::release(&state).await;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert!(room.lock().await.action_log.len() > n);
}

#[tokio::test]
async fn admin_http_endpoints() {
    let state = state();
    let app = admin::admin_router(state.clone());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let c = reqwest::Client::new();

    let r = c
        .post(format!("http://{addr}/admin/quiesce"))
        .json(&json!({ "ttl_secs": 500 }))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 400, "ttl above 120 s rejected");

    let v: Value = c
        .post(format!("http://{addr}/admin/quiesce"))
        .json(&json!({ "ttl_secs": 60 }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(v["paused"], true);
    let v: Value = c
        .get(format!("http://{addr}/admin/status"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(v["paused"], true);
    let v: Value = c
        .post(format!("http://{addr}/admin/release"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(v["paused"], false);
    assert!(!state.lobby.store.is_paused());
}
