use std::fmt;

use crate::card::{Card, Color};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GameError {
    PlayerCount {
        got: usize,
        min: usize,
        max: usize,
    },
    WrongPhase(&'static str),
    NotYourTurn,
    BidTooHigh {
        bid: usize,
        max: usize,
    },
    CardNotInHand(Card),
    /// The player holds the led color.
    MustFollow(Color),
    NameNeeded(Card),
    NameNotWanted(Card),
    SameTrump(Color),
    NothingToChallenge,
    AlreadyPassed,
    GameOver,
    InvalidSave(String),
    InvalidRules(String),
    UnknownStrategy(String),
    UnsupportedStrategy(String),
}

impl fmt::Display for GameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PlayerCount { got, min, max } => {
                write!(f, "{got} players: this game needs {min} to {max}")
            }
            Self::WrongPhase(expected) => write!(f, "that move is not possible now: {expected}"),
            Self::NotYourTurn => write!(f, "it is not your turn"),
            Self::BidTooHigh { bid, max } => {
                write!(f, "you cannot win {bid} tricks with {max} cards")
            }
            Self::CardNotInHand(card) => write!(f, "{card} is not in your hand"),
            Self::MustFollow(color) => write!(f, "you have a {color} card, so you must follow"),
            Self::NameNeeded(card) => write!(f, "say what your {card} card is"),
            Self::NameNotWanted(card) => write!(f, "{card} is only what is printed on it"),
            Self::SameTrump(color) => write!(f, "{color} is trump already, so name another color"),
            Self::NothingToChallenge => write!(f, "there is nothing to challenge there"),
            Self::AlreadyPassed => write!(f, "you have passed on this trick"),
            Self::GameOver => write!(f, "the game is over"),
            Self::InvalidSave(why) => write!(f, "this save cannot be read: {why}"),
            Self::InvalidRules(why) => write!(f, "these settings cannot be used: {why}"),
            Self::UnknownStrategy(name) => write!(f, "unknown strategy: {name}"),
            Self::UnsupportedStrategy(name) => {
                write!(f, "{name} does not play with these settings")
            }
        }
    }
}

impl std::error::Error for GameError {}

pub type Result<T> = std::result::Result<T, GameError>;
