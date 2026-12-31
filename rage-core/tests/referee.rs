//! A second set of rules, written from `docs/rules.md` without any engine code.
//! It works on the text of cards, rebuilds every trick from scratch and looks at
//! all hands at once. Random games must agree with it after every move.

use std::collections::BTreeSet;

use rage_core::card::Card;
use rage_core::error::GameError;
use rage_core::game::{Game, Phase, PlayerAction};
use rage_core::rules::{CHALLENGE_VALUES, RuleOptions};
use rand::{RngExt, SeedableRng, rngs::StdRng};
use serde_json::{Value, json};

const COLORS: [&str; 6] = ["red", "orange", "yellow", "green", "blue", "purple"];

/// Color and number of a printed number card.
fn printed(card: &str) -> Option<(&'static str, i32)> {
    let letter = card.chars().last()?;
    let number = card[..card.len() - 1].parse().ok()?;
    let color = COLORS
        .into_iter()
        .find(|c| c.starts_with(letter.to_ascii_lowercase()))?;
    Some((color, number))
}

#[derive(Clone, Debug)]
struct Down {
    player: usize,
    card: String,
    color: Option<String>,
    number: Option<i32>,
    lie: bool,
    doubtful: bool,
    /// Whether everyone knows if this card is legal.
    open: bool,
    /// A card that was taken back, whether it was a lie, and whether the hand
    /// was shown.
    back: Option<(String, bool, bool)>,
}

struct Referee {
    challenges: bool,
    classic: bool,
    any_time: bool,
    choose: bool,
    discard: bool,
    hands: Vec<Vec<String>>,
    /// Every card of the stock in order. Cards put back under it are never
    /// reached, so a position is enough.
    stock: Vec<String>,
    at: usize,
    /// Trump and position in the stock before the trick.
    trump: Option<String>,
    trick: Vec<Down>,
    leader: usize,
    gap: Option<usize>,
    /// Who challenged, and the place of the card.
    asked: Option<(usize, usize)>,
    /// Who has seen whose hand. From then on they can follow every card of it.
    seen: BTreeSet<(usize, usize)>,
    bids: Vec<Option<usize>>,
    won: Vec<usize>,
    side: Vec<i32>,
    extra: Vec<i32>,
    passed: BTreeSet<usize>,
    totals: Vec<i32>,
    dealer: usize,
    round: usize,
    /// Tricks that nobody won.
    discarded: usize,
}

struct Outcome {
    trump: Option<String>,
    at: usize,
    winner: Option<usize>,
    led: Option<String>,
    side: i32,
    /// Trump before each card.
    before: Vec<Option<String>>,
}

type Way = (String, Option<String>, Option<String>);

impl Referee {
    fn new(options: RuleOptions, game: &Game) -> Referee {
        let options = serde_json::to_value(options).unwrap();
        let players = game.num_players();
        let mut referee = Referee {
            challenges: options["ruleset"] == "challenges",
            classic: options["scoring"] == "classic",
            any_time: options["action_cards"] == "any_time",
            choose: options["change_rage"] == "choose",
            discard: options["action_tricks"] == "nobody",
            hands: Vec::new(),
            stock: Vec::new(),
            at: 0,
            trump: None,
            trick: Vec::new(),
            leader: 0,
            gap: None,
            asked: None,
            seen: BTreeSet::new(),
            bids: Vec::new(),
            won: Vec::new(),
            side: Vec::new(),
            extra: Vec::new(),
            passed: BTreeSet::new(),
            totals: vec![0; players],
            dealer: game.view(None).dealer,
            round: 0,
            discarded: 0,
        };
        referee.deal(game);
        referee
    }

    fn players(&self) -> usize {
        self.totals.len()
    }

    /// Take the hidden cards from the engine. Only the shuffle is trusted.
    fn deal(&mut self, game: &Game) {
        let players = self.players();
        let cards = game.snapshot();
        let text = |cards: &[Card]| cards.iter().map(Card::to_string).collect::<Vec<_>>();
        self.hands = cards.hands.iter().map(|h| text(h)).collect();
        assert!(self.hands.iter().all(|h| h.len() == 10 - self.round));
        self.stock = text(&cards.turned_up);
        self.stock.extend(text(&cards.stock).into_iter().rev());
        assert_eq!(self.stock.len() + players * (10 - self.round), 112);
        self.at = 0;
        let (trump, at) = self.turn_up(0);
        self.trump = Some(trump);
        self.at = at;
        self.leader = (self.dealer + 1) % players;
        self.trick.clear();
        self.gap = None;
        self.seen.clear();
        self.bids = vec![None; players];
        self.won = vec![0; players];
        self.side = vec![0; players];
        self.extra = vec![0; players];
        self.passed.clear();
    }

    fn turn_up(&self, mut at: usize) -> (String, usize) {
        loop {
            at += 1;
            if let Some((color, _)) = printed(&self.stock[at - 1]) {
                return (color.to_string(), at);
            }
        }
    }

    fn outcome(&self) -> Outcome {
        let (mut trump, mut at) = (self.trump.clone(), self.at);
        let mut before = Vec::new();
        let mut led = None;
        let mut side = 0;
        for down in &self.trick {
            before.push(trump.clone());
            match down.card.as_str() {
                "Out" => trump = None,
                "Change" if self.choose => trump = down.color.clone(),
                "Change" => {
                    let turned = self.turn_up(at);
                    trump = Some(turned.0);
                    at = turned.1;
                }
                "Bonus" => side += 5,
                "Mad" => side -= 5,
                "" => {}
                _ => led = led.or(down.color.clone()),
            }
        }
        before.push(trump.clone());
        // Look for a trump first, then for the led color, one number at a time
        // from the top.
        let mut winner = None;
        for color in [&trump, &led].into_iter().flatten() {
            for number in (-3..=19).rev() {
                let hits: Vec<_> = self
                    .trick
                    .iter()
                    .filter(|d| d.number == Some(number) && d.color.as_ref() == Some(color))
                    .collect();
                assert!(hits.len() <= 1, "two equal cards: {:?}", self.trick);
                winner = winner.or(hits.first().map(|d| d.player));
            }
        }
        let mut first = self.trick.iter().find(|d| !d.card.is_empty());
        if self.discard {
            first = None;
        }
        Outcome {
            trump,
            at,
            winner: winner.or(first.map(|d| d.player)),
            led,
            side,
            before,
        }
    }

    /// Every way to play a card, with whether it is legal and doubtful.
    fn ways(&self, player: usize) -> Vec<(Way, bool, bool)> {
        let outcome = self.outcome();
        let hand = &self.hands[player];
        let place = self.gap.unwrap_or(self.trick.len());
        let mut ways = BTreeSet::new();
        for card in hand {
            match card.as_str() {
                "Wild" => {
                    for color in COLORS {
                        for end in ["low", "high"] {
                            ways.insert((card.clone(), Some(color.into()), Some(end.into())));
                        }
                    }
                }
                "Change" if self.choose => {
                    for color in COLORS {
                        if outcome.before[place].as_deref() != Some(color) {
                            ways.insert((card.clone(), Some(color.into()), None));
                        }
                    }
                }
                _ => {
                    ways.insert((card.clone(), None, None));
                }
            }
        }
        let holds = |color: &str| {
            hand.iter()
                .any(|c| printed(c).is_some_and(|p| p.0 == color))
        };
        ways.into_iter()
            .map(|way| {
                let action = printed(&way.0).is_none();
                let color = match way.0.as_str() {
                    "Wild" => way.1.clone(),
                    card => printed(card).map(|p| p.0.to_string()),
                };
                let astray = match &outcome.led {
                    None => false,
                    Some(_) if action && self.any_time => false,
                    led => color != *led,
                };
                let lie = astray && holds(outcome.led.as_deref().unwrap());
                (way, !lie, astray)
            })
            .collect()
    }

    fn put(&mut self, player: usize, way: &Way) {
        let ways = self.ways(player);
        let (_, legal, astray) = ways.iter().find(|w| w.0 == *way).unwrap();
        let wilds: Vec<i32> = self
            .trick
            .iter()
            .filter(|d| d.card == "Wild" && d.color == way.1)
            .map(|d| d.number.unwrap())
            .collect();
        let number = match way.2.as_deref() {
            Some("high") => Some(1 + wilds.iter().copied().max().unwrap_or(15).max(15)),
            Some(_) => Some(wilds.iter().copied().min().unwrap_or(0).min(0) - 1),
            None => printed(&way.0).map(|p| p.1),
        };
        let doubtful = *astray && self.challenges && self.gap.is_none();
        let down = Down {
            player,
            card: way.0.clone(),
            color: way.1.clone().or(printed(&way.0).map(|p| p.0.into())),
            number,
            lie: !legal,
            doubtful,
            open: !doubtful,
            back: self.gap.and_then(|place| self.trick[place].back.clone()),
        };
        let hand = &mut self.hands[player];
        hand.remove(hand.iter().position(|c| *c == way.0).unwrap());
        match self.gap.take() {
            Some(place) => self.trick[place] = down,
            None => self.trick.push(down),
        }
        self.settle();
    }

    fn targets(&self, player: usize) -> Vec<usize> {
        if self.passed.contains(&player) || self.gap.is_some() || self.asked.is_some() {
            return Vec::new();
        }
        let doubtful = self.trick.iter().filter(|d| d.doubtful);
        doubtful
            .map(|d| d.player)
            .filter(|&p| p != player)
            .collect()
    }

    fn challenge(&mut self, player: usize, target: usize) {
        let place = self.trick.iter().position(|d| d.player == target).unwrap();
        self.trick[place].doubtful = false;
        self.asked = Some((player, place));
    }

    /// Returns whether an innocent player gave in.
    fn answer(&mut self, show: bool) -> bool {
        let (challenger, place) = self.asked.take().unwrap();
        let down = &mut self.trick[place];
        let (target, lie) = (down.player, down.lie);
        down.open = true;
        if show {
            self.seen.insert((challenger, target));
        }
        if show && !lie {
            self.points(challenger, -CHALLENGE_VALUES.wrong);
        } else {
            let card = std::mem::take(&mut down.card);
            down.back = Some((card.clone(), lie, show));
            (down.color, down.number) = (None, None);
            self.hands[target].push(card);
            self.gap = Some(place);
            let loss = if show {
                CHALLENGE_VALUES.shown
            } else {
                CHALLENGE_VALUES.gave_in
            };
            self.points(target, -loss);
            self.points(challenger, CHALLENGE_VALUES.right);
        }
        self.settle();
        !show && !lie
    }

    fn points(&mut self, player: usize, points: i32) {
        self.extra[player] += points;
        self.totals[player] += points;
    }

    fn window(&self) -> bool {
        self.trick.len() == self.players() && self.gap.is_none() && self.asked.is_none()
    }

    fn waiting(&self) -> Vec<usize> {
        let players = self.players();
        if let Some(place) = self.gap.or(self.asked.map(|a| a.1)) {
            return vec![self.trick[place].player];
        }
        if let Some(step) = (1..=players).find(|s| self.bids[(self.dealer + s) % players].is_none())
        {
            return vec![(self.dealer + step) % players];
        }
        if self.window() {
            let open = |&p: &usize| !self.targets(p).is_empty();
            return (0..players).filter(open).collect();
        }
        if self.hands.iter().all(Vec::is_empty) {
            return Vec::new();
        }
        vec![(self.leader + self.trick.len()) % players]
    }

    fn settle(&mut self) {
        if !self.window() || !self.waiting().is_empty() {
            return;
        }
        let outcome = self.outcome();
        assert!(self.discard || outcome.winner.is_some());
        if let Some(winner) = outcome.winner {
            self.won[winner] += 1;
            self.side[winner] += outcome.side;
            self.leader = winner;
        } else {
            self.discarded += 1;
        }
        self.trump = outcome.trump;
        self.at = outcome.at;
        self.trick.clear();
        self.passed.clear();
        if self.hands[0].is_empty() {
            for player in 0..self.players() {
                let (bid, won) = (self.bids[player].unwrap(), self.won[player]);
                let hit = match (self.classic, bid == won, bid) {
                    (false, true, _) => 10,
                    (false, false, _) => -5,
                    (true, true, 0) => 5,
                    (true, true, _) => 10,
                    (true, false, _) => 0,
                };
                self.totals[player] += won as i32 + hit + self.side[player];
            }
        }
    }

    fn agree(&self, game: &Game) {
        let view = serde_json::to_value(game.view(None)).unwrap();
        let outcome = self.outcome();
        assert_eq!(view["waiting_for"], json!(self.waiting()), "{view}");
        assert_eq!(view["trump"], json!(outcome.trump));
        assert_eq!(view["led"], json!(outcome.led));
        assert_eq!(view["winning"], json!(outcome.winner));
        assert_eq!(view["tricks_won"], json!(self.won));
        assert_eq!(view["challenge_points"], json!(self.extra));
        assert_eq!(view["totals"], json!(self.totals));
        let trick: Vec<&str> = self.trick.iter().map(|d| d.card.as_str()).collect();
        let seen: Vec<&str> = view["trick"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["card"].as_str().unwrap_or(""))
            .collect();
        assert_eq!(seen, trick);
        for (down, seen) in self.trick.iter().zip(view["trick"].as_array().unwrap()) {
            if down.card == "Wild" {
                let named = json!({"color": down.color, "number": down.number});
                assert_eq!(seen["named"], named);
            }
        }
        let numbers: Vec<_> = game
            .view(None)
            .trick
            .iter()
            .filter_map(
                |p| match p.named.and_then(|n| n.number.map(|at| (n.color, at))) {
                    Some(wild) => Some(wild),
                    None => p.card.and_then(|c| Some((c.color()?, c.value()? as i8))),
                },
            )
            .collect();
        for (at, card) in numbers.iter().enumerate() {
            assert!(
                !numbers[..at].contains(card),
                "two equal cards: {numbers:?}"
            );
        }
        assert!(
            view["seen_hands"]
                .as_array()
                .unwrap()
                .iter()
                .all(Value::is_null)
        );
        self.agree_on_verdicts(game, None);
        let asked = self
            .asked
            .map(|(who, place)| json!({"challenger": who, "target": self.trick[place].player}));
        assert_eq!(view["challenge"], json!(asked));
        assert_eq!(view["phase"] == "answer", asked.is_some());
        // Every card is somewhere, once.
        let cards = game.snapshot();
        let mut all: Vec<Card> = cards.hands.iter().flatten().copied().collect();
        all.extend(cards.stock.iter().chain(&cards.turned_up));
        let finished = cards.tricks.iter().flat_map(|t| &t.plays);
        all.extend(finished.chain(&cards.trick).filter_map(|p| p.card));
        all.sort();
        let mut deck = rage_core::card::standard_deck();
        deck.sort();
        assert_eq!(all, deck);
        // Cards turned up and put back are still in the place they came from.
        let left = self.stock.len() - outcome.at;
        let top: Vec<String> = cards
            .stock
            .iter()
            .rev()
            .take(left)
            .map(Card::to_string)
            .collect();
        assert_eq!(top, self.stock[outcome.at..]);

        for player in 0..self.players() {
            let mine = game.view(Some(player));
            assert_eq!(mine.can_challenge, self.targets(player));
            for (other, shown) in mine.seen_hands.iter().enumerate() {
                let text = |h: &Vec<Card>| h.iter().map(Card::to_string).collect::<Vec<_>>();
                let mut shown = shown.as_ref().map(text);
                let known = self.seen.contains(&(player, other));
                let mut hand = known.then(|| self.hands[other].clone());
                shown.iter_mut().for_each(|h| h.sort());
                hand.iter_mut().for_each(|h| h.sort());
                assert_eq!(shown, hand);
            }
            self.agree_on_verdicts(game, Some(player));
            let turn = self.asked.is_none()
                && !self.window()
                && self.waiting() == [player]
                && self.bids[self.dealer].is_some();
            let mut expected: BTreeSet<_> = BTreeSet::new();
            if turn {
                for (way, legal, astray) in self.ways(player) {
                    if legal || (self.challenges && self.gap.is_none()) {
                        let doubtful = astray && self.challenges && self.gap.is_none();
                        expected.insert((way, legal, doubtful));
                    }
                }
            }
            let offered: BTreeSet<_> = mine
                .choices
                .iter()
                .map(|c| {
                    (
                        way(&serde_json::to_value(c).unwrap()),
                        c.legal,
                        c.suspicious,
                    )
                })
                .collect();
            assert_eq!(offered.len(), mine.choices.len());
            assert_eq!(offered, expected);
        }
    }

    /// What a viewer may know about each card of the trick.
    fn agree_on_verdicts(&self, game: &Game, viewer: Option<usize>) {
        let view = serde_json::to_value(game.view(viewer)).unwrap();
        for (down, seen) in self.trick.iter().zip(view["trick"].as_array().unwrap()) {
            let own = viewer == Some(down.player);
            let known = !down.card.is_empty() && (down.open || own);
            assert_eq!(seen["legal"], json!(known.then_some(!down.lie)), "{view}");
            let back = down.back.as_ref().map(|(card, lie, shown)| {
                assert_eq!(seen["answer"], if *shown { "shown" } else { "gave_in" });
                (card.as_str(), (*shown || own).then_some(!lie))
            });
            let returned = &seen["returned"];
            assert_eq!(returned["card"], json!(back.map(|b| b.0)));
            assert_eq!(returned["legal"], json!(back.and_then(|b| b.1)));
        }
    }

    /// While a challenge waits for an answer no card can be played.
    fn refuse_everything(&self, game: &mut Game) {
        let player = self.waiting()[0];
        for (way, ..) in self.ways(player) {
            for replace in [false, true] {
                assert!(game.apply(action(player, &way, replace)).is_err());
            }
        }
    }

    /// Try every card of the pack in every way: the engine takes only those the
    /// referee allows.
    fn try_everything(&self, game: &mut Game) {
        let player = self.waiting()[0];
        let allowed: BTreeSet<Way> = self
            .ways(player)
            .into_iter()
            .filter(|w| w.1 || (self.challenges && self.gap.is_none()))
            .map(|w| w.0)
            .collect();
        let before = game.snapshot();
        for index in 0..101 {
            let card = Card::from_index(index).to_string();
            let colors = COLORS.map(|c| Some(c.to_string()));
            for color in std::iter::once(None).chain(colors) {
                for end in [None, Some("low"), Some("high")] {
                    let way = (card.clone(), color.clone(), end.map(String::from));
                    if allowed.contains(&way) || (color.is_none() && end.is_some()) {
                        continue;
                    }
                    let refused = game.apply(action(player, &way, self.gap.is_some()));
                    assert!(refused.is_err(), "{way:?} was accepted");
                }
            }
        }
        assert_eq!(game.snapshot(), before);
    }
}

fn way(choice: &Value) -> Way {
    let text = |v: &Value| v.as_str().map(String::from);
    let named = &choice["named"];
    (
        text(&choice["card"]).unwrap(),
        text(&named["color"]),
        text(&named["end"]),
    )
}

fn action(player: usize, way: &Way, replace: bool) -> PlayerAction {
    let kind = if replace { "replace" } else { "play" };
    let mut action = json!({"type": kind, "player": player, "card": way.0});
    if let Some(color) = &way.1 {
        action["named"] = json!({"color": color});
        if let Some(end) = &way.2 {
            action["named"]["end"] = json!(end);
        }
    }
    serde_json::from_value(action).unwrap()
}

#[test]
fn random_games_agree_with_the_referee() {
    let (mut illegal, mut replaced_wilds, mut two_wilds, mut lost_trump) = (0, 0, 0, 0);
    let (mut innocent, mut discarded) = (0, 0);
    for (number, options) in RuleOptions::all().into_iter().enumerate() {
        for players in 2..=8 {
            for repeat in 0..3 {
                let seed = (number * 100 + players * 10 + repeat) as u64;
                let mut rng = StdRng::seed_from_u64(seed);
                let names = vec![String::new(); players];
                let mut game = Game::new(options, names, seed).unwrap();
                let mut referee = Referee::new(options, &game);
                let mut moves = 0;
                while !game.is_over() {
                    moves += 1;
                    assert!(moves < 3000, "the game goes on forever");
                    referee.agree(&game);
                    if game.phase() == Phase::RoundOver {
                        game.apply(PlayerAction::ContinueToNextRound).unwrap();
                        referee.round += 1;
                        referee.dealer = (referee.dealer + 1) % players;
                        referee.deal(&game);
                        continue;
                    }
                    let doubters: Vec<usize> = (0..players)
                        .filter(|&p| !referee.targets(p).is_empty())
                        .collect();
                    if !doubters.is_empty() && rng.random_range(0..3) == 0 {
                        let player = doubters[rng.random_range(0..doubters.len())];
                        let targets = referee.targets(player);
                        let target = targets[rng.random_range(0..targets.len())];
                        game.apply(PlayerAction::Challenge { player, target })
                            .unwrap();
                        referee.challenge(player, target);
                        continue;
                    }
                    let waiting = referee.waiting();
                    let player = waiting[rng.random_range(0..waiting.len())];
                    match game.phase() {
                        Phase::Bid => {
                            let tricks = rng.random_range(0..=10 - referee.round);
                            game.apply(PlayerAction::Bid { player, tricks }).unwrap();
                            referee.bids[player] = Some(tricks);
                        }
                        Phase::Answer => {
                            for other in 0..players {
                                let pass = PlayerAction::Pass { player: other };
                                let show = PlayerAction::Answer {
                                    player: other,
                                    show: true,
                                };
                                assert!(game.apply(pass).is_err());
                                assert!(other == player || game.apply(show).is_err());
                                for target in 0..players {
                                    let more = PlayerAction::Challenge {
                                        player: other,
                                        target,
                                    };
                                    assert!(game.apply(more).is_err());
                                }
                            }
                            referee.refuse_everything(&mut game);
                            let show = rng.random();
                            game.apply(PlayerAction::Answer { player, show }).unwrap();
                            innocent += usize::from(referee.answer(show));
                        }
                        Phase::ChallengeWindow => {
                            game.apply(PlayerAction::Pass { player }).unwrap();
                            referee.passed.insert(player);
                            referee.settle();
                        }
                        _ => {
                            if moves % 40 == 0 {
                                referee.try_everything(&mut game);
                            }
                            let replacing = referee.gap.is_some();
                            let mut ways = referee.ways(player);
                            if replacing || !referee.challenges {
                                ways.retain(|w| w.1);
                            }
                            // Action cards make the interesting tricks.
                            let actions: Vec<_> = ways
                                .iter()
                                .filter(|w| printed(&w.0.0).is_none())
                                .cloned()
                                .collect();
                            if !actions.is_empty() && rng.random_range(0..4) > 0 {
                                ways = actions;
                            }
                            let (way, legal, _) = &ways[rng.random_range(0..ways.len())];
                            game.apply(action(player, way, replacing)).unwrap();
                            illegal += usize::from(!legal);
                            replaced_wilds += usize::from(replacing && way.0 == "Wild");
                            referee.put(player, way);
                            let wilds = referee.trick.iter().filter(|d| d.card == "Wild");
                            two_wilds += usize::from(wilds.count() == 2);
                            lost_trump += usize::from(referee.trump.is_none());
                        }
                    }
                }
                referee.agree(&game);
                discarded += referee.discarded;
                let best = referee.totals.iter().max().unwrap();
                let winners: Vec<usize> = (0..players)
                    .filter(|&p| referee.totals[p] == *best)
                    .collect();
                assert_eq!(game.winners(), winners);
                let one_more = PlayerAction::Pass { player: 0 };
                assert_eq!(game.apply(one_more), Err(GameError::GameOver));
                assert!(game.history().verify().unwrap());
            }
        }
    }
    let seen = (illegal, replaced_wilds, two_wilds, lost_trump, innocent);
    assert!(illegal > 1000 && replaced_wilds > 20, "{seen:?}");
    assert!(innocent > 300 && discarded > 100, "{seen:?} {discarded}");
    assert!(two_wilds > 50 && lost_trump > 1000, "{seen:?}");
}
