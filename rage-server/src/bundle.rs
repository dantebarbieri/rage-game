//! Replay bundles: a finished game as one JSON document.
//!
//! `save` is an ordinary save file, which the browser's engine steps through.
//! `history` lists every card and score, so a later engine that shuffles
//! differently can still show the game. Both give away every hidden card, so a
//! bundle exists only once its game has ended.

use rage_core::game::{ENGINE_REV, Game, PlayerAction};
use rage_core::history::GameHistory;
use rage_core::rules::RuleOptions;
use rage_core::save::{SavedGame, Seat};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::accounts;
use crate::store::{self, GameConfig, SeatRecord};

pub const REPLAY_FORMAT: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReplaySeat {
    pub seat: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account_id: Option<uuid::Uuid>,
    pub display_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bot_strategy: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub forfeited: bool,
    /// Final place; ties share one. `None` if the game was abandoned.
    pub place: Option<u16>,
    pub total: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReplayBundle {
    pub replay_format: u32,
    pub game: String,
    pub rules_rev: u32,
    pub engine_build: String,
    pub rules: RuleOptions,
    pub turn_timer_secs: Option<u64>,
    pub rated: bool,
    pub finished: bool,
    pub seats: Vec<ReplaySeat>,
    pub save: SavedGame,
    pub history: GameHistory,
}

pub fn new_game(seats: &[SeatRecord], config: &GameConfig) -> Result<Game, String> {
    let names = seats.iter().map(|s| s.name.clone()).collect();
    Game::new(config.rules, names, config.seed).map_err(|e| e.to_string())
}

/// Fingerprint of the complete state, to prove that a log replays exactly.
/// Never sent to anyone: it covers the hidden cards.
pub fn state_hash(game: &Game) -> String {
    let state = serde_json::to_vec(&game.snapshot()).expect("a snapshot serializes");
    Sha256::digest(state)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// The bundle of a game that has ended.
pub fn build(
    seats: &[SeatRecord],
    config: &GameConfig,
    actions: &[PlayerAction],
) -> Result<Vec<u8>, String> {
    let mut game = new_game(seats, config)?;
    for action in actions {
        game.apply(*action).map_err(|e| e.to_string())?;
    }
    let places = game
        .is_over()
        .then(|| accounts::placements(game.totals(), &config.forfeits));
    let bundle = ReplayBundle {
        replay_format: REPLAY_FORMAT,
        game: accounts::GAME_ID.into(),
        rules_rev: ENGINE_REV,
        engine_build: store::engine_build(),
        rules: config.rules,
        turn_timer_secs: config.turn_timer_secs,
        rated: config.ledger == Some(store::LedgerMode::Rated),
        finished: game.is_over(),
        seats: seats
            .iter()
            .enumerate()
            .map(|(i, s)| ReplaySeat {
                seat: i,
                account_id: s.account_id,
                display_name: s.name.clone(),
                bot_strategy: s.bot_strategy.clone(),
                forfeited: config.forfeits.iter().any(|(f, _)| *f == i),
                place: places.as_ref().map(|p| p[i].place),
                total: game.totals()[i],
            })
            .collect(),
        save: SavedGame::new(
            config.rules,
            config.seed,
            seats
                .iter()
                .enumerate()
                .map(|(i, s)| Seat {
                    name: s.name.clone(),
                    // A forfeited seat was played by both, so it has no one bot.
                    strategy: s
                        .bot_strategy
                        .clone()
                        .filter(|_| !config.forfeits.iter().any(|(f, _)| *f == i)),
                })
                .collect(),
            actions.to_vec(),
        ),
        history: game.history(),
    };
    serde_json::to_vec(&bundle).map_err(|e| e.to_string())
}
