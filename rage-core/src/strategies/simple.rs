use rand::{Rng, RngExt};

use super::common::{Odds, Reading, Seat, cheapest, lie_chance, round_bid};
use crate::rules::PlayChoice;
use crate::strategy::{Complexity, Strategy, StrategyDescription, StrategyView};

/// Uniformly random bids and plays, illegal ones included.
pub struct Random;

impl Strategy for Random {
    fn name(&self) -> &'static str {
        "Random"
    }

    fn describe(&self) -> StrategyDescription {
        StrategyDescription {
            name: self.name().into(),
            summary: "Bids a random number, then plays random cards. It has no idea what it bid."
                .into(),
            complexity: Complexity::Trivial,
            bidding: "Any number of tricks, with equal chance.".into(),
            playing: "Any card it may play, with equal chance.".into(),
            honesty:
                "Never checks whether a card is legal, and sometimes challenges for no reason."
                    .into(),
            strengths: vec!["Impossible to read".into()],
            weaknesses: vec![
                "Hits its bid only by accident".into(),
                "Breaks the rules without noticing".into(),
            ],
        }
    }

    fn choose_bid(&self, view: &StrategyView, rng: &mut dyn Rng) -> usize {
        rng.random_range(0..=view.hand_size)
    }

    fn choose_play(&self, view: &StrategyView, rng: &mut dyn Rng) -> PlayChoice {
        // Pick the card first, or a Wild with its twelve names would come up often.
        let card = view.hand[rng.random_range(0..view.hand.len())];
        let ways: Vec<_> = view.choices.iter().filter(|c| c.card == card).collect();
        match ways.len() {
            0 => view.choices[rng.random_range(0..view.choices.len())],
            n => *ways[rng.random_range(0..n)],
        }
    }

    fn choose_challenge(&self, _view: &StrategyView, _place: usize, rng: &mut dyn Rng) -> bool {
        rng.random_range(0..12) == 0
    }

    fn shows_hand(&self, _view: &StrategyView, rng: &mut dyn Rng) -> bool {
        rng.random()
    }
}

/// Reads its own hand and the table, and nothing else.
pub(super) fn plain_reading(view: &StrategyView) -> Reading {
    let mut reading = Reading::new(view);
    reading.seen = reading.hand;
    reading
}

/// Play the choice that leaves the best chance of an exact bid.
pub(super) fn aim(
    view: &StrategyView,
    reading: &Reading,
    odds: &Odds,
    extra: impl Fn(&Seat, PlayChoice) -> f32,
) -> PlayChoice {
    let seat = reading.seat(view, odds);
    let moves: Vec<_> = view.legal_choices().collect();
    cheapest(&moves, |choice| {
        seat.outlook(reading.as_move(choice)).loss + extra(&seat, choice)
    })
}

/// A fair estimate and sound play from its own hand, without remembering cards.
pub struct Steady;

impl Strategy for Steady {
    fn name(&self) -> &'static str {
        "Steady"
    }

    fn describe(&self) -> StrategyDescription {
        StrategyDescription {
            name: self.name().into(),
            summary: "Bids what its hand is worth and plays to land on that number. Looks only \
                      at its own cards and the current trick."
                .into(),
            complexity: Complexity::Low,
            bidding: "Adds up the chance of each card to win a trick and rounds the sum.".into(),
            playing: "Takes tricks while the rest of its hand is too weak for its bid, and ducks \
                      while it is too strong. Gets rid of cards that could go either way."
                .into(),
            honesty: "Always follows the rules and never challenges.".into(),
            strengths: vec!["Bids are close to the truth".into()],
            weaknesses: vec![
                "Forgets every card as soon as the trick is gone".into(),
                "Lets liars get away with everything".into(),
            ],
        }
    }

    fn choose_bid(&self, view: &StrategyView, _rng: &mut dyn Rng) -> usize {
        let reading = plain_reading(view);
        let odds = reading.odds(view);
        round_bid(odds.estimate(reading.hand, view.trump), view.hand_size)
    }

    fn choose_play(&self, view: &StrategyView, _rng: &mut dyn Rng) -> PlayChoice {
        let reading = plain_reading(view);
        aim(view, &reading, &reading.odds(view), |_, _| 0.0)
    }
}

/// Bids too much and grabs its tricks as early as it can.
pub struct Hothead;

impl Strategy for Hothead {
    fn name(&self) -> &'static str {
        "Hothead"
    }

    fn describe(&self) -> StrategyDescription {
        StrategyDescription {
            name: self.name().into(),
            summary: "Always thinks its hand is better than it is. Storms into the round, wins \
                      everything it can, then tries to calm down."
                .into(),
            complexity: Complexity::Low,
            bidding: "A third more tricks than its hand is worth.".into(),
            playing: "Plays its strongest card until it has its bid, then ducks as well as it \
                      can. Loves to throw action cards."
                .into(),
            honesty: "Plays fair, but shouts at anyone who looks even slightly suspicious.".into(),
            strengths: vec!["Hard to stop when the cards are really there".into()],
            weaknesses: vec![
                "Bids more than it can win".into(),
                "Spends its best cards before anyone else is under pressure".into(),
            ],
        }
    }

    fn choose_bid(&self, view: &StrategyView, _rng: &mut dyn Rng) -> usize {
        let reading = plain_reading(view);
        let odds = reading.odds(view);
        let expected = odds.estimate(reading.hand, view.trump);
        round_bid(1.33 * expected + 0.1, view.hand_size)
    }

    fn choose_play(&self, view: &StrategyView, _rng: &mut dyn Rng) -> PlayChoice {
        let reading = plain_reading(view);
        aim(view, &reading, &reading.odds(view), |seat, choice| {
            let flash = if choice.card.is_action() { -0.1 } else { 0.0 };
            if seat.won < seat.bid {
                flash - 3.0 * seat.outlook(reading.as_move(choice)).wins
            } else {
                flash
            }
        })
    }

    fn choose_challenge(&self, view: &StrategyView, place: usize, _rng: &mut dyn Rng) -> bool {
        lie_chance(view, place, 0.3) > 0.4
    }
}

/// Bids as close to zero as it dares and stays out of the way.
pub struct Monk;

impl Strategy for Monk {
    fn name(&self) -> &'static str {
        "Monk"
    }

    fn describe(&self) -> StrategyDescription {
        StrategyDescription {
            name: self.name().into(),
            summary: "Wants nothing. Bids zero whenever its hand allows it and slips under every \
                      trick."
                .into(),
            complexity: Complexity::Low,
            bidding: "Zero, unless its hand is worth well over one trick. Even then it bids one \
                      less than most would."
                .into(),
            playing: "Throws its highest cards under higher ones and makes its Wilds Low.".into(),
            honesty: "Never breaks a rule and never accuses anyone.".into(),
            strengths: vec!["An exact zero scores as much as any other exact bid".into()],
            weaknesses: vec![
                "Earns little from strong hands".into(),
                "One forced trick ruins the round".into(),
            ],
        }
    }

    fn choose_bid(&self, view: &StrategyView, _rng: &mut dyn Rng) -> usize {
        let reading = plain_reading(view);
        let odds = reading.odds(view);
        let expected = odds.estimate(reading.hand, view.trump);
        round_bid(expected - 0.8, view.hand_size)
    }

    fn choose_play(&self, view: &StrategyView, _rng: &mut dyn Rng) -> PlayChoice {
        let reading = plain_reading(view);
        aim(view, &reading, &reading.odds(view), |_, _| 0.0)
    }
}
