use serde::{Deserialize, Serialize};

use crate::card::{Card, Color};
use crate::game::PlayerAction;
use crate::rules::{Answer, RuleOptions};
use crate::seed::GameSeed;
use crate::trick::Named;

/// Complete record of a game, including every hidden card and which plays were
/// illegal. Never send one to a player while the game is running.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameHistory {
    pub engine_rev: u32,
    pub rules: RuleOptions,
    pub seed: GameSeed,
    pub player_names: Vec<String>,
    pub rounds: Vec<RoundHistory>,
    pub totals: Vec<i32>,
    /// Empty until the game is over.
    pub winners: Vec<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoundHistory {
    /// Counts from 0.
    pub round: usize,
    pub dealer: usize,
    /// The shuffled deck in the order cards leave it: the deal, then the cards
    /// turned up for trump.
    pub deck: Vec<Card>,
    pub dealt_hands: Vec<Vec<Card>>,
    /// Turned up after the deal. The last one gave the first trump.
    pub opening: Vec<Card>,
    pub tricks: Vec<TrickRecord>,
    pub results: Vec<PlayerResult>,
    /// Running totals after this round.
    pub totals: Vec<i32>,
    /// Every move in order, passes and challenges included.
    pub actions: Vec<PlayerAction>,
}

/// A finished trick as it was scored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrickRecord {
    pub leader: usize,
    pub plays: Vec<PlayRecord>,
    pub led: Option<Color>,
    /// Trump when the trick was taken.
    pub trump: Option<Color>,
    /// `None` if the cards were discarded.
    pub winner: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayRecord {
    pub player: usize,
    /// `None` only while a caught card is waiting to be replaced.
    pub card: Option<Card>,
    pub named: Option<Named>,
    /// Cards a Change Rage turned up. The last one gave the new trump.
    pub turned_up: Vec<Card>,
    /// Trump once this card was down.
    pub trump_after: Option<Color>,
    /// Open to a challenge when it was played.
    pub suspicious: bool,
    /// Of the card that is here now. A replacement is always legal.
    pub legal: bool,
    pub challenged_by: Option<usize>,
    /// `None` until the challenged player answers.
    pub answer: Option<Answer>,
    /// The card that was here before a challenge took it back.
    pub returned: Option<ReturnedCard>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReturnedCard {
    pub card: Card,
    pub named: Option<Named>,
    /// False unless its player gave in with a legal card.
    pub legal: bool,
}

/// How a round ended for one player.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerResult {
    pub bid: usize,
    pub tricks: usize,
    pub bonus: usize,
    pub mad: usize,
    /// Points won or lost by challenges.
    pub challenge_points: i32,
    /// Everything together, challenges included.
    pub points: i32,
}
