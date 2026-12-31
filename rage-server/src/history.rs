//! Game-history reports for the accounts service (`HistoryReport`, schema 1).
//!
//! Built from the persisted seats and config, so a resumed or unrecoverable
//! game reports the same way as a live one, and from the engine's state when
//! there is one. Places follow the final totals, highest first; ties share a
//! place (1, 1, 3). A sole 1st is a `win`, a shared 1st a `draw`. Games that
//! end without a result are `abandoned`, with `result: none` for every seat.

use std::collections::BTreeMap;

use game_accounts::protocol::{
    HISTORY_SCHEMA, HistoryBot, HistoryEnd, HistoryReport, HistorySeat, HistorySeatKind, ReplayRef,
    ScoreOrder, SeatEnd, SeatResult,
};
use rage_core::game::{ENGINE_REV, Game};
use serde_json::{Map, json};

use crate::accounts;
use crate::bundle::REPLAY_FORMAT;
use crate::store::{self, GameConfig, LedgerMode, SeatRecord};

/// Everything a report is built from.
pub struct HistoryInput<'a> {
    pub seats: &'a [SeatRecord],
    pub config: &'a GameConfig,
    /// Engine state at the end, when it could be rebuilt.
    pub game: Option<&'a Game>,
    pub moves: u64,
    /// Ended without a result (reaped or unrecoverable).
    pub abandoned: bool,
    /// The stored replay, if there is one.
    pub bundle: Option<&'a [u8]>,
    pub ended_at: i64,
}

/// Whether seat `i` belongs to a person, including one who forfeited it to a
/// bot.
pub fn is_human(seat: &SeatRecord, config: &GameConfig, i: usize) -> bool {
    seat.kind == "Human" || config.forfeits.iter().any(|(s, _)| *s == i)
}

/// The report for a finished game, or `None` when it must not be reported:
/// no human action, or no seat held by a signed-in full account.
pub fn build_report(input: HistoryInput<'_>) -> Option<HistoryReport> {
    let HistoryInput {
        seats,
        config,
        game,
        moves,
        ended_at,
        ..
    } = input;
    let any_full = seats
        .iter()
        .enumerate()
        .any(|(i, s)| is_human(s, config, i) && s.account_id.is_some() && !s.guest);
    if config.human_actions == 0 || moves == 0 || !any_full {
        return None;
    }

    let finished = game.filter(|g| g.is_over() && !input.abandoned);
    let abandoned = finished.is_none();
    let places = finished.map(|g| accounts::placements(g.totals(), &config.forfeits));
    let firsts = places
        .iter()
        .flatten()
        .filter(|place| place.place == 1)
        .count();
    let history = game.map(Game::history);

    let report_seats = seats
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let kind = match (is_human(s, config, i), s.account_id, s.guest) {
                (false, _, _) => HistorySeatKind::Bot,
                (true, Some(_), false) => HistorySeatKind::Full,
                (true, Some(_), true) => HistorySeatKind::Guest,
                (true, None, _) => HistorySeatKind::Anonymous,
            };
            let place = places.as_ref().map(|p| p[i].place);
            let result = match place {
                None => SeatResult::None,
                Some(1) if firsts == 1 => SeatResult::Win,
                Some(1) => SeatResult::Draw,
                Some(_) => SeatResult::Loss,
            };
            let end = if abandoned {
                SeatEnd::Abandoned
            } else if config.forfeits.iter().any(|(f, _)| *f == i) {
                SeatEnd::Forfeit
            } else if !config.forfeits.is_empty() {
                SeatEnd::OpponentForfeit
            } else {
                SeatEnd::Completed
            };
            let mut scores = BTreeMap::new();
            if let Some(history) = &history {
                let results = || history.rounds.iter().map(|r| &r.results[i]);
                let mut add = |key: &str, n: usize| scores.insert(key.to_string(), n as f64);
                add("rounds", results().count());
                add(
                    "exact_bids",
                    results().filter(|r| r.bid == r.tricks).count(),
                );
                add("tricks", results().map(|r| r.tricks).sum());
            }
            HistorySeat {
                seat: i as u16,
                account_id: s.account_id,
                kind,
                display_name: (!s.name.is_empty()).then(|| s.name.clone()),
                bot: (kind == HistorySeatKind::Bot).then(|| HistoryBot {
                    strategy: s.bot_strategy.clone().unwrap_or_default(),
                    version: None,
                    difficulty: None,
                }),
                result,
                place,
                end,
                score: game.map(|g| f64::from(g.totals()[i])),
                scores,
                side: None,
                facets: Map::new(),
            }
        })
        .collect();

    let n = seats.len();
    let mut facets = Map::new();
    let settings = json!(config.rules);
    for (setting, choice) in settings.as_object().into_iter().flatten() {
        facets.insert(setting.clone(), choice.clone());
    }
    facets.insert("num_players".into(), json!(n));
    if let Some(t) = config.turn_timer_secs {
        facets.insert("turn_timer_secs".into(), json!(t));
    }
    let mode = config.ledger.unwrap_or(LedgerMode::Casual);
    let started_at = config.started_at;
    Some(HistoryReport {
        schema: HISTORY_SCHEMA,
        started_at,
        ended_at,
        duration_secs: started_at.map_or(0, |s| ended_at.saturating_sub(s).max(0) as u64),
        moves,
        end: if abandoned {
            HistoryEnd::Abandoned
        } else {
            HistoryEnd::Completed
        },
        rated: mode == LedgerMode::Rated,
        pool: accounts::pool(mode).to_string(),
        variant: accounts::variant(&config.rules).to_string(),
        rules_version: ENGINE_REV.to_string(),
        engine_build: store::engine_build(),
        score_order: Some(ScoreOrder::Desc),
        seats: report_seats,
        metadata: json!({
            "rules": config.rules,
            "num_players": n,
            "turn_timer_secs": config.turn_timer_secs,
            "rounds": history.map_or(0, |h| h.rounds.len()),
        }),
        facets,
        replay: input
            .bundle
            .map_or_else(ReplayRef::unavailable, |b| replay_ref(b, ended_at)),
    })
}

/// `ReplayRef` for a stored bundle (the JSON bytes written to `game_replays`).
fn replay_ref(bundle_json: &[u8], finished_at: i64) -> ReplayRef {
    ReplayRef::for_bundle(&game_accounts::store::ReplayBundle {
        replay_format: REPLAY_FORMAT,
        rules_rev: ENGINE_REV,
        engine_build: store::engine_build(),
        bundle: String::from_utf8_lossy(bundle_json).into_owned(),
        finished_at,
    })
}

/// Seat accounts that may view a replay: human seats with an account id.
pub fn replay_viewers(seats: &[SeatRecord], config: &GameConfig) -> Vec<uuid::Uuid> {
    seats
        .iter()
        .enumerate()
        .filter(|(i, s)| is_human(s, config, *i))
        .filter_map(|(_, s)| s.account_id)
        .collect()
}
