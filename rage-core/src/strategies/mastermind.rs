use rand::Rng;

use super::common::{Move, Reading, id_in, lane, lie_chance, looks_like_a_lie, round_bid};
use super::sampling::{Dealer, Playout};
use crate::card::{Card, Color};
use crate::rules::{Answer, Name, PlayChoice};
use crate::strategy::{Complexity, PublicPlay, Strategy, StrategyDescription, StrategyView};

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
    /// The least doubt that it reckons with for any lie.
    pub caution: f32,
    /// How often one opponent challenges a suspicious play before it knows them.
    pub vigilance: f32,
    /// How much it minds being caught. Below 1 it lies more than it should.
    pub fear: f32,
    /// How often it expects a stranger to lie.
    pub suspicion: f32,
    /// What it is worth to see a hand, and to hide one, in points for each card.
    /// `arena reveal` measures it.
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
                vigilance: 0.06,
                fear: 1.0,
                suspicion: 0.15,
                insight: 0.1,
            },
        }
    }
}

/// Cards played in simulations to judge a challenge. Every bot at the table may
/// have to after one card, so it is far less than for a play.
const SETTLE_EFFORT: usize = 4_000;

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
                    sums[candidate] += self.value(view, &playout);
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

    /// Points won here less what an average opponent wins.
    fn balance(&self, view: &StrategyView, own: i32, other: i32) -> f32 {
        let others = self.weights.rivalry / (view.num_players - 1) as f32;
        own as f32 - others * other as f32
    }

    /// What an answer to a challenge is worth in points and in what it gives away.
    fn answer_value(&self, view: &StrategyView, answer: Answer, legal: bool) -> f32 {
        let outcome = view.rules.settle(answer, legal);
        let given_away = match answer {
            Answer::Shown => self.weights.insight * self.secrets(view),
            Answer::GaveIn => 0.0,
        };
        self.balance(view, outcome.player, outcome.challenger) - given_away
    }

    /// Cards the challenger would learn about.
    fn secrets(&self, view: &StrategyView) -> f32 {
        let asker = view.challenge.map(|c| c.challenger);
        let own = |p: &&PublicPlay| p.player == view.player && p.answer == Some(Answer::Shown);
        let plays = view.tricks.iter().flat_map(|t| &t.plays).chain(view.trick);
        if plays
            .filter(own)
            .any(|p| asker.is_none() || p.challenged_by == asker)
        {
            return 0.0;
        }
        (view.hand.len() - view.known_cards[view.player].len()) as f32
    }

    /// How likely an illegal play is to be challenged, from how it looks and from
    /// how often each opponent has challenged so far.
    fn risk(&self, view: &StrategyView, reading: &Reading) -> f32 {
        let caution = self.weights.caution;
        let doubt = looks_like_a_lie(view, reading, 0.3);
        let each = (caution + (1.0 - caution) * doubt) / (view.num_players - 1) as f32;
        let mut unseen = 1.0;
        for (player, record) in view.reputations.iter().enumerate() {
            if player != view.player {
                let (made, passed) = (record.challenges as f32, record.let_pass as f32);
                let usual = self.weights.vigilance;
                let zeal = (made + 5.0 * usual) / ((made + passed + 5.0) * usual);
                unseen *= 1.0 - (each * zeal).min(1.0);
            }
        }
        1.0 - unseen
    }

    /// How often to expect a lie from a player nothing is known about, going by
    /// the rest of the table.
    fn mood(&self, view: &StrategyView) -> f32 {
        let (mut lies, mut followed) = (0.0, 0.0);
        for (player, record) in view.reputations.iter().enumerate() {
            if player != view.player {
                lies += record.proven_lies as f32;
                followed += record.followed as f32;
            }
        }
        (lies + 12.0 * self.weights.suspicion) / (lies + followed + 12.0)
    }

    /// The average value of each thing that can become of the card in `place`,
    /// over the same guesses. With `lied`, only guesses where its player could
    /// have followed that color.
    fn settle(
        &self,
        view: &StrategyView,
        place: usize,
        fates: &[Fate],
        lied: Option<Color>,
        rng: &mut dyn Rng,
    ) -> Vec<f32> {
        let reading = Reading::new(view);
        let odds = reading.odds(view);
        let mut dealer = Dealer::new(view, &reading, rng);
        let player = view.trick[place].player;
        let cards: usize = view.hand_sizes.iter().sum();
        let wanted = (SETTLE_EFFORT / (fates.len() * cards.max(1))).clamp(4, 200);
        let mut sums = vec![0.0; fates.len()];
        let mut worlds = 0;
        for _ in 0..4 * wanted {
            let world = dealer.deal();
            if lied.is_some_and(|led| lane(world.hands[player], led) == 0) {
                continue;
            }
            for (fate, sum) in fates.iter().zip(&mut sums) {
                let mut playout = Playout::between(view, &reading, &odds, &world);
                match fate {
                    Fate::Stays if playout.placed == playout.players => playout.finish_trick(),
                    Fate::Stays => {}
                    Fate::Replaced => {
                        playout.take_back(view, place);
                        playout.play(playout.quick_move());
                    }
                    Fate::Swapped(card, named) => {
                        playout.take_back(view, place);
                        let id = id_in(playout.hands[player], *card);
                        playout.play(Move { id, named: *named });
                    }
                }
                playout.finish();
                *sum += self.value(view, &playout);
            }
            worlds += 1;
            if worlds == wanted {
                break;
            }
        }
        sums.iter().map(|sum| sum / worlds.max(1) as f32).collect()
    }

    fn value(&self, view: &StrategyView, playout: &Playout) -> f32 {
        let own = playout.points(view.player) as f32;
        let all: i32 = (0..view.num_players).map(|p| playout.points(p)).sum();
        let others = (all as f32 - own) / (view.num_players - 1) as f32;
        own - self.weights.rivalry * others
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
            honesty: "Lies only when the gain is worth the risk, and learns how often each \
                      opponent challenges. Challenges when the points and the new card in the \
                      trick are worth it."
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
        let caught = self.weights.fear * self.risk(view, &reading);
        let fine = self
            .answer_value(view, Answer::Shown, false)
            .max(self.answer_value(view, Answer::GaveIn, false));
        let risky = (1.0 - caught) * lie_value + caught * (honest_value + fine);
        if risky > honest_value { lie } else { honest }
    }

    fn choose_challenge(&self, view: &StrategyView, place: usize, rng: &mut dyn Rng) -> bool {
        let lie = lie_chance(view, place, self.mood(view));
        let target = view.trick[place].player;
        let seen = match view.seen_hands[target] {
            Some(_) => 0.0,
            None => {
                let hidden = view.hand_sizes[target] - view.known_cards[target].len();
                self.weights.insight * hidden as f32
            }
        };
        let right = view.rules.settle(Answer::Shown, false);
        let wrong = view.rules.settle(Answer::Shown, true);
        let right = self.balance(view, right.challenger, right.player) + seen;
        let wrong = self.balance(view, wrong.challenger, wrong.player) + seen;
        // A new card in the trick is worth at most about an exact bid.
        if lie * (right + 15.0) + (1.0 - lie) * wrong <= 0.0 {
            return false;
        }
        let values = self.settle(view, place, &[Fate::Stays, Fate::Replaced], view.led, rng);
        lie * (right + values[1] - values[0]) + (1.0 - lie) * wrong > 0.0
    }

    fn shows_hand(&self, view: &StrategyView, rng: &mut dyn Rng) -> bool {
        let Some(place) = view.trick.iter().position(|p| p.player == view.player) else {
            return true;
        };
        let legal = view.trick[place].legal != Some(false);
        let price = self.answer_value(view, Answer::Shown, legal)
            - self.answer_value(view, Answer::GaveIn, legal);
        // The card goes back either way after a lie. An honest player may like to
        // swap it, now that others have played.
        if !legal || price > 30.0 || view.hand.is_empty() {
            return price >= 0.0;
        }
        let mut fates = vec![Fate::Stays];
        for (at, &card) in view.hand.iter().enumerate() {
            if view.hand[..at].contains(&card) {
                continue;
            }
            let names = view.rules.names_for(card, view.trump);
            if names.is_empty() {
                fates.push(Fate::Swapped(card, None));
            }
            fates.extend(names.into_iter().map(|n| Fate::Swapped(card, Some(n))));
        }
        let values = self.settle(view, place, &fates, None, rng);
        let best = values[1..].iter().fold(f32::NEG_INFINITY, |a, &b| a.max(b));
        price >= best - values[0]
    }
}

/// What becomes of a challenged card.
enum Fate {
    Stays,
    /// Its player picks a legal card.
    Replaced,
    Swapped(Card, Option<Name>),
}
