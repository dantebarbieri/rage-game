use rand::Rng;
use serde::{Deserialize, Serialize};

use crate::card::{Card, Color, NUM_COLORS, NUM_FACES};
use crate::history::ReturnedCard;
use crate::rules::{PlayChoice, Rules};
use crate::trick::Named;

/// A card on the table as one viewer may see it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublicPlay {
    pub player: usize,
    /// `None` only while a caught card is waiting to be replaced.
    pub card: Option<Card>,
    pub named: Option<Named>,
    /// Cards a Change Rage turned up. The last one gave the new trump.
    pub turned_up: Vec<Card>,
    pub trump_after: Option<Color>,
    /// It left the led color, so it was open to a challenge.
    pub suspicious: bool,
    /// Whether the play was legal, if this viewer may know: it was not
    /// suspicious, a challenge settled it, or the viewer made it.
    pub legal: Option<bool>,
    pub challenged_by: Option<usize>,
    /// The illegal card that was here before.
    pub returned: Option<ReturnedCard>,
}

impl PublicPlay {
    pub fn color_in_play(&self) -> Option<Color> {
        self.card
            .and_then(|card| card.color_in_play(self.named.map(|n| n.color)))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublicTrick {
    pub leader: usize,
    pub plays: Vec<PublicPlay>,
    pub led: Option<Color>,
    /// Trump when the trick was taken.
    pub trump: Option<Color>,
    pub winner: usize,
}

/// What the whole table has seen of a player's honesty in this game.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reputation {
    pub suspicious_plays: u32,
    /// Times a suspicious play turned out to be illegal, either in a challenge
    /// or because the player later showed a card they should have followed with.
    pub proven_lies: u32,
}

/// Everything one player may legally know when deciding, and nothing else.
///
/// Built by the engine with other players' hands and the stock left out, so a
/// strategy cannot peek even by accident.
#[derive(Debug, Clone, Serialize)]
pub struct StrategyView<'a> {
    pub player: usize,
    pub num_players: usize,
    pub dealer: usize,
    pub round: usize,
    pub num_rounds: usize,
    /// Tricks in this round.
    pub hand_size: usize,
    #[serde(skip)]
    pub rules: Rules,
    pub hand: &'a [Card],
    /// Bids so far. `None` for players still to bid.
    pub bids: &'a [Option<usize>],
    pub tricks_won: &'a [usize],
    pub bonus_won: &'a [usize],
    pub mad_won: &'a [usize],
    pub trump: Option<Color>,
    pub led: Option<Color>,
    /// Who leads or led the current trick.
    pub leader: usize,
    pub trick: &'a [PublicPlay],
    /// Finished tricks of this round.
    pub tricks: &'a [PublicTrick],
    /// Ways to play now, illegal ones included if the settings allow them.
    /// Empty unless this player is about to play.
    pub choices: &'a [PlayChoice],
    /// Set when this player was caught and must replace the card in this place
    /// of the trick.
    pub replacing: Option<usize>,
    /// Face-up cards from the stock, the last one on top.
    pub turned_up: &'a [Card],
    /// Cards back on top of the stock that everyone has seen, next first.
    pub stock_known: &'a [Card],
    /// Cards turned up earlier and put under the stock.
    pub buried: &'a [Card],
    pub stock_count: usize,
    pub hand_sizes: &'a [usize],
    /// Cards each player is known to hold: caught, taken back and not played.
    pub known_cards: &'a [Vec<Card>],
    pub totals: &'a [i32],
    pub reputations: &'a [Reputation],
}

impl StrategyView<'_> {
    pub fn bid(&self) -> usize {
        self.bids[self.player].unwrap_or(0)
    }

    /// Tricks not yet taken, the current one included.
    pub fn tricks_left(&self) -> usize {
        self.hand_size - self.tricks.len()
    }

    pub fn legal_choices(&self) -> impl Iterator<Item = PlayChoice> + '_ {
        self.choices.iter().copied().filter(|c| c.legal)
    }

    /// Copies of each face this player cannot account for: in the stock or in
    /// another hand. Indexed by [`Card::index`].
    pub fn unseen(&self) -> [u8; NUM_FACES] {
        let mut counts = [0u8; NUM_FACES];
        for (index, count) in counts.iter_mut().enumerate() {
            *count = Card::from_index(index).copies();
        }
        let played = self
            .tricks
            .iter()
            .flat_map(|t| &t.plays)
            .chain(self.trick)
            .filter_map(|p| p.card);
        let others = self
            .known_cards
            .iter()
            .enumerate()
            .filter(|&(p, _)| p != self.player)
            .flat_map(|(_, cards)| cards.iter().copied());
        for card in self
            .hand
            .iter()
            .chain(self.turned_up)
            .chain(self.stock_known)
            .chain(self.buried)
            .copied()
            .chain(played)
            .chain(others)
        {
            counts[card.index()] -= 1;
        }
        counts
    }

    /// How sure it is that each player holds no number card of a color, from
    /// the plays that did not follow it.
    pub fn voids(&self) -> Vec<[Void; NUM_COLORS]> {
        let mut voids = vec![[Void::Unknown; NUM_COLORS]; self.num_players];
        let finished = self.tricks.iter().map(|t| &t.plays[..]);
        for plays in finished.chain([self.trick]) {
            let mut led = None;
            for play in plays {
                let Some(card) = play.card else { continue };
                let voids = &mut voids[play.player];
                // A card shown later proves an earlier claim false.
                if let Some(color) = card.color() {
                    voids[color as usize] = Void::Unknown;
                }
                if let Some(color) = led
                    && self
                        .rules
                        .leaves_color(card, play.named.map(|n| n.color), led)
                {
                    let void = &mut voids[color as usize];
                    *void = (*void).max(match play.legal {
                        Some(true) => Void::Certain,
                        Some(false) => Void::Unknown,
                        None => Void::Claimed,
                    });
                }
                led = led.or(play.color_in_play());
            }
        }
        voids
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Void {
    Unknown,
    /// A suspicious play that nobody has tested.
    Claimed,
    Certain,
}

/// A computer player. Strategies hold no state between decisions: anything
/// they remember is in the view, so games resume and replay exactly.
pub trait Strategy: Send + Sync {
    fn name(&self) -> &'static str;

    fn describe(&self) -> StrategyDescription;

    /// Whether this strategy may be offered with these settings. The engine
    /// refuses a strategy that does not support the settings in play.
    fn supports(&self, _rules: &Rules) -> bool {
        true
    }

    /// Choose from 0 to `view.hand_size`.
    fn choose_bid(&self, view: &StrategyView, rng: &mut dyn Rng) -> usize;

    /// Choose one of `view.choices`. When `view.replacing` is set, only legal
    /// ones are offered.
    fn choose_play(&self, view: &StrategyView, rng: &mut dyn Rng) -> PlayChoice;

    /// Whether to challenge the suspicious play in this place of the trick.
    /// Asked right after the play, and again before the trick is taken away.
    fn choose_challenge(&self, _view: &StrategyView, _place: usize, _rng: &mut dyn Rng) -> bool {
        false
    }
}

/// Plain-language account of how a strategy plays, shown in the app.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StrategyDescription {
    pub name: String,
    pub summary: String,
    pub complexity: Complexity,
    pub bidding: String,
    pub playing: String,
    /// What it does when illegal plays are possible.
    pub honesty: String,
    pub strengths: Vec<String>,
    pub weaknesses: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Complexity {
    Trivial,
    Low,
    Medium,
    High,
}
