//! What the bots share: chances of winning with a card, a way to weigh a play
//! against a bid, and reading suspicious plays.
//!
//! Only plain arithmetic is used, because `exp` and friends may differ between
//! the server and the browser.

use crate::card::{ActionCard, Card, Color, Kind, NUM_COLORS, NUM_NUMBER_CARDS};
use crate::rules::{Answer, End, Name, PlayChoice, Rules};
use crate::strategy::{PublicPlay, Reputation, StrategyView, Void};
use crate::trick::TrickState;

/// A set of cards, one bit for each of the 112 in the pack. Bits 0 to 95 are the
/// number cards by index, then come the copies of each action card.
pub type Cards = u128;

/// First bit of each action card, in the order of [`ActionCard::ALL`].
const ACTION_BITS: [u8; 6] = [96, 98, 102, 106, 109, 112];
pub const WILDS: Cards = 0b11 << 96;
pub const ACTIONS: Cards = 0xffff << 96;

pub fn bit(id: u8) -> Cards {
    1 << id
}

pub fn card_of(id: u8) -> Card {
    if usize::from(id) < NUM_NUMBER_CARDS {
        return Card::from_index(id.into());
    }
    let action = ACTION_BITS[1..].iter().position(|&end| id < end);
    Card::action(ActionCard::ALL[action.expect("a card of the pack")])
}

/// Add a card, taking the next free copy of an action card.
pub fn insert(cards: &mut Cards, card: Card) {
    let mut id = match card.kind() {
        Kind::Number { .. } => card.index() as u8,
        Kind::Action(action) => ACTION_BITS[action as usize],
    };
    while *cards & bit(id) != 0 {
        id += 1;
    }
    debug_assert_eq!(card_of(id), card);
    *cards |= bit(id);
}

/// A copy of this card in the set. The card must be there.
pub fn id_in(cards: Cards, card: Card) -> u8 {
    ids(cards)
        .find(|&id| card_of(id) == card)
        .expect("the card is in the set")
}

pub fn ids(mut cards: Cards) -> impl Iterator<Item = u8> {
    std::iter::from_fn(move || {
        (cards != 0).then(|| {
            let id = cards.trailing_zeros() as u8;
            cards &= cards - 1;
            id
        })
    })
}

/// The number cards of one color, as bits 0 to 15.
pub fn lane(cards: Cards, color: Color) -> u16 {
    (cards >> (16 * color as usize)) as u16
}

pub fn color_of(id: u8) -> Option<Color> {
    Color::ALL.get(usize::from(id) / 16).copied()
}

#[derive(Debug, Clone, Copy)]
struct Chance {
    /// One later player does not beat the card in a trick where it leads.
    holds: f32,
    /// The card wins a trick at some point.
    wins: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Class {
    /// Not trump, in a round with a trump.
    Plain,
    Trump,
    /// There is no trump.
    Free,
}

/// Between hitting and missing a bid.
const POINTS: f32 = 15.0;

const MAX_HAND: usize = 10;

/// Rough chances for a number card, by hand size and by how many higher cards of
/// its color are unaccounted for.
#[derive(Debug, Clone)]
pub struct Odds {
    chances: [[[Chance; 17]; 3]; MAX_HAND + 1],
    others: usize,
    /// The chance that a color is led in one of so many tricks.
    led: [f32; MAX_HAND + 1],
}

fn power(base: f32, times: usize) -> f32 {
    (0..times).fold(1.0, |product, _| product * base)
}

impl Odds {
    /// `stock` counts the cards nobody holds and this player has not seen.
    pub fn new(players: usize, stock: usize) -> Odds {
        let mut chances = [[[Chance {
            holds: 1.0,
            wins: 0.0,
        }; 17]; 3]; MAX_HAND + 1];
        let others = players - 1;
        let led = std::array::from_fn(|tricks| 1.0 - power(1.0 - 1.0 / players as f32, tricks));
        for (size, by_class) in chances.iter_mut().enumerate().skip(1) {
            let pool = (stock + others * size) as f32;
            let held = size as f32 / pool;
            let color = (pool / 7.0) as usize;
            let void = power(1.0 - held, color);
            let ruffed = 0.5 * void * (1.0 - void);
            for class in [Class::Plain, Class::Trump, Class::Free] {
                for (higher, chance) in by_class[class as usize].iter_mut().enumerate() {
                    let beaten = 0.86 * (1.0 - power(1.0 - held, higher));
                    let holds = match class {
                        Class::Plain => (1.0 - beaten) * (1.0 - ruffed),
                        Class::Trump => 1.0 - 0.7 * beaten,
                        Class::Free => 1.0 - beaten,
                    };
                    let wins = power(holds, others);
                    *chance = Chance {
                        holds,
                        wins: if class == Class::Trump {
                            wins
                        } else {
                            wins * led[size]
                        },
                    };
                }
            }
        }
        Odds {
            chances,
            others,
            led,
        }
    }

    fn chance(&self, size: usize, class: Class, higher: u32) -> Chance {
        self.chances[size][class as usize][higher as usize]
    }

    /// Expected tricks from the number cards of a hand, and the variance.
    pub fn hand(&self, hand: Cards, seen: Cards, trump: Option<Color>) -> (f32, f32) {
        let size = hand.count_ones() as usize;
        let (mut sum, mut variance) = (0.0, 0.0);
        for color in Color::ALL {
            let mut mine = lane(hand, color);
            let unseen = u32::from(!lane(seen, color));
            let class = class(color, trump);
            while mine != 0 {
                let value = mine.trailing_zeros();
                mine &= mine - 1;
                let higher = (unseen >> (value + 1)).count_ones();
                let wins = self.chance(size, class, higher).wins;
                sum += wins;
                variance += wins * (1.0 - wins);
            }
        }
        (sum, variance)
    }

    /// Expected tricks from a whole hand before the first card.
    ///
    /// A card that is not trump needs its color led. Whoever starts leads their
    /// best one for sure, and the others have one trick fewer for it to happen.
    pub fn estimate(&self, hand: Cards, trump: Option<Color>, starts: bool) -> f32 {
        let size = hand.count_ones() as usize;
        let (mut trumps, mut plain, mut best) = (0.0, 0.0, 0.0f32);
        for color in Color::ALL {
            let mut mine = lane(hand, color);
            let unseen = !mine;
            let class = class(color, trump);
            while mine != 0 {
                let value = mine.trailing_zeros();
                mine &= mine - 1;
                let higher = (u32::from(unseen) >> (value + 1)).count_ones();
                let wins = power(self.chance(size, class, higher).holds, self.others);
                if class == Class::Trump {
                    trumps += wins;
                } else {
                    plain += wins;
                    best = best.max(wins);
                }
            }
        }
        let led = self.led[size - 1];
        let first = if starts { (1.0 - led) * best } else { 0.0 };
        trumps + led * plain + first + 0.8 * (hand & WILDS).count_ones() as f32
    }
}

fn class(color: Color, trump: Option<Color>) -> Class {
    match trump {
        None => Class::Free,
        Some(trump) if trump == color => Class::Trump,
        Some(_) => Class::Plain,
    }
}

/// A card and what is said with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Move {
    pub id: u8,
    pub named: Option<Name>,
}

/// One player's side of a trick in progress.
#[derive(Debug, Clone, Copy)]
pub struct Seat<'a> {
    pub odds: &'a Odds,
    pub hand: Cards,
    /// Every card this player can account for, their own included.
    pub seen: Cards,
    pub trick: TrickState,
    /// Players still to play after this one.
    pub later: usize,
    /// An action card played now wins if nothing but action cards follows.
    pub first_card_wins: bool,
    pub bid: i32,
    pub won: i32,
}

/// What a play leads to, roughly.
#[derive(Debug, Clone, Copy)]
pub struct Outlook {
    /// Chance to win this trick.
    pub wins: f32,
    /// Lower is better. One unit is what an exact bid is worth.
    pub loss: f32,
}

impl Seat<'_> {
    /// Hitting the bid is out of reach.
    pub fn missed(&self) -> bool {
        let need = self.bid - self.won;
        need < 0 || need > self.hand.count_ones() as i32
    }

    fn wins(&self, color: Color, number: i8) -> f32 {
        if !self.trick.beats(color, number) {
            return 0.0;
        }
        let size = self.hand.count_ones() as usize;
        let unseen = u32::from(!lane(self.seen, color));
        let higher = match number {
            ..0 => unseen.count_ones(),
            0..=15 => (unseen >> (number + 1)).count_ones(),
            _ => 0,
        };
        let class = class(color, self.trick.trump);
        power(self.odds.chance(size, class, higher).holds, self.later)
    }

    /// Tricks to expect from the rest of the hand under a trump.
    fn rest(&self, rest: Cards, trump: Option<Color>, need: f32) -> (f32, f32) {
        let (mut sum, mut variance) = self.odds.hand(rest, self.seen, trump);
        // A Wild wins or loses as its player likes.
        for _ in 0..(rest & WILDS).count_ones() {
            if need - sum > 0.5 {
                sum += 0.85;
                variance += 0.1;
            } else {
                sum += 0.05;
                variance += 0.05;
            }
        }
        (sum, variance)
    }

    /// The chance to end on exactly the bid, if the cards were independent.
    fn exact(&self, rest: Cards, trump: Option<Color>, wins: f32) -> f32 {
        let need = (self.bid - self.won) as usize;
        let size = rest.count_ones() as usize;
        // Chances of 0 to `need` tricks from the cards so far.
        let mut chances = [0.0; MAX_HAND + 2];
        chances[0] = 1.0;
        for color in Color::ALL {
            let mut mine = lane(rest, color);
            let unseen = u32::from(!lane(self.seen, color));
            let class = class(color, trump);
            while mine != 0 {
                let value = mine.trailing_zeros();
                mine &= mine - 1;
                let higher = (unseen >> (value + 1)).count_ones();
                let wins = self.odds.chance(size, class, higher).wins;
                for tricks in (1..=need).rev() {
                    chances[tricks] = chances[tricks] * (1.0 - wins) + chances[tricks - 1] * wins;
                }
                chances[0] *= 1.0 - wins;
            }
        }
        for _ in 0..(rest & WILDS).count_ones() {
            for tricks in (1..=need).rev() {
                chances[tricks] = chances[tricks].max(0.9 * chances[tricks - 1]);
            }
        }
        let before = if need > 0 { chances[need - 1] } else { 0.0 };
        wins * before + (1.0 - wins) * chances[need]
    }

    pub fn outlook(&self, play: Move) -> Outlook {
        let card = card_of(play.id);
        let rest = self.hand & !bit(play.id);
        let trump = self.trick.trump;
        let mut side = f32::from(self.trick.bonus) - f32::from(self.trick.mad);
        let mut gift = 0.0;
        let wins = match (card.kind(), play.named) {
            (Kind::Number { color, value }, _) => self.wins(color, value as i8),
            (Kind::Action(ActionCard::Wild), Some(name)) => {
                let end = name.end.unwrap_or(End::High);
                self.wins(name.color, self.trick.wild_number(name.color, end))
            }
            (Kind::Action(action), _) => {
                match action {
                    ActionCard::Bonus => gift = 1.0,
                    ActionCard::Mad => gift = -1.0,
                    _ => {}
                }
                // Only a trick of nothing but action cards goes to the first one.
                if self.first_card_wins { 0.03 } else { 0.0 }
            }
        };
        side += gift;
        let need = (self.bid - self.won) as f32 - wins;
        let missed = self.missed();
        let judge = |trump| {
            let (sum, variance) = self.rest(rest, trump, need);
            if missed {
                // Every trick still counts one.
                return -(wins + sum) / POINTS;
            }
            // An exact hit is what counts, but the cards are not independent: a
            // player can steer. Being near the bid with few doubtful cards leaves
            // the most room for it. The weights come from a search.
            let gap = need - sum;
            0.15 * gap * gap + 0.38 * variance + 0.12 * wins * (1.0 - wins)
                - 0.015 * wins
                - self.exact(rest, trump, wins)
        };
        let future = match card {
            Card::OUT => judge(None),
            Card::CHANGE => match play.named {
                Some(name) => judge(Some(name.color)),
                None => {
                    Color::ALL.into_iter().map(|c| judge(Some(c))).sum::<f32>() / NUM_COLORS as f32
                }
            },
            _ => judge(trump),
        };
        let weight = Rules::ACTION_POINTS as f32 / POINTS;
        Outlook {
            wins,
            loss: future - weight * wins * side + 0.1 * (1.0 - wins) * gift,
        }
    }
}

/// What a view says, in the form the odds need.
pub struct Reading {
    pub hand: Cards,
    /// Everything this player can account for.
    pub seen: Cards,
    /// What everyone can account for.
    pub public: Cards,
    pub trick: TrickState,
    pub later: usize,
    /// Cards that are in nobody's hand and that this player has not seen.
    pub stock: usize,
}

impl Reading {
    pub fn new(view: &StrategyView) -> Reading {
        let mut public = 0;
        let mut trick = TrickState::new(view.trump);
        for play in view.trick {
            if let Some(card) = play.card {
                trick.play(play.player, card, play.named, play.trump_after);
            }
        }
        trick.trump = view.trump;
        let played = view
            .tricks
            .iter()
            .flat_map(|t| &t.plays)
            .chain(view.trick)
            .filter_map(|p| p.card);
        let on_show = view.turned_up.iter().chain(view.stock_known);
        for card in on_show.chain(view.buried).copied().chain(played) {
            insert(&mut public, card);
        }
        let mut hand = 0;
        let mut seen = public;
        for &card in view.hand {
            // The same copy in both sets.
            let before = seen;
            insert(&mut seen, card);
            hand |= seen & !before;
        }
        let gap = usize::from(view.replacing.is_none());
        Reading {
            hand,
            seen,
            public,
            trick,
            later: (view.num_players - view.trick.len()).saturating_sub(gap),
            stock: view.stock_count - view.stock_known.len() - view.buried.len(),
        }
    }

    /// Expected tricks from the hand, for a bid.
    pub fn estimate(&self, view: &StrategyView) -> f32 {
        self.odds(view)
            .estimate(self.hand, view.trump, view.starter() == view.player)
    }

    pub fn odds(&self, view: &StrategyView) -> Odds {
        Odds::new(view.num_players, self.stock)
    }

    pub fn seat<'a>(&self, view: &StrategyView, odds: &'a Odds) -> Seat<'a> {
        Seat {
            odds,
            hand: self.hand,
            seen: self.seen,
            trick: self.trick,
            later: self.later,
            first_card_wins: view.trick.is_empty() && !view.rules.discards_action_tricks(),
            bid: view.bid() as i32,
            won: view.tricks_won[view.player] as i32,
        }
    }

    pub fn as_move(&self, choice: PlayChoice) -> Move {
        Move {
            id: id_in(self.hand, choice.card),
            named: choice.named,
        }
    }
}

/// The choice with the lowest cost, the first one on a tie.
pub fn cheapest(choices: &[PlayChoice], cost: impl Fn(PlayChoice) -> f32) -> PlayChoice {
    let mut best = (f32::INFINITY, choices[0]);
    for &choice in choices {
        let cost = cost(choice);
        if cost < best.0 {
            best = (cost, choice);
        }
    }
    best.1
}

/// Bids do better a little low: a strong card is easier to lose with than a weak
/// one is to win with.
pub fn round_bid(expected: f32, hand_size: usize) -> usize {
    (((expected - 0.27).max(0.0) + 0.5) as usize).min(hand_size)
}

/// The chance that `cards` drawn from `pool` include none of `wanted`.
fn chance_of_none(pool: usize, wanted: usize, cards: usize) -> f32 {
    (0..cards.min(pool)).fold(1.0, |chance, i| {
        chance * pool.saturating_sub(wanted + i) as f32 / (pool - i) as f32
    })
}

/// How likely it is that a player who breaks the rules `lies` of the times they
/// could did so here, if honest players would be void with chance `void`.
fn doubt(void: f32, lies: f32) -> f32 {
    let lied = (1.0 - void) * lies;
    lied / (void + lied).max(1e-6)
}

/// How often to expect a lie from someone with this record when they could
/// follow. Giving in says something against them without proving it.
fn dishonesty(seen: Reputation, stranger: f32) -> f32 {
    let lies = seen.proven_lies as f32 + 0.6 * seen.gave_in as f32;
    (lies + TRUST * stranger) / (lies + seen.followed as f32 + TRUST)
}

/// How many plays it takes to know a player better than the table.
const TRUST: f32 = 8.0;

/// The chance of a lie at which a challenge breaks even, when each point of
/// `rivalry` counts what an average opponent loses. `insight` is what seeing the
/// hand is worth.
pub fn break_even(view: &StrategyView, rivalry: f32, insight: f32) -> f32 {
    let others = rivalry / (view.num_players - 1) as f32;
    let right = view.rules.settle(Answer::Shown, false);
    let wrong = view.rules.settle(Answer::Shown, true);
    let gain = right.challenger as f32 - others * right.player as f32 + insight;
    let loss = others * wrong.player as f32 - wrong.challenger as f32 - insight;
    loss.max(0.0) / (gain + loss.max(0.0))
}

/// How likely the suspicious play in this place is to be illegal, going by the
/// cards this player has seen. `lies` is how often to expect a lie from someone
/// nothing is known about; it adapts to what each player has been caught at.
pub fn lie_chance(view: &StrategyView, place: usize, lies: f32) -> f32 {
    let play = &view.trick[place];
    let Some(led) = view.led else { return 0.0 };
    let held = view.cards_of(play.player);
    if held.iter().any(|c| c.color() == Some(led)) {
        return 1.0;
    }
    if view.seen_hands[play.player].is_some() {
        return 0.0;
    }
    // This very play is a claim as well, so look only at what came before.
    let before = StrategyView {
        trick: &[],
        ..view.clone()
    };
    if before.voids()[play.player][led as usize] == Void::Certain {
        return 0.0;
    }
    let reading = Reading::new(view);
    let known: usize = view.known_cards[play.player].len();
    let pool = view.unseen().iter().map(|&n| usize::from(n)).sum();
    let wanted = lane(!reading.seen, led).count_ones() as usize;
    let void = chance_of_none(pool, wanted, view.hand_sizes[play.player] - known);
    let seen = view.reputations[play.player];
    doubt(void, dishonesty(seen, lies))
}

/// How likely an illegal play by this player would look to everyone else.
pub fn looks_like_a_lie(view: &StrategyView, reading: &Reading, lies: f32) -> f32 {
    let Some(led) = view.led else { return 0.0 };
    let shown = |p: &PublicPlay| p.player == view.player && p.answer == Some(Answer::Shown);
    if view.tricks.iter().flat_map(|t| &t.plays).any(shown)
        || view.known_cards[view.player]
            .iter()
            .any(|c| c.color() == Some(led))
    {
        return 1.0;
    }
    let pool = (!reading.public & (Cards::MAX >> 16)).count_ones() as usize;
    let wanted = lane(!reading.public, led).count_ones() as usize;
    let void = chance_of_none(pool, wanted, view.hand.len());
    let seen = view.reputations[view.player];
    doubt(void, dishonesty(seen, lies))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::{DECK_SIZE, standard_deck};

    #[test]
    fn card_sets_hold_the_whole_pack() {
        let mut cards = 0;
        for card in standard_deck() {
            insert(&mut cards, card);
        }
        assert_eq!(cards, Cards::MAX >> 16);
        let mut back: Vec<Card> = ids(cards).map(card_of).collect();
        assert_eq!(back.len(), DECK_SIZE);
        back.sort();
        let mut deck = standard_deck();
        deck.sort();
        assert_eq!(back, deck);
        assert_eq!(id_in(cards & !bit(98), Card::CHANGE), 99);
    }

    #[test]
    fn higher_cards_have_better_odds() {
        for players in 2..=8 {
            let odds = Odds::new(players, 111 - players * 5);
            let expected = |card: Card, trump, starts| {
                let mut hand = 0;
                insert(&mut hand, card);
                insert(&mut hand, Card::MAD);
                odds.estimate(hand, trump, starts)
            };
            for (value, starts) in (1..=15).flat_map(|v| [(v, false), (v, true)]) {
                let card = |v| Card::number(v, Color::Red);
                let expected = |v, trump| expected(card(v), trump, starts);
                for trump in [None, Some(Color::Red), Some(Color::Blue)] {
                    assert!(expected(value, trump) >= expected(value - 1, trump));
                }
                assert!(expected(value, Some(Color::Red)) > expected(value, Some(Color::Blue)));
            }
        }
    }

    #[test]
    fn starting_helps_every_card_but_trump() {
        for players in 2..=8 {
            for size in 1..=MAX_HAND {
                let odds = Odds::new(players, 111 - players * size);
                let mut hand = ids(ACTIONS & !WILDS)
                    .take(size - 1)
                    .fold(0, |hand, id| hand | bit(id));
                insert(&mut hand, Card::number(15, Color::Red));
                for trump in [None, Some(Color::Blue)] {
                    let gain = odds.estimate(hand, trump, true) - odds.estimate(hand, trump, false);
                    assert!(gain > 0.0);
                }
                let red = Some(Color::Red);
                assert_eq!(
                    odds.estimate(hand, red, true),
                    odds.estimate(hand, red, false)
                );
            }
            // With one card each, only the first card decides what color counts.
            let odds = Odds::new(players, 111 - players);
            let mut hand = 0;
            insert(&mut hand, Card::number(15, Color::Red));
            assert_eq!(odds.estimate(hand, Some(Color::Blue), false), 0.0);
        }
    }

    #[test]
    fn small_hands_are_often_void() {
        assert_eq!(chance_of_none(10, 0, 5), 1.0);
        assert_eq!(chance_of_none(4, 2, 3), 0.0);
        assert!((chance_of_none(4, 1, 2) - 0.5).abs() < 1e-6);
        assert!(doubt(0.1, 0.2) > doubt(0.5, 0.2));
        assert_eq!(doubt(1.0, 0.2), 0.0);
    }
}
