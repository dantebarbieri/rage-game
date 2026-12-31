//! Browser-played games (`POST /api/history/local`).
//!
//! A local game against the computer runs entirely in the browser's WASM
//! engine, so the server never sees it. When it ends, a signed-in full
//! account submits the complete record; the server replays it with the same
//! engine, checking every action for legality and that the game finished,
//! then stores it like a finished server game and stages the history report
//! built by [`crate::history::build_report`].

use rage_core::game::{ENGINE_REV, PlayerAction};
use rage_core::rules::RuleOptions;
use rage_core::seed::GameSeed;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::accounts::{Accounts, GAME_ID};
use crate::bot_names::{free_name, same_name};
use crate::bundle;
use crate::history::{self, HistoryInput};
use crate::limits::clean_name;
use crate::room::MAX_PLAYERS;
use crate::store::{self, ActionRecord, FinishRecord, GameConfig, GameRoomRecord, SeatRecord};
use crate::strategies;

pub const SUBMISSION_SCHEMA: u32 = 1;
/// Request body cap.
pub const MAX_BODY_BYTES: usize = 1 << 20;
/// Submissions allowed per account per [`RATE_WINDOW`].
pub const RATE_LIMIT: usize = 120;
pub const RATE_WINDOW: std::time::Duration = std::time::Duration::from_secs(3600);
/// Oldest `started_at` accepted, relative to `ended_at`.
pub const MAX_GAME_SECS: i64 = 7 * 24 * 3600;
/// Namespace for `local_ref = UUIDv5(ns, "rage:<account>:<client_game_id>")`.
pub const LOCAL_REF_NAMESPACE: Uuid = Uuid::from_u128(0x93984918_1466_48d0_8ac0_246754c70ea4);
/// `room_code` recorded for browser games.
pub const LOCAL_ROOM_CODE: &str = "LOCAL";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalSubmission {
    pub schema: u32,
    pub client_game_id: Uuid,
    pub rules_rev: u32,
    pub engine_build: String,
    pub started_at: String,
    pub ended_at: String,
    pub human_seat: usize,
    pub record: LocalRecord,
}

/// Everything needed to replay a browser game. The settings are read later, so
/// that ones this server does not know get an answer of their own.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalRecord {
    pub rules: Value,
    pub seed: GameSeed,
    pub seats: Vec<LocalSeat>,
    /// Every action applied, human and computer, in order.
    pub actions: Vec<PlayerAction>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalSeat {
    pub name: String,
    /// Computer strategy; `None` for the human seat.
    #[serde(default)]
    pub strategy: Option<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Rejection {
    InvalidRecord(String),
    UnsupportedRules,
}

pub fn local_ref(account_id: Uuid, client_game_id: Uuid) -> Uuid {
    Uuid::new_v5(
        &LOCAL_REF_NAMESPACE,
        format!("{GAME_ID}:{account_id}:{client_game_id}").as_bytes(),
    )
}

pub fn body_sha256(body: &[u8]) -> String {
    Sha256::digest(body)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn parse_time(s: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(s)
        .ok()
        .map(|t| t.timestamp())
}

/// `(started_at, ended_at)` from untrusted client clocks: `ended_at` is
/// capped at `received`; `started_at` is used only when earlier than it and
/// within [`MAX_GAME_SECS`], else it equals `ended_at`.
pub fn clamp_times(started_at: &str, ended_at: &str, received: i64) -> (i64, i64) {
    let ended = parse_time(ended_at).map_or(received, |t| t.min(received));
    let started = parse_time(started_at)
        .filter(|s| *s < ended && ended - s <= MAX_GAME_SECS)
        .unwrap_or(ended);
    (started, ended)
}

/// A verified game ready to store.
pub struct Verified {
    pub room: GameRoomRecord,
    pub actions: Vec<ActionRecord>,
    pub bundle_json: Vec<u8>,
    pub report: Option<game_accounts::protocol::HistoryReport>,
}

/// Replay and check a submission for `player`, building everything that is
/// stored for it. `received` is the server's receive time (unix seconds).
pub fn verify(
    sub: &LocalSubmission,
    player: &game_accounts::auth::Player,
    accounts: Option<&Accounts>,
    local_ref: Uuid,
    received: i64,
) -> Result<Verified, Rejection> {
    let invalid = |m: String| Rejection::InvalidRecord(m);
    if sub.schema != SUBMISSION_SCHEMA {
        return Err(invalid("unknown schema".into()));
    }
    let rec = &sub.record;
    if sub.rules_rev != ENGINE_REV {
        return Err(Rejection::UnsupportedRules);
    }
    let rules: RuleOptions =
        serde_json::from_value(rec.rules.clone()).map_err(|_| Rejection::UnsupportedRules)?;
    let humans: Vec<usize> = (0..rec.seats.len())
        .filter(|&i| rec.seats[i].strategy.is_none())
        .collect();
    if humans != [sub.human_seat] {
        return Err(invalid("exactly one human seat is required".into()));
    }
    for s in &rec.seats {
        if let Some(name) = &s.strategy {
            strategies::for_rules(name, rules).map_err(invalid)?;
        }
    }

    let (started_at, ended_at) = clamp_times(&sub.started_at, &sub.ended_at, received);
    let mut seats: Vec<SeatRecord> = rec
        .seats
        .iter()
        .map(|s| SeatRecord {
            name: match &s.strategy {
                None => player.name.clone(),
                Some(strategy) => clean_name(&s.name).unwrap_or_else(|| strategy.clone()),
            },
            kind: if s.strategy.is_none() { "Human" } else { "Bot" }.to_string(),
            bot_strategy: s.strategy.clone(),
            session_token: None,
            account_id: match &s.strategy {
                None => Some(player.id),
                Some(strategy) => accounts.and_then(|a| a.bot_account(strategy)),
            },
            guest: false,
        })
        .collect();
    // Locally the player may have been "You", so a bot could have their name.
    if seats.len() <= MAX_PLAYERS {
        for i in 0..seats.len() {
            if i != sub.human_seat && same_name(&seats[i].name, &player.name) {
                let taken: Vec<&str> = seats.iter().map(|s| s.name.as_str()).collect();
                seats[i].name = free_name(&taken).to_string();
            }
        }
    }
    let mut config = GameConfig {
        seed: rec.seed,
        rules,
        num_players: seats.len(),
        creator: sub.human_seat,
        turn_timer_secs: None,
        ledger: None,
        started_at: Some(started_at),
        forfeits: vec![],
        human_actions: 0,
        party: None,
    };

    let mut game = bundle::new_game(&seats, &config).map_err(invalid)?;
    let mut actions = Vec::with_capacity(rec.actions.len());
    for (idx, action) in rec.actions.iter().enumerate() {
        // The next round starts by itself.
        let actor = action.player();
        game.apply(*action)
            .map_err(|e| invalid(format!("action {idx}: {e}")))?;
        if actor == Some(sub.human_seat) {
            config.human_actions += 1;
        }
        actions.push(ActionRecord {
            idx: idx as u64,
            actor_seat: actor.unwrap_or(sub.human_seat),
            action_json: serde_json::to_string(action).map_err(|e| invalid(e.to_string()))?,
            state_hash: bundle::state_hash(&game),
        });
    }
    if !game.is_over() {
        return Err(invalid("the game did not finish".into()));
    }
    let bundle_json = bundle::build(&seats, &config, &rec.actions).map_err(invalid)?;

    let report = accounts.and_then(|_| {
        let mut report = history::build_report(HistoryInput {
            seats: &seats,
            config: &config,
            game: Some(&game),
            moves: actions.len() as u64,
            abandoned: false,
            bundle: Some(&bundle_json),
            ended_at,
        })?;
        report
            .facets
            .insert("mode".into(), serde_json::json!("local"));
        if let Some(m) = report.metadata.as_object_mut() {
            m.insert("mode".into(), serde_json::json!("local"));
            m.insert(
                "client_engine_build".into(),
                serde_json::json!(sub.engine_build),
            );
        }
        Some(report)
    });

    Ok(Verified {
        room: GameRoomRecord {
            local_ref: local_ref.to_string(),
            room_code: LOCAL_ROOM_CODE.to_string(),
            seats,
            config,
            rules_rev: ENGINE_REV,
            engine_build: store::engine_build(),
        },
        actions,
        bundle_json,
        report,
    })
}

/// What a stored submission's response says.
pub enum StoreOutcome {
    Stored,
    Duplicate,
    Conflict,
}

/// Store a verified game (or detect a resubmission).
pub fn store(
    store: &store::Store,
    v: &Verified,
    account: Uuid,
    sha: &str,
) -> rusqlite::Result<StoreOutcome> {
    let stages: Vec<_> = v
        .report
        .clone()
        .map(|r| store::LedgerStage::History(Box::new(r)))
        .into_iter()
        .collect();
    let existing = store.store_local_game(
        &v.room,
        account,
        sha,
        &v.actions,
        FinishRecord {
            replay_format: bundle::REPLAY_FORMAT,
            rules_rev: ENGINE_REV,
            bundle_json: &v.bundle_json,
        },
        &stages,
    )?;
    Ok(match existing {
        None => StoreOutcome::Stored,
        Some(h) if h == sha => StoreOutcome::Duplicate,
        Some(_) => StoreOutcome::Conflict,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_ref_is_uuid_v5_of_game_account_and_client_id() {
        let a = Uuid::nil();
        let c = Uuid::from_u128(1);
        let r = local_ref(a, c);
        assert_eq!(r.get_version_num(), 5);
        assert_eq!(
            r,
            Uuid::new_v5(
                &"93984918-1466-48d0-8ac0-246754c70ea4".parse().unwrap(),
                format!("rage:{a}:{c}").as_bytes()
            )
        );
        assert_ne!(r, local_ref(c, a));
    }

    #[test]
    fn timestamps_are_clamped() {
        let now = 1_800_000_000;
        let t = |s: i64| chrono::DateTime::from_timestamp(s, 0).unwrap().to_rfc3339();
        assert_eq!(
            clamp_times(&t(now - 60), &t(now - 10), now),
            (now - 60, now - 10)
        );
        // Future end is capped at receive time.
        assert_eq!(
            clamp_times(&t(now - 60), &t(now + 999), now),
            (now - 60, now)
        );
        // Start after end, too old, or garbage falls back to the end.
        assert_eq!(clamp_times(&t(now + 5), &t(now), now), (now, now));
        assert_eq!(
            clamp_times(&t(now - MAX_GAME_SECS - 1), &t(now), now),
            (now, now)
        );
        assert_eq!(clamp_times("nope", "nope", now), (now, now));
    }
}
