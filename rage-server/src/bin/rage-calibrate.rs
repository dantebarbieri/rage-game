//! Bot ratings for the rated pool, `rage:ffa`.
//!
//! Plays seeded games between the bots, fits them with the shared
//! `game_ratings::calibrate` code (Steady pinned at 1500) and writes a file that
//! `accounts-admin calibration import` accepts. The same seeds give the same
//! file for any number of threads. See `docs/calibration.md`.
//!
//! ```text
//! rage-calibrate --out calibration/standard.json
//! rage-calibrate --write-bots
//! ```

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use clap::Parser;
use game_ratings::calibrate::{
    Acceptance, CalibrationFile, Fit, FitSpec, HeldOutCell, Model, Observation, Parameter,
    ParameterKind, Probe, Recovery, SeedSpread, SeededLineups, StrategyWinRate, duel, fit,
    held_out_log_loss, predicted_score,
};
use game_ratings::{ALGORITHM_VERSION, RankedPlayer, WengLinRating, update_weng_lin};
use rage_core::game::ENGINE_REV;
use rage_core::rules::RuleOptions;
use rage_core::simulator::play_game;
use rage_core::strategies::{strategies_for, strategy_by_name};
use rage_server::accounts::RATED_POOL;
use rage_server::calibration;
use rage_server::store::engine_build;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const MODEL: Model = Model::WengLin;
const ANCHOR: &str = "Steady";
const SEEDS: [u64; 5] = [1, 2, 3, 4, 5];
const HELD_OUT_SEED: u64 = 1000;
const SCREEN_SEED: u64 = 999;
const GOLDEN_SEED: u64 = 4242;
const PROBE_SEED: u64 = 927;
const RECOVERY_SEED: u64 = 31;
/// Fixed by the import checks.
const GOLDEN_GAMES: usize = 500;
const PROBE_GAMES: usize = 400;
const MAX_SPREAD: f64 = 25.0;
const TABLE_SIZES: std::ops::RangeInclusive<usize> = 2..=8;

#[derive(Parser)]
#[command(about = "Calibrate Rage bot ratings")]
struct Args {
    #[arg(long, required_unless_present_any = ["write_bots", "check"])]
    out: Option<PathBuf>,
    /// Games for each fitting seed. Doubles until the seeds agree.
    #[arg(long, default_value_t = 16_000)]
    games_per_seed: usize,
    #[arg(long, default_value_t = 4000)]
    held_out_games: usize,
    #[arg(long, default_value_t = 6000)]
    screen_games: usize,
    #[arg(long, default_value_t = 6)]
    threads: usize,
    /// Copy the ratings from the calibration file into `bots.json`.
    #[arg(long)]
    write_bots: bool,
    /// Only replay a few of the games of the committed calibration, to see
    /// whether the bots still play the same.
    #[arg(long)]
    check: bool,
}

/// One finished game: the bot in each seat, and its place from 1. Equal totals
/// share a place.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
struct Outcome {
    lineup: Vec<usize>,
    places: Vec<usize>,
}

struct Pool {
    names: Vec<String>,
    threads: usize,
}

impl Pool {
    fn play_one(&self, lineup: Vec<usize>, seed: u64) -> Outcome {
        let bots: Vec<_> = lineup
            .iter()
            .map(|&i| strategy_by_name(&self.names[i]).expect("known bot"))
            .collect();
        let totals = play_game(RuleOptions::default(), &bots, seed)
            .expect("legal game")
            .totals;
        let places = totals
            .iter()
            .map(|t| 1 + totals.iter().filter(|o| *o > t).count())
            .collect();
        Outcome { lineup, places }
    }

    /// Lineups are drawn with replacement from `entrants`, for tables of two to
    /// eight in equal shares. The plan is made first, so the number of threads
    /// cannot change it.
    fn play(&self, entrants: &[usize], seed: u64, games: usize) -> Vec<Outcome> {
        let mut rng = SeededLineups::new(seed);
        let sizes = TABLE_SIZES.count();
        let plan: Vec<(Vec<usize>, u64)> = (0..games)
            .map(|i| {
                let lineup = rng
                    .lineup(entrants.len(), TABLE_SIZES.start() + i % sizes, i)
                    .expect("valid table size");
                let lineup = lineup.into_iter().map(|j| entrants[j]).collect();
                (lineup, rng.next_u64())
            })
            .collect();
        let next = AtomicUsize::new(0);
        let mut done: Vec<(usize, Outcome)> = std::thread::scope(|scope| {
            let workers: Vec<_> = (0..self.threads.max(1))
                .map(|_| {
                    scope.spawn(|| {
                        let mut mine = Vec::new();
                        while let Some((i, (lineup, seed))) = {
                            let i = next.fetch_add(1, Ordering::Relaxed);
                            plan.get(i).map(|game| (i, game))
                        } {
                            mine.push((i, self.play_one(lineup.clone(), *seed)));
                        }
                        mine
                    })
                })
                .collect();
            workers
                .into_iter()
                .flat_map(|w| w.join().expect("worker"))
                .collect()
        });
        done.sort_by_key(|(i, _)| *i);
        done.into_iter().map(|(_, outcome)| outcome).collect()
    }
}

/// Every pair of different bots at a table, seen from both sides, with equal
/// results added up. `param` maps a bot to its fitted parameter.
fn observations(outcomes: &[Outcome], param: &[Option<usize>]) -> Vec<Observation> {
    // Keyed by the pair and twice the score, so that a tie counts as one half.
    let mut counts: BTreeMap<(usize, usize, u8), u64> = BTreeMap::new();
    for Outcome { lineup, places } in outcomes {
        for (i, a) in lineup.iter().enumerate() {
            for (j, b) in lineup.iter().enumerate() {
                let (Some(a), Some(b)) = (param[*a], param[*b]) else {
                    continue;
                };
                if a != b {
                    let score = match places[i].cmp(&places[j]) {
                        std::cmp::Ordering::Less => 2,
                        std::cmp::Ordering::Equal => 1,
                        std::cmp::Ordering::Greater => 0,
                    };
                    *counts.entry((a, b, score)).or_default() += 1;
                }
            }
        }
    }
    counts
        .into_iter()
        .map(|((a, b, score), n)| Observation {
            weight: n as f64,
            ..duel(a, b, f64::from(score) / 2.0)
        })
        .collect()
}

fn display(latent: f64) -> f64 {
    1500.0 + (latent - MODEL.prior()) * MODEL.display_scale()
}

fn calibrate(args: &Args) -> Result<CalibrationFile, Box<dyn std::error::Error>> {
    let names = strategy_names();
    let pool = Pool {
        names: names.clone(),
        threads: args.threads,
    };

    // Bots that hardly ever win have no meaningful rating.
    let all: Vec<usize> = (0..names.len()).collect();
    let mut seats = vec![0u64; names.len()];
    let mut wins = vec![0.0; names.len()];
    for Outcome { lineup, places } in pool.play(&all, SCREEN_SEED, args.screen_games) {
        let winners = places.iter().filter(|p| **p == 1).count() as f64;
        for (bot, place) in lineup.into_iter().zip(places) {
            seats[bot] += 1;
            if place == 1 {
                wins[bot] += 1.0 / winners;
            }
        }
    }
    let (included, excluded): (Vec<usize>, Vec<usize>) = all
        .iter()
        .partition(|&&i| wins[i] / seats[i] as f64 >= 0.01);
    eprintln!(
        "excluded {:?}",
        excluded.iter().map(|&i| &names[i]).collect::<Vec<_>>()
    );
    let mut param = vec![None; names.len()];
    for (p, &bot) in included.iter().enumerate() {
        param[bot] = Some(p);
    }
    let spec = FitSpec {
        model: MODEL,
        anchor: included
            .iter()
            .position(|&i| names[i] == ANCHOR)
            .ok_or("the anchor was excluded")?,
        parameters: included
            .iter()
            .map(|&i| Parameter {
                id: names[i].clone(),
                kind: ParameterKind::Bot,
            })
            .collect(),
    };

    // More games keep adding to the ones already played, seed by seed.
    let mut games_per_seed = args.games_per_seed;
    let (runs, seed_spreads) = loop {
        let runs: Vec<Vec<Outcome>> = SEEDS
            .iter()
            .map(|&seed| pool.play(&included, seed, games_per_seed))
            .collect();
        let fits: Vec<Fit> = runs
            .iter()
            .map(|run| fit(&spec, &observations(run, &param)))
            .collect::<Result<_, _>>()?;
        let spreads: Vec<SeedSpread> = (0..spec.parameters.len())
            .map(|p| SeedSpread {
                parameter_id: spec.parameters[p].id.clone(),
                estimates: fits.iter().map(|f| f.estimates[p].latent).collect(),
            })
            .collect();
        let worst = spreads.iter().map(spread).fold(0.0, f64::max);
        eprintln!("{games_per_seed} games a seed, spread {worst:.1}");
        if worst <= MAX_SPREAD {
            break (runs, spreads);
        }
        games_per_seed *= 2;
    };
    let pooled: Vec<Outcome> = runs.into_iter().flatten().collect();
    let fitted = fit(&spec, &observations(&pooled, &param))?;

    let held = pool.play(&included, HELD_OUT_SEED, args.held_out_games);
    let (held_out_log_loss, equal_strength_log_loss) =
        held_out_log_loss(&spec, &fitted, &observations(&held, &param))?;
    let held_out_cells = (0..spec.parameters.len())
        .map(|p| {
            let (mut pairs, mut observed, mut predicted) = (0.0, 0.0, 0.0);
            for o in observations(&held, &param)
                .iter()
                .filter(|o| o.terms[0].0 == p)
            {
                pairs += o.weight;
                observed += o.weight * o.score;
                predicted += o.weight * predicted_score(&spec, &fitted, o)?;
            }
            let games = held
                .iter()
                .filter(|o| o.lineup.iter().any(|&b| param[b] == Some(p)))
                .filter(|o| o.lineup.iter().any(|&b| param[b] != Some(p)))
                .count();
            Ok(HeldOutCell {
                id: spec.parameters[p].id.clone(),
                games: games as u64,
                observed: observed / pairs,
                predicted: predicted / pairs,
            })
        })
        .collect::<Result<_, game_ratings::Error>>()?;

    let file = CalibrationFile {
        format_version: 1,
        algo_version: ALGORITHM_VERSION.to_string(),
        pool: RATED_POOL.to_string(),
        engine_build: engine_build(),
        rules_version: ENGINE_REV.to_string(),
        fitting_games: pooled.len() as u64,
        held_out_games: held.len() as u64,
        seeds: SEEDS.to_vec(),
        held_out_seed: HELD_OUT_SEED,
        acceptance: Acceptance {
            held_out_cells,
            held_out_log_loss,
            equal_strength_log_loss,
            probe: probe(&pool, &spec, &fitted, &included, &param)?,
            synthetic_recovery: recovery(&spec, &fitted, pooled.len())?,
            golden_games: GOLDEN_GAMES as u64,
            golden_sha256: golden(&pool, &included, &spec, &param)?,
            repeated_golden_sha256: golden(&pool, &included, &spec, &param)?,
            seed_spreads,
        },
        excluded_strategies: excluded.iter().map(|&i| names[i].clone()).collect(),
        win_rates: included
            .iter()
            .chain(&excluded)
            .map(|&i| StrategyWinRate {
                parameter_id: names[i].clone(),
                games: seats[i],
                wins: wins[i],
            })
            .collect(),
        spec,
        fit: fitted,
    };
    report(&file, &pooled, &param)?;
    Ok(file)
}

fn spread(s: &SeedSpread) -> f64 {
    let max = s.estimates.iter().copied().fold(f64::MIN, f64::max);
    let min = s.estimates.iter().copied().fold(f64::MAX, f64::min);
    (max - min) * MODEL.display_scale()
}

/// The strongest bot plays as a new account would, against the fitted bots,
/// through the live rating update. It should arrive near its fitted rating.
fn probe(
    pool: &Pool,
    spec: &FitSpec,
    fitted: &Fit,
    included: &[usize],
    param: &[Option<usize>],
) -> Result<Probe, Box<dyn std::error::Error>> {
    let latent = |p: usize| fitted.estimates[p].latent;
    let best = (0..included.len())
        .filter(|&p| p != spec.anchor)
        .max_by(|&a, &b| latent(a).total_cmp(&latent(b)))
        .ok_or("only one bot")?;
    let mut rng = SeededLineups::new(PROBE_SEED);
    let mut rating = WengLinRating::default();
    for game in 0..PROBE_GAMES {
        let size = TABLE_SIZES.start() + game % TABLE_SIZES.count();
        let mut lineup = rng.lineup(included.len(), size, 0)?;
        let seat = (rng.next_u64() % size as u64) as usize;
        lineup[seat] = best;
        let lineup = lineup.into_iter().map(|p| included[p]).collect();
        let outcome = pool.play_one(lineup, rng.next_u64());
        let players: Vec<RankedPlayer> = outcome
            .lineup
            .iter()
            .zip(&outcome.places)
            .enumerate()
            .map(|(i, (&bot, &place))| {
                let e = &fitted.estimates[param[bot].expect("rated bot")];
                RankedPlayer {
                    rating: if i == seat {
                        rating
                    } else {
                        WengLinRating {
                            mu: e.latent,
                            sigma: e.fixed_uncertainty,
                            games: 0,
                            last_rated_at: None,
                        }
                    },
                    place,
                    fixed: i != seat,
                }
            })
            .collect();
        rating = update_weng_lin(&players, game as i64)?[seat];
    }
    Ok(Probe {
        parameter_id: spec.parameters[best].id.clone(),
        games: PROBE_GAMES as u64,
        final_display: display(rating.mu),
        fitted_display: display(latent(best)),
        final_rd: rating.sigma * MODEL.display_scale(),
    })
}

/// Fits made-up results drawn from the fitted ratings, to check the fit finds
/// what it was given.
fn recovery(
    spec: &FitSpec,
    fitted: &Fit,
    games: usize,
) -> Result<Vec<Recovery>, Box<dyn std::error::Error>> {
    let mut rng = SeededLineups::new(RECOVERY_SEED);
    let mut wins: BTreeMap<(usize, usize), u64> = BTreeMap::new();
    let bots = spec.parameters.len();
    let mut chance = vec![vec![0.5; bots]; bots];
    for (a, row) in chance.iter_mut().enumerate() {
        for (b, p) in row.iter_mut().enumerate().filter(|(b, _)| *b != a) {
            *p = predicted_score(spec, fitted, &duel(a, b, 1.0))?;
        }
    }
    for i in 0..games {
        let lineup = rng.lineup(bots, TABLE_SIZES.start() + i % TABLE_SIZES.count(), 0)?;
        for (i, &a) in lineup.iter().enumerate() {
            for &b in lineup[i + 1..].iter().filter(|b| **b != a) {
                let roll = (rng.next_u64() >> 11) as f64 / (1u64 << 53) as f64;
                let pair = if roll < chance[a][b] { (a, b) } else { (b, a) };
                *wins.entry(pair).or_default() += 1;
            }
        }
    }
    let synthetic: Vec<Observation> = wins
        .into_iter()
        .flat_map(|((a, b), n)| {
            [duel(a, b, 1.0), duel(b, a, 0.0)].map(|o| Observation {
                weight: n as f64,
                ..o
            })
        })
        .collect();
    Ok(fit(spec, &synthetic)?
        .estimates
        .into_iter()
        .zip(&fitted.estimates)
        .map(|(found, truth)| Recovery {
            parameter_id: found.id,
            truth: truth.latent,
            fitted: found.latent,
            standard_error: found.standard_error,
        })
        .collect())
}

/// Hash of a small run and its fit, played again to prove it repeats.
fn golden(
    pool: &Pool,
    included: &[usize],
    spec: &FitSpec,
    param: &[Option<usize>],
) -> Result<String, Box<dyn std::error::Error>> {
    let outcomes = pool.play(included, GOLDEN_SEED, GOLDEN_GAMES);
    let fitted = fit(spec, &observations(&outcomes, param))?;
    // Rounded, because the last digits of a fit differ between machines.
    let estimates: Vec<String> = fitted
        .estimates
        .iter()
        .map(|e| format!("{} {:.4}", e.id, e.latent))
        .collect();
    let digest = Sha256::digest(serde_json::to_vec(&(&outcomes, &estimates))?);
    Ok(digest.iter().map(|b| format!("{b:02x}")).collect())
}

/// Whether the bots still play as they did for the committed calibration.
fn check(threads: usize) -> Result<(), Box<dyn std::error::Error>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let text = std::fs::read_to_string(root.join("calibration/standard.json"))?;
    let file = calibration::check(&text)?;
    let names = strategy_names();
    let included: Vec<usize> = file
        .spec
        .parameters
        .iter()
        .map(|p| names.iter().position(|n| *n == p.id).ok_or("unknown bot"))
        .collect::<Result<_, _>>()?;
    let mut param = vec![None; names.len()];
    for (p, &bot) in included.iter().enumerate() {
        param[bot] = Some(p);
    }
    let pool = Pool { names, threads };
    if golden(&pool, &included, &file.spec, &param)? != file.acceptance.golden_sha256 {
        return Err("the bots play differently since they were rated: calibrate them again".into());
    }
    println!("The bots play as they did when they were rated.");
    Ok(())
}

fn strategy_names() -> Vec<String> {
    strategies_for(&RuleOptions::default())
        .iter()
        .map(|s| s.name().to_string())
        .collect()
}

/// Tables for `docs/calibration.md`.
fn report(
    file: &CalibrationFile,
    games: &[Outcome],
    param: &[Option<usize>],
) -> Result<(), Box<dyn std::error::Error>> {
    println!("## {}\n", file.pool);
    println!("| Bot | Rating | Ahead of Steady | Seed spread | Screening wins |");
    println!("|---|---:|---:|---:|---:|");
    let mut order: Vec<usize> = (0..file.fit.estimates.len()).collect();
    let latent = |p: usize| file.fit.estimates[p].latent;
    order.sort_by(|&a, &b| latent(b).total_cmp(&latent(a)));
    let win_rate = |id: &str| {
        let r = file.win_rates.iter().find(|w| w.parameter_id == id);
        r.map_or(0.0, |r| 100.0 * r.wins / r.games as f64)
    };
    for &p in &order {
        let id = &file.fit.estimates[p].id;
        let ahead = if p == file.spec.anchor {
            0.5
        } else {
            predicted_score(&file.spec, &file.fit, &duel(p, file.spec.anchor, 1.0))?
        };
        println!(
            "| {id} | {:.0} | {:.0}% | {:.1} | {:.1}% |",
            display(latent(p)),
            100.0 * ahead,
            spread(&file.acceptance.seed_spreads[p]),
            win_rate(id),
        );
    }
    for id in &file.excluded_strategies {
        println!("| {id} | not rated | | | {:.2}% |", win_rate(id));
    }
    println!("\nRatings from tables of one size only:\n");
    let sizes: Vec<String> = TABLE_SIZES.map(|n| n.to_string()).collect();
    println!("| Bot | {} |", sizes.join(" | "));
    println!("|---|{}", "---:|".repeat(sizes.len()));
    let by_size: Vec<Fit> = TABLE_SIZES
        .map(|size| {
            let some: Vec<Outcome> = games
                .iter()
                .filter(|o| o.lineup.len() == size)
                .cloned()
                .collect();
            fit(&file.spec, &observations(&some, param))
        })
        .collect::<Result<_, _>>()?;
    for &p in &order {
        let row: Vec<String> = by_size
            .iter()
            .map(|f| format!("{:.0}", display(f.estimates[p].latent)))
            .collect();
        println!("| {} | {} |", file.fit.estimates[p].id, row.join(" | "));
    }
    let a = &file.acceptance;
    let gap = a
        .held_out_cells
        .iter()
        .map(|c| (c.observed - c.predicted).abs())
        .fold(0.0, f64::max);
    println!(
        "\n{} fitting games, {} held out. Held-out log-loss {:.4} against {:.4} for equal bots; \
         largest gap between predicted and actual score {gap:.3}. Probe {}: {:.0} ± {:.0}, \
         fitted {:.0}. Golden `{}…`.\n",
        file.fitting_games,
        file.held_out_games,
        a.held_out_log_loss,
        a.equal_strength_log_loss,
        a.probe.parameter_id,
        a.probe.final_display,
        a.probe.final_rd,
        a.probe.fitted_display,
        &a.golden_sha256[..8],
    );
    Ok(())
}

/// Puts each bot's ratings on its own line in `bots.json`.
fn write_bots() -> Result<(), Box<dyn std::error::Error>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut manifest: Value =
        serde_json::from_str(&std::fs::read_to_string(root.join("bots.json"))?)?;
    let bots = manifest["bots"].as_array_mut().ok_or("no bots")?;
    for bot in bots.iter_mut() {
        bot.as_object_mut().ok_or("not a bot")?.remove("ratings");
    }
    let text = std::fs::read_to_string(root.join("calibration/standard.json"))?;
    let file = calibration::check(&text)?;
    for e in &file.fit.estimates {
        let bot = bots
            .iter_mut()
            .find(|b| b["strategy"] == e.id.as_str())
            .ok_or("a calibrated bot is missing from bots.json")?;
        bot["ratings"][&file.pool] = json!({
            "mu": (e.latent * 1e4).round() / 1e4,
            "sigma": (e.fixed_uncertainty * 1e4).round() / 1e4,
            "display": display(e.latent).round() as i64,
        });
    }
    let lines: Vec<String> = bots
        .iter()
        .map(|b| {
            let fields: Vec<String> = ["strategy", "version", "name", "description", "ratings"]
                .iter()
                .filter(|key| !b[**key].is_null())
                .map(|key| format!("\"{key}\": {}", b[*key]))
                .collect();
            format!("    {{{}}}", fields.join(", "))
        })
        .collect();
    let text = format!(
        "{{\n  \"game\": {},\n  \"bots\": [\n{}\n  ]\n}}\n",
        manifest["game"],
        lines.join(",\n")
    );
    std::fs::write(root.join("bots.json"), text)?;
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = Args::parse();
    if args.write_bots {
        return write_bots();
    }
    if args.check {
        return check(args.threads);
    }
    let out = args.out.as_ref().ok_or("--out is needed")?;
    let file = calibrate(&args)?;
    let json = serde_json::to_string_pretty(&file)?;
    calibration::check(&json)?;
    std::fs::write(out, format!("{json}\n"))?;
    eprintln!("wrote {}", out.display());
    Ok(())
}
