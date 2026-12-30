//! Saved games: the seed, the seats and every action. Replaying them rebuilds
//! the game exactly.
//!
//! A save gives away every hidden card, because the seed fixes the shuffles,
//! and shows which plays were illegal.
//! Never send one to a player while an online game is running.

use serde::{Deserialize, Serialize};

use crate::error::{GameError, Result};
use crate::game::{ENGINE_REV, Game, PlayerAction};
use crate::history::GameHistory;
use crate::rules::{RuleOptions, Rules};
use crate::seed::GameSeed;
use crate::strategies::strategy_by_name;

pub const SAVE_FORMAT: &str = "rage-save";
pub const SAVE_VERSION: u32 = 1;
/// Written into every save, for anyone who opens the file.
pub const SAVE_NOTICE: &str =
    "This file reveals every hidden card. Do not open it if you are still playing this game.";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Seat {
    pub name: String,
    /// The strategy playing this seat, or `None` for a person.
    pub strategy: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedGame {
    pub format: String,
    #[serde(default)]
    pub notice: String,
    pub version: u32,
    pub engine_rev: u32,
    pub rules: RuleOptions,
    /// Numbers stay below 2^53, so JavaScript can hold them exactly.
    pub seed: GameSeed,
    pub seats: Vec<Seat>,
    pub actions: Vec<PlayerAction>,
}

impl SavedGame {
    pub fn new(
        rules: RuleOptions,
        seed: impl Into<GameSeed>,
        seats: Vec<Seat>,
        actions: Vec<PlayerAction>,
    ) -> Self {
        SavedGame {
            format: SAVE_FORMAT.into(),
            notice: SAVE_NOTICE.into(),
            version: SAVE_VERSION,
            engine_rev: ENGINE_REV,
            rules,
            seed: seed.into(),
            seats,
            actions,
        }
    }

    /// A simulated game, whose player names are strategy names.
    pub fn from_simulation(history: &GameHistory) -> Self {
        let seats = history
            .player_names
            .iter()
            .map(|name| Seat {
                name: name.clone(),
                strategy: Some(name.clone()),
            })
            .collect();
        SavedGame {
            engine_rev: history.engine_rev,
            ..Self::new(history.rules, history.seed, seats, history.actions())
        }
    }

    pub fn parse(text: &str) -> Result<Self> {
        let save: SavedGame =
            serde_json::from_str(text).map_err(|e| GameError::InvalidSave(e.to_string()))?;
        if save.format != SAVE_FORMAT {
            return Err(GameError::InvalidSave("not a Rage save".into()));
        }
        if save.version != SAVE_VERSION {
            return Err(GameError::InvalidSave(format!(
                "version {} is not supported",
                save.version
            )));
        }
        Ok(save)
    }

    /// False if another engine revision wrote this save, so it may not replay
    /// the way it was played.
    pub fn is_current(&self) -> bool {
        self.engine_rev == ENGINE_REV
    }

    fn start(&self) -> Result<Game> {
        for seat in &self.seats {
            if let Some(name) = &seat.strategy {
                let strategy = strategy_by_name(name)?;
                if !strategy.supports(&Rules::from(self.rules)) {
                    return Err(GameError::UnsupportedStrategy(name.clone()));
                }
            }
        }
        let names = self.seats.iter().map(|s| s.name.clone()).collect();
        Game::new(self.rules, names, self.seed)
    }

    /// The game after the first `count` actions.
    pub fn game_at(&self, count: usize) -> Result<Game> {
        let mut game = self.start()?;
        for action in self.actions.iter().take(count) {
            game.apply(*action)?;
        }
        Ok(game)
    }

    pub fn game(&self) -> Result<Game> {
        self.game_at(self.actions.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::Ruleset;
    use crate::simulator::play_game;
    use crate::strategies::strategies_for;

    fn finished() -> (GameHistory, SavedGame) {
        let rules = RuleOptions {
            ruleset: Ruleset::Challenges,
            ..RuleOptions::default()
        };
        let bots: Vec<_> = strategies_for(&rules).into_iter().take(8).collect();
        let history = play_game(rules, &bots, 12).unwrap();
        let save = SavedGame::from_simulation(&history);
        (history, save)
    }

    #[test]
    fn a_save_rebuilds_the_game() {
        let (history, save) = finished();
        let text = serde_json::to_string(&save).unwrap();
        let loaded = SavedGame::parse(&text).unwrap();
        assert_eq!(loaded, save);
        assert!(loaded.is_current());
        assert_eq!(loaded.game().unwrap().history(), history);
        assert_eq!(loaded.game_at(3).unwrap().action_count(), 3);
    }

    #[test]
    fn bad_saves_are_refused() {
        let (_, save) = finished();
        assert!(SavedGame::parse("{}").is_err());
        assert!(SavedGame::parse("not json").is_err());
        let write = |save: &SavedGame| serde_json::to_string(save).unwrap();
        let mut other = save.clone();
        other.format = "skat".into();
        assert!(SavedGame::parse(&write(&other)).is_err());
        let mut newer = save.clone();
        newer.version = 99;
        assert!(SavedGame::parse(&write(&newer)).is_err());
        let mut old = save.clone();
        old.engine_rev = 0;
        assert!(!SavedGame::parse(&write(&old)).unwrap().is_current());
        let mut illegal = save.clone();
        illegal.actions.insert(0, PlayerAction::ContinueToNextRound);
        assert!(illegal.game().is_err());
        let mut mismatch = save;
        mismatch.rules = RuleOptions::default();
        assert!(mismatch.game().is_err(), "Fibber needs challenges");
    }
}
