//! Browser bindings: JSON strings in and out, no game logic of its own.

use rage_core::card::Card;
use rage_core::game::{ENGINE_REV, Game, GameView, PlayerAction};
use rage_core::rules::{ChallengeValues, RuleOptions, Rules, SETTINGS, Setting};
use rage_core::save::{SavedGame, Seat};
use rage_core::seed::GameSeed;
use rage_core::simulator::{Simulator, SimulatorConfig, Tally};
use rage_core::strategies::{strategies_for, strategy_by_name};
use rage_core::strategy::{Strategy, StrategyDescription};
use serde::{Deserialize, Serialize};
use wasm_bindgen::prelude::*;

type Js<T> = Result<T, JsError>;

fn json(value: &impl Serialize) -> Js<String> {
    Ok(serde_json::to_string(value)?)
}

fn parse<'a, T: Deserialize<'a>>(text: &'a str) -> Js<T> {
    Ok(serde_json::from_str(text)?)
}

#[wasm_bindgen]
pub fn engine_rev() -> u32 {
    ENGINE_REV
}

#[derive(Serialize)]
struct GameInfo {
    min_players: usize,
    max_players: usize,
    num_rounds: usize,
    /// How many of each are in the deck.
    bonus_cards: u8,
    mad_cards: u8,
    defaults: RuleOptions,
    settings: &'static [Setting],
}

/// The size of a table and every setting with its choices.
#[wasm_bindgen]
pub fn game_info() -> Js<String> {
    json(&GameInfo {
        min_players: Rules::MIN_PLAYERS,
        max_players: Rules::MAX_PLAYERS,
        num_rounds: Rules::NUM_ROUNDS,
        bonus_cards: Card::BONUS.copies(),
        mad_cards: Card::MAD.copies(),
        defaults: RuleOptions::default(),
        settings: &SETTINGS,
    })
}

#[derive(Serialize)]
struct RuleInfo {
    /// Complete, with the defaults filled in.
    rules: RuleOptions,
    may_be_rated: bool,
    /// Points a challenge moves. Not a setting.
    challenge_values: ChallengeValues,
    has_challenges: bool,
    /// Cards in each hand, round by round.
    hand_sizes: Vec<usize>,
    strategies: Vec<Bot>,
}

#[derive(Serialize)]
struct Bot {
    #[serde(flatten)]
    about: StrategyDescription,
    /// Null until it has been measured with these settings.
    rating: Option<i64>,
}

const BOTS: &str = include_str!("../../bots.json");

fn rating(bots: &serde_json::Value, strategy: &str, rules: &RuleOptions) -> Option<i64> {
    if !rules.may_be_rated() {
        return None;
    }
    let bot = bots["bots"]
        .as_array()?
        .iter()
        .find(|b| b["strategy"] == strategy)?;
    bot["ratings"]["rage:ffa"]["display"].as_i64()
}

/// Check settings, and list the bots that may be offered with them.
#[wasm_bindgen]
pub fn rule_info(rules: &str) -> Js<String> {
    let rules = RuleOptions::parse(rules)?;
    let ratings = serde_json::from_str(BOTS)?;
    let engine = Rules::from(rules);
    json(&RuleInfo {
        rules,
        may_be_rated: rules.may_be_rated(),
        challenge_values: engine.challenge_values(),
        has_challenges: engine.has_challenges(),
        hand_sizes: (0..Rules::NUM_ROUNDS)
            .map(|r| engine.hand_size(r))
            .collect(),
        strategies: strategies_for(&rules)
            .iter()
            .map(|s| Bot {
                about: s.describe(),
                rating: rating(&ratings, s.name(), &rules),
            })
            .collect(),
    })
}

/// What a player did in a round at a real table, as written on a scorecard.
#[derive(Deserialize)]
struct TableHand {
    bid: usize,
    tricks: usize,
    bonus: usize,
    mad: usize,
    /// Won and lost with challenges.
    challenge: i32,
}

/// Points for a round that was played with real cards.
#[wasm_bindgen]
pub fn score_hand(rules: &str, hand: &str) -> Js<i32> {
    let hand: TableHand = parse(hand)?;
    let rules = Rules::from(RuleOptions::parse(rules)?);
    Ok(rules.round_points(hand.bid, hand.tricks, hand.bonus, hand.mad) + hand.challenge)
}

#[derive(Serialize)]
struct SaveInfo {
    rules: RuleOptions,
    seats: Vec<Seat>,
    engine_rev: u32,
    /// False when another engine revision wrote it.
    current: bool,
    actions: usize,
    /// Why it cannot be replayed with this engine, if it cannot.
    problem: Option<String>,
    round: usize,
    finished: bool,
    totals: Vec<i32>,
}

/// Look at a save before opening it. Fails only if it is not a save at all.
#[wasm_bindgen]
pub fn inspect_save(text: &str) -> Js<String> {
    let save = SavedGame::parse(text)?;
    let game = save.game();
    let (round, finished, totals) = match &game {
        Ok(game) => (
            game.snapshot().round,
            game.is_over(),
            game.totals().to_vec(),
        ),
        Err(_) => (0, false, Vec::new()),
    };
    json(&SaveInfo {
        current: save.is_current(),
        engine_rev: save.engine_rev,
        actions: save.actions.len(),
        problem: game.err().map(|e| e.to_string()),
        rules: save.rules,
        seats: save.seats,
        round,
        finished,
        totals,
    })
}

#[derive(Deserialize)]
struct NewGame {
    rules: RuleOptions,
    seed: GameSeed,
    seats: Vec<Seat>,
}

/// A game on this device. It holds every hidden card, so the page must only
/// render the views it asks for.
#[wasm_bindgen]
pub struct LocalGame {
    game: Game,
    save: SavedGame,
    /// The bot in each seat, or `None` for a person.
    bots: Vec<Option<Box<dyn Strategy>>>,
}

impl LocalGame {
    fn open(save: SavedGame) -> Js<LocalGame> {
        Ok(LocalGame {
            game: save.game()?,
            bots: save
                .seats
                .iter()
                .map(|seat| seat.strategy.as_deref().map(strategy_by_name).transpose())
                .collect::<Result<_, _>>()?,
            save,
        })
    }

    fn apply(&mut self, action: PlayerAction) -> Js<()> {
        self.game.apply(action)?;
        self.save.actions.push(action);
        Ok(())
    }
}

#[wasm_bindgen]
impl LocalGame {
    #[wasm_bindgen(constructor)]
    pub fn new(config: &str) -> Js<LocalGame> {
        let NewGame { rules, seed, seats } = parse(config)?;
        LocalGame::open(SavedGame::new(rules, seed, seats, Vec::new()))
    }

    pub fn load(text: &str) -> Js<LocalGame> {
        let old = SavedGame::parse(text)?;
        // Its actions are legal under this engine, so it continues as ours.
        LocalGame::open(SavedGame::new(old.rules, old.seed, old.seats, old.actions))
    }

    pub fn save(&self) -> Js<String> {
        json(&self.save)
    }

    pub fn view(&self, viewer: Option<usize>) -> Js<String> {
        json(&self.game.view(viewer))
    }

    pub fn act(&mut self, action: &str) -> Js<()> {
        self.apply(parse(action)?)
    }

    /// Make the next move of any bot: a challenge, a pass, or its turn. Returns
    /// whether there was one.
    pub fn bot_act(&mut self) -> Js<bool> {
        let bots = &self.bots;
        let action = self.game.next_bot_action(|seat| bots[seat].as_deref())?;
        if let Some(action) = action {
            self.apply(action)?;
        }
        Ok(action.is_some())
    }
}

#[derive(Serialize)]
struct Hand {
    player: usize,
    cards: Vec<Card>,
}

#[derive(Serialize)]
struct Frame {
    view: GameView,
    /// The viewer's hand, or everyone's when there is no viewer.
    hands: Vec<Hand>,
    /// Players whose card in this trick is illegal, as far as the viewer knows.
    /// Everyone's when there is no viewer.
    illegal: Vec<usize>,
    /// The same for cards that a challenge took back in this trick. This is the
    /// only place that tells whether someone who gave in had lied.
    illegal_returned: Vec<usize>,
    /// The move that comes next.
    next: Option<PlayerAction>,
}

#[derive(Serialize)]
struct ReplayInfo {
    reviewable: bool,
    rules: RuleOptions,
    seats: Vec<Seat>,
    /// Actions in the game: frames run from 0 to this number.
    actions: usize,
    /// The frame each round starts on.
    rounds: Vec<usize>,
}

/// Steps through a saved game.
#[wasm_bindgen]
pub struct Replay {
    reviewable: bool,
    save: SavedGame,
    at: usize,
    game: Game,
    rounds: Vec<usize>,
}

#[wasm_bindgen]
impl Replay {
    #[wasm_bindgen(constructor)]
    pub fn new(text: &str) -> Js<Replay> {
        let save = SavedGame::parse(text)?;
        let reviewable = save.game()?.is_over() && save.is_current();
        let later = save
            .actions
            .iter()
            .enumerate()
            .filter(|(_, action)| **action == PlayerAction::ContinueToNextRound)
            .map(|(at, _)| at + 1);
        let rounds = std::iter::once(0).chain(later).collect();
        Ok(Replay {
            reviewable,
            game: save.game_at(0)?,
            save,
            at: 0,
            rounds,
        })
    }

    pub fn info(&self) -> Js<String> {
        json(&ReplayInfo {
            reviewable: self.reviewable,
            rules: self.save.rules,
            seats: self.save.seats.clone(),
            actions: self.save.actions.len(),
            rounds: self.rounds.clone(),
        })
    }

    pub fn review(&self, player: usize) -> Js<String> {
        json(&self.save.review(player)?)
    }

    /// The table after `index` actions, as `viewer` saw it, or with all hands
    /// open.
    pub fn frame(&mut self, index: usize, viewer: Option<usize>) -> Js<String> {
        let index = index.min(self.save.actions.len());
        if index < self.at {
            self.game = self.save.game_at(index)?;
        } else {
            for action in &self.save.actions[self.at..index] {
                self.game.apply(*action)?;
            }
        }
        self.at = index;
        let table = self.game.snapshot();
        let shown = |player: usize| viewer.is_none_or(|v| v == player);
        json(&Frame {
            view: self.game.view(viewer),
            hands: table
                .hands
                .into_iter()
                .enumerate()
                .filter(|(player, _)| shown(*player))
                .map(|(player, cards)| Hand { player, cards })
                .collect(),
            illegal: table
                .trick
                .iter()
                .filter(|play| !play.legal && shown(play.player))
                .map(|play| play.player)
                .collect(),
            illegal_returned: table
                .trick
                .iter()
                .filter(|play| play.returned.is_some_and(|r| !r.legal) && shown(play.player))
                .map(|play| play.player)
                .collect(),
            next: self.save.actions.get(index).copied(),
        })
    }
}

#[derive(Serialize)]
struct GameRow {
    index: usize,
    scores: Vec<i32>,
    winners: Vec<usize>,
    /// Rounds in which each player hit their bid.
    exact: Vec<u32>,
}

/// One worker's share of a batch of bot games: every `step`th game from `first`.
#[wasm_bindgen]
pub struct SimulationBatch {
    simulator: Simulator,
    tally: Tally,
    num_games: usize,
    next: usize,
    step: usize,
}

#[wasm_bindgen]
impl SimulationBatch {
    #[wasm_bindgen(constructor)]
    pub fn new(config: &str, first: usize, step: usize) -> Js<SimulationBatch> {
        let config: SimulatorConfig = parse(config)?;
        let players = config.strategies.len();
        if !(Rules::MIN_PLAYERS..=Rules::MAX_PLAYERS).contains(&players) {
            return Err(JsError::new("this game needs 2 to 8 players"));
        }
        Ok(SimulationBatch {
            tally: Tally::new(players),
            num_games: config.num_games,
            simulator: Simulator::new(config)?,
            next: first,
            step: step.max(1),
        })
    }

    pub fn finished(&self) -> bool {
        self.next >= self.num_games
    }

    /// Play the next game and return its row, listing players in config order.
    pub fn run(&mut self) -> Js<String> {
        if self.finished() {
            return Err(JsError::new("this batch is finished"));
        }
        let stats = self.simulator.stats(self.next)?;
        self.tally.add(&stats);
        let row = GameRow {
            index: self.next,
            scores: stats.seats.iter().map(|s| s.score).collect(),
            exact: stats.seats.iter().map(|s| s.exact).collect(),
            winners: stats.winners,
        };
        self.next += self.step;
        json(&row)
    }

    /// Exact sums so far, for [`merged_summary`].
    pub fn tally(&self) -> Js<String> {
        json(&self.tally)
    }

    /// A game of this batch as a save, for the replay viewer.
    pub fn game(&self, index: usize) -> Js<String> {
        json(&SavedGame::from_simulation(&self.simulator.play(index)?))
    }
}

/// Statistics over the shares of a batch, however it was split.
#[wasm_bindgen]
pub fn merged_summary(tallies: Vec<String>) -> Js<String> {
    let mut parts = tallies.iter().map(|text| parse::<Tally>(text));
    let mut whole = parts
        .next()
        .ok_or_else(|| JsError::new("nothing to add up"))??;
    for part in parts {
        whole.merge(&part?);
    }
    json(&whole.summary())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn read(text: Js<String>) -> Value {
        serde_json::from_str(&text.unwrap_or_else(|_| panic!("the call failed"))).unwrap()
    }

    fn game() -> LocalGame {
        let config = json!({
            "rules": {"ruleset": "challenges"},
            "seed": 3,
            "seats": [
                {"name": "Ann", "strategy": null},
                {"name": "Bot", "strategy": "Mastermind"},
                {"name": "Cam", "strategy": "Fibber"},
            ],
        });
        LocalGame::new(&config.to_string()).unwrap_or_else(|_| panic!("no game"))
    }

    /// Ann bids one, plays the last card she may, even an illegal one, and
    /// challenges whatever she can.
    fn play_out(game: &mut LocalGame) {
        loop {
            let view = read(game.view(Some(0)));
            let mine = view["waiting_for"].as_array().unwrap().contains(&json!(0));
            let action = if let Some(target) = view["can_challenge"][0].as_u64() {
                json!({"type": "challenge", "player": 0, "target": target})
            } else if view["phase"] == "game_over" {
                return;
            } else if view["phase"] == "round_over" {
                json!({"type": "continue_to_next_round"})
            } else if !mine {
                assert!(game.bot_act().unwrap_or(false), "{view}");
                continue;
            } else if view["phase"] == "answer" {
                json!({"type": "answer", "player": 0, "show": view["round"] == 0})
            } else if view["phase"] == "bid" {
                json!({"type": "bid", "player": 0, "tricks": 1})
            } else {
                let choice = view["choices"].as_array().unwrap().last().unwrap();
                let kind = match view["phase"].as_str() {
                    Some("replace") => "replace",
                    _ => "play",
                };
                json!({
                    "type": kind, "player": 0,
                    "card": choice["card"], "named": choice["named"],
                })
            };
            assert!(game.act(&action.to_string()).is_ok(), "{action}");
        }
    }

    #[test]
    fn a_mixed_game_saves_loads_and_replays() {
        let mut game = game();
        play_out(&mut game);
        let save = game.save().unwrap_or_default();
        let loaded = LocalGame::load(&save).unwrap_or_else(|_| panic!("no load"));
        assert_eq!(read(loaded.view(None)), read(game.view(None)));

        let info = read(inspect_save(&save));
        assert_eq!(
            (&info["current"], &info["finished"]),
            (&json!(true), &json!(true))
        );

        let mut replay = Replay::new(&save).unwrap_or_else(|_| panic!("no replay"));
        let about = read(replay.info());
        assert_eq!(about["rounds"].as_array().unwrap().len(), 10);
        let last = about["actions"].as_u64().unwrap() as usize;
        let end = read(replay.frame(last, None));
        assert_eq!(end["view"], read(game.view(None)));
        assert_eq!(end["next"], Value::Null);
        let (mut lies, mut returned) = (0, 0);
        for index in (0..last).rev().step_by(3) {
            let open = read(replay.frame(index, None));
            assert_eq!(open["hands"].as_array().unwrap().len(), 3);
            lies += open["illegal"].as_array().unwrap().len();
            returned += open["illegal_returned"].as_array().unwrap().len();
            let own = read(replay.frame(index, Some(1)));
            assert_eq!(own["hands"].as_array().unwrap().len(), 1);
            assert_eq!(own["hands"][0]["cards"], own["view"]["hand"]);
        }
        assert!(lies > 0 && returned > 0);
    }

    #[test]
    fn settings_decide_which_bots_are_offered() {
        let info = read(game_info());
        assert_eq!(info["defaults"]["ruleset"], "fair_play");
        assert_eq!(info["settings"].as_array().unwrap().len(), 5);
        let plain = read(rule_info("{}"));
        assert_eq!(plain["rules"], info["defaults"]);
        assert_eq!(plain["may_be_rated"], true);
        assert!(!plain["strategies"].to_string().contains("Fibber"));
        let open = read(rule_info(r#"{"ruleset":"challenges"}"#));
        assert_eq!(open["may_be_rated"], false);
        let values = json!({"shown": 5, "gave_in": 10, "right": 5, "wrong": 5});
        assert_eq!(open["challenge_values"], values);
        assert!(open["strategies"].to_string().contains("Fibber"));
    }

    #[test]
    fn a_hand_from_a_real_table_is_scored_by_its_settings() {
        let score = |rules: &str, hand: Value| {
            score_hand(rules, &hand.to_string()).unwrap_or_else(|_| panic!("no score"))
        };
        let zero = json!({"bid": 0, "tricks": 0, "bonus": 0, "mad": 0, "challenge": 0});
        assert_eq!(score("{}", zero.clone()), 10);
        assert_eq!(score(r#"{"scoring":"classic"}"#, zero), 5);
        let miss = json!({"bid": 3, "tricks": 4, "bonus": 2, "mad": 1, "challenge": -5});
        assert_eq!(score("{}", miss), -1);
        let info = read(rule_info("{}"));
        assert_eq!(info["has_challenges"], false);
        assert_eq!(info["hand_sizes"], json!([10, 9, 8, 7, 6, 5, 4, 3, 2, 1]));
    }

    #[test]
    fn every_bot_has_a_name_and_description() {
        let bots: Value = serde_json::from_str(BOTS).unwrap();
        let listed: Vec<&str> = bots["bots"]
            .as_array()
            .unwrap()
            .iter()
            .map(|b| b["strategy"].as_str().unwrap())
            .collect();
        let all = rage_core::strategies::all_strategies();
        let names: Vec<&str> = all.iter().map(|s| s.name()).collect();
        assert_eq!(listed, names);
    }

    #[test]
    fn a_simulated_game_can_be_replayed() {
        let config = json!({
            "rules": {}, "strategies": ["Steady", "Monk"], "num_games": 5, "base_seed": 1,
        });
        let mut batches = [0, 1].map(|first| {
            SimulationBatch::new(&config.to_string(), first, 2)
                .unwrap_or_else(|_| panic!("no batch"))
        });
        let mut rows = Vec::new();
        for batch in &mut batches {
            while !batch.finished() {
                rows.push(read(batch.run()));
            }
        }
        rows.sort_by_key(|row| row["index"].as_u64());
        assert_eq!(rows.len(), 5);
        let info = read(inspect_save(&batches[0].game(4).unwrap_or_default()));
        let mut scores = [info["totals"].clone(), rows[4]["scores"].clone()];
        scores.iter_mut().for_each(|s| {
            s.as_array_mut()
                .unwrap()
                .sort_by_key(|v| v.as_i64().unwrap())
        });
        assert_eq!(scores[0], scores[1]);
        let tallies = batches.iter().map(|b| b.tally().unwrap_or_default());
        assert_eq!(read(merged_summary(tallies.collect()))["num_games"], 5);
    }
}
