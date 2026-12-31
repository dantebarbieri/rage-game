//! What the cards on the table do, one after another.

use serde::{Deserialize, Serialize};

use crate::card::{ActionCard, Card, Color, Kind, NUM_COLORS, NUM_VALUES};
use crate::rules::{End, Name};

/// What was said with a card on the table: the color and number of a Wild, or
/// the color chosen with a Change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Named {
    pub color: Color,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number: Option<i8>,
}

/// A trick so far. The caller turns up cards for a Change Rage and passes the
/// new trump in.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TrickState {
    pub trump: Option<Color>,
    pub led: Option<Color>,
    pub bonus: u8,
    pub mad: u8,
    first: Option<u8>,
    best: [Option<Best>; NUM_COLORS],
    wilds: [Option<Named>; 2],
}

/// The highest card of a color.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Best {
    number: i8,
    player: u8,
}

impl TrickState {
    pub fn new(trump: Option<Color>) -> TrickState {
        TrickState {
            trump,
            ..TrickState::default()
        }
    }

    /// The number a Wild gets if it is played now. It is always past every card
    /// of its color on the table, so two cards never have the same number.
    pub fn wild_number(&self, color: Color, end: End) -> i8 {
        let wilds = self.wilds.iter().flatten().filter(|w| w.color == color);
        let numbers = wilds.filter_map(|w| w.number);
        match end {
            End::High => numbers.fold(NUM_VALUES as i8 - 1, i8::max) + 1,
            End::Low => numbers.fold(0, i8::min) - 1,
        }
    }

    /// What a name becomes on the table.
    pub fn assign(&self, name: Name) -> Named {
        Named {
            color: name.color,
            number: name.end.map(|end| self.wild_number(name.color, end)),
        }
    }

    /// `new_trump` is the color a Change sets, whether chosen or turned up.
    pub fn play(
        &mut self,
        player: usize,
        card: Card,
        named: Option<Named>,
        new_trump: Option<Color>,
    ) {
        let player = player as u8;
        self.first.get_or_insert(player);
        let (color, number) = match card.kind() {
            Kind::Number { color, value } => (color, value as i8),
            Kind::Action(ActionCard::Wild) => {
                let Some(Named {
                    color,
                    number: Some(number),
                }) = named
                else {
                    return;
                };
                let slot = usize::from(self.wilds[0].is_some());
                self.wilds[slot] = named;
                (color, number)
            }
            Kind::Action(ActionCard::Change) => return self.trump = new_trump,
            Kind::Action(ActionCard::Out) => return self.trump = None,
            Kind::Action(ActionCard::Bonus) => return self.bonus += 1,
            Kind::Action(ActionCard::Mad) => return self.mad += 1,
        };
        self.led.get_or_insert(color);
        let best = &mut self.best[color as usize];
        if best.is_none_or(|b| number > b.number) {
            *best = Some(Best { number, player });
        }
    }

    fn best(&self) -> Option<(Color, Best)> {
        [self.trump, self.led]
            .into_iter()
            .flatten()
            .find_map(|color| self.best[color as usize].map(|best| (color, best)))
    }

    /// Who has the highest card, if there is a number card or a Wild. Ask
    /// [`Rules::trick_winner`](crate::rules::Rules::trick_winner) who wins.
    pub fn highest(&self) -> Option<usize> {
        self.best().map(|(_, best)| usize::from(best.player))
    }

    /// Who played the first card.
    pub fn first(&self) -> Option<usize> {
        self.first.map(usize::from)
    }

    /// Whether a card of this color and number would take the lead now.
    pub fn beats(&self, color: Color, number: i8) -> bool {
        match self.best() {
            None => true,
            Some((best_color, best)) if color == best_color => number > best.number,
            Some(_) => Some(color) == self.trump,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::{RuleOptions, Rules};

    /// Cards as `7R`, `Wild:blue:high` or `Change:green`.
    fn table(trump: Option<Color>, plays: &str) -> TrickState {
        let mut state = TrickState::new(trump);
        for (player, text) in plays.split_whitespace().enumerate() {
            let mut parts = text.split(':');
            let card = parts.next().unwrap().parse().unwrap();
            let color = parts.next().unwrap_or_default();
            let color = Color::ALL.into_iter().find(|c| c.to_string() == color);
            let end = match parts.next() {
                Some("high") => Some(End::High),
                Some("low") => Some(End::Low),
                _ => None,
            };
            let named = color.map(|color| state.assign(Name { color, end }));
            state.play(player, card, named, color);
        }
        state
    }

    fn winner(trump: Option<Color>, plays: &str) -> usize {
        Rules::default().trick_winner(&table(trump, plays)).unwrap()
    }

    #[test]
    fn the_highest_trump_or_else_the_highest_of_the_led_color_wins() {
        let blue = Some(Color::Blue);
        assert_eq!(winner(blue, "7R 9R 15G"), 1);
        assert_eq!(winner(blue, "7R 0B 15R 1B"), 3);
        assert_eq!(winner(None, "7R 15B 8R"), 2);
        assert_eq!(winner(blue, "Mad 3R 15G"), 1);
    }

    #[test]
    fn a_wild_is_the_highest_or_lowest_card_of_its_color() {
        let blue = Some(Color::Blue);
        assert_eq!(winner(blue, "15R Wild:red:high 3R"), 1);
        assert_eq!(winner(blue, "0R Wild:red:low 3G"), 0);
        assert_eq!(winner(blue, "15B Wild:blue:high 14B"), 1);
        assert_eq!(winner(blue, "15R Wild:green:high"), 0);
        assert_eq!(winner(blue, "Wild:red:high 15R 0B"), 2);
        assert_eq!(winner(blue, "Wild:red:low Wild:green:high"), 0);
        assert_eq!(winner(blue, "Wild:red:low 0R"), 1);
    }

    #[test]
    fn a_low_trump_wild_is_still_a_trump() {
        let blue = Some(Color::Blue);
        assert_eq!(winner(blue, "15R Wild:blue:low 14R"), 1);
        assert_eq!(winner(blue, "15R Wild:blue:low 0B"), 2);
    }

    #[test]
    fn a_second_wild_goes_past_the_first_in_the_same_color_only() {
        let numbers = |first: &str, color| {
            let state = table(None, first);
            (
                state.wild_number(color, End::Low),
                state.wild_number(color, End::High),
            )
        };
        assert_eq!(numbers("15R 0R", Color::Red), (-1, 16));
        assert_eq!(numbers("Wild:red:high", Color::Red), (-1, 17));
        assert_eq!(numbers("Wild:red:low", Color::Red), (-2, 16));
        assert_eq!(numbers("Wild:red:high", Color::Blue), (-1, 16));
        assert_eq!(winner(None, "Wild:red:high Wild:red:high 15R"), 1);
        assert_eq!(winner(None, "Wild:red:high Wild:red:low 15R"), 0);
        assert_eq!(winner(None, "Wild:red:low Wild:red:low"), 0);
        assert_eq!(winner(None, "Wild:red:low Wild:red:high"), 1);
    }

    #[test]
    fn changes_and_outs_act_at_once_and_in_order() {
        let blue = Some(Color::Blue);
        assert_eq!(winner(blue, "3R 9B Change:green 1G"), 3);
        assert_eq!(winner(blue, "3G 9B Change:green"), 0);
        assert_eq!(winner(blue, "3R 9B Out"), 0);
        assert_eq!(winner(blue, "3R 9B Out Change:blue"), 1);
        assert_eq!(winner(blue, "3R 9B Change:blue Out"), 0);
    }

    #[test]
    fn a_trick_of_action_cards_goes_to_the_first() {
        assert_eq!(winner(Some(Color::Red), "Mad Bonus Out Change:blue"), 0);
        assert_eq!(winner(Some(Color::Red), "Mad Wild:blue:low Out"), 1);
    }

    #[test]
    fn a_trick_of_action_cards_can_go_to_nobody() {
        let rules: Rules = RuleOptions::parse(r#"{"action_tricks":"nobody"}"#)
            .unwrap()
            .into();
        let winner = |plays| rules.trick_winner(&table(Some(Color::Red), plays));
        assert_eq!(winner("Mad Bonus Out Change:blue"), None);
        assert_eq!(winner("Mad Wild:blue:low Out"), Some(1));
        assert_eq!(winner("Mad Out 0G"), Some(2));
    }

    #[test]
    fn an_out_lasts_until_a_change() {
        let mut state = TrickState::new(Some(Color::Red));
        state.play(0, Card::OUT, None, None);
        assert_eq!(state.trump, None);
        state.play(1, Card::CHANGE, None, Some(Color::Blue));
        assert_eq!(state.trump, Some(Color::Blue));
    }
}
