//! The server on a runtime with a single worker thread, which is what a small
//! container gets. The accounts client writes to the same database in
//! transactions that wait for that worker, so nothing else may block it.

mod common;

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use common::*;
use rage_core::game::Phase;
use rage_server::lobby::Lobby;
use rage_server::room::{SharedRoom, Tick};
use rage_server::{admin, resume};
use tokio::sync::oneshot;

/// Well under SQLite's five seconds of patience, and far over what a save takes.
const PROMPT: Duration = Duration::from_secs(2);

async fn accounts_store(dir: &Path) -> game_accounts::Store {
    let url = format!("sqlite:{}?mode=rwc", dir.join("game.db").display());
    game_accounts::Store::connect(&url).await.unwrap()
}

/// Run `save` on the worker while the accounts client is halfway through a write.
async fn during_a_write<T: Send + 'static>(
    accounts: &game_accounts::Store,
    what: &str,
    save: impl Future<Output = T> + Send + 'static,
) -> T {
    let (held, holding) = oneshot::channel();
    let accounts = accounts.clone();
    let write = tokio::spawn(async move {
        let mut tx = accounts.begin().await.unwrap();
        held.send(()).unwrap();
        tokio::time::sleep(Duration::from_millis(100)).await;
        tx.cache_put("one_worker", &1).await.unwrap();
        tx.commit().await.unwrap();
    });
    let save = tokio::spawn(async move {
        holding.await.unwrap();
        let start = Instant::now();
        (save.await, start.elapsed())
    });
    let (saved, took) = save.await.unwrap();
    write.await.unwrap();
    assert!(took < PROMPT, "{what} took {took:?}");
    saved
}

async fn act(room: SharedRoom) -> Result<(), String> {
    let mut g = room.lock().await;
    let seat = g.current_player().unwrap();
    let (action, seq) = (
        good_move(game(&g), seat),
        g.game.as_ref().unwrap().action_count(),
    );
    g.act(seat, seq, action)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 1)]
async fn saves_wait_for_the_accounts_client_without_stopping_it() {
    let dir = tempfile::tempdir().unwrap();
    let lobby: Arc<Lobby> = Arc::new(persistent_lobby(dir.path()));
    let accounts = accounts_store(dir.path()).await;

    let l = lobby.clone();
    let start = async move { start_game(&l, fair(), &["Counter"]).await };
    let (code, _) = during_a_write(&accounts, "a new game", start).await;
    let room = lobby.get_room(&code).unwrap();

    until_turn(&room, 0, Phase::Play).await;
    let local_ref = room.lock().await.local_ref.clone().unwrap();

    during_a_write(&accounts, "a move", act(room.clone()))
        .await
        .unwrap();

    until_turn(&room, 1, Phase::Play).await;
    let r = room.clone();
    let bot = async move { r.lock().await.tick() };
    assert_eq!(
        during_a_write(&accounts, "a bot's move", bot).await,
        Ok(Tick::Acted)
    );

    let saved = lobby.store.actions(&local_ref).unwrap();
    let g = room.lock().await;
    assert_eq!(saved.len(), g.action_log.len());
    for (i, (row, action)) in saved.iter().zip(&g.action_log).enumerate() {
        assert_eq!(row.idx, i as u64);
        assert_eq!(row.action_json, serde_json::to_string(action).unwrap());
    }
    drop(g);

    let l = lobby.clone();
    let reap = async move { l.cleanup_stale_rooms(Duration::ZERO, Duration::ZERO) };
    during_a_write(&accounts, "closing an empty table", reap).await;
    assert_eq!(
        lobby.store.status(&local_ref).unwrap().as_deref(),
        Some("abandoned")
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 1)]
async fn restarts_and_deploys_wait_for_the_accounts_client_too() {
    let dir = tempfile::tempdir().unwrap();
    let lobby = persistent_lobby(dir.path());
    let accounts = accounts_store(dir.path()).await;
    start_game(&lobby, fair(), &["Counter"]).await;
    start_game(&lobby, fair(), &["Counter"]).await;
    drop(lobby);
    // One of the two cannot come back, and that is written down.
    let db = rusqlite::Connection::open(dir.path().join("game.db")).unwrap();
    db.execute(
        "UPDATE game_rooms SET config = '{}' WHERE rowid = (SELECT max(rowid) FROM game_rooms)",
        [],
    )
    .unwrap();

    let state = new_state(persistent_lobby(dir.path()));
    let s = state.clone();
    let resumed = async move { resume::resume_games(&s).await };
    assert_eq!(during_a_write(&accounts, "a restart", resumed).await, 1);

    let quiesce = async move { admin::quiesce(&state, Duration::from_secs(5)).await };
    assert!(during_a_write(&accounts, "a quiesce", quiesce).await.paused);
}

/// Even a save that waits until SQLite gives up leaves the rest of the server
/// running, and the move it was for did not happen.
#[tokio::test(flavor = "multi_thread", worker_threads = 1)]
async fn a_save_that_fails_stops_neither_the_server_nor_the_game() {
    let dir = tempfile::tempdir().unwrap();
    let lobby = persistent_lobby(dir.path());
    let (code, _) = start_game(&lobby, fair(), &["Counter"]).await;
    let room = lobby.get_room(&code).unwrap();
    until_turn(&room, 0, Phase::Play).await;
    let before = room.lock().await.action_log.clone();

    let db = rusqlite::Connection::open(dir.path().join("game.db")).unwrap();
    db.execute_batch("BEGIN IMMEDIATE").unwrap();
    let (beating, first_beat) = oneshot::channel();
    let (stop, mut stopped) = oneshot::channel::<()>();
    let pulse = tokio::spawn(async move {
        beating.send(()).unwrap();
        let mut longest = Duration::ZERO;
        while stopped.try_recv().is_err() {
            let start = Instant::now();
            tokio::time::sleep(Duration::from_millis(5)).await;
            longest = longest.max(start.elapsed());
        }
        longest
    });
    first_beat.await.unwrap();
    let saved = tokio::spawn(act(room.clone())).await.unwrap();
    stop.send(()).unwrap();
    let longest = pulse.await.unwrap();
    assert!(saved.is_err());
    assert!(longest < PROMPT, "the server stood still for {longest:?}");
    assert_eq!(room.lock().await.action_log, before);

    db.execute_batch("ROLLBACK").unwrap();
    act(room.clone()).await.unwrap();
    let g = room.lock().await;
    assert_eq!(g.action_log.len(), before.len() + 1);
    let saved = lobby.store.actions(g.local_ref.as_ref().unwrap()).unwrap();
    assert_eq!(saved.len(), g.action_log.len());
}
