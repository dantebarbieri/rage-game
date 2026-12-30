//! The game engine: one state machine for play, simulation, replay and online
//! rooms.

use chacha20::ChaCha12Rng;
use rand::RngExt;
use rand::prelude::SliceRandom;
use serde::{Deserialize, Serialize};

use crate::card::{Card, Color, standard_deck};
use crate::error::{GameError, Result};
use crate::history::{
    GameHistory, PlayRecord, PlayerResult, ReturnedCard, RoundHistory, TrickRecord,
};
use crate::rules::{End, Name, PlayChoice, RuleOptions, Rules};
use crate::seed::GameSeed;
use crate::strategies::Steady;
use crate::strategy::{PublicPlay, PublicTrick, Reputation, Strategy, StrategyView};
use crate::trick::TrickState;

/// Revision of the engine's observable behavior. Bump it whenever an old action
/// log would replay to a different state.
pub const ENGINE_REV: u32 = 1;

/// A move. Challenges come out of turn, so every move names its player.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PlayerAction {
    Bid {
        player: usize,
        tricks: usize,
    },
    Play {
        player: usize,
        card: Card,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        named: Option<Name>,
    },
    /// Say that the card `target` played to this trick was illegal.
    Challenge {
        player: usize,
        target: usize,
    },
    /// Give up challenging anything in this trick.
    Pass {
        player: usize,
    },
    /// Put a legal card in the place of the one that was caught.
    Replace {
        player: usize,
        card: Card,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        named: Option<Name>,
    },
    ContinueToNextRound,
}

impl PlayerAction {
    /// Whose move it is. `None` for starting the next round, which is nobody's.
    pub fn player(&self) -> Option<usize> {
        match *self {
            PlayerAction::Bid { player, .. }
            | PlayerAction::Play { player, .. }
            | PlayerAction::Challenge { player, .. }
            | PlayerAction::Pass { player }
            | PlayerAction::Replace { player, .. } => Some(player),
            PlayerAction::ContinueToNextRound => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Bid,
    Play,
    /// Every card is down, and someone may still challenge.
    ChallengeWindow,
    /// A caught player must put down a legal card.
    Replace,
    RoundOver,
    GameOver,
}

/// The cards left after the deal.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Stock {
    /// The next card to turn up is last.
    cards: Vec<Card>,
    /// Face up, the top one last.
    turned: Vec<Card>,
    /// Cards at the bottom that were turned up and put back by an Out Rage.
    buried: usize,
    /// Cards turned up so far this round.
    taken: usize,
}

impl Stock {
    /// Turn up cards until a number card appears. The stock cannot run out: even
    /// with 80 cards dealt it holds 32, of which at most 16 are action cards,
    /// and a round needs at most five number cards.
    fn turn_up(&mut self) -> (Vec<Card>, Color) {
        let mut cards = Vec::new();
        loop {
            let card = self.cards.pop().expect("the stock holds number cards");
            self.taken += 1;
            self.turned.push(card);
            cards.push(card);
            if let Some(color) = card.color() {
                return (cards, color);
            }
        }
    }

    fn bury_turned(&mut self) {
        self.buried += self.turned.len();
        self.cards.splice(0..0, self.turned.drain(..));
    }
}

/// The trick on the table, with what is needed to work it out again.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Trick {
    leader: usize,
    plays: Vec<PlayRecord>,
    /// As they were before the first card.
    stock_before: Stock,
    trump_before: Option<Color>,
    passed: Vec<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Round {
    index: usize,
    dealer: usize,
    hands: Vec<Vec<Card>>,
    known: Vec<Vec<Card>>,
    stock: Stock,
    /// The most cards ever turned up this round. Undoing a caught Change puts
    /// cards back, but everyone has seen them.
    deepest: usize,
    /// The current trick after every card on the table.
    table: TrickState,
    trick: Trick,
    bids: Vec<Option<usize>>,
    tricks_won: Vec<usize>,
    bonus_won: Vec<usize>,
    mad_won: Vec<usize>,
    penalties: Vec<i32>,
    history: RoundHistory,
}

impl Round {
    /// Work out the trick from the state before it and the cards now on the
    /// table, in order. Nothing else ever changes the trump or the stock.
    fn work_out(&mut self, rules: &Rules) {
        let mut stock = self.trick.stock_before.clone();
        let mut table = TrickState::new(self.trick.trump_before);
        for play in &mut self.trick.plays {
            play.turned_up.clear();
            if let Some(card) = play.card {
                let mut new_trump = None;
                if card == Card::CHANGE {
                    new_trump = play.named.map(|name| name.color);
                    if !rules.change_names_color() {
                        let (cards, color) = stock.turn_up();
                        play.turned_up = cards;
                        new_trump = Some(color);
                    }
                } else if card == Card::OUT {
                    stock.bury_turned();
                }
                table.play(play.player, card, play.named, new_trump);
            }
            play.trump_after = table.trump;
        }
        self.deepest = self.deepest.max(stock.taken);
        self.stock = stock;
        self.table = table;
    }

    /// Trump as it was when the card in this place went down.
    fn trump_at(&self, place: usize) -> Option<Color> {
        match place.checked_sub(1) {
            Some(before) => self.trick.plays[before].trump_after,
            None => self.trick.trump_before,
        }
    }

    fn stock_known(&self) -> Vec<Card> {
        let known = self.deepest - self.stock.taken;
        self.stock.cards.iter().rev().take(known).copied().collect()
    }

    fn start_trick(&mut self, leader: usize) {
        self.trick = Trick {
            leader,
            plays: Vec::with_capacity(self.hands.len()),
            stock_before: self.stock.clone(),
            trump_before: self.table.trump,
            passed: vec![false; self.hands.len()],
        };
        self.table = TrickState::new(self.table.trump);
    }

    /// Players whose cards `player` may challenge.
    fn challengeable_by(&self, player: usize) -> Vec<usize> {
        if self.trick.passed.get(player) != Some(&false) {
            return Vec::new();
        }
        self.trick
            .plays
            .iter()
            .filter(|p| p.player != player && p.suspicious && p.challenged_by.is_none())
            .map(|p| p.player)
            .collect()
    }

    fn may_still_challenge(&self) -> Vec<usize> {
        (0..self.hands.len())
            .filter(|&p| !self.challengeable_by(p).is_empty())
            .collect()
    }

    fn wild_numbers(&self, color: Color) -> WildNumbers {
        WildNumbers {
            color,
            low: self.table.wild_number(color, End::Low),
            high: self.table.wild_number(color, End::High),
        }
    }

    fn replacing(&self) -> Option<usize> {
        self.trick.plays.iter().position(|p| p.card.is_none())
    }
}

/// Complete state, including hidden cards and which plays are illegal: for
/// integrity checks and finished replays only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GameSnapshot {
    pub engine_rev: u32,
    pub rules: RuleOptions,
    pub seed: GameSeed,
    pub action_count: u64,
    pub phase: Phase,
    pub waiting_for: Vec<usize>,
    pub round: usize,
    pub dealer: usize,
    pub hands: Vec<Vec<Card>>,
    /// The next card to turn up is last.
    pub stock: Vec<Card>,
    pub turned_up: Vec<Card>,
    pub trump: Option<Color>,
    pub led: Option<Color>,
    pub leader: usize,
    pub trick: Vec<PlayRecord>,
    pub passed: Vec<bool>,
    pub tricks: Vec<TrickRecord>,
    pub bids: Vec<Option<usize>>,
    pub tricks_won: Vec<usize>,
    pub penalties: Vec<i32>,
    pub totals: Vec<i32>,
}

/// What a Wild of this color would be.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WildNumbers {
    pub color: Color,
    pub low: i8,
    pub high: i8,
}

/// The game as one player (or a spectator) may see it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameView {
    pub rules: RuleOptions,
    pub viewer: Option<usize>,
    pub player_names: Vec<String>,
    pub phase: Phase,
    /// Whose turn it is to bid, play or replace a card.
    pub current_player: Option<usize>,
    /// Everyone the game is waiting for: the current player, or in the
    /// challenge window everyone who may still challenge and has not passed.
    pub waiting_for: Vec<usize>,
    pub round: usize,
    pub num_rounds: usize,
    pub hand_size: usize,
    pub dealer: usize,
    pub hand: Option<Vec<Card>>,
    pub hand_sizes: Vec<usize>,
    pub bids: Vec<Option<usize>>,
    pub tricks_won: Vec<usize>,
    /// Bonus Rage and Mad Rage cards in the tricks each player has won.
    pub bonus_won: Vec<usize>,
    pub mad_won: Vec<usize>,
    /// Points each player has lost to challenges this round.
    pub penalties: Vec<i32>,
    pub trump: Option<Color>,
    pub led: Option<Color>,
    pub leader: usize,
    /// The cards on the table, in order.
    pub trick: Vec<PublicPlay>,
    /// Who would win the trick as it lies.
    pub winning: Option<usize>,
    /// Finished tricks of this round.
    pub tricks: Vec<PublicTrick>,
    /// Ways the viewer may play a card now, only on their turn. Illegal ones are
    /// listed, and marked, if the settings allow them.
    pub choices: Vec<PlayChoice>,
    /// The numbers a Wild would get now, for each color.
    pub wild_numbers: Vec<WildNumbers>,
    /// Players whose cards the viewer may challenge now.
    pub can_challenge: Vec<usize>,
    /// Face-up cards from the stock, the top one last.
    pub turned_up: Vec<Card>,
    /// Cards back on top of the stock that everyone has seen, next first.
    pub stock_known: Vec<Card>,
    pub stock_count: usize,
    /// Cards others were caught with and still hold.
    pub known_cards: Vec<Vec<Card>>,
    /// Running score. Challenge penalties count at once, the rest when the round
    /// ends.
    pub totals: Vec<i32>,
    /// Results of every finished round, per player.
    pub results: Vec<Vec<PlayerResult>>,
    pub winners: Vec<usize>,
}

pub struct Game {
    rules: Rules,
    /// Shuffles only. Bot decisions use [`GameSeed::decision`].
    rng: ChaCha12Rng,
    seed: GameSeed,
    player_names: Vec<String>,
    action_count: u64,
    phase: Phase,
    current: usize,
    totals: Vec<i32>,
    reputations: Vec<Reputation>,
    round: Round,
    finished: Vec<RoundHistory>,
}

impl Game {
    pub fn new(
        rules: impl Into<Rules>,
        player_names: Vec<String>,
        seed: impl Into<GameSeed>,
    ) -> Result<Self> {
        let rules = rules.into();
        let players = player_names.len();
        if !(Rules::MIN_PLAYERS..=Rules::MAX_PLAYERS).contains(&players) {
            return Err(GameError::PlayerCount {
                got: players,
                min: Rules::MIN_PLAYERS,
                max: Rules::MAX_PLAYERS,
            });
        }
        let seed = seed.into();
        let mut rng = seed.shuffler();
        let dealer = rng.random_range(0..players);
        Ok(Game {
            current: (dealer + 1) % players,
            totals: vec![0; players],
            reputations: vec![Reputation::default(); players],
            phase: Phase::Bid,
            action_count: 0,
            finished: Vec::new(),
            round: deal(&rules, &mut rng, players, 0, dealer),
            rules,
            rng,
            seed,
            player_names,
        })
    }

    /// Rebuild a game from its action log. Strategies are never consulted.
    pub fn replay(
        rules: impl Into<Rules>,
        player_names: Vec<String>,
        seed: impl Into<GameSeed>,
        actions: impl IntoIterator<Item = PlayerAction>,
    ) -> Result<Self> {
        let mut game = Self::new(rules, player_names, seed)?;
        for action in actions {
            game.apply(action)?;
        }
        Ok(game)
    }

    pub fn num_players(&self) -> usize {
        self.player_names.len()
    }

    pub fn rules(&self) -> &Rules {
        &self.rules
    }

    pub fn seed(&self) -> GameSeed {
        self.seed
    }

    pub fn action_count(&self) -> u64 {
        self.action_count
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }

    pub fn is_over(&self) -> bool {
        self.phase == Phase::GameOver
    }

    pub fn totals(&self) -> &[i32] {
        &self.totals
    }

    /// Whose turn it is, or `None` in the challenge window, between rounds and
    /// after the game.
    pub fn current_player(&self) -> Option<usize> {
        matches!(self.phase, Phase::Bid | Phase::Play | Phase::Replace).then_some(self.current)
    }

    /// Everyone the game cannot go on without.
    pub fn waiting_for(&self) -> Vec<usize> {
        match self.phase {
            Phase::ChallengeWindow => self.round.may_still_challenge(),
            _ => self.current_player().into_iter().collect(),
        }
    }

    /// Players whose cards `player` may challenge now.
    pub fn can_challenge(&self, player: usize) -> Vec<usize> {
        match self.phase {
            Phase::Play | Phase::ChallengeWindow => self.round.challengeable_by(player),
            _ => Vec::new(),
        }
    }

    /// Apply a move. An error leaves the game unchanged.
    pub fn apply(&mut self, action: PlayerAction) -> Result<()> {
        if self.is_over() {
            return Err(GameError::GameOver);
        }
        let mine = action.player().is_none_or(|p| p == self.current);
        match (self.phase, action) {
            (Phase::RoundOver, PlayerAction::ContinueToNextRound) => self.next_round(),
            (Phase::RoundOver, _) => return Err(GameError::WrongPhase("the round is over")),
            (_, PlayerAction::ContinueToNextRound) => {
                return Err(GameError::WrongPhase("the round is still going"));
            }
            (_, PlayerAction::Challenge { player, target }) => self.challenge(player, target)?,
            (Phase::ChallengeWindow, PlayerAction::Pass { player }) => self.pass(player)?,
            (_, PlayerAction::Pass { .. }) => {
                return Err(GameError::WrongPhase("nobody needs to pass"));
            }
            (Phase::ChallengeWindow, _) => {
                return Err(GameError::WrongPhase("the trick can still be challenged"));
            }
            (Phase::Bid, PlayerAction::Bid { player, tricks }) if mine => {
                self.bid(player, tricks)?;
            }
            (
                Phase::Play,
                PlayerAction::Play {
                    player,
                    card,
                    named,
                },
            ) if mine => {
                self.play(player, card, named)?;
            }
            (
                Phase::Replace,
                PlayerAction::Replace {
                    player,
                    card,
                    named,
                },
            ) if mine => {
                self.replace(player, card, named)?;
            }
            (Phase::Bid, _) if mine => return Err(GameError::WrongPhase("make a bid")),
            (Phase::Play, _) if mine => return Err(GameError::WrongPhase("play a card")),
            (Phase::Replace, _) if mine => {
                return Err(GameError::WrongPhase("replace the card you took back"));
            }
            _ => return Err(GameError::NotYourTurn),
        }
        self.action_count += 1;
        match self.phase {
            // `end_round` stored the history already, before this move was in it.
            Phase::RoundOver | Phase::GameOver => {
                let last = self.finished.last_mut().expect("a round just ended");
                last.actions.push(action);
            }
            _ if action == PlayerAction::ContinueToNextRound => {}
            _ => self.round.history.actions.push(action),
        }
        Ok(())
    }

    fn bid(&mut self, player: usize, tricks: usize) -> Result<()> {
        let max = self.rules.hand_size(self.round.index);
        if tricks > max {
            return Err(GameError::BidTooHigh { bid: tricks, max });
        }
        self.round.bids[player] = Some(tricks);
        self.current = (player + 1) % self.num_players();
        if self.round.bids.iter().all(Option::is_some) {
            self.phase = Phase::Play;
        }
        Ok(())
    }

    /// Check a card and what was named with it, for a place in the trick.
    fn check(
        &self,
        player: usize,
        card: Card,
        named: Option<Name>,
        place: usize,
    ) -> Result<PlayChoice> {
        let hand = &self.round.hands[player];
        if !hand.contains(&card) {
            return Err(GameError::CardNotInHand(card));
        }
        match named {
            None if self.rules.needs_name(card) => return Err(GameError::NameNeeded(card)),
            Some(_) if !self.rules.needs_name(card) => {
                return Err(GameError::NameNotWanted(card));
            }
            Some(name) => {
                let names = self.rules.names_for(card, self.round.trump_at(place));
                if !names.contains(&name) {
                    return Err(match (card, name.end) {
                        (Card::WILD, _) => GameError::NameNeeded(card),
                        (_, Some(_)) => GameError::NameNotWanted(card),
                        (_, None) => GameError::SameTrump(name.color),
                    });
                }
            }
            None => {}
        }
        Ok(self.rules.choice(hand, card, named, self.round.table.led))
    }

    fn play(&mut self, player: usize, card: Card, named: Option<Name>) -> Result<()> {
        let choice = self.check(player, card, named, self.round.trick.plays.len())?;
        if !choice.legal
            && !self.rules.has_challenges()
            && let Some(led) = self.round.table.led
        {
            return Err(GameError::MustFollow(led));
        }
        self.take_from_hand(player, card);
        self.round.trick.plays.push(PlayRecord {
            player,
            card: Some(card),
            named: named.map(|name| self.round.table.assign(name)),
            turned_up: Vec::new(),
            trump_after: None,
            suspicious: choice.suspicious,
            legal: choice.legal,
            challenged_by: None,
            returned: None,
        });
        self.go_on();
        Ok(())
    }

    fn challenge(&mut self, player: usize, target: usize) -> Result<()> {
        if !self.can_challenge(player).contains(&target) {
            let passed = self.round.trick.passed.get(player) == Some(&true);
            return Err(match self.phase {
                Phase::ChallengeWindow if passed => GameError::AlreadyPassed,
                _ => GameError::NothingToChallenge,
            });
        }
        let round = &mut self.round;
        let place = round
            .trick
            .plays
            .iter()
            .position(|p| p.player == target)
            .ok_or(GameError::NothingToChallenge)?;
        let play = &mut round.trick.plays[place];
        play.challenged_by = Some(player);
        let loser = if play.legal { player } else { target };
        round.penalties[loser] += Rules::CHALLENGE_PENALTY;
        self.totals[loser] -= Rules::CHALLENGE_PENALTY;
        if !play.legal
            && let Some(card) = play.card.take()
        {
            let named = play.named.take();
            play.returned = Some(ReturnedCard { card, named });
            round.hands[target].push(card);
            round.known[target].push(card);
        }
        self.go_on();
        Ok(())
    }

    fn pass(&mut self, player: usize) -> Result<()> {
        if self.round.trick.passed.get(player) == Some(&true) {
            return Err(GameError::AlreadyPassed);
        }
        if self.can_challenge(player).is_empty() {
            return Err(GameError::NothingToChallenge);
        }
        self.round.trick.passed[player] = true;
        self.go_on();
        Ok(())
    }

    fn replace(&mut self, player: usize, card: Card, named: Option<Name>) -> Result<()> {
        let place = self
            .round
            .replacing()
            .ok_or(GameError::WrongPhase("no card needs replacing"))?;
        let choice = self.check(player, card, named, place)?;
        if !choice.legal
            && let Some(led) = self.round.table.led
        {
            return Err(GameError::MustFollow(led));
        }
        self.take_from_hand(player, card);
        let play = &mut self.round.trick.plays[place];
        play.card = Some(card);
        play.named = named.map(|name| self.round.table.assign(name));
        play.legal = true;
        self.go_on();
        Ok(())
    }

    fn take_from_hand(&mut self, player: usize, card: Card) {
        for cards in [&mut self.round.hands[player], &mut self.round.known[player]] {
            if let Some(at) = cards.iter().position(|&c| c == card) {
                cards.remove(at);
            }
        }
    }

    /// Work out the trick after any change to it and find out what comes next.
    fn go_on(&mut self) {
        let players = self.num_players();
        let round = &mut self.round;
        round.work_out(&self.rules);
        if let Some(place) = round.replacing() {
            self.phase = Phase::Replace;
            self.current = round.trick.plays[place].player;
        } else if round.trick.plays.len() < players {
            self.phase = Phase::Play;
            self.current = (round.trick.leader + round.trick.plays.len()) % players;
        } else if !round.may_still_challenge().is_empty() {
            self.phase = Phase::ChallengeWindow;
        } else {
            let winner = round.table.winner().expect("the trick has cards");
            self.end_trick(winner);
        }
    }

    fn end_trick(&mut self, winner: usize) {
        let round = &mut self.round;
        round.tricks_won[winner] += 1;
        round.bonus_won[winner] += usize::from(round.table.bonus);
        round.mad_won[winner] += usize::from(round.table.mad);
        round.history.tricks.push(TrickRecord {
            leader: round.trick.leader,
            plays: std::mem::take(&mut round.trick.plays),
            led: round.table.led,
            trump: round.table.trump,
            winner,
        });
        round.start_trick(winner);
        self.current = winner;
        self.phase = Phase::Play;
        if round.hands[winner].is_empty() {
            self.end_round();
        }
    }

    fn end_round(&mut self) {
        let round = &mut self.round;
        for player in 0..self.player_names.len() {
            let bid = round.bids[player].expect("everyone has bid");
            let (tricks, bonus, mad) = (
                round.tricks_won[player],
                round.bonus_won[player],
                round.mad_won[player],
            );
            let penalty = round.penalties[player];
            let points = self.rules.round_points(bid, tricks, bonus, mad);
            self.totals[player] += points;
            round.history.results.push(PlayerResult {
                bid,
                tricks,
                bonus,
                mad,
                penalty,
                points: points - penalty,
            });
        }
        for (sum, new) in self.reputations.iter_mut().zip(reputations(
            &round.history.tricks,
            &[],
            self.player_names.len(),
        )) {
            sum.suspicious_plays += new.suspicious_plays;
            sum.proven_lies += new.proven_lies;
        }
        round.history.totals = self.totals.clone();
        self.finished.push(round.history.clone());
        self.phase = if self.finished.len() == Rules::NUM_ROUNDS {
            Phase::GameOver
        } else {
            Phase::RoundOver
        };
    }

    fn next_round(&mut self) {
        let players = self.num_players();
        let dealer = (self.round.dealer + 1) % players;
        self.round = deal(
            &self.rules,
            &mut self.rng,
            players,
            self.round.index + 1,
            dealer,
        );
        self.current = (dealer + 1) % players;
        self.phase = Phase::Bid;
    }

    /// The ways `player` may play a card now, if it is their turn to.
    fn choices(&self, player: usize) -> Vec<PlayChoice> {
        if player != self.current || !matches!(self.phase, Phase::Play | Phase::Replace) {
            return Vec::new();
        }
        let round = &self.round;
        let replacing = round.replacing();
        let place = replacing.unwrap_or(round.trick.plays.len());
        let mut choices =
            self.rules
                .choices(&round.hands[player], round.table.led, round.trump_at(place));
        if replacing.is_some() || !self.rules.has_challenges() {
            choices.retain(|c| c.legal);
        }
        if replacing.is_some() {
            choices.iter_mut().for_each(|c| c.suspicious = false);
        }
        choices
    }

    /// Run a closure on what `player` may know when deciding.
    pub fn with_strategy_view<T>(
        &self,
        player: usize,
        f: impl FnOnce(&StrategyView<'_>) -> T,
    ) -> T {
        let round = &self.round;
        let viewer = Some(player);
        let mut seen = self.reputations.clone();
        if self.rules.has_challenges() {
            let now = reputations(
                &round.history.tricks,
                &round.trick.plays,
                self.num_players(),
            );
            for (sum, new) in seen.iter_mut().zip(now) {
                sum.suspicious_plays += new.suspicious_plays;
                sum.proven_lies += new.proven_lies;
            }
        }
        let hand_sizes: Vec<usize> = round.hands.iter().map(Vec::len).collect();
        f(&StrategyView {
            player,
            num_players: self.num_players(),
            dealer: round.dealer,
            round: round.index,
            num_rounds: Rules::NUM_ROUNDS,
            hand_size: self.rules.hand_size(round.index),
            rules: self.rules,
            hand: &round.hands[player],
            bids: &round.bids,
            tricks_won: &round.tricks_won,
            bonus_won: &round.bonus_won,
            mad_won: &round.mad_won,
            trump: round.table.trump,
            led: round.table.led,
            leader: round.trick.leader,
            trick: &public_plays(&round.trick.plays, viewer),
            tricks: &public_tricks(&round.history.tricks, viewer),
            choices: &self.choices(player),
            replacing: round.replacing().filter(|_| player == self.current),
            turned_up: &round.stock.turned,
            stock_known: &round.stock_known(),
            buried: &round.stock.cards[..round.stock.buried],
            stock_count: round.stock.cards.len(),
            hand_sizes: &hand_sizes,
            known_cards: &round.known,
            totals: &self.totals,
            reputations: &seen,
        })
    }

    /// What a strategy in `player`'s seat does now, or `None` if it has nothing
    /// to do. A bot whose turn it is not may answer with a challenge. During
    /// play it is only asked about the newest card; in the challenge window it
    /// is asked about them all and then passes.
    ///
    /// Depends only on the seed, the number of actions so far and the seat, so a
    /// resumed game plays on identically.
    pub fn bot_action(
        &self,
        player: usize,
        strategy: &dyn Strategy,
    ) -> Result<Option<PlayerAction>> {
        if !strategy.supports(&self.rules) {
            return Err(GameError::UnsupportedStrategy(strategy.name().to_string()));
        }
        let mut targets = self.can_challenge(player);
        if self.phase == Phase::Play {
            let newest = self.round.trick.plays.last().map(|p| p.player);
            targets.retain(|&t| Some(t) == newest);
        }
        let must_act = self.current_player() == Some(player);
        if !must_act && targets.is_empty() {
            return Ok(None);
        }
        let mut rng = self.seed.decision(self.action_count, player);
        Ok(self.with_strategy_view(player, |view| {
            for target in targets {
                let place = view.trick.iter().position(|p| p.player == target)?;
                if strategy.choose_challenge(view, place, &mut rng) {
                    return Some(PlayerAction::Challenge { player, target });
                }
            }
            match self.phase {
                Phase::ChallengeWindow => Some(PlayerAction::Pass { player }),
                Phase::Bid if must_act => Some(PlayerAction::Bid {
                    player,
                    tricks: strategy.choose_bid(view, &mut rng),
                }),
                Phase::Play if must_act => {
                    let PlayChoice { card, named, .. } = strategy.choose_play(view, &mut rng);
                    Some(PlayerAction::Play {
                        player,
                        card,
                        named,
                    })
                }
                Phase::Replace if must_act => {
                    let PlayChoice { card, named, .. } = strategy.choose_play(view, &mut rng);
                    Some(PlayerAction::Replace {
                        player,
                        card,
                        named,
                    })
                }
                _ => None,
            }
        }))
    }

    /// A move for someone who ran out of time, or `None` if the game is not
    /// waiting for them. They never challenge. Other moves are those of a plain bot.
    pub fn timeout_action(&self, player: usize) -> Result<Option<PlayerAction>> {
        if !self.waiting_for().contains(&player) {
            return Ok(None);
        }
        match self.phase {
            Phase::ChallengeWindow => Ok(Some(PlayerAction::Pass { player })),
            _ => self.bot_action(player, &Steady),
        }
    }

    /// The next move by any bot, or `None` while the game waits for a person,
    /// between rounds and at the end. `bot` gives the strategy in a seat. Bots
    /// may challenge a card before the next one is played.
    pub fn next_bot_action<'a>(
        &self,
        bot: impl Fn(usize) -> Option<&'a dyn Strategy>,
    ) -> Result<Option<PlayerAction>> {
        let players = self.num_players();
        // The current player comes last.
        for step in 1..=players {
            let player = (self.current + step) % players;
            if let Some(strategy) = bot(player)
                && let Some(action) = self.bot_action(player, strategy)?
            {
                return Ok(Some(action));
            }
        }
        Ok(None)
    }

    /// Play one strategy per seat until the game is over.
    pub fn play_out(&mut self, strategies: &[&dyn Strategy]) -> Result<()> {
        while !self.is_over() {
            let action = match self.phase {
                Phase::RoundOver => PlayerAction::ContinueToNextRound,
                _ => self
                    .next_bot_action(|seat| Some(strategies[seat]))?
                    .ok_or(GameError::WrongPhase("a bot did not move"))?,
            };
            self.apply(action)?;
        }
        Ok(())
    }

    /// What `viewer` may see, or a spectator's view for `None`.
    pub fn view(&self, viewer: Option<usize>) -> GameView {
        let round = &self.round;
        GameView {
            rules: self.rules.options(),
            viewer,
            player_names: self.player_names.clone(),
            phase: self.phase,
            current_player: self.current_player(),
            waiting_for: self.waiting_for(),
            round: round.index,
            num_rounds: Rules::NUM_ROUNDS,
            hand_size: self.rules.hand_size(round.index),
            dealer: round.dealer,
            hand: viewer.and_then(|v| round.hands.get(v).cloned()),
            hand_sizes: round.hands.iter().map(Vec::len).collect(),
            bids: round.bids.clone(),
            tricks_won: round.tricks_won.clone(),
            bonus_won: round.bonus_won.clone(),
            mad_won: round.mad_won.clone(),
            penalties: round.penalties.clone(),
            trump: round.table.trump,
            led: round.table.led,
            leader: round.trick.leader,
            trick: public_plays(&round.trick.plays, viewer),
            winning: round.table.winner(),
            tricks: public_tricks(&round.history.tricks, viewer),
            choices: viewer.map(|v| self.choices(v)).unwrap_or_default(),
            wild_numbers: Color::ALL.map(|c| round.wild_numbers(c)).to_vec(),
            can_challenge: viewer.map(|v| self.can_challenge(v)).unwrap_or_default(),
            turned_up: round.stock.turned.clone(),
            stock_known: round.stock_known(),
            stock_count: round.stock.cards.len(),
            known_cards: round.known.clone(),
            totals: self.totals.clone(),
            results: self.finished.iter().map(|r| r.results.clone()).collect(),
            winners: self.winners(),
        }
    }

    /// Change everything `viewer` cannot see: the hidden cards of the stock and
    /// of the other hands, and whether untested plays were legal.
    #[cfg(any(test, feature = "test-support"))]
    pub fn scramble_hidden(&mut self, viewer: Option<usize>, seed: u64) {
        use rand::SeedableRng;
        let mut rng = ChaCha12Rng::seed_from_u64(seed);
        let round = &mut self.round;
        let stock = &mut round.trick.stock_before;
        let hidden = stock.buried..stock.cards.len() - (round.deepest - stock.taken);
        let mut pool: Vec<Card> = stock.cards[hidden.clone()].to_vec();
        for (player, hand) in round.hands.iter_mut().enumerate() {
            if viewer != Some(player) {
                let known = &round.known[player];
                for card in known {
                    hand.remove(hand.iter().position(|c| c == card).unwrap());
                }
                pool.append(hand);
                hand.extend(known);
            }
        }
        pool.shuffle(&mut rng);
        for slot in &mut stock.cards[hidden] {
            *slot = pool.pop().unwrap();
        }
        let in_hand = self.rules.hand_size(round.index) - round.history.tricks.len();
        for (player, hand) in round.hands.iter_mut().enumerate() {
            let played = round
                .trick
                .plays
                .iter()
                .any(|p| p.player == player && p.card.is_some());
            while hand.len() < in_hand - usize::from(played) {
                hand.push(pool.pop().unwrap());
            }
        }
        assert!(pool.is_empty());
        let finished = round.history.tricks.iter_mut().flat_map(|t| &mut t.plays);
        for play in finished.chain(&mut round.trick.plays) {
            if play.suspicious && play.challenged_by.is_none() && viewer != Some(play.player) {
                play.legal = rng.random();
            }
        }
        round.work_out(&self.rules);
    }

    pub fn winners(&self) -> Vec<usize> {
        if self.is_over() {
            self.rules.winners(&self.totals)
        } else {
            Vec::new()
        }
    }

    pub fn snapshot(&self) -> GameSnapshot {
        let round = &self.round;
        GameSnapshot {
            engine_rev: ENGINE_REV,
            rules: self.rules.options(),
            seed: self.seed,
            action_count: self.action_count,
            phase: self.phase,
            waiting_for: self.waiting_for(),
            round: round.index,
            dealer: round.dealer,
            hands: round.hands.clone(),
            stock: round.stock.cards.clone(),
            turned_up: round.stock.turned.clone(),
            trump: round.table.trump,
            led: round.table.led,
            leader: round.trick.leader,
            trick: round.trick.plays.clone(),
            passed: round.trick.passed.clone(),
            tricks: round.history.tricks.clone(),
            bids: round.bids.clone(),
            tricks_won: round.tricks_won.clone(),
            penalties: round.penalties.clone(),
            totals: self.totals.clone(),
        }
    }

    /// Everything played so far. Finished rounds only, until the game ends.
    pub fn history(&self) -> GameHistory {
        GameHistory {
            engine_rev: ENGINE_REV,
            rules: self.rules.options(),
            seed: self.seed,
            player_names: self.player_names.clone(),
            rounds: self.finished.clone(),
            totals: match self.finished.last() {
                Some(round) => round.totals.clone(),
                None => vec![0; self.num_players()],
            },
            winners: self.winners(),
        }
    }
}

impl GameHistory {
    /// The action log this history describes, for replaying through [`Game`].
    pub fn actions(&self) -> Vec<PlayerAction> {
        let mut actions = Vec::new();
        for (i, round) in self.rounds.iter().enumerate() {
            if i > 0 {
                actions.push(PlayerAction::ContinueToNextRound);
            }
            actions.extend(&round.actions);
        }
        actions
    }

    /// Replay from the seed and check that every card and score comes out the
    /// same.
    pub fn verify(&self) -> Result<bool> {
        let game = Game::replay(
            self.rules,
            self.player_names.clone(),
            self.seed,
            self.actions(),
        )?;
        Ok(game.history() == *self)
    }
}

fn public_plays(plays: &[PlayRecord], viewer: Option<usize>) -> Vec<PublicPlay> {
    plays
        .iter()
        .map(|play| PublicPlay {
            player: play.player,
            card: play.card,
            named: play.named,
            turned_up: play.turned_up.clone(),
            trump_after: play.trump_after,
            suspicious: play.suspicious,
            legal: (!play.suspicious
                || play.challenged_by.is_some()
                || viewer == Some(play.player))
            .then_some(play.legal),
            challenged_by: play.challenged_by,
            returned: play.returned,
        })
        .collect()
}

fn public_tricks(tricks: &[TrickRecord], viewer: Option<usize>) -> Vec<PublicTrick> {
    tricks
        .iter()
        .map(|trick| PublicTrick {
            leader: trick.leader,
            plays: public_plays(&trick.plays, viewer),
            led: trick.led,
            trump: trick.trump,
            winner: trick.winner,
        })
        .collect()
}

/// What the table can tell from one round's face-up cards. Never looks at
/// `legal`, which is hidden until a challenge.
fn reputations(finished: &[TrickRecord], trick: &[PlayRecord], players: usize) -> Vec<Reputation> {
    let mut seen = vec![Reputation::default(); players];
    let mut claims: Vec<(usize, Color)> = Vec::new();
    for plays in finished.iter().map(|t| &t.plays[..]).chain([trick]) {
        let mut led = None;
        for play in plays {
            if let Some(color) = play.card.and_then(Card::color) {
                let before = claims.len();
                claims.retain(|&claim| claim != (play.player, color));
                seen[play.player].proven_lies += (before - claims.len()) as u32;
            }
            if play.suspicious {
                seen[play.player].suspicious_plays += 1;
                if play.returned.is_some() {
                    seen[play.player].proven_lies += 1;
                } else if play.challenged_by.is_none()
                    && let Some(color) = led
                {
                    claims.push((play.player, color));
                }
            }
            led = led.or(play
                .card
                .and_then(|c| c.color_in_play(play.named.map(|n| n.color))));
        }
    }
    seen
}

fn deal(
    rules: &Rules,
    rng: &mut ChaCha12Rng,
    players: usize,
    index: usize,
    dealer: usize,
) -> Round {
    let mut deck = standard_deck();
    deck.shuffle(rng);
    let order: Vec<Card> = deck.iter().rev().copied().collect();

    // One card at a time, clockwise from the dealer's left.
    let mut hands = vec![Vec::with_capacity(rules.hand_size(index)); players];
    for _ in 0..rules.hand_size(index) {
        for seat in 1..=players {
            let card = deck.pop().expect("at most 80 of 112 cards are dealt");
            hands[(dealer + seat) % players].push(card);
        }
    }
    let mut stock = Stock {
        cards: deck,
        ..Stock::default()
    };
    let (opening, trump) = stock.turn_up();
    let mut round = Round {
        index,
        dealer,
        known: vec![Vec::new(); players],
        deepest: stock.taken,
        table: TrickState::new(Some(trump)),
        trick: Trick {
            leader: 0,
            plays: Vec::new(),
            stock_before: Stock::default(),
            trump_before: None,
            passed: Vec::new(),
        },
        stock,
        bids: vec![None; players],
        tricks_won: vec![0; players],
        bonus_won: vec![0; players],
        mad_won: vec![0; players],
        penalties: vec![0; players],
        history: RoundHistory {
            round: index,
            dealer,
            deck: order,
            dealt_hands: hands.clone(),
            opening,
            tricks: Vec::new(),
            results: Vec::new(),
            totals: Vec::new(),
            actions: Vec::new(),
        },
        hands,
    };
    round.start_trick((dealer + 1) % players);
    round
}

#[cfg(test)]
mod tests;
