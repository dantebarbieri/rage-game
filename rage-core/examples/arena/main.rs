//! Bot tables for tuning and reports, on every core but two.
//!
//! ```text
//! arena field <settings> <players> <games>          random lineups of every bot
//! arena duel <settings> <players> <games> <A> <B>   A in one seat, B in the rest
//! arena pair <settings> <players> <games> <A> <B>   the same, minus the same deals with B in A's seat
//! arena same <settings> <players> <games> <bot>     one bot everywhere
//! arena time <settings> <players> <games> <bot>     how long its decisions take
//! arena balance <settings> <players> <games> <values> [table...]
//!                                                   fixed habits against judging each case
//! arena reveal <settings> <players> <games>         what a hand shown to one opponent is worth
//! ```
//!
//! Values are the points of a challenge as `shown,gave_in,right,wrong`.
//! Settings are `default`, or any of `challenges`, `classic`, `any_time`,
//! `choose` and `nobody` joined by commas. A bot is a name, or `key=value,...` for a trial
//! Mastermind. The last columns count, for each game, illegal plays, those
//! caught, challenges, those that were right, and innocent plays given up. Seats are shuffled in every game. Intervals are 95%, from the
//! normal approximation over games.

mod balance;

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use chacha20::ChaCha12Rng;
use rage_core::game::{Game, Phase, PlayerAction};
use rage_core::rules::{ActionCards, ActionTricks, ChangeRage, RuleOptions, Ruleset, Scoring};
use rage_core::simulator::{GameStats, SeatStats, play_game};
use rage_core::strategies::{Mastermind, strategies_for, strategy_by_name};
use rage_core::strategy::Strategy;
use rand::prelude::SliceRandom;
use rand::{RngExt, SeedableRng};

fn settings(text: &str) -> RuleOptions {
    let mut options = RuleOptions::default();
    for word in text.split(',') {
        match word {
            "default" => {}
            "challenges" => options.ruleset = Ruleset::Challenges,
            "classic" => options.scoring = Scoring::Classic,
            "any_time" => options.action_cards = ActionCards::AnyTime,
            "choose" => options.change_rage = ChangeRage::Choose,
            "nobody" => options.action_tricks = ActionTricks::Nobody,
            _ => panic!("no such setting: {word}"),
        }
    }
    options
}

fn bot(name: &str) -> Box<dyn Strategy> {
    if !name.contains('=') {
        return strategy_by_name(name).unwrap_or_else(|e| panic!("{e}"));
    }
    let mut trial = Mastermind::default();
    let w = &mut trial.weights;
    for setting in name.split(',') {
        let (key, value) = setting.split_once('=').unwrap();
        let x: f32 = value.parse().unwrap();
        match key {
            "effort" => w.effort = x as usize,
            "rivalry" => w.rivalry = x,
            "width" => w.width = x as usize,
            "caution" => w.caution = x,
            "suspicion" => w.suspicion = x,
            "insight" => w.insight = x,
            "vigilance" => w.vigilance = x,
            "fear" => w.fear = x,
            _ => panic!("no such weight: {key}"),
        }
    }
    Box::new(trial)
}

/// Run a job for each number on every core but two, in order.
fn spread<T: Send>(jobs: usize, job: &(dyn Fn(usize) -> T + Sync)) -> Vec<T> {
    let threads =
        std::thread::available_parallelism().map_or(4, |n| n.get().saturating_sub(2).max(1));
    let next = AtomicUsize::new(0);
    let mut results: Vec<(usize, T)> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                scope.spawn(|| {
                    let mut out = Vec::new();
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        if i >= jobs {
                            return out;
                        }
                        out.push((i, job(i)));
                    }
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|w| w.join().unwrap())
            .collect()
    });
    results.sort_by_key(|r| r.0);
    results.into_iter().map(|r| r.1).collect()
}

fn play(
    rules: RuleOptions,
    games: usize,
    seed: u64,
    lineup: &(dyn Fn(usize, &mut ChaCha12Rng) -> Vec<String> + Sync),
) -> Vec<(Vec<String>, GameStats)> {
    spread(games, &|i| {
        let seed = seed.wrapping_add(i as u64);
        let names = lineup(i, &mut ChaCha12Rng::seed_from_u64(seed ^ 0xa5a5));
        let bots: Vec<_> = names.iter().map(|n| bot(n)).collect();
        let history = play_game(rules, &bots, seed).unwrap();
        (names, GameStats::from_history(&history))
    })
}

fn mean_ci(values: &[f64]) -> (f64, f64) {
    let n = values.len() as f64;
    let mean = values.iter().sum::<f64>() / n;
    let var = values.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / (n - 1.0).max(1.0);
    (mean, 1.96 * (var / n).sqrt())
}

#[derive(Default)]
struct Row {
    wins: Vec<f64>,
    scores: Vec<f64>,
    total: SeatStats,
}

fn table(results: &[(Vec<String>, GameStats)]) {
    let mut rows: BTreeMap<&str, Row> = BTreeMap::new();
    for (names, game) in results {
        for (seat, name) in names.iter().enumerate() {
            let row = rows.entry(name).or_default();
            let s = &game.seats[seat];
            row.wins.push(100.0 * game.win_share(seat));
            row.scores.push(s.score as f64);
            row.total.bid += s.bid;
            row.total.tricks += s.tricks;
            row.total.exact += s.exact;
            row.total.over += s.over;
            row.total.under += s.under;
            row.total.illegal_plays += s.illegal_plays;
            row.total.caught += s.caught;
            row.total.challenges += s.challenges;
            row.total.upheld += s.upheld;
            row.total.gave_in_innocent += s.gave_in_innocent;
        }
    }
    let mut rows: Vec<_> = rows.into_iter().collect();
    rows.sort_by(|a, b| mean_ci(&b.1.wins).0.total_cmp(&mean_ci(&a.1.wins).0));
    println!(
        "{:<22} {:>6} {:>12} {:>14} {:>6} {:>6} {:>6} {:>5} {:>6} {:>6} {:>6} {:>6} {:>6} {:>7}",
        "bot",
        "games",
        "win %",
        "score",
        "exact%",
        "over%",
        "under%",
        "bid",
        "tricks",
        "lies",
        "caught",
        "chall.",
        "right",
        "gave in"
    );
    for (name, row) in rows {
        let (win, win_ci) = mean_ci(&row.wins);
        let (score, score_ci) = mean_ci(&row.scores);
        let games = row.wins.len() as f64;
        let rounds = |n: u32| n as f64 / games / 10.0;
        println!(
            "{name:<22} {games:>6} {win:>6.1} ±{win_ci:>4.1} {score:>8.1} ±{score_ci:>4.1} {:>6.1} {:>6.1} {:>6.1} {:>5.2} {:>6.2} {:>6.2} {:>6.2} {:>6.2} {:>6.2} {:>7.2}",
            100.0 * rounds(row.total.exact),
            100.0 * rounds(row.total.over),
            100.0 * rounds(row.total.under),
            rounds(row.total.bid),
            rounds(row.total.tricks),
            10.0 * rounds(row.total.illegal_plays),
            10.0 * rounds(row.total.caught),
            10.0 * rounds(row.total.challenges),
            10.0 * rounds(row.total.upheld),
            10.0 * rounds(row.total.gave_in_innocent),
        );
    }
    println!();
}

/// A seat's score less the average of the others.
fn lead(game: &GameStats, seat: usize) -> f64 {
    let own = game.seats[seat].score as f64;
    let sum: f64 = game.seats.iter().map(|s| s.score as f64).sum();
    own - (sum - own) / (game.seats.len() - 1) as f64
}

fn time(rules: RuleOptions, players: usize, games: usize, name: &str) {
    let strategy = bot(name);
    let mut times: BTreeMap<&str, Vec<f64>> = BTreeMap::new();
    for seed in 0..games as u64 {
        let names = vec![name.to_string(); players];
        let mut game = Game::new(rules, names, seed).unwrap();
        while !game.is_over() {
            if game.phase() == Phase::RoundOver {
                game.apply(PlayerAction::ContinueToNextRound).unwrap();
                continue;
            }
            let start = Instant::now();
            let action = game.next_bot_action(|_| Some(strategy.as_ref())).unwrap();
            let action = action.unwrap();
            let kind = match action {
                PlayerAction::Bid { .. } => "bid",
                _ => "play",
            };
            times
                .entry(kind)
                .or_default()
                .push(1000.0 * start.elapsed().as_secs_f64());
            game.apply(action).unwrap();
        }
    }
    for (kind, mut times) in times {
        times.sort_by(f64::total_cmp);
        let at = |share: f64| times[((times.len() - 1) as f64 * share) as usize];
        println!(
            "{name}, {players} players, {kind}: mean {:.3} ms, 99% {:.3}, most {:.3}",
            mean_ci(&times).0,
            at(0.99),
            at(1.0)
        );
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    if let ["reveal", rules, players, games] = args[..] {
        return balance::reveal(
            settings(rules),
            players.parse().unwrap(),
            games.parse().unwrap(),
        );
    }
    let [mode, rules, players, games, ref bots @ ..] = args[..] else {
        eprintln!("usage: arena field|duel|pair|same|time ... (see the top of this file)");
        return;
    };
    let options = settings(rules);
    let (players, games): (usize, usize) = (players.parse().unwrap(), games.parse().unwrap());
    println!("{mode}: {rules}, {players} players, {games} games {bots:?}");
    match (mode, bots) {
        ("field", []) => {
            let names: Vec<String> = strategies_for(&options)
                .iter()
                .map(|s| s.name().to_string())
                .collect();
            table(&play(options, games, 1_000_000, &|_, rng| {
                // More seats than bots: start over with the list.
                let mut lineup = Vec::new();
                while lineup.len() < players {
                    let mut more = names.clone();
                    more.shuffle(rng);
                    lineup.extend(more);
                }
                lineup.truncate(players);
                lineup
            }));
        }
        ("duel", [a, b]) => {
            let results = play(options, games, 2_000_000, &|_, rng| {
                let mut names = vec![b.to_string(); players];
                names[rng.random_range(0..players)] = a.to_string();
                names
            });
            table(&results);
        }
        ("pair", [a, b]) => {
            let run = |name: &str| {
                play(options, games, 2_000_000, &|i, _| {
                    let mut names = vec![b.to_string(); players];
                    names[i % players] = name.to_string();
                    names
                })
            };
            let (with, without) = (run(a), run(b));
            let gaps = |f: &dyn Fn(&GameStats, usize) -> f64| {
                let gaps: Vec<f64> = (0..games)
                    .map(|i| f(&with[i].1, i % players) - f(&without[i].1, i % players))
                    .collect();
                mean_ci(&gaps)
            };
            let (gap, gap_ci) = gaps(&lead);
            let (win, win_ci) = gaps(&|game, seat| 100.0 * game.win_share(seat));
            println!(
                "{a} for {b}: {gap:+.2} ±{gap_ci:.2} points a game, {win:+.2} ±{win_ci:.2} wins in 100\n"
            );
        }
        ("same", [name]) => {
            table(&play(options, games, 3_000_000, &|_, _| {
                vec![name.to_string(); players]
            }));
        }
        ("balance", [values, tables @ ..]) => balance::run(options, players, games, values, tables),
        ("time", [name]) => time(options, players, games, name),
        _ => eprintln!("unknown mode or wrong number of bots"),
    }
}
