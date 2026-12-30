use rand::Rng;

use super::common::{Reading, lie_chance, round_bid};
use super::simple::aim;
use crate::rules::PlayChoice;
use crate::strategy::{Complexity, Strategy, StrategyDescription, StrategyView};

/// Steady with a perfect memory for cards.
pub struct Counter;

/// The chance of a lie at which challenging breaks even. Everyone gains a little
/// when one of several opponents loses 10 points, but the challenger risks 10.
pub(super) fn break_even(players: usize) -> f32 {
    (players - 1) as f32 / players as f32
}

impl Strategy for Counter {
    fn name(&self) -> &'static str {
        "Counter"
    }

    fn describe(&self) -> StrategyDescription {
        StrategyDescription {
            name: self.name().into(),
            summary: "Remembers every card that has been played or turned up, so it knows when \
                      its nine has become the highest one left."
                .into(),
            complexity: Complexity::Medium,
            bidding: "Adds up the chance of each card to win a trick, knowing which cards are \
                      already on the table."
                .into(),
            playing: "Works out for each card how many higher ones are still out, then picks the \
                      play that brings its expected tricks closest to its bid."
                .into(),
            honesty: "Always plays fair. Challenges when the cards it has not seen make an honest \
                      play very unlikely."
                .into(),
            strengths: vec!["Very accurate late in a round".into()],
            weaknesses: vec![
                "Treats every hidden card alike, whatever the bids say".into(),
                "Never tries to spoil anyone's bid".into(),
            ],
        }
    }

    fn choose_bid(&self, view: &StrategyView, _rng: &mut dyn Rng) -> usize {
        let reading = Reading::new(view);
        let odds = reading.odds(view);
        round_bid(odds.estimate(reading.hand, view.trump), view.hand_size)
    }

    fn choose_play(&self, view: &StrategyView, _rng: &mut dyn Rng) -> PlayChoice {
        let reading = Reading::new(view);
        aim(view, &reading, &reading.odds(view), |_, _| 0.0)
    }

    fn choose_challenge(&self, view: &StrategyView, place: usize, _rng: &mut dyn Rng) -> bool {
        lie_chance(view, place, 0.15) > break_even(view.num_players)
    }
}
