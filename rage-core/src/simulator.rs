//! Batches of bot games and the statistics drawn from them.

use chacha20::ChaCha12Rng;
use rand::SeedableRng;
use rand::prelude::SliceRandom;
use serde::{Deserialize, Serialize};

use crate::error::{GameError, Result};
use crate::game::Game;
use crate::history::GameHistory;
use crate::rules::{RuleOptions, Rules};
use crate::seed::{GameSeed, mix};
use crate::strategies::strategy_by_name;
use crate::strategy::Strategy;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SimulatorConfig {
    pub rules: RuleOptions,
    /// The bots at the table. Every game seats them in a new random order.
    pub strategies: Vec<String>,
    pub num_games: usize,
    pub base_seed: u64,
}

/// What one seat did over one game.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeatStats {
    pub score: i32,
    /// Tricks bid and tricks won, over all rounds.
    pub bid: u32,
    pub tricks: u32,
    /// Rounds in which the bid was hit exactly.
    pub exact: u32,
    /// Rounds that ended with more or fewer tricks than bid.
    pub over: u32,
    pub under: u32,
    pub illegal_plays: u32,
    /// Illegal plays that a challenge took back.
    pub caught: u32,
    pub challenges: u32,
    /// Challenges that earned points.
    pub upheld: u32,
    /// Times this seat gave in although its play was legal.
    pub gave_in_innocent: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameStats {
    pub seed: GameSeed,
    pub winners: Vec<usize>,
    pub seats: Vec<SeatStats>,
    /// Points scored in each round, per player.
    pub round_points: Vec<Vec<i32>>,
}

impl GameStats {
    pub fn from_history(history: &GameHistory) -> GameStats {
        let mut seats = vec![SeatStats::default(); history.player_names.len()];
        for (seat, &score) in seats.iter_mut().zip(&history.totals) {
            seat.score = score;
        }
        for round in &history.rounds {
            for (seat, result) in seats.iter_mut().zip(&round.results) {
                seat.bid += result.bid as u32;
                seat.tricks += result.tricks as u32;
                seat.exact += u32::from(result.tricks == result.bid);
                seat.over += u32::from(result.tricks > result.bid);
                seat.under += u32::from(result.tricks < result.bid);
            }
            for play in round.tricks.iter().flat_map(|t| &t.plays) {
                let caught = play.returned.is_some_and(|r| !r.legal);
                let innocent = play.returned.is_some_and(|r| r.legal);
                seats[play.player].illegal_plays += u32::from(caught || !play.legal);
                seats[play.player].caught += u32::from(caught);
                seats[play.player].gave_in_innocent += u32::from(innocent);
                if let Some(challenger) = play.challenged_by {
                    seats[challenger].challenges += 1;
                    seats[challenger].upheld += u32::from(caught || innocent);
                }
            }
        }
        GameStats {
            seed: history.seed,
            winners: history.winners.clone(),
            seats,
            round_points: history
                .rounds
                .iter()
                .map(|r| r.results.iter().map(|p| p.points).collect())
                .collect(),
        }
    }

    /// The same game with players listed by who they are, not where they sat.
    /// `seating` holds the entrant in each seat.
    pub fn by_entrant(mut self, seating: &[usize]) -> GameStats {
        fn reorder<T: Clone>(seats: &[T], seating: &[usize]) -> Vec<T> {
            let mut order: Vec<usize> = (0..seats.len()).collect();
            order.sort_by_key(|&seat| seating[seat]);
            order.into_iter().map(|seat| seats[seat].clone()).collect()
        }
        self.seats = reorder(&self.seats, seating);
        for points in &mut self.round_points {
            *points = reorder(points, seating);
        }
        for winner in &mut self.winners {
            *winner = seating[*winner];
        }
        self.winners.sort_unstable();
        self
    }

    /// Share of the win: 1 for a sole winner, split evenly on a tie.
    pub fn win_share(&self, seat: usize) -> f64 {
        if self.winners.contains(&seat) {
            1.0 / self.winners.len() as f64
        } else {
            0.0
        }
    }
}

/// A mean with its 95% margin of error (normal approximation).
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Estimate {
    pub mean: f64,
    pub margin: f64,
}

/// Exact running sums, so batches played apart add up to the same result in any
/// order. Values are whole numbers of some unit, which `estimate` divides out.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Running {
    n: u64,
    sum: i64,
    squares: u128,
}

impl Running {
    fn add(&mut self, value: i64) {
        self.n += 1;
        self.sum += value;
        self.squares += u128::from(value.unsigned_abs()).pow(2);
    }

    fn merge(&mut self, other: &Running) {
        self.n += other.n;
        self.sum += other.sum;
        self.squares += other.squares;
    }

    fn estimate(&self, per_unit: u64) -> Estimate {
        if self.n == 0 {
            return Estimate::default();
        }
        let n = self.n as f64;
        let unit = per_unit as f64;
        let margin = if self.n > 1 {
            // n² times the variance, exact until the division.
            let spread =
                u128::from(self.n) * self.squares - u128::from(self.sum.unsigned_abs()).pow(2);
            1.96 * (spread as f64 / (n * n * (n - 1.0))).sqrt()
        } else {
            0.0
        };
        Estimate {
            mean: self.sum as f64 / n / unit,
            margin: margin / unit,
        }
    }
}

/// Divisible by every number of winners who can share a game, 1 to 8.
const WIN_UNIT: i64 = 840;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct SeatTally {
    win: Running,
    score: Running,
    exact: Running,
    min: Option<i32>,
    max: Option<i32>,
    bid: u64,
    tricks: u64,
    over: u64,
    under: u64,
    illegal_plays: u64,
    caught: u64,
    challenges: u64,
    upheld: u64,
    gave_in_innocent: u64,
}

/// Results of a batch so far. Every estimate treats one game as one
/// observation, because rounds and seats within a game are not independent.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tally {
    seats: Vec<SeatTally>,
    points: Running,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SeatSummary {
    /// Share of games won, from 0 to 1. A tie is split.
    pub win_rate: Estimate,
    pub score: Estimate,
    pub min_score: i32,
    pub max_score: i32,
    /// Share of rounds in which the bid was hit exactly.
    pub exact_rate: Estimate,
    /// Share of rounds with more tricks than bid, and with fewer.
    pub over_rate: f64,
    pub under_rate: f64,
    /// Tricks bid and won per round.
    pub bid: f64,
    pub tricks: f64,
    /// Per game.
    pub illegal_plays: f64,
    pub caught: f64,
    pub challenges: f64,
    pub upheld: f64,
    pub gave_in_innocent: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Summary {
    pub num_games: usize,
    pub seats: Vec<SeatSummary>,
    /// Points per player per round.
    pub points_per_round: Estimate,
}

impl Tally {
    pub fn new(num_players: usize) -> Tally {
        Tally {
            seats: vec![SeatTally::default(); num_players],
            ..Tally::default()
        }
    }

    pub fn add(&mut self, game: &GameStats) {
        for (i, (tally, seat)) in self.seats.iter_mut().zip(&game.seats).enumerate() {
            let won = game.winners.contains(&i);
            tally.win.add(if won {
                WIN_UNIT / game.winners.len() as i64
            } else {
                0
            });
            tally.score.add(seat.score.into());
            tally.exact.add(seat.exact.into());
            tally.min = Some(tally.min.map_or(seat.score, |m| m.min(seat.score)));
            tally.max = tally.max.max(Some(seat.score));
            tally.bid += u64::from(seat.bid);
            tally.tricks += u64::from(seat.tricks);
            tally.over += u64::from(seat.over);
            tally.under += u64::from(seat.under);
            tally.illegal_plays += u64::from(seat.illegal_plays);
            tally.caught += u64::from(seat.caught);
            tally.challenges += u64::from(seat.challenges);
            tally.upheld += u64::from(seat.upheld);
            tally.gave_in_innocent += u64::from(seat.gave_in_innocent);
        }
        self.points
            .add(game.seats.iter().map(|s| i64::from(s.score)).sum());
    }

    /// Add games of the same batch that were played elsewhere.
    pub fn merge(&mut self, other: &Tally) {
        for (mine, theirs) in self.seats.iter_mut().zip(&other.seats) {
            mine.win.merge(&theirs.win);
            mine.score.merge(&theirs.score);
            mine.exact.merge(&theirs.exact);
            mine.min = mine.min.into_iter().chain(theirs.min).min();
            mine.max = mine.max.max(theirs.max);
            mine.bid += theirs.bid;
            mine.tricks += theirs.tricks;
            mine.over += theirs.over;
            mine.under += theirs.under;
            mine.illegal_plays += theirs.illegal_plays;
            mine.caught += theirs.caught;
            mine.challenges += theirs.challenges;
            mine.upheld += theirs.upheld;
            mine.gave_in_innocent += theirs.gave_in_innocent;
        }
        self.points.merge(&other.points);
    }

    pub fn summary(&self) -> Summary {
        let games = self.points.n.max(1) as f64;
        let rounds = games * Rules::NUM_ROUNDS as f64;
        Summary {
            num_games: self.points.n as usize,
            seats: self
                .seats
                .iter()
                .map(|s| SeatSummary {
                    win_rate: s.win.estimate(WIN_UNIT as u64),
                    score: s.score.estimate(1),
                    min_score: s.min.unwrap_or(0),
                    max_score: s.max.unwrap_or(0),
                    exact_rate: s.exact.estimate(Rules::NUM_ROUNDS as u64),
                    over_rate: s.over as f64 / rounds,
                    under_rate: s.under as f64 / rounds,
                    bid: s.bid as f64 / rounds,
                    tricks: s.tricks as f64 / rounds,
                    illegal_plays: s.illegal_plays as f64 / games,
                    caught: s.caught as f64 / games,
                    challenges: s.challenges as f64 / games,
                    upheld: s.upheld as f64 / games,
                    gave_in_innocent: s.gave_in_innocent as f64 / games,
                })
                .collect(),
            points_per_round: self
                .points
                .estimate((Rules::NUM_ROUNDS * self.seats.len().max(1)) as u64),
        }
    }
}

pub struct Simulator {
    config: SimulatorConfig,
    strategies: Vec<Box<dyn Strategy>>,
}

impl Simulator {
    /// Fails on an unknown strategy, or one that does not play these settings.
    pub fn new(config: SimulatorConfig) -> Result<Simulator> {
        let strategies = config
            .strategies
            .iter()
            .map(|name| strategy_by_name(name))
            .collect::<Result<Vec<_>>>()?;
        if let Some(refused) = strategies
            .iter()
            .find(|s| !s.supports(&config.rules.into()))
        {
            return Err(GameError::UnsupportedStrategy(refused.name().into()));
        }
        Ok(Simulator { config, strategies })
    }

    fn seed(&self, index: usize) -> u64 {
        self.config.base_seed.wrapping_add(index as u64)
    }

    /// The entrant in each seat of game `index`. Shuffled for every game, because
    /// it matters who bids and plays before you.
    pub fn seating(&self, index: usize) -> Vec<usize> {
        const SEATING: u64 = u64::from_le_bytes(*b"seating!");
        let mut seating: Vec<usize> = (0..self.strategies.len()).collect();
        seating.shuffle(&mut ChaCha12Rng::seed_from_u64(mix(&[
            self.seed(index),
            SEATING,
        ])));
        seating
    }

    /// Play game `index` of the batch. Any game can be replayed on its own.
    /// Players are in seat order.
    pub fn play(&self, index: usize) -> Result<GameHistory> {
        let table: Vec<&dyn Strategy> = self
            .seating(index)
            .into_iter()
            .map(|entrant| self.strategies[entrant].as_ref())
            .collect();
        play_table(self.config.rules, &table, self.seed(index))
    }

    /// Play game `index` and list its players in the order of the config.
    pub fn stats(&self, index: usize) -> Result<GameStats> {
        let stats = GameStats::from_history(&self.play(index)?);
        Ok(stats.by_entrant(&self.seating(index)))
    }

    pub fn run(&self) -> Result<Vec<GameStats>> {
        (0..self.config.num_games).map(|i| self.stats(i)).collect()
    }
}

/// Play one full game between strategies.
pub fn play_game(
    rules: RuleOptions,
    strategies: &[Box<dyn Strategy>],
    seed: u64,
) -> Result<GameHistory> {
    let table: Vec<&dyn Strategy> = strategies.iter().map(AsRef::as_ref).collect();
    play_table(rules, &table, seed)
}

fn play_table(rules: RuleOptions, table: &[&dyn Strategy], seed: u64) -> Result<GameHistory> {
    let names = table.iter().map(|s| s.name().to_string()).collect();
    let mut game = Game::new(rules, names, seed)?;
    game.play_out(table)?;
    Ok(game.history())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::Ruleset;

    fn simulator(names: &[&str], num_games: usize, base_seed: u64) -> Simulator {
        Simulator::new(SimulatorConfig {
            rules: RuleOptions {
                ruleset: Ruleset::Challenges,
                ..RuleOptions::default()
            },
            strategies: names.iter().map(|n| n.to_string()).collect(),
            num_games,
            base_seed,
        })
        .unwrap()
    }

    #[test]
    fn estimates_match_the_textbook() {
        for shift in [0, -7] {
            let mut running = Running::default();
            for value in [2, 4, 4, 4, 5, 5, 7, 9] {
                running.add(value + shift);
            }
            let Estimate { mean, margin } = running.estimate(1);
            assert!((mean - 5.0 - shift as f64).abs() < 1e-12);
            assert!((margin - 1.96 * (32.0_f64 / 7.0 / 8.0).sqrt()).abs() < 1e-12);
        }
    }

    #[test]
    fn a_tally_adds_up() {
        let games = simulator(&["Steady", "Fibber", "Skeptic"], 20, 5)
            .run()
            .unwrap();
        let mut tally = Tally::new(3);
        games.iter().for_each(|g| tally.add(g));
        let summary = tally.summary();
        assert_eq!(summary.num_games, 20);
        let sum = |f: fn(&SeatSummary) -> f64| summary.seats.iter().map(f).sum::<f64>();
        assert!((sum(|s| s.win_rate.mean) - 1.0).abs() < 1e-9);
        assert!((sum(|s| s.score.mean) - summary.points_per_round.mean * 30.0).abs() < 1e-6);
        assert!((sum(|s| s.tricks) - 5.5).abs() < 1e-9);
        for seat in &summary.seats {
            let all = seat.exact_rate.mean + seat.over_rate + seat.under_rate;
            assert!((all - 1.0).abs() < 1e-9);
        }
        assert_eq!(summary.seats[0].illegal_plays, 0.0);
        assert!(summary.seats[1].illegal_plays >= summary.seats[1].caught);
    }

    #[test]
    fn a_split_batch_adds_up_exactly() {
        let games = simulator(&["Steady", "Monk", "Fibber", "Skeptic"], 24, 77)
            .run()
            .unwrap();
        let mut whole = Tally::new(4);
        games.iter().for_each(|g| whole.add(g));
        for workers in [2, 5] {
            let mut merged = Tally::new(4);
            for worker in (0..workers).rev() {
                let mut part = Tally::new(4);
                games
                    .iter()
                    .skip(worker)
                    .step_by(workers)
                    .for_each(|g| part.add(g));
                let text = serde_json::to_string(&part).unwrap();
                merged.merge(&serde_json::from_str(&text).unwrap());
            }
            assert_eq!(merged, whole);
        }
    }

    #[test]
    fn seating_is_fair_and_credited_to_the_right_bot() {
        let names = ["Monk", "Steady", "Hothead"];
        let simulator = simulator(&names, 600, 1);
        let mut follows = [0_i32; 3];
        for index in 0..600 {
            let seating = simulator.seating(index);
            let at = seating.iter().position(|&e| e == 0).unwrap();
            follows[seating[(at + 2) % 3]] += 1;
        }
        assert_eq!(follows[0], 0);
        assert!(follows[1].abs_diff(300) < 60, "{follows:?}");
        for index in 0..5 {
            let history = simulator.play(index).unwrap();
            let stats = simulator.stats(index).unwrap();
            for (seat, name) in history.player_names.iter().enumerate() {
                let entrant = names.iter().position(|n| n == name).unwrap();
                assert_eq!(stats.seats[entrant].score, history.totals[seat]);
                assert_eq!(
                    stats.winners.contains(&entrant),
                    history.winners.contains(&seat)
                );
            }
        }
    }
}
