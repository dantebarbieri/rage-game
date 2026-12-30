//! Is lying, challenging or hiding the hand ever a habit worth having? One
//! strong bot plays with fixed habits and by judging each case, on the same
//! deals and against opponents who lean one way: who lie whenever it helps, never lie,
//! challenge often, never challenge, or judge as well.

use std::collections::BTreeMap;
use std::sync::Mutex;

use rage_core::game::{Game, Phase, PlayerAction};
use rage_core::rules::{ChallengeValues, PlayChoice, RuleOptions, Rules};
use rage_core::simulator::GameStats;
use rage_core::strategies::{Counter, Mastermind, strategies_for};
use rage_core::strategy::{Strategy, StrategyDescription, StrategyView};
use rand::{Rng, RngExt, SeedableRng, rngs::StdRng};

use crate::{lead, mean_ci, spread};

/// Cards simulated for one decision, fewer than in play to save time.
const EFFORT: usize = 15_000;

#[derive(Clone, Copy, PartialEq)]
enum Habit {
    Never,
    Always,
    /// Four times in ten.
    Often,
    Judge,
}

use Habit::{Always, Judge, Never, Often};

/// The strongest bot with some of its judgment replaced by habits.
struct Player {
    judge: Mastermind,
    /// `Always` means whenever an illegal card helps, whatever the risk.
    lie: Habit,
    challenge: Habit,
    /// Showing the hand after a lie, and after an honest play.
    show_lie: Habit,
    show_honest: Habit,
    log: Mutex<Vec<Choice>>,
}

/// One decision: what it was about, the situation, and whether it said yes.
struct Choice {
    about: &'static str,
    cards: usize,
    need: &'static str,
    place: &'static str,
    record: &'static str,
    yes: bool,
}

impl Player {
    fn new([lie, challenge, show_lie, show_honest]: [Habit; 4]) -> Player {
        let mut judge = Mastermind::default();
        judge.weights.effort = EFFORT;
        if lie == Always {
            judge.weights.fear = 0.0;
        }
        Player {
            judge,
            lie,
            challenge,
            show_lie,
            show_honest,
            log: Mutex::default(),
        }
    }

    fn note(&self, about: &'static str, view: &StrategyView, other: Option<usize>, yes: bool) {
        let need = view.bid() as i32 - view.tricks_won[view.player] as i32;
        let best = view.totals.iter().max();
        let sum = |f: fn(&rage_core::strategy::Reputation) -> u32| -> u32 {
            let others = view.reputations.iter().enumerate();
            others
                .filter(|(p, _)| *p != view.player)
                .map(|(_, r)| f(r))
                .sum()
        };
        let record = match other {
            Some(player) => match view.reputations[player] {
                r if r.proven_lies > 0 => "known liar",
                r if r.proven_honest > 0 => "shown honest",
                _ => "unknown",
            },
            None => {
                let (made, passed) = (sum(|r| r.challenges), sum(|r| r.let_pass));
                match made + passed {
                    0..10 => "few chances yet",
                    all if made * 10 > all => "challenge often",
                    _ => "challenge rarely",
                }
            }
        };
        self.log.lock().unwrap().push(Choice {
            about,
            cards: view.hand.len(),
            need: match need {
                _ if need < 0 || need > view.tricks_left() as i32 => "bid missed",
                0 => "wants no more",
                _ => "wants tricks",
            },
            place: match Some(&view.totals[view.player]) == best {
                true => "leading",
                false => "behind",
            },
            record,
            yes,
        });
    }
}

impl Strategy for Player {
    fn name(&self) -> &'static str {
        "Player"
    }
    fn describe(&self) -> StrategyDescription {
        self.judge.describe()
    }
    fn choose_bid(&self, view: &StrategyView, rng: &mut dyn Rng) -> usize {
        self.judge.choose_bid(view, rng)
    }
    fn choose_play(&self, view: &StrategyView, rng: &mut dyn Rng) -> PlayChoice {
        let choice = self.judge.choose_play(view, rng);
        if view.choices.iter().any(|c| !c.legal) {
            self.note("lie", view, None, !choice.legal);
        }
        if choice.legal || self.lie != Never {
            return choice;
        }
        let honest: Vec<_> = view.legal_choices().collect();
        let view = StrategyView {
            choices: &honest,
            ..view.clone()
        };
        self.judge.choose_play(&view, rng)
    }
    fn choose_challenge(&self, view: &StrategyView, place: usize, rng: &mut dyn Rng) -> bool {
        let yes = match self.challenge {
            Never => false,
            Always => true,
            Often => rng.random_bool(0.4),
            Judge => self.judge.choose_challenge(view, place, rng),
        };
        self.note("challenge", view, Some(view.trick[place].player), yes);
        yes
    }
    fn shows_hand(&self, view: &StrategyView, rng: &mut dyn Rng) -> bool {
        let own = view.trick.iter().find(|p| p.player == view.player);
        let honest = own.is_some_and(|p| p.legal == Some(true));
        let yes = match if honest {
            self.show_honest
        } else {
            self.show_lie
        } {
            Never => false,
            Always | Often => true,
            Judge => self.judge.shows_hand(view, rng),
        };
        let about = if honest { "show honest" } else { "show lie" };
        self.note(about, view, None, yes);
        yes
    }
}

const TABLES: [&str; 6] = ["mixed", "liars", "honest", "watchful", "trusting", "strong"];

fn opponent(table: &str, options: &RuleOptions, rng: &mut StdRng) -> Box<dyn Strategy> {
    let leaning = |lie, challenge| Box::new(Player::new([lie, challenge, Judge, Judge]));
    match table {
        "mixed" => {
            // The shipped bots but Random, with the strongest at less effort.
            let mut bots = strategies_for(options);
            bots.retain(|b| b.name() != "Random");
            let at = rng.random_range(0..bots.len());
            let bot = bots.swap_remove(at);
            match bot.name() {
                Mastermind::NAME => Box::new(Player::new([Judge; 4])),
                _ => bot,
            }
        }
        "liars" => leaning(Always, Judge),
        "honest" => leaning(Never, Judge),
        "watchful" => leaning(Judge, Often),
        "trusting" => leaning(Judge, Never),
        "strong" => leaning(Judge, Judge),
        _ => panic!("no such table: {table}"),
    }
}

const HABITS: [(&str, [Habit; 4]); 9] = [
    ("judge every case", [Judge; 4]),
    ("never lie", [Never, Judge, Judge, Judge]),
    ("lie when it helps", [Always, Judge, Judge, Judge]),
    ("never challenge", [Judge, Never, Judge, Judge]),
    ("always challenge", [Judge, Always, Judge, Judge]),
    ("lied: give in", [Judge, Judge, Never, Judge]),
    ("lied: show", [Judge, Judge, Always, Judge]),
    ("honest: give in", [Judge, Judge, Judge, Never]),
    ("honest: show", [Judge, Judge, Judge, Always]),
];

fn values(text: &str) -> ChallengeValues {
    let all: Vec<i32> = text.split(',').map(|n| n.parse().unwrap()).collect();
    let [shown, gave_in, right, wrong] = all[..] else {
        panic!("four numbers: shown,gave_in,right,wrong");
    };
    ChallengeValues {
        shown,
        gave_in,
        right,
        wrong,
    }
}

pub fn run(options: RuleOptions, players: usize, games: usize, points: &str, tables: &[&str]) {
    let points = values(points);
    let tables = if tables.is_empty() { &TABLES } else { tables };
    let mut log: BTreeMap<(&str, &str, String), (u32, u32)> = BTreeMap::new();
    println!("{:<18} points a game against judging, by table", "habit");
    print!("{:<18}", "");
    tables.iter().for_each(|t| print!("{t:>15}"));
    println!();
    let mut base: Vec<Vec<f64>> = Vec::new();
    for (habit, habits) in HABITS {
        print!("{habit:<18}");
        for (at, table) in tables.iter().enumerate() {
            let results = spread(games, &|game| {
                let mut rng = StdRng::seed_from_u64(game as u64);
                let seat = game % players;
                let own = Player::new(habits);
                let others: Vec<_> = (0..players)
                    .map(|_| opponent(table, &options, &mut rng))
                    .collect();
                let bots: Vec<&dyn Strategy> = (0..players)
                    .map(|p| {
                        if p == seat {
                            &own as &dyn Strategy
                        } else {
                            others[p].as_ref()
                        }
                    })
                    .collect();
                let names = vec![String::new(); players];
                let mut game = Game::new(options, names, 5_000_000 + game as u64).unwrap();
                game.set_challenge_values(points);
                game.play_out(&bots).unwrap();
                let stats = GameStats::from_history(&game.history());
                (lead(&stats, seat), own.log.into_inner().unwrap())
            });
            let leads: Vec<f64> = results.iter().map(|r| r.0).collect();
            if habits == [Judge; 4] {
                print!("{:>9.1} ±{:>4.1}", mean_ci(&leads).0, mean_ci(&leads).1);
                base.push(leads);
                for choice in results.iter().flat_map(|r| &r.1) {
                    let cards = match choice.cards {
                        0..=2 => "0-2 cards left",
                        3..=5 => "3-5 cards left",
                        _ => "6+ cards left",
                    };
                    for (kind, case) in [
                        ("all", ""),
                        ("table", table),
                        ("cards", cards),
                        ("need", choice.need),
                        ("score", choice.place),
                        ("record", choice.record),
                    ] {
                        let key = (choice.about, kind, case.to_string());
                        let count = log.entry(key).or_default();
                        count.0 += u32::from(choice.yes);
                        count.1 += 1;
                    }
                }
            } else {
                let gaps: Vec<f64> = leads.iter().zip(&base[at]).map(|(a, b)| a - b).collect();
                print!("{:>+9.2} ±{:>4.2}", mean_ci(&gaps).0, mean_ci(&gaps).1);
            }
        }
        println!();
    }
    println!("\nWhat judging chose, yes in 100 (times asked):");
    for ((about, kind, case), (yes, all)) in log {
        println!(
            "{about:<12} {kind:<7} {case:<17} {:>5.1} ({all})",
            100.0 * yes as f64 / all as f64
        );
    }
}

/// Show one hand to one opponent at some point of a round, and compare with the
/// same round without it. Everybody is the strongest bot. The player who is seen
/// has just failed to follow, as after a challenge.
pub fn reveal(options: RuleOptions, players: usize, games: usize) {
    // How much each side does better than the average of the others, from the
    // moment on. `None` if nobody played a suspicious card then.
    let round = |deal: usize, dealt: usize, left: usize, reveal: bool| {
        let bot = Player::new([Never, Never, Judge, Judge]);
        let names = vec![String::new(); players];
        let mut game = Game::new(options, names, 7_000_000 + deal as u64).unwrap();
        while game.view(None).round < Rules::NUM_ROUNDS - dealt {
            let action = match game.phase() {
                Phase::RoundOver => PlayerAction::ContinueToNextRound,
                _ => game.next_bot_action(|_| Some(&Counter)).unwrap().unwrap(),
            };
            game.apply(action).unwrap();
        }
        let mut seen = None;
        while !matches!(game.phase(), Phase::RoundOver | Phase::GameOver) {
            let action = game.next_bot_action(|_| Some(&bot)).unwrap().unwrap();
            game.apply(action).unwrap();
            let view = game.view(None);
            if seen.is_none()
                && let Some(play) = view.trick.last()
                && play.suspicious
                && view.hand_sizes[play.player] == left
            {
                let viewer = (play.player + 1 + deal % (players - 1)) % players;
                seen = Some((viewer, play.player));
                if reveal {
                    game.reveal_hand(viewer, play.player);
                }
            }
        }
        let (viewer, player) = seen?;
        let view = game.view(None);
        let points: Vec<f64> = view.results[view.round]
            .iter()
            .map(|r| f64::from(r.points))
            .collect();
        let sum: f64 = points.iter().sum();
        let lead = |p: usize| points[p] - (sum - points[p]) / (players - 1) as f64;
        Some((lead(viewer), lead(player)))
    };
    for (dealt, left) in [
        (10, 9),
        (10, 7),
        (10, 5),
        (10, 3),
        (8, 7),
        (8, 5),
        (8, 3),
        (6, 5),
        (6, 3),
        (4, 3),
        (4, 2),
    ] {
        let gaps: Vec<(f64, f64)> = spread(games, &|deal| {
            let with = round(deal, dealt, left, true)?;
            let without = round(deal, dealt, left, false)?;
            Some((with.0 - without.0, with.1 - without.1))
        })
        .into_iter()
        .flatten()
        .collect();
        let (gain, gain_ci) = mean_ci(&gaps.iter().map(|g| g.0).collect::<Vec<_>>());
        let (loss, loss_ci) = mean_ci(&gaps.iter().map(|g| g.1).collect::<Vec<_>>());
        println!(
            "{dealt:>2} dealt, {left} left: who sees it {gain:+.2} ±{gain_ci:.2}, whose hand it is {loss:+.2} ±{loss_ci:.2} ({} rounds)",
            gaps.len()
        );
    }
}
