use rand::Rng;

use super::common::{Reading, lie_chance, round_bid};
use super::counter::break_even;
use super::simple::aim;
use crate::card::Card;
use crate::rules::PlayChoice;
use crate::strategy::{Complexity, Strategy, StrategyDescription, StrategyView};

/// Plays for its own bid and against everyone else's.
pub struct Spoiler;

/// How a trick would change the round of the player who is winning it now, from
/// -1 (it ruins their bid) to 1 (they need it).
fn worth_to_leader(view: &StrategyView, winner: Option<usize>) -> f32 {
    let Some(player) = winner.filter(|&w| w != view.player) else {
        return 0.0;
    };
    let need = view.bids[player].unwrap_or(0) as i32 - view.tricks_won[player] as i32;
    match need {
        0 => -1.0,
        1.. if need <= view.tricks_left() as i32 => 1.0,
        _ => 0.0,
    }
}

impl Strategy for Spoiler {
    fn name(&self) -> &'static str {
        "Spoiler"
    }

    fn describe(&self) -> StrategyDescription {
        StrategyDescription {
            name: self.name().into(),
            summary: "Watches what everyone else bid and works against it. Nothing makes it \
                      happier than handing a trick to someone who has enough."
                .into(),
            complexity: Complexity::Medium,
            bidding: "What its hand is worth, like Counter.".into(),
            playing: "Plays for its own bid, but gives up a little of it to take tricks from \
                      players who need them and to leave tricks and Mad Rage cards with players \
                      who do not."
                .into(),
            honesty: "Plays fair. Challenges a little sooner against whoever is ahead.".into(),
            strengths: vec!["Dangerous once its own bid is settled".into()],
            weaknesses: vec!["Sometimes misses its bid to ruin another".into()],
        }
    }

    fn choose_bid(&self, view: &StrategyView, _rng: &mut dyn Rng) -> usize {
        let reading = Reading::new(view);
        let odds = reading.odds(view);
        round_bid(odds.estimate(reading.hand, view.trump), view.hand_size)
    }

    fn choose_play(&self, view: &StrategyView, _rng: &mut dyn Rng) -> PlayChoice {
        let reading = Reading::new(view);
        let worth = worth_to_leader(view, reading.trick.winner());
        aim(view, &reading, &reading.odds(view), |seat, choice| {
            let takes = seat.outlook(reading.as_move(choice)).wins;
            let gift = match choice.card {
                Card::MAD => -0.1,
                Card::BONUS => 0.1,
                _ => 0.0,
            };
            0.1 * worth * (1.0 - takes) + gift * (1.0 - takes)
        })
    }

    fn choose_challenge(&self, view: &StrategyView, place: usize, _rng: &mut dyn Rng) -> bool {
        let target = view.totals[view.trick[place].player];
        let ahead = view.totals.iter().all(|&total| total <= target);
        let nerve = if ahead { 0.1 } else { 0.0 };
        lie_chance(view, place, 0.15) > break_even(view.num_players) - nerve
    }
}
