//! Resume in-progress games after a restart.
//!
//! On startup every `active` game in the ledger is rebuilt by replaying its
//! action log and checking each step's `state_hash`. Seats come back
//! disconnected with their original session tokens, so clients' existing
//! auto-reconnect lands them straight back in the game. Anything that does
//! not replay cleanly is marked `unrecoverable` rather than guessed at.

use std::sync::Arc;
use std::time::Instant;

use rage_core::game::{ENGINE_REV, Game, PlayerAction};
use tokio::sync::Mutex;

use crate::AppState;
use crate::bundle;
use crate::history::{self, HistoryInput};
use crate::lobby::{Lobby, abandon_stages};
use crate::messages::PlayerSlotType;
use crate::room::{Room, SharedRoom, SlotAccount};
use crate::session::SessionToken;
use crate::store::{self, GameRoomRecord};

/// Rebuild rooms for every resumable game. Returns the restored rooms so
/// the caller can restart their drivers (see [`resume_games`]).
pub fn restore_rooms(lobby: &Lobby) -> Vec<SharedRoom> {
    let store = lobby.store.clone();
    let records = match store.active_games() {
        Ok(r) => r,
        Err(e) => {
            tracing::error!("Could not read active games: {e}");
            return Vec::new();
        }
    };
    let mut restored = Vec::new();
    for rec in records {
        let rec = match rec {
            Ok(r) => r,
            Err((local_ref, e)) => {
                mark_unrecoverable(lobby, &local_ref, &format!("corrupt row ({e})"));
                continue;
            }
        };
        if lobby.rooms.contains_key(&rec.room_code) {
            mark_unrecoverable(lobby, &rec.local_ref, "room code already in use");
            continue;
        }
        match rebuild_room(lobby, &rec) {
            Ok(room) => {
                for token in room.players.iter().filter_map(|p| p.session_token.as_ref()) {
                    lobby
                        .sessions
                        .insert(token.as_str().to_string(), rec.room_code.clone());
                }
                if let Some(party) = room.party {
                    lobby.parties.insert(party, rec.room_code.clone());
                }
                tracing::info!(
                    room = %rec.room_code,
                    local_ref = %rec.local_ref,
                    actions = room.action_log.len(),
                    "Resumed game"
                );
                let shared = Arc::new(Mutex::new(room));
                lobby.rooms.insert(rec.room_code.clone(), shared.clone());
                restored.push(shared);
            }
            Err(e) => mark_unrecoverable(lobby, &rec.local_ref, &e),
        }
    }
    restored
}

/// Restore rooms and restart what drives them.
pub async fn resume_games(state: &AppState) -> usize {
    let rooms = restore_rooms(&state.lobby);
    let n = rooms.len();
    for room in rooms {
        crate::ws::drive(room);
    }
    n
}

fn mark_unrecoverable(lobby: &Lobby, local_ref: &str, why: &str) {
    tracing::warn!(%local_ref, "Game not resumable: {why}");
    // Abandon any accounts ledger entry in the same transaction (a no-op
    // when the game never reported to accounts).
    let mut stages = abandon_stages(true);
    let (bundle, history) = unrecoverable_history(lobby, local_ref);
    stages.extend(history);
    let finish = bundle.as_deref().map(|b| store::FinishRecord {
        replay_format: bundle::REPLAY_FORMAT,
        rules_rev: ENGINE_REV,
        bundle_json: b,
    });
    if let Err(e) =
        lobby
            .store
            .end_game_with(local_ref, store::STATUS_UNRECOVERABLE, finish, &stages)
    {
        tracing::error!(%local_ref, "Could not mark unrecoverable: {e}");
    }
}

/// Best-effort replay bundle and history report for a game that can't be
/// resumed. The bundle is rebuilt only if the log still replays cleanly.
fn unrecoverable_history(
    lobby: &Lobby,
    local_ref: &str,
) -> (Option<Vec<u8>>, Option<store::LedgerStage>) {
    if lobby.accounts.is_none() {
        return (None, None);
    }
    let Ok(Some((seats, config))) = lobby.store.game_seats(local_ref) else {
        return (None, None);
    };
    let moves = lobby.store.actions(local_ref).map_or(0, |a| a.len() as u64);
    let rec = GameRoomRecord {
        local_ref: local_ref.to_string(),
        room_code: String::new(),
        seats,
        config,
        rules_rev: ENGINE_REV,
        engine_build: store::engine_build(),
    };
    let replayed = replay_log(&lobby.store, &rec).ok();
    let bundle = replayed
        .as_ref()
        .filter(|(_, log)| !log.is_empty())
        .and_then(|(_, log)| bundle::build(&rec.seats, &rec.config, log).ok());
    let report = history::build_report(HistoryInput {
        seats: &rec.seats,
        config: &rec.config,
        game: replayed.as_ref().map(|(g, _)| g),
        moves,
        abandoned: true,
        bundle: bundle.as_deref(),
        ended_at: game_accounts::client::unix_now(),
    });
    (
        bundle,
        report.map(|r| store::LedgerStage::History(Box::new(r))),
    )
}

/// Replay an active game's stored log with this engine: `rules_rev` must match
/// [`ENGINE_REV`], and every step must reproduce its stored `state_hash`. The
/// log must not end in a finished game (that would have been recorded with a
/// replay). Shared by resume and `check-compat`.
pub fn replay_active_log(
    store: &store::Store,
    rec: &GameRoomRecord,
) -> Result<(Game, Vec<PlayerAction>), String> {
    let (game, log) = replay_log(store, rec)?;
    if game.is_over() {
        return Err("log ends in a finished game but no replay was recorded".to_string());
    }
    Ok((game, log))
}

/// Replay a stored log (any status), verifying `rules_rev` and every
/// `state_hash`.
pub fn replay_log(
    store: &store::Store,
    rec: &GameRoomRecord,
) -> Result<(Game, Vec<PlayerAction>), String> {
    if rec.rules_rev != ENGINE_REV {
        return Err(format!(
            "rules_rev {} does not match engine {ENGINE_REV}",
            rec.rules_rev
        ));
    }
    if rec.seats.len() != rec.config.num_players {
        return Err("seat count mismatch".to_string());
    }
    let records = store
        .actions(&rec.local_ref)
        .map_err(|e| format!("reading actions: {e}"))?;
    let mut game = bundle::new_game(&rec.seats, &rec.config)?;
    let mut log = Vec::with_capacity(records.len());
    for (i, r) in records.iter().enumerate() {
        if r.idx != i as u64 {
            return Err(format!("action log gap at {i} (found idx {})", r.idx));
        }
        let action: PlayerAction =
            serde_json::from_str(&r.action_json).map_err(|e| format!("action {i}: {e}"))?;
        game.apply(action)
            .map_err(|e| format!("action {i} rejected on replay: {e}"))?;
        if bundle::state_hash(&game) != r.state_hash {
            return Err(format!("state hash mismatch after action {i}"));
        }
        log.push(action);
    }
    Ok((game, log))
}

fn rebuild_room(lobby: &Lobby, rec: &GameRoomRecord) -> Result<Room, String> {
    let (game, log) = replay_active_log(&lobby.store, rec)?;
    let cfg = &rec.config;
    let mut room = lobby.new_room(rec.room_code.clone(), cfg.rules, cfg.num_players)?;
    let now = Instant::now();
    for (i, (slot, seat)) in room.players.iter_mut().zip(&rec.seats).enumerate() {
        slot.name = seat.name.clone();
        slot.slot_type = match (seat.kind.as_str(), &seat.bot_strategy) {
            ("Human", _) => PlayerSlotType::Human,
            ("Bot", Some(strategy)) => PlayerSlotType::Bot {
                strategy: strategy.clone(),
            },
            (other, _) => return Err(format!("unexpected seat kind {other}")),
        };
        slot.session_token = seat.session_token.clone().map(SessionToken::from);
        slot.disconnected_at = Some(now);
        // Signed-in humans keep their account, including on a forfeited seat a
        // bot took over; ordinary bot seats derive theirs from the strategy.
        let human = seat.kind == "Human" || cfg.forfeits.iter().any(|(s, _)| *s == i);
        slot.account = seat.account_id.filter(|_| human).map(|id| SlotAccount {
            id,
            guest: seat.guest,
        });
    }
    if cfg.ledger.is_some() && lobby.accounts.is_none() {
        // Without the accounts client the ledger can't be delivered; still
        // resume the game, it will be reported once accounts are back.
        tracing::warn!(local_ref = %rec.local_ref, "ledger game resumed without accounts");
    }
    room.creator = cfg.creator.min(cfg.num_players - 1);
    room.turn_timer_secs = cfg.turn_timer_secs;
    room.ledger = cfg.ledger;
    room.started_at = cfg.started_at;
    room.forfeits = cfg.forfeits.clone();
    room.human_actions = cfg.human_actions;
    room.party = cfg.party;
    room.local_ref = Some(rec.local_ref.clone());
    room.resume(cfg.seed, game, log);
    Ok(room)
}

/// Abandon (Unrecoverable) every open ledger entry whose game is not live
/// after resume: it can never finish, so it must not stay open.
pub async fn recover_ledger(state: &AppState, accounts: &crate::accounts::Accounts) {
    let live: std::collections::HashSet<String> = {
        let rooms: Vec<_> = state
            .lobby
            .rooms
            .iter()
            .map(|e| e.value().clone())
            .collect();
        let mut live = std::collections::HashSet::new();
        for room in rooms {
            if let Some(r) = room.lock().await.local_ref.clone() {
                live.insert(r);
            }
        }
        live
    };
    let entries = match accounts.client.store().ledger_entries().await {
        Ok(e) => e,
        Err(e) => {
            tracing::error!("Could not read accounts ledger: {e}");
            return;
        }
    };
    for (id, entry) in entries {
        let resumable = live.contains(&id.to_string());
        if entry.terminal.is_none()
            && let Err(e) = accounts.client.store().recover(id, resumable).await
        {
            tracing::error!(local_ref = %id, "Ledger recovery failed: {e}");
        }
    }
}
