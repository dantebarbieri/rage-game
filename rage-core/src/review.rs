//! A retrospective comparison. Only the replay driver can see the save.
use crate::{
    card::{Card, DECK_SIZE, NUM_VALUES},
    error::Result,
    game::PlayerAction as Action,
    save::SavedGame,
    seed::GameSeed,
    strategies::{
        common::Reading,
        sampling::{Dealer, Playout},
    },
    strategy::StrategyView,
};
use serde::Serialize;

#[derive(Debug, Serialize, PartialEq)]
pub struct Forecast {
    pub action: Action,
    pub margin: f32,
    pub exact: f32,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct Decision {
    pub grade: &'static str,
    pub index: usize,
    pub round: usize,
    pub actual: Forecast,
    pub alternative: Forecast,
    pub options: usize,
    pub samples: usize,
}

#[derive(Default, Serialize)]
pub struct Review {
    pub decisions: Vec<Decision>,
    pub trumps_and_wilds: usize,
    pub expected: f32,
    pub skipped_bluffs: usize,
    pub loss: f32,
    pub estimate: Option<Estimate>,
}

#[derive(Serialize)]
pub struct Estimate {
    pub rating: i32,
    pub lower: i32,
    pub upper: i32,
}

// scripts/review-calibration.py: (mean loss, bot rating) anchors and held-out
// absolute error at the 90th percentile, for two through eight seats.
type Calibration = ([(f32, i32); 7], i32);
#[rustfmt::skip]
const CALIBRATION: [Calibration; 7] = [
    ([(0.172, 1653), (0.7351, 1496), (1.0237, 1477), (1.2257, 1477), (1.5354, 1420), (1.8215, 1336), (2.1974, 783)], 220),
    ([(0.1922, 1653), (0.6597, 1495), (0.8334, 1489), (0.9366, 1486), (1.0265, 1486), (1.2088, 1419), (1.8379, 616)], 63),
    ([(0.1725, 1646), (0.4811, 1500), (0.6401, 1496), (0.7588, 1488), (0.8775, 1488), (1.1182, 1317), (1.8586, 707)], 144),
    ([(0.1742, 1638), (0.3638, 1515), (0.481, 1492), (0.6001, 1492), (0.7314, 1480), (0.9582, 1436), (1.9633, 592)], 84),
    ([(0.1674, 1627), (0.3168, 1519), (0.4305, 1491), (0.5148, 1489), (0.612, 1487), (0.8187, 1443), (2.051, 587)], 96),
    ([(0.1642, 1602), (0.2794, 1537), (0.3605, 1500), (0.4534, 1484), (0.564, 1484), (0.794, 1452), (2.2554, 584)], 115),
    ([(0.1466, 1595), (0.2687, 1533), (0.3649, 1502), (0.4736, 1490), (0.5906, 1480), (0.8289, 1480), (2.3678, 563)], 95),
];

fn estimate(players: usize, loss: f32, decisions: usize) -> Option<Estimate> {
    if decisions < 25 {
        return None;
    }
    let (anchors, radius) = CALIBRATION[players - 2];
    let mut predicted = anchors[0].1 as f32;
    for pair in anchors.windows(2) {
        let (a, b) = pair[0];
        let (c, d) = pair[1];
        predicted += (d - b) as f32 * ((loss - a) / (c - a)).clamp(0., 1.);
    }
    let rating = predicted.round() as i32;
    Some(Estimate {
        rating,
        lower: rating - radius,
        upper: rating + radius,
    })
}

impl SavedGame {
    pub fn review(&self, player: usize) -> Result<Option<Review>> {
        if !self.is_current() || player >= self.seats.len() || !self.game()?.is_over() {
            return Ok(None);
        }
        let mut game = self.game_at(0)?;
        let mut review = Review::default();
        for (index, &action) in self.actions.iter().enumerate() {
            if action.player() == Some(player) {
                game.with_strategy_view(player, |view| {
                    if matches!(action, Action::Bid { .. }) {
                        let strong = |c: &&Card| **c == Card::WILD || c.color() == view.trump;
                        review.trumps_and_wilds += view.hand.iter().filter(strong).count();
                        let left = NUM_VALUES + Card::WILD.copies() as usize
                            - view.turned_up.iter().filter(strong).count();
                        review.expected += view.hand.len() as f32 * left as f32
                            / (DECK_SIZE - view.turned_up.len()) as f32;
                    }
                    if let Some(d) = compare(view, index, action) {
                        review.loss += (d.alternative.margin - d.actual.margin).max(0.0);
                        review.decisions.push(d);
                    } else if let Action::Play { card, named, .. } = action
                        && !view
                            .legal_choices()
                            .any(|c| c.card == card && c.named == named)
                    {
                        review.skipped_bluffs += 1;
                    }
                });
            }
            game.apply(action)?;
        }
        review.loss /= review.decisions.len().max(1) as f32;
        if self.rules.may_be_rated() {
            review.estimate = estimate(self.seats.len(), review.loss, review.decisions.len());
        }
        Ok(Some(review))
    }
}

fn grade(gap: f32, error: f32, exact_sacrificed: f32) -> &'static str {
    if gap.abs() < 1. || gap.abs() <= 2. * error {
        "Close"
    } else if gap >= 5. && gap > 3. * error && exact_sacrificed >= 0.1 {
        "Brilliant"
    } else if gap >= 3. {
        "Great"
    } else if gap > 0. {
        "Best"
    } else if gap > -3. {
        "Inaccuracy"
    } else if gap > -7. {
        "Mistake"
    } else {
        "Blunder"
    }
}

// Compare deals in pairs. Variation shared by both plays cancels out.
fn paired_error(a: &[f32], b: &[f32], gap: f32) -> f32 {
    let n = a.len() as f32;
    let squares: f32 = a.iter().zip(b).map(|(x, y)| (x - y - gap).powi(2)).sum();
    (squares / (n * (n - 1.))).sqrt()
}

fn compare(view: &StrategyView, index: usize, action: Action) -> Option<Decision> {
    let player = view.player;
    let choices: Vec<_> = match action {
        Action::Bid { .. } => (0..=view.hand_size)
            .map(|tricks| (Action::Bid { player, tricks }, None))
            .collect(),
        Action::Play { .. } | Action::Replace { .. } => view
            .legal_choices()
            .map(|c| {
                let (card, named) = (c.card, c.named);
                let a = if view.replacing.is_some() {
                    Action::Replace {
                        player,
                        card,
                        named,
                    }
                } else {
                    Action::Play {
                        player,
                        card,
                        named,
                    }
                };
                (a, Some(c))
            })
            .collect(),
        _ => return None,
    };
    let actual = choices.iter().position(|c| c.0 == action)?;
    if choices.len() < 2 {
        return None;
    }
    let reading = Reading::new(view);
    let odds = reading.odds(view);
    // Independent of the actual shuffle, bot RNG, and which action was taken.
    let mut rng = GameSeed::Number(0x726576696577).decision(index as u64, player);
    let mut dealer = Dealer::new(view, &reading, &mut rng);
    let cards: usize = view.hand_sizes.iter().sum();
    let samples = (24000 / (cards * choices.len())).clamp(32, 128);
    let mut sums = vec![(0., 0.); choices.len()];
    let mut margins = vec![Vec::new(); choices.len()];
    for _ in 0..samples {
        let world = dealer.deal();
        let base = Playout::new(view, &reading, &odds, &world);
        for (i, ((a, card), (margin, exact))) in choices.iter().zip(&mut sums).enumerate() {
            let mut p = base.clone();
            if let Some(c) = card {
                p.play(reading.as_move(*c));
            } else if let Action::Bid { tricks, .. } = a {
                p.bids[player] = *tricks as i32;
            }
            p.finish();
            let others: i32 = (0..view.num_players)
                .filter(|&s| s != player)
                .map(|s| p.points(s))
                .sum();
            let score = p.points(player) as f32 - others as f32 / (view.num_players - 1) as f32;
            margins[i].push(score);
            *margin += score;
            *exact += f32::from(p.bids[player] == p.won[player]);
        }
    }
    let forecast = |i: usize| Forecast {
        action: choices[i].0,
        margin: sums[i].0 / samples as f32,
        exact: sums[i].1 / samples as f32,
    };
    let other = (0..choices.len())
        .filter(|&i| i != actual)
        .max_by(|&i, &j| sums[i].0.total_cmp(&sums[j].0))?;
    let played = forecast(actual);
    let alternative = forecast(other);
    let gap = played.margin - alternative.margin;
    let error = paired_error(&margins[actual], &margins[other], gap);
    Some(Decision {
        grade: grade(gap, error, alternative.exact - played.exact),
        index,
        round: view.round,
        actual: played,
        alternative,
        options: choices.len(),
        samples,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        rules::RuleOptions,
        simulator::play_game,
        strategies::{Random, Steady},
    };

    #[test]
    fn small_or_uncertain_leads_and_losses_are_close() {
        assert_eq!(paired_error(&[2., 12.], &[1., 11.], 1.), 0.);
        assert_eq!(paired_error(&[2., 12.], &[0., 8.], 3.), 1.);
        assert_eq!(grade(-0.9, 0., 0.), "Close");
        assert_eq!(grade(-8., 4., 0.), "Close");
        assert_eq!(grade(5., 2., 0.2), "Great");
        assert_eq!(grade(5., 0., 0.), "Great");
        assert_eq!(grade(5., 1., 0.1), "Brilliant");
        assert_eq!(grade(1., 0., 0.), "Best");
        assert_eq!(grade(-1., 0., 0.), "Inaccuracy");
        assert_eq!(grade(-3., 0., 0.), "Mistake");
        assert_eq!(grade(-7., 0., 0.), "Blunder");
    }

    #[test]
    fn thin_samples_abstain() {
        assert!(estimate(4, 0.5, 24).is_none());
    }

    #[test]
    fn hidden_cards_cannot_change_a_comparison() {
        let history = play_game(
            RuleOptions::default(),
            &[Box::new(Steady), Box::new(Random)],
            19,
        )
        .unwrap();
        let save = SavedGame::from_simulation(&history);
        for index in [0, 2] {
            let mut game = save.game_at(index).unwrap();
            let action = save.actions[index];
            let player = action.player().unwrap();
            let score = |v: &StrategyView| compare(v, index, action).unwrap();
            let before = game.with_strategy_view(player, score);
            game.scramble_hidden(Some(player), 75);
            assert_eq!(game.with_strategy_view(player, score), before);
        }
    }

    #[test]
    fn finished_games_only_and_each_alternative_is_playable() {
        for rules in [RuleOptions::default(), *RuleOptions::all().last().unwrap()] {
            let history = play_game(
                rules,
                &[Box::new(Random), Box::new(Random), Box::new(Steady)],
                97,
            )
            .unwrap();
            let mut save = SavedGame::from_simulation(&history);
            let r = save.review(0).unwrap().unwrap();
            assert_eq!(r.estimate.is_some(), rules.may_be_rated());
            assert!(r.expected > 7. && r.expected < 10.);
            assert!(r.decisions.len() >= 25);
            for d in r.decisions {
                assert_eq!(d.actual.action, save.actions[d.index]);
                assert_ne!(d.actual.action, d.alternative.action);
                assert!(d.options >= 2 && d.samples >= 32);
                save.game_at(d.index)
                    .unwrap()
                    .apply(d.alternative.action)
                    .unwrap();
            }
            save.actions.pop();
            assert!(save.review(0).unwrap().is_none());
        }
    }
}
