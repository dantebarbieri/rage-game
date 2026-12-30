//! Bots that only make sense where illegal cards can be played.

use rand::Rng;

use super::common::{Reading, lie_chance, looks_like_a_lie};
use super::simple::aim;
use super::{Counter, common::cheapest};
use crate::rules::{PlayChoice, Rules};
use crate::strategy::{Complexity, PublicPlay, Strategy, StrategyDescription, StrategyView};

/// Plays like Counter, but breaks the rules when it helps and looks innocent.
pub struct Fibber;

impl Strategy for Fibber {
    fn name(&self) -> &'static str {
        "Fibber"
    }

    fn describe(&self) -> StrategyDescription {
        StrategyDescription {
            name: self.name().into(),
            summary: "Has never seen a red card in its life, officer. Plays an illegal card \
                      whenever following would hurt and nobody can be sure."
                .into(),
            complexity: Complexity::Medium,
            bidding: "What its hand is worth, like Counter.".into(),
            playing: "Weighs illegal cards like legal ones, less the risk of being caught.".into(),
            honesty: "Lies when it gains by it, more boldly the likelier it is that an honest \
                      player would be out of that color. Trusts others about as far as Counter \
                      does."
                .into(),
            strengths: vec![
                "Escapes tricks it should have been forced to win".into(),
                "Forces everyone to think about challenges".into(),
            ],
            weaknesses: vec![
                "Each time it is caught costs points".into(),
                "Once caught, it is watched".into(),
            ],
        }
    }

    fn supports(&self, rules: &Rules) -> bool {
        rules.has_challenges()
    }

    fn choose_bid(&self, view: &StrategyView, rng: &mut dyn Rng) -> usize {
        Counter.choose_bid(view, rng)
    }

    fn choose_play(&self, view: &StrategyView, _rng: &mut dyn Rng) -> PlayChoice {
        let reading = Reading::new(view);
        let odds = reading.odds(view);
        let honest = aim(view, &reading, &odds, |_, _| 0.0);
        let lies: Vec<_> = view.choices.iter().copied().filter(|c| !c.legal).collect();
        if lies.is_empty() {
            return honest;
        }
        let seat = reading.seat(view, &odds);
        let loss = |choice| seat.outlook(reading.as_move(choice)).loss;
        let lie = cheapest(&lies, loss);
        let risk = looks_like_a_lie(view, &reading, 0.3);
        if loss(honest) - loss(lie) > 0.05 + 0.5 * risk {
            lie
        } else {
            honest
        }
    }

    fn choose_challenge(&self, view: &StrategyView, place: usize, rng: &mut dyn Rng) -> bool {
        Counter.choose_challenge(view, place, rng)
    }

    fn shows_hand(&self, view: &StrategyView, _rng: &mut dyn Rng) -> bool {
        let lied = |p: &PublicPlay| p.player == view.player && p.legal == Some(false);
        let hidden = view.hand.len() - view.known_cards[view.player].len();
        // Hiding a card is worth about a tenth of a point.
        let values = view.rules.challenge_values();
        let extra = (values.gave_in - values.shown) as f32;
        !view.trick.iter().any(lied) || extra >= 0.1 * hidden as f32
    }
}

/// Plays like Counter, but trusts nobody.
pub struct Skeptic;

impl Strategy for Skeptic {
    fn name(&self) -> &'static str {
        "Skeptic"
    }

    fn describe(&self) -> StrategyDescription {
        StrategyDescription {
            name: self.name().into(),
            summary: "Believes nobody. Counts how many cards of the led color are missing and \
                      asks to see your hand."
                .into(),
            complexity: Complexity::Medium,
            bidding: "What its hand is worth, like Counter.".into(),
            playing: "The same as Counter.".into(),
            honesty: "Never lies, and expects everyone else to. Challenges when a lie is almost \
                      as likely as not, and soonest against a known liar."
                .into(),
            strengths: vec!["A nightmare for liars".into()],
            weaknesses: vec!["Pays for every honest player it accuses".into()],
        }
    }

    fn supports(&self, rules: &Rules) -> bool {
        rules.has_challenges()
    }

    fn choose_bid(&self, view: &StrategyView, rng: &mut dyn Rng) -> usize {
        Counter.choose_bid(view, rng)
    }

    fn choose_play(&self, view: &StrategyView, rng: &mut dyn Rng) -> PlayChoice {
        Counter.choose_play(view, rng)
    }

    fn choose_challenge(&self, view: &StrategyView, place: usize, _rng: &mut dyn Rng) -> bool {
        lie_chance(view, place, 0.25) > 0.4
    }
}
