use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

pub const NUM_COLORS: usize = 6;
/// Number cards in one color: 0 to 15.
pub const NUM_VALUES: usize = 16;
pub const NUM_NUMBER_CARDS: usize = NUM_COLORS * NUM_VALUES;
/// Distinct card faces: 96 number cards and five kinds of action card.
pub const NUM_FACES: usize = NUM_NUMBER_CARDS + ActionCard::ALL.len();
pub const DECK_SIZE: usize = 112;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Color {
    Red,
    Orange,
    Yellow,
    Green,
    Blue,
    Purple,
}

impl Color {
    pub const ALL: [Color; NUM_COLORS] = [
        Color::Red,
        Color::Orange,
        Color::Yellow,
        Color::Green,
        Color::Blue,
        Color::Purple,
    ];

    fn letter(self) -> char {
        match self {
            Color::Red => 'R',
            Color::Orange => 'O',
            Color::Yellow => 'Y',
            Color::Green => 'G',
            Color::Blue => 'B',
            Color::Purple => 'P',
        }
    }
}

impl fmt::Display for Color {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Color::Red => "red",
            Color::Orange => "orange",
            Color::Yellow => "yellow",
            Color::Green => "green",
            Color::Blue => "blue",
            Color::Purple => "purple",
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionCard {
    Wild,
    Change,
    Out,
    Bonus,
    Mad,
}

impl ActionCard {
    pub const ALL: [ActionCard; 5] = [
        ActionCard::Wild,
        ActionCard::Change,
        ActionCard::Out,
        ActionCard::Bonus,
        ActionCard::Mad,
    ];

    fn name(self) -> &'static str {
        match self {
            ActionCard::Wild => "Wild",
            ActionCard::Change => "Change",
            ActionCard::Out => "Out",
            ActionCard::Bonus => "Bonus",
            ActionCard::Mad => "Mad",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Number { color: Color, value: u8 },
    Action(ActionCard),
}

/// A card face. Copies of an action card are indistinguishable, as they are on
/// a real table, so nothing can leak which copy moved where.
///
/// Serialized as text: value then color letter (`"7R"`, `"15P"`), or the name
/// of an action card (`"Wild"`).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Card(u8);

impl Card {
    pub const WILD: Card = Card::action(ActionCard::Wild);
    pub const CHANGE: Card = Card::action(ActionCard::Change);
    pub const OUT: Card = Card::action(ActionCard::Out);
    pub const BONUS: Card = Card::action(ActionCard::Bonus);
    pub const MAD: Card = Card::action(ActionCard::Mad);

    /// Panics if `value` is above 15.
    pub fn number(value: u8, color: Color) -> Card {
        assert!((value as usize) < NUM_VALUES, "invalid value {value}");
        Card(color as u8 * NUM_VALUES as u8 + value)
    }

    pub const fn action(action: ActionCard) -> Card {
        Card(NUM_NUMBER_CARDS as u8 + action as u8)
    }

    /// Dense index in `0..NUM_FACES`, for counting tables.
    pub fn index(self) -> usize {
        self.0 as usize
    }

    pub fn from_index(index: usize) -> Card {
        assert!(index < NUM_FACES, "invalid card index {index}");
        Card(index as u8)
    }

    pub fn kind(self) -> Kind {
        match self.index().checked_sub(NUM_NUMBER_CARDS) {
            Some(action) => Kind::Action(ActionCard::ALL[action]),
            None => Kind::Number {
                color: Color::ALL[self.index() / NUM_VALUES],
                value: self.0 % NUM_VALUES as u8,
            },
        }
    }

    pub fn is_action(self) -> bool {
        self.index() >= NUM_NUMBER_CARDS
    }

    /// The printed color. A Wild has none until it is played.
    pub fn color(self) -> Option<Color> {
        match self.kind() {
            Kind::Number { color, .. } => Some(color),
            Kind::Action(_) => None,
        }
    }

    pub fn value(self) -> Option<u8> {
        match self.kind() {
            Kind::Number { value, .. } => Some(value),
            Kind::Action(_) => None,
        }
    }

    /// The color this card has in a trick, given the color its player named.
    pub fn color_in_play(self, named: Option<Color>) -> Option<Color> {
        if self == Card::WILD {
            named
        } else {
            self.color()
        }
    }

    /// Copies of this face in the full pack.
    pub fn copies(self) -> u8 {
        match self.kind() {
            Kind::Number { .. } => 1,
            Kind::Action(ActionCard::Wild) => 2,
            Kind::Action(ActionCard::Change | ActionCard::Out) => 4,
            Kind::Action(ActionCard::Bonus | ActionCard::Mad) => 3,
        }
    }
}

impl fmt::Display for Card {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.kind() {
            Kind::Number { color, value } => write!(f, "{value}{}", color.letter()),
            Kind::Action(action) => f.write_str(action.name()),
        }
    }
}

impl fmt::Debug for Card {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl FromStr for Card {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let invalid = || format!("invalid card: {s:?}");
        if let Some(action) = ActionCard::ALL.into_iter().find(|a| a.name() == s) {
            return Ok(Card::action(action));
        }
        let letter = s.chars().next_back().ok_or_else(invalid)?;
        let color = Color::ALL
            .into_iter()
            .find(|color| color.letter() == letter)
            .ok_or_else(invalid)?;
        let digits = &s[..s.len() - letter.len_utf8()];
        let value = (0..NUM_VALUES as u8)
            .find(|value| value.to_string() == digits)
            .ok_or_else(invalid)?;
        Ok(Card::number(value, color))
    }
}

impl Serialize for Card {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Card {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer)?
            .parse()
            .map_err(serde::de::Error::custom)
    }
}

/// 0 to 15 in six colors, and 16 action cards.
pub fn standard_deck() -> Vec<Card> {
    (0..NUM_FACES)
        .map(Card::from_index)
        .flat_map(|card| std::iter::repeat_n(card, card.copies() as usize))
        .collect()
}

/// Parse a space-separated list of cards. Handy in tests and tools.
pub fn parse_cards(text: &str) -> Result<Vec<Card>, String> {
    text.split_whitespace().map(str::parse).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deck_matches_the_rules() {
        let deck = standard_deck();
        assert_eq!(deck.len(), DECK_SIZE);
        let count = |card: Card| deck.iter().filter(|&&c| c == card).count();
        for color in Color::ALL {
            for value in 0..=15 {
                assert_eq!(count(Card::number(value, color)), 1);
            }
        }
        let actions = [Card::WILD, Card::CHANGE, Card::OUT, Card::BONUS, Card::MAD];
        assert_eq!(actions.map(count), [2, 4, 4, 3, 3]);
    }

    #[test]
    fn text_form_round_trips_for_every_face() {
        for index in 0..NUM_FACES {
            let card = Card::from_index(index);
            assert_eq!(card.to_string().parse::<Card>().unwrap(), card);
            let json = serde_json::to_string(&card).unwrap();
            assert_eq!(serde_json::from_str::<Card>(&json).unwrap(), card);
        }
        for bad in ["", "R", "16R", "07R", "+7R", "7", "7X", "wild", "7é"] {
            assert!(bad.parse::<Card>().is_err(), "{bad:?} should not parse");
        }
    }
}
