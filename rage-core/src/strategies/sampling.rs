//! Guesses at the hidden cards, and quick games played on them.

use rand::Rng;

use super::common::{
    ACTIONS, Cards, Move, Odds, Reading, Seat, WILDS, bit, card_of, color_of, id_in, ids, insert,
    lane, round_bid,
};
use crate::card::{Card, Color, NUM_COLORS};
use crate::rules::{End, Name, Rules};
use crate::strategy::{StrategyView, Void};
use crate::trick::TrickState;

pub const MAX_PLAYERS: usize = Rules::MAX_PLAYERS;

/// A small generator for the many draws of a simulation.
struct Quick(u64);

impl Quick {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, limit: usize) -> usize {
        (((self.next() >> 32) * limit as u64) >> 32) as usize
    }

    fn unit(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 24) as f32
    }
}

const STOCK: usize = MAX_PLAYERS;

/// Deals the unseen cards again and again so that they agree with what the table
/// has shown: cards known to be somewhere, colors a player could not follow, and
/// roughly the hand each bid suggests.
///
/// A deal starts at random and changes by swaps, each kept as often as it makes
/// the public information more likely (the Metropolis method).
pub struct Dealer {
    quick: Quick,
    /// Unseen cards, and who holds each.
    cards: Vec<u8>,
    owners: Vec<usize>,
    fixed: [Cards; MAX_PLAYERS],
    /// Stock cards everyone has seen, next first.
    stock_known: Vec<u8>,
    voids: Vec<[Void; NUM_COLORS]>,
    /// What each card is worth in a bid, to most players and to whoever starts.
    worth: [[f32; 112]; 2],
    starter: usize,
    /// Expected tricks of each hand as it was dealt.
    expected: [f32; MAX_PLAYERS],
    bids: Vec<Option<usize>>,
    me: usize,
}

/// One full layout of the hidden cards.
pub struct World {
    pub hands: [Cards; MAX_PLAYERS],
    /// Next card first.
    pub stock: Vec<u8>,
    /// What each hand was worth when it was dealt.
    pub expected: [f32; MAX_PLAYERS],
}

impl Dealer {
    pub fn new(view: &StrategyView, reading: &Reading, rng: &mut dyn Rng) -> Dealer {
        let quick = Quick(rng.next_u64() | 1);
        let start = Odds::new(
            view.num_players,
            112 - 1 - view.num_players * view.hand_size,
        );
        let trump = first_trump(view);
        let starter = view.starter();
        let mut worth = [[0.0; 112]; 2];
        for id in 0..112 {
            // Weigh the card as part of a full hand.
            let id = id as u8;
            let mut hand = bit(id);
            let fillers = ids(ACTIONS & !WILDS & !bit(id)).take(view.hand_size - 1);
            fillers.for_each(|filler| hand |= bit(filler));
            let plain = start.estimate(hand, trump, false);
            // Only the best card gains from being led, which is one of many.
            let gain = start.estimate(hand, trump, true) - plain;
            worth[0][usize::from(id)] = plain;
            worth[1][usize::from(id)] = plain + gain * 2.0 / (view.hand_size + 1) as f32;
        }
        let mut seen = reading.seen;
        let mut fixed = [0; MAX_PLAYERS];
        let mut expected = [0.0; MAX_PLAYERS];
        for (player, fixed) in fixed.iter_mut().enumerate().take(view.num_players) {
            if player != view.player {
                for &card in view.cards_of(player) {
                    let before = seen;
                    insert(&mut seen, card);
                    *fixed |= seen & !before;
                }
            }
        }
        fixed[view.player] = reading.hand;
        for play in view.tricks.iter().flat_map(|t| &t.plays).chain(view.trick) {
            if let Some(card) = play.card {
                let worth = &worth[usize::from(play.player == starter)];
                expected[play.player] += worth[usize::from(id_in(Cards::MAX, card))];
            }
        }
        for (player, &cards) in fixed.iter().enumerate() {
            let worth = &worth[usize::from(player == starter)];
            expected[player] += ids(cards).map(|id| worth[usize::from(id)]).sum::<f32>();
        }
        let mut dealer = Dealer {
            quick,
            cards: ids(!seen & (Cards::MAX >> 16)).collect(),
            owners: Vec::new(),
            fixed,
            stock_known: view
                .stock_known
                .iter()
                .map(|&card| id_in(reading.public, card))
                .collect(),
            voids: view.voids(),
            worth,
            starter,
            expected,
            bids: view.bids.to_vec(),
            me: view.player,
        };
        for (player, &size) in view.hand_sizes.iter().enumerate() {
            let hidden = size - fixed[player].count_ones() as usize;
            dealer.owners.extend(std::iter::repeat_n(player, hidden));
        }
        dealer.owners.resize(dealer.cards.len(), STOCK);
        for at in (1..dealer.cards.len()).rev() {
            let other = dealer.quick.below(at + 1);
            dealer.cards.swap(at, other);
        }
        for at in 0..dealer.cards.len() {
            let (card, owner) = (dealer.cards[at], dealer.owners[at]);
            if owner != STOCK {
                dealer.expected[owner] += dealer.worth(card, owner);
            }
        }
        dealer.mix(30 * view.num_players);
        dealer
    }

    fn worth(&self, card: u8, owner: usize) -> f32 {
        self.worth[usize::from(owner == self.starter)][usize::from(card)]
    }

    fn void_cost(&self, card: u8, owner: usize) -> f32 {
        match color_of(card) {
            Some(color) if owner != STOCK => match self.voids[owner][color as usize] {
                Void::Unknown => 0.0,
                Void::Claimed => 1.5,
                Void::Certain => 12.0,
            },
            _ => 0.0,
        }
    }

    fn bid_cost(&self, owner: usize, expected: f32) -> f32 {
        if owner == STOCK || owner == self.me {
            return 0.0;
        }
        match self.bids[owner] {
            Some(bid) => {
                let gap = expected - bid as f32;
                0.4 * gap * gap
            }
            None => 0.0,
        }
    }

    fn mix(&mut self, swaps: usize) {
        let hidden = self.owners.iter().filter(|&&o| o != STOCK).count();
        if hidden == 0 {
            return;
        }
        for _ in 0..swaps {
            let a = self.quick.below(hidden);
            let b = self.quick.below(self.cards.len());
            let (from, to) = (self.owners[a], self.owners[b]);
            if from == to {
                continue;
            }
            let (x, y) = (self.cards[a], self.cards[b]);
            let gain = self.worth(y, from) - self.worth(x, from);
            let loss = self.worth(y, to) - self.worth(x, to);
            let expected = |owner: usize| self.expected.get(owner).copied().unwrap_or(0.0);
            let change = self.void_cost(y, from) + self.void_cost(x, to)
                - self.void_cost(x, from)
                - self.void_cost(y, to)
                + self.bid_cost(from, expected(from) + gain)
                - self.bid_cost(from, expected(from))
                + self.bid_cost(to, expected(to) - loss)
                - self.bid_cost(to, expected(to));
            if change > 0.0 && self.quick.unit() * exp(change) > 1.0 {
                continue;
            }
            self.cards.swap(a, b);
            self.expected[from] += gain;
            if to != STOCK {
                self.expected[to] -= loss;
            }
        }
    }

    pub fn deal(&mut self) -> World {
        self.mix(6 * self.bids.len());
        let mut hands = self.fixed;
        let mut stock = self.stock_known.clone();
        for (&card, &owner) in self.cards.iter().zip(&self.owners) {
            if owner == STOCK {
                stock.push(card);
            } else {
                hands[owner] |= bit(card);
            }
        }
        // Swaps move stock cards rarely, so start at a new place each time.
        let known = self.stock_known.len();
        if stock.len() > known + 1 {
            let turn = self.quick.below(stock.len() - known);
            stock[known..].rotate_left(turn);
        }
        World {
            hands,
            stock,
            expected: self.expected,
        }
    }
}

/// e to the power of `x`, near enough and the same on every machine.
fn exp(x: f32) -> f32 {
    let mut value = 1.0 + x.min(20.0) / 64.0;
    for _ in 0..6 {
        value *= value;
    }
    value
}

/// Trump when the bids were made, or the oldest one still known.
fn first_trump(view: &StrategyView) -> Option<Color> {
    let first = view.tricks.first().map_or(view.trick, |t| &t.plays[..]);
    match first.first() {
        Some(play) if ![Some(Card::CHANGE), Some(Card::OUT)].contains(&play.card) => {
            play.trump_after
        }
        _ => view.trump,
    }
}

/// A round being played out with every hand open, by a plain way of playing.
#[derive(Clone)]
pub struct Playout<'a> {
    pub odds: &'a Odds,
    pub rules: Rules,
    pub players: usize,
    pub hands: [Cards; MAX_PLAYERS],
    pub public: Cards,
    pub bids: [i32; MAX_PLAYERS],
    pub won: [i32; MAX_PLAYERS],
    pub bonus: [i32; MAX_PLAYERS],
    pub trick: TrickState,
    /// Cards on the table, or places filled in the trick.
    pub placed: usize,
    pub leader: usize,
    pub turn: usize,
    pub stock: &'a [u8],
}

impl<'a> Playout<'a> {
    pub fn new(
        view: &StrategyView,
        reading: &Reading,
        odds: &'a Odds,
        world: &'a World,
    ) -> Playout<'a> {
        let mut bids = [0; MAX_PLAYERS];
        let mut won = [0; MAX_PLAYERS];
        let mut bonus = [0; MAX_PLAYERS];
        for player in 0..view.num_players {
            bids[player] = match view.bids[player] {
                Some(bid) => bid as i32,
                None => round_bid(world.expected[player], view.hand_size) as i32,
            };
            won[player] = view.tricks_won[player] as i32;
            bonus[player] = view.bonus_won[player] as i32 - view.mad_won[player] as i32;
        }
        Playout {
            odds,
            rules: view.rules,
            players: view.num_players,
            hands: world.hands,
            public: reading.public,
            bids,
            won,
            bonus,
            trick: reading.trick,
            placed: view.num_players - 1 - reading.later,
            leader: view.leader,
            // While bids are made, nobody has led yet.
            turn: if view.choices.is_empty() {
                view.leader
            } else {
                view.player
            },
            stock: &world.stock,
        }
    }

    /// The table between two cards, or before the finished trick is taken away.
    pub fn between(
        view: &StrategyView,
        reading: &Reading,
        odds: &'a Odds,
        world: &'a World,
    ) -> Playout<'a> {
        let mut playout = Playout::new(view, reading, odds, world);
        playout.placed = view.trick.len();
        playout.turn = (view.leader + playout.placed) % playout.players;
        playout
    }

    /// Give the card in this place back to its player, who moves next.
    pub fn take_back(&mut self, view: &StrategyView, place: usize) {
        let mut trick = TrickState::new(None);
        let mut trump = view.trump;
        for (at, play) in view.trick.iter().enumerate() {
            let Some(card) = play.card else { continue };
            if at == place {
                let id = id_in(self.public, card);
                self.public &= !bit(id);
                self.hands[play.player] |= bit(id);
                self.turn = play.player;
                // Only right if no later card changed the trump again.
                if (card == Card::CHANGE || card == Card::OUT) && place > 0 {
                    trump = view.trick[place - 1].trump_after;
                }
            } else {
                trick.play(play.player, card, play.named, play.trump_after);
            }
        }
        trick.trump = trump;
        self.trick = trick;
        self.placed -= 1;
    }

    pub fn play(&mut self, play: Move) {
        let card = card_of(play.id);
        self.hands[self.turn] &= !bit(play.id);
        self.public |= bit(play.id);
        let mut trump = None;
        if card == Card::CHANGE {
            trump = play.named.map(|name| name.color);
            while trump.is_none() {
                let Some((&next, rest)) = self.stock.split_first() else {
                    break;
                };
                self.stock = rest;
                self.public |= bit(next);
                trump = color_of(next);
            }
        }
        let named = play.named.map(|name| self.trick.assign(name));
        self.trick.play(self.turn, card, named, trump);
        self.placed += 1;
        self.turn = (self.leader + self.placed) % self.players;
        if self.placed == self.players {
            self.finish_trick();
        }
    }

    pub fn finish_trick(&mut self) {
        let winner = self.rules.trick_winner(&self.trick);
        if let Some(winner) = winner {
            self.won[winner] += 1;
            self.bonus[winner] += i32::from(self.trick.bonus) - i32::from(self.trick.mad);
        }
        self.trick = TrickState::new(self.trick.trump);
        self.placed = 0;
        self.leader = winner.unwrap_or(self.leader);
        self.turn = self.leader;
    }

    pub fn quick_move(&self) -> Move {
        let hand = self.hands[self.turn];
        let seat = Seat {
            odds: self.odds,
            hand,
            seen: self.public | hand,
            trick: self.trick,
            later: self.players - 1 - self.placed,
            first_card_wins: self.placed == 0 && !self.rules.discards_action_tricks(),
            bid: self.bids[self.turn],
            won: self.won[self.turn],
        };
        let mut allowed = hand;
        let mut must_follow = false;
        if let Some(led) = self.trick.led {
            let following = Cards::from(lane(hand, led)) << (16 * led as usize);
            if following != 0 {
                must_follow = true;
                allowed = following | (hand & WILDS);
                if self.rules.always_allowed(Card::MAD) {
                    allowed |= hand & ACTIONS;
                }
            }
        }
        if allowed.is_power_of_two() && allowed & WILDS == 0 && allowed & ACTIONS == 0 {
            return Move {
                id: allowed.trailing_zeros() as u8,
                named: None,
            };
        }
        let mut best: Option<(f32, Move)> = None;
        let mut consider = |play: Move| {
            let loss = seat.outlook(play).loss;
            if best.is_none_or(|(least, _)| loss < least) {
                best = Some((loss, play));
            }
        };
        let mut last = None;
        for id in ids(allowed) {
            let card = card_of(id);
            if card.is_action() && last == Some(card) {
                continue;
            }
            last = Some(card);
            match card {
                Card::WILD => {
                    let color = match self.trick.led {
                        Some(led) if must_follow => led,
                        led => self.trick.trump.or(led).unwrap_or(Color::Red),
                    };
                    for named in [
                        Name::wild(color, End::High),
                        Name::wild(self.trick.led.unwrap_or(color), End::Low),
                    ] {
                        consider(Move {
                            id,
                            named: Some(named),
                        });
                    }
                }
                Card::CHANGE if self.rules.change_names_color() => {
                    for color in Color::ALL {
                        if Some(color) != self.trick.trump {
                            consider(Move {
                                id,
                                named: Some(Name::trump(color)),
                            });
                        }
                    }
                }
                _ => consider(Move { id, named: None }),
            }
        }
        best.expect("the hand has a legal card").1
    }

    pub fn finish(&mut self) {
        while self.placed > 0 || self.hands[self.turn] != 0 {
            let play = self.quick_move();
            self.play(play);
        }
    }

    pub fn points(&self, player: usize) -> i32 {
        let (bid, won) = (self.bids[player], self.won[player]);
        self.rules.round_points(bid as usize, won as usize, 0, 0)
            + Rules::ACTION_POINTS * self.bonus[player]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::{Game, Phase};
    use crate::rules::RuleOptions;
    use crate::seed::GameSeed;
    use crate::strategies::Steady;

    #[test]
    fn guesses_agree_with_everything_on_the_table() {
        let mut checked = 0;
        for players in [2, 4, 8] {
            for at in [0, 15, 31] {
                let options = RuleOptions::all()[at];
                let names = vec!["x".to_string(); players];
                let mut game = Game::new(options, names, 5).unwrap();
                while game.phase() != Phase::RoundOver {
                    let seat = game.waiting_for()[0];
                    game.with_strategy_view(seat, |view| {
                        let reading = Reading::new(view);
                        let mut rng = GameSeed::Number(1).decision(0, 0);
                        let odds = reading.odds(view);
                        let mut dealer = Dealer::new(view, &reading, &mut rng);
                        for _ in 0..5 {
                            let world = dealer.deal();
                            check(view, &reading, &world);
                            let mut playout = Playout::new(view, &reading, &odds, &world);
                            if view.replacing.is_none() && view.trick.len() < view.num_players {
                                playout.finish();
                                let won: i32 = playout.won.iter().sum();
                                if view.rules.discards_action_tricks() {
                                    assert!(won as usize <= view.hand_size);
                                } else {
                                    assert_eq!(won as usize, view.hand_size);
                                }
                            }
                            checked += 1;
                        }
                    });
                    let action = game.next_bot_action(|_| Some(&Steady)).unwrap();
                    game.apply(action.unwrap()).unwrap();
                }
            }
        }
        assert!(checked > 1000);
    }

    fn check(view: &StrategyView, reading: &Reading, world: &World) {
        let voids = view.voids();
        let mut all = reading.public;
        for (player, &hand) in world.hands[..view.num_players].iter().enumerate() {
            assert_eq!(hand.count_ones() as usize, view.hand_sizes[player]);
            assert_eq!(all & hand, 0);
            all |= hand;
            if player == view.player {
                assert_eq!(hand, reading.hand);
                continue;
            }
            // Early voids are easy to respect. Late ones may leave no exact fit.
            for color in Color::ALL {
                if view.tricks.len() < view.hand_size / 2
                    && voids[player][color as usize] == Void::Certain
                {
                    assert_eq!(lane(hand, color), 0, "{view:?}");
                }
            }
        }
        for &card in &world.stock[view.stock_known.len()..] {
            assert_eq!(all & bit(card), 0);
            all |= bit(card);
        }
        assert_eq!(all, Cards::MAX >> 16);
    }
}
