use rand::Rng;

use super::common::{Reading, break_even, lie_chance, looks_like_a_lie, round_bid};
use super::sampling::{Dealer, Playout};
use crate::rules::{Answer, PlayChoice};
use crate::strategy::{Complexity, Strategy, StrategyDescription, StrategyView};

/// Plays the rest of the round out many times on guesses at the hidden cards.
pub struct Mastermind {
    pub weights: Weights,
}

#[derive(Debug, Clone, Copy)]
pub struct Weights {
    /// Cards played in simulations for one decision. This sets the time it takes.
    pub effort: usize,
    /// How much a point for an average opponent hurts, compared with a point won.
    pub rivalry: f32,
    /// Plays that get a simulation at all.
    pub width: usize,
    /// The least chance of being caught that it reckons with for any lie.
    pub caution: f32,
    /// How often it expects a stranger to lie.
    pub suspicion: f32,
    /// What seeing a hand is worth, in points for each card in it.
    pub insight: f32,
}

impl Default for Mastermind {
    fn default() -> Self {
        Mastermind {
            weights: Weights {
                effort: 60_000,
                rivalry: 1.0,
                width: 8,
                caution: 0.05,
                suspicion: 0.15,
                insight: 0.1,
            },
        }
    }
}

const STAGES: usize = 3;

impl Mastermind {
    pub const NAME: &'static str = "Mastermind";

    /// The average value of each candidate over the same guesses. After each
    /// stage the weaker half drops out. `start` applies a candidate.
    fn compare(
        &self,
        view: &StrategyView,
        reading: &Reading,
        effort: usize,
        candidates: usize,
        rng: &mut dyn Rng,
        start: impl Fn(&mut Playout, usize),
    ) -> Vec<f32> {
        let odds = reading.odds(view);
        let mut dealer = Dealer::new(view, reading, rng);
        let cards_left: usize = view.hand_sizes.iter().sum();
        let mut sums = vec![0.0; candidates];
        let mut worlds = 0;
        let mut alive: Vec<usize> = (0..candidates).collect();
        for _ in 0..STAGES {
            let count = (effort / STAGES / (alive.len() * cards_left.max(1))).clamp(4, 300);
            for _ in 0..count {
                let world = dealer.deal();
                let base = Playout::new(view, reading, &odds, &world);
                for &candidate in &alive {
                    let mut playout = base.clone();
                    start(&mut playout, candidate);
                    playout.finish();
                    let own = playout.points(view.player) as f32;
                    let all: i32 = (0..view.num_players).map(|p| playout.points(p)).sum();
                    let others = (all as f32 - own) / (view.num_players - 1) as f32;
                    sums[candidate] += own - self.weights.rivalry * others;
                }
            }
            worlds += count;
            alive.sort_by(|&a, &b| sums[b].total_cmp(&sums[a]));
            alive.truncate(alive.len().div_ceil(2));
            if alive.len() == 1 {
                break;
            }
        }
        // Those who dropped out have fewer worlds behind them and stay out.
        (0..candidates)
            .map(|c| {
                if alive.contains(&c) {
                    sums[c] / worlds as f32
                } else {
                    f32::NEG_INFINITY
                }
            })
            .collect()
    }

    /// What an answer to a challenge costs in points, with the gain of the
    /// challenger, and in what it gives away.
    fn cost(&self, view: &StrategyView, answer: Answer, legal: bool) -> f32 {
        let outcome = view.rules.settle(answer, legal);
        let others = self.weights.rivalry / (view.num_players - 1) as f32;
        let hidden = view.hand.len() - view.known_cards[view.player].len();
        let given_away = match answer {
            Answer::Shown => self.weights.insight * hidden as f32,
            Answer::GaveIn => 0.0,
        };
        others * outcome.challenger as f32 - outcome.player as f32 + given_away
    }

    /// The best of these plays and its value.
    fn best_play(
        &self,
        view: &StrategyView,
        reading: &Reading,
        effort: usize,
        choices: Vec<PlayChoice>,
        rng: &mut dyn Rng,
    ) -> (PlayChoice, f32) {
        let odds = reading.odds(view);
        let seat = reading.seat(view, &odds);
        let mut ranked: Vec<(f32, PlayChoice)> = choices
            .into_iter()
            .map(|c| (seat.outlook(reading.as_move(c)).loss, c))
            .collect();
        ranked.sort_by(|a, b| a.0.total_cmp(&b.0));
        ranked.truncate(self.weights.width);
        let values = self.compare(view, reading, effort, ranked.len(), rng, |playout, at| {
            playout.play(reading.as_move(ranked[at].1));
        });
        let best = (0..values.len())
            .max_by(|&a, &b| values[a].total_cmp(&values[b]))
            .expect("there is always something to play");
        (ranked[best].1, values[best])
    }
}

impl Strategy for Mastermind {
    fn name(&self) -> &'static str {
        Self::NAME
    }

    fn describe(&self) -> StrategyDescription {
        StrategyDescription {
            name: self.name().into(),
            summary: "Imagines hundreds of ways the hidden cards could lie, plays each of them \
                      to the end, and does what works out best on average."
                .into(),
            complexity: Complexity::High,
            bidding: "Plays the round out for each bid that makes sense and takes the one that \
                      scores best."
                .into(),
            playing: "Deals the unseen cards so that they fit every bid, every color a player \
                      was out of and every card seen. Then it tries its plays on those deals."
                .into(),
            honesty: "Lies only when the gain is worth the risk of being caught, and challenges \
                      only when the odds are on its side."
                .into(),
            strengths: vec![
                "Reads the other players' hands from their bids".into(),
                "Knows when a trick hurts somebody else".into(),
            ],
            weaknesses: vec!["Expects everyone to play sensibly".into()],
        }
    }

    fn choose_bid(&self, view: &StrategyView, rng: &mut dyn Rng) -> usize {
        let reading = Reading::new(view);
        let expected = reading.odds(view).estimate(reading.hand, view.trump);
        let middle = round_bid(expected, view.hand_size);
        let low = middle.saturating_sub(2);
        let high = (middle + 2).min(view.hand_size);
        let values = self.compare(
            view,
            &reading,
            self.weights.effort,
            high - low + 1,
            rng,
            |playout, at| {
                playout.bids[view.player] = (low + at) as i32;
            },
        );
        let best = (0..values.len()).max_by(|&a, &b| values[a].total_cmp(&values[b]));
        low + best.unwrap_or(0)
    }

    fn choose_play(&self, view: &StrategyView, rng: &mut dyn Rng) -> PlayChoice {
        let reading = Reading::new(view);
        let honest: Vec<_> = view.legal_choices().collect();
        let lies: Vec<_> = view.choices.iter().copied().filter(|c| !c.legal).collect();
        if lies.is_empty() {
            if let [only] = honest[..] {
                return only;
            }
            return self
                .best_play(view, &reading, self.weights.effort, honest, rng)
                .0;
        }
        let effort = self.weights.effort / 2;
        let (honest, honest_value) = self.best_play(view, &reading, effort, honest, rng);
        let (lie, lie_value) = self.best_play(view, &reading, effort, lies, rng);
        let doubt = looks_like_a_lie(view, &reading, 0.3);
        let caught = self.weights.caution + (1.0 - self.weights.caution) * doubt;
        let fine =
            self.cost(view, Answer::Shown, false)
                .min(self.cost(view, Answer::GaveIn, false));
        let risky = (1.0 - caught) * lie_value + caught * (honest_value - fine);
        if risky > honest_value { lie } else { honest }
    }

    fn choose_challenge(&self, view: &StrategyView, place: usize, _rng: &mut dyn Rng) -> bool {
        let cards = view.hand_sizes[view.trick[place].player] as f32;
        let needed = break_even(view, self.weights.rivalry, self.weights.insight * cards);
        lie_chance(view, place, self.weights.suspicion) > needed
    }

    fn shows_hand(&self, view: &StrategyView, _rng: &mut dyn Rng) -> bool {
        let own = view.trick.iter().find(|p| p.player == view.player);
        let legal = own.and_then(|p| p.legal).unwrap_or(true);
        self.cost(view, Answer::Shown, legal) <= self.cost(view, Answer::GaveIn, legal)
    }
}
