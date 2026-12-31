use std::collections::HashMap;

use rage_core::game::{Game, PlayerAction};
use rage_core::history::GameHistory;
use rage_core::rules::{RuleOptions, Rules, Ruleset};
use rage_core::save::{SavedGame, Seat};
use rage_core::seed::GameSeed;
use rage_core::simulator::{GameStats, Simulator, SimulatorConfig, play_game};
use rage_core::strategies::{strategies_for, strategy_by_name};
use rage_core::strategy::Strategy;

/// Bots for a table, a different mix for every start.
fn table(rules: RuleOptions, players: usize, start: usize) -> Vec<Box<dyn Strategy>> {
    let names: Vec<_> = strategies_for(&rules).iter().map(|s| s.name()).collect();
    (0..players)
        .map(|seat| strategy_by_name(names[(start * 3 + seat) % names.len()]).unwrap())
        .collect()
}

fn challenges() -> RuleOptions {
    RuleOptions {
        ruleset: Ruleset::Challenges,
        ..RuleOptions::default()
    }
}

#[test]
fn player_count_is_checked() {
    for players in [0, 1, 9] {
        let names = vec!["x".to_string(); players];
        assert!(Game::new(RuleOptions::default(), names, 0).is_err());
    }
}

#[test]
fn the_first_dealer_varies() {
    let mut dealers = HashMap::new();
    for seed in 0..400 {
        let names = vec!["x".to_string(); 4];
        let game = Game::new(RuleOptions::default(), names, seed).unwrap();
        *dealers.entry(game.view(None).dealer).or_insert(0) += 1;
    }
    assert_eq!(dealers.len(), 4);
    assert!(dealers.values().all(|&n| n > 60), "{dealers:?}");
}

#[test]
fn ten_rounds_from_ten_cards_to_one_and_the_deal_passes_left() {
    let rules = RuleOptions::default();
    let history = play_game(rules, &table(rules, 8, 0), 3).unwrap();
    assert_eq!(history.rounds.len(), 10);
    let mut totals = vec![0; 8];
    for (i, round) in history.rounds.iter().enumerate() {
        assert_eq!(round.dealer, (history.rounds[0].dealer + i) % 8);
        assert_eq!(round.tricks[0].leader, (round.dealer + 1) % 8);
        assert!(round.dealt_hands.iter().all(|h| h.len() == 10 - i));
        assert_eq!(round.tricks.len(), 10 - i);
        let won: usize = round.results.iter().map(|r| r.tricks).sum();
        assert_eq!(won, 10 - i);
        for pair in round.tricks.windows(2) {
            assert_eq!(pair[0].winner, Some(pair[1].leader));
        }
        for (total, result) in totals.iter_mut().zip(&round.results) {
            *total += result.points;
        }
        assert_eq!(round.totals, totals);
    }
    assert_eq!(history.totals, totals);
}

#[test]
fn games_replay_exactly_from_their_json() {
    for (start, rules) in RuleOptions::all().into_iter().enumerate() {
        for players in 2..=8 {
            let bots = table(rules, players, start + players);
            let seed = (start * 10 + players) as u64;
            let history = play_game(rules, &bots, seed).unwrap();
            let text = serde_json::to_string(&history).unwrap();
            let parsed: GameHistory = serde_json::from_str(&text).unwrap();
            assert_eq!(parsed, history);
            assert!(parsed.verify().unwrap());
            assert_eq!(play_game(rules, &bots, seed).unwrap(), history);

            let save = SavedGame::from_simulation(&history);
            let text = serde_json::to_string(&save).unwrap();
            let loaded = SavedGame::parse(&text).unwrap();
            assert_eq!(loaded.game().unwrap().history(), history);
        }
    }
}

#[test]
fn a_tampered_history_fails_verification() {
    let rules = challenges();
    let history = play_game(rules, &table(rules, 3, 1), 8).unwrap();
    let mut totals = history.clone();
    totals.totals[0] += 1;
    assert!(!totals.verify().unwrap());
    let mut lie = history;
    lie.rounds[0].tricks[0].plays[1].legal ^= true;
    assert!(!lie.verify().unwrap());
}

#[test]
fn a_resumed_game_continues_identically() {
    let rules = challenges();
    let bots = table(rules, 5, 1);
    let bots: Vec<&dyn Strategy> = bots.iter().map(AsRef::as_ref).collect();
    let seats: Vec<Seat> = bots
        .iter()
        .map(|b| Seat {
            name: b.name().into(),
            strategy: Some(b.name().into()),
        })
        .collect();
    let seed = GameSeed::Key([9; 32]);
    let names = seats.iter().map(|s| s.name.clone()).collect();
    let mut game = Game::new(rules, names, seed).unwrap();
    let mut log = Vec::new();
    for _ in 0..200 {
        let action = game
            .next_bot_action(|seat| Some(bots[seat]))
            .unwrap()
            .unwrap_or(PlayerAction::ContinueToNextRound);
        log.push(action);
        game.apply(action).unwrap();
    }
    let text = serde_json::to_string(&SavedGame::new(rules, seed, seats, log)).unwrap();
    let mut resumed = SavedGame::parse(&text).unwrap().game().unwrap();
    assert_eq!(resumed.snapshot(), game.snapshot());
    game.play_out(&bots).unwrap();
    resumed.play_out(&bots).unwrap();
    assert_eq!(resumed.history(), game.history());
}

#[test]
fn a_strategy_cannot_play_settings_it_does_not_support() {
    let bots: Vec<_> = ["Fibber", "Steady"]
        .map(|name| strategy_by_name(name).unwrap())
        .into();
    assert!(play_game(RuleOptions::default(), &bots, 0).is_err());
    assert!(play_game(challenges(), &bots, 0).is_ok());
}

#[test]
fn honest_bots_never_break_a_rule_and_liars_do() {
    for name in ["Hothead", "Monk", "Steady", "Counter", "Spoiler", "Skeptic"] {
        let bots: Vec<_> = (0..4).map(|_| strategy_by_name(name).unwrap()).collect();
        let stats = GameStats::from_history(&play_game(challenges(), &bots, 4).unwrap());
        assert!(stats.seats.iter().all(|s| s.illegal_plays == 0), "{name}");
    }
    let config = SimulatorConfig {
        rules: challenges(),
        strategies: ["Fibber", "Skeptic", "Fibber", "Skeptic"]
            .map(String::from)
            .into(),
        num_games: 400,
        base_seed: 1,
    };
    let games = Simulator::new(config).unwrap().run().unwrap();
    let count = |seat: usize, f: fn(&GameStats, usize) -> u32| -> u32 {
        games.iter().map(|g| f(g, seat)).sum()
    };
    for seat in [0, 2] {
        assert!(count(seat, |g, s| g.seats[s].illegal_plays) > 10);
        assert!(count(seat, |g, s| g.seats[s].caught) > 0);
    }
    assert!(count(1, |g, s| g.seats[s].challenges) > 10);
}

#[test]
fn people_who_run_out_of_time_do_not_stop_the_game() {
    for rules in [RuleOptions::default(), challenges()] {
        let bots = table(rules, 4, 0);
        let names = vec!["x".to_string(); 4];
        let mut game = Game::new(rules, names, 6).unwrap();
        while !game.is_over() {
            // Seat 1 never answers.
            let bot = game
                .next_bot_action(|seat| (seat != 1).then(|| bots[seat].as_ref()))
                .unwrap();
            let action = match bot {
                Some(action) => action,
                None => game
                    .timeout_action(1)
                    .unwrap()
                    .unwrap_or(PlayerAction::ContinueToNextRound),
            };
            game.apply(action).unwrap();
        }
    }
}

#[test]
fn stronger_bots_win_more() {
    let average = |names: [&str; 4], entrant: usize| {
        let config = SimulatorConfig {
            rules: RuleOptions::default(),
            strategies: names.map(String::from).into(),
            num_games: 60,
            base_seed: 900,
        };
        let games = Simulator::new(config).unwrap().run().unwrap();
        let share: f64 = games.iter().map(|g| g.win_share(entrant)).sum();
        share / games.len() as f64
    };
    assert!(average(["Random", "Steady", "Steady", "Steady"], 0) < 0.1);
    assert!(average(["Mastermind", "Steady", "Steady", "Steady"], 0) > 0.35);
    assert_eq!(Rules::MAX_PLAYERS, 8);
}
