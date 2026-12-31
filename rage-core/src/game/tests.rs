//! Scripted tricks, with hands and stock set by hand.

use super::*;
use crate::card::parse_cards;
use crate::rules::CHALLENGE_VALUES;
use crate::strategies::strategies_for;

const SHOWN: i32 = CHALLENGE_VALUES.shown;
const GAVE_IN: i32 = CHALLENGE_VALUES.gave_in;
const RIGHT: i32 = CHALLENGE_VALUES.right;
const WRONG: i32 = CHALLENGE_VALUES.wrong;

fn challenges() -> RuleOptions {
    RuleOptions {
        ruleset: Ruleset::Challenges,
        ..RuleOptions::default()
    }
}

/// A round with these hands, where player 0 leads and everyone bid zero. The
/// next card of the stock comes first.
fn rig(rules: RuleOptions, trump: Color, hands: &[&str], stock: &str) -> Game {
    let players = hands.len();
    let names = (0..players).map(|p| format!("P{p}")).collect();
    let mut game = Game::new(rules, names, 1).unwrap();
    let round = &mut game.round;
    round.hands = hands.iter().map(|h| parse_cards(h).unwrap()).collect();
    round.index = Rules::NUM_ROUNDS - round.hands[0].len();
    round.dealer = players - 1;
    let mut cards = parse_cards(stock).unwrap();
    cards.reverse();
    round.stock = Stock {
        cards,
        turned: vec![Card::number(0, trump)],
        buried: 0,
        taken: 1,
    };
    round.deepest = 1;
    round.table = TrickState::new(Some(trump));
    round.start_trick(0);
    game.current = 0;
    for player in 0..players {
        game.apply(PlayerAction::Bid { player, tricks: 0 }).unwrap();
    }
    game
}

/// `7R`, `Wild:red:high` or `Change:green`.
fn card(text: &str) -> (Card, Option<Name>) {
    let mut parts = text.split(':');
    let card = parts.next().unwrap().parse().unwrap();
    let color = parts
        .next()
        .and_then(|text| Color::ALL.into_iter().find(|c| c.to_string() == text));
    let end = parts
        .next()
        .map(|end| if end == "high" { End::High } else { End::Low });
    (card, color.map(|color| Name { color, end }))
}

fn play(game: &mut Game, text: &str) {
    let player = game.current_player().unwrap();
    let (card, named) = card(text);
    game.apply(PlayerAction::Play {
        player,
        card,
        named,
    })
    .unwrap_or_else(|e| panic!("{text}: {e}"));
}

fn replace(game: &mut Game, text: &str) {
    let player = game.current_player().unwrap();
    let (card, named) = card(text);
    game.apply(PlayerAction::Replace {
        player,
        card,
        named,
    })
    .unwrap_or_else(|e| panic!("{text}: {e}"));
}

fn refuse(game: &mut Game, action: PlayerAction) -> GameError {
    let before = game.snapshot();
    let error = game.apply(action).unwrap_err();
    assert_eq!(game.snapshot(), before);
    error
}

fn refuse_play(game: &mut Game, text: &str) -> GameError {
    let (card, named) = card(text);
    let player = game.current_player().unwrap();
    refuse(
        game,
        PlayerAction::Play {
            player,
            card,
            named,
        },
    )
}

fn challenge(game: &mut Game, player: usize, target: usize) {
    game.apply(PlayerAction::Challenge { player, target })
        .unwrap();
}

fn answer(game: &mut Game, show: bool) {
    let player = game.current_player().unwrap();
    game.apply(PlayerAction::Answer { player, show }).unwrap();
}

/// Challenge a card and have its player show their hand.
fn test(game: &mut Game, player: usize, target: usize) {
    challenge(game, player, target);
    answer(game, true);
}

fn pass(game: &mut Game, player: usize) {
    game.apply(PlayerAction::Pass { player }).unwrap();
}

/// The numbers of the Wilds and number cards on the table, by seat.
fn numbers(game: &Game) -> Vec<Option<i8>> {
    game.view(None)
        .trick
        .iter()
        .map(|p| p.named.and_then(|n| n.number))
        .collect()
}

#[test]
fn bids_go_around_from_the_dealers_left() {
    let names = (0..3).map(|p| p.to_string()).collect();
    let mut game = Game::new(RuleOptions::default(), names, 4).unwrap();
    let dealer = game.view(None).dealer;
    for step in 1..=3 {
        let player = (dealer + step) % 3;
        assert_eq!(game.phase(), Phase::Bid);
        assert_eq!(game.waiting_for(), [player]);
        let other = (player + 1) % 3;
        let early = PlayerAction::Bid {
            player: other,
            tricks: 1,
        };
        assert_eq!(refuse(&mut game, early), GameError::NotYourTurn);
        let high = PlayerAction::Bid { player, tricks: 11 };
        assert_eq!(
            refuse(&mut game, high),
            GameError::BidTooHigh { bid: 11, max: 10 }
        );
        // Bids may add up to anything, the number of tricks included.
        let tricks = if step == 1 { 10 } else { 0 };
        game.apply(PlayerAction::Bid { player, tricks }).unwrap();
        assert_eq!(game.view(None).bids[player], Some(tricks));
    }
    assert_eq!(game.phase(), Phase::Play);
    assert_eq!(game.current_player(), Some((dealer + 1) % 3));
}

#[test]
fn fair_play_refuses_a_card_that_does_not_follow() {
    let mut game = rig(
        RuleOptions::default(),
        Color::Blue,
        &["7R 1G", "3R 9G", "9P Mad"],
        "",
    );
    play(&mut game, "7R");
    assert_eq!(
        refuse_play(&mut game, "9G"),
        GameError::MustFollow(Color::Red)
    );
    assert_eq!(
        refuse_play(&mut game, "5R"),
        GameError::CardNotInHand("5R".parse().unwrap())
    );
    let view = game.view(Some(1));
    assert_eq!(view.choices.len(), 1);
    assert!(!view.choices[0].suspicious);
    assert!(game.view(Some(2)).choices.is_empty());
    play(&mut game, "3R");
    play(&mut game, "Mad");
    let view = game.view(None);
    assert_eq!((view.leader, view.tricks_won), (0, vec![1, 0, 0]));
    assert_eq!(view.mad_won, [1, 0, 0]);
    assert_eq!(view.tricks[0].winner, Some(0));
    assert!(view.tricks[0].plays.iter().all(|p| !p.suspicious));
}

#[test]
fn a_change_turns_up_cards_until_a_number() {
    let mut game = rig(
        RuleOptions::default(),
        Color::Blue,
        &["7R 1G", "Change 9G", "4Y 2G"],
        "Mad Wild 6Y 3G",
    );
    play(&mut game, "7R");
    play(&mut game, "Change");
    let view = game.view(None);
    assert_eq!(view.trump, Some(Color::Yellow));
    assert_eq!(view.turned_up, parse_cards("0B Mad Wild 6Y").unwrap());
    assert_eq!(view.trick[1].turned_up, parse_cards("Mad Wild 6Y").unwrap());
    assert_eq!(view.stock_count, 1);
    play(&mut game, "4Y");
    let view = game.view(None);
    assert_eq!(
        view.tricks[0].winner,
        Some(2),
        "the new trump counts at once"
    );
    assert_eq!(view.trump, Some(Color::Yellow), "and stays");
}

#[test]
fn an_out_lasts_for_the_round_until_a_change() {
    let mut game = rig(
        RuleOptions::default(),
        Color::Blue,
        &["7R 8R 1P", "Out Mad 9G", "9B 3B Change"],
        "4Y 3G",
    );
    play(&mut game, "7R");
    play(&mut game, "Out");
    let view = game.view(None);
    assert_eq!(view.trump, None);
    assert!(view.turned_up.is_empty(), "they go under the stock");
    assert_eq!(view.stock_count, 3);
    play(&mut game, "9B");
    assert_eq!(game.view(None).tricks[0].winner, Some(0));
    assert_eq!(game.view(None).trump, None);
    play(&mut game, "8R");
    play(&mut game, "Mad");
    play(&mut game, "3B");
    assert_eq!(game.view(None).tricks[1].winner, Some(0));
    play(&mut game, "1P");
    play(&mut game, "9G");
    play(&mut game, "Change");
    let last = game.history().rounds[0].tricks[2].clone();
    assert_eq!((last.trump, last.winner), (Some(Color::Yellow), Some(0)));
}

#[test]
fn a_chosen_trump_must_differ_from_the_present_one() {
    let options = RuleOptions {
        change_rage: ChangeRage::Choose,
        ..RuleOptions::default()
    };
    let hands = ["Change Out", "Change Change", "5B 6B"];
    let mut game = rig(options, Color::Blue, &hands, "4Y");
    assert_eq!(
        refuse_play(&mut game, "Change"),
        GameError::NameNeeded(Card::CHANGE)
    );
    assert_eq!(
        refuse_play(&mut game, "Change:blue"),
        GameError::SameTrump(Color::Blue)
    );
    assert_eq!(
        refuse_play(&mut game, "Change:red:high"),
        GameError::NameNotWanted(Card::CHANGE)
    );
    assert_eq!(
        refuse_play(&mut game, "Out:red"),
        GameError::NameNotWanted(Card::OUT)
    );
    assert_eq!(game.view(Some(0)).choices.len(), 5 + 1);
    play(&mut game, "Change:green");
    assert_eq!(game.view(None).stock_count, 1, "nothing is turned up");
    play(&mut game, "Change:blue");
    play(&mut game, "5B");
    assert_eq!(game.view(None).tricks[0].winner, Some(2));
    play(&mut game, "6B");
    play(&mut game, "Out");
    // With no trump, any color is new.
    assert_eq!(game.view(Some(1)).choices.len(), 6);
}

#[test]
fn a_wild_is_named_with_a_color_and_an_end() {
    let hands = ["7R 1G", "3R Wild", "9P Wild"];
    let mut game = rig(RuleOptions::default(), Color::Blue, &hands, "");
    play(&mut game, "7R");
    assert_eq!(
        refuse_play(&mut game, "Wild:red"),
        GameError::NameNeeded(Card::WILD)
    );
    assert_eq!(
        refuse_play(&mut game, "Wild"),
        GameError::NameNeeded(Card::WILD)
    );
    // It may follow even from a hand that holds the color, but not leave it.
    assert_eq!(
        refuse_play(&mut game, "Wild:blue:high"),
        GameError::MustFollow(Color::Red)
    );
    let numbers_of = |game: &Game, color: Color| {
        let wild = game.view(None).wild_numbers[color as usize];
        assert_eq!(wild.color, color);
        (wild.low, wild.high)
    };
    play(&mut game, "Wild:red:high");
    assert_eq!(numbers_of(&game, Color::Red), (-1, 17));
    assert_eq!(numbers_of(&game, Color::Blue), (-1, 16));
    play(&mut game, "Wild:red:high");
    let trick = &game.view(None).tricks[0];
    assert_eq!(trick.winner, Some(2));
    assert_eq!(trick.plays[2].named.unwrap().number, Some(17));
}

#[test]
fn leading_a_wild_sets_the_led_color() {
    let hands = ["Wild 1G", "3R 5B", "9R 15R"];
    let mut game = rig(RuleOptions::default(), Color::Blue, &hands, "");
    play(&mut game, "Wild:red:low");
    assert_eq!(game.view(None).led, Some(Color::Red));
    assert_eq!(
        refuse_play(&mut game, "5B"),
        GameError::MustFollow(Color::Red)
    );
    play(&mut game, "3R");
    play(&mut game, "9R");
    assert_eq!(game.view(None).tricks[0].winner, Some(2));
}

#[test]
fn a_caught_player_pays_at_once_and_plays_another_card() {
    let hands = ["7R 1G", "3R 9G", "9R 2G"];
    let mut game = rig(challenges(), Color::Green, &hands, "");
    play(&mut game, "7R");

    let own = game.view(Some(1));
    let illegal = own.choices.iter().find(|c| c.card.to_string() == "9G");
    assert!(!illegal.unwrap().legal && illegal.unwrap().suspicious);
    play(&mut game, "9G");
    assert_eq!(game.view(Some(1)).trick[1].legal, Some(false));
    for viewer in [None, Some(0), Some(2)] {
        let seen = game.view(viewer).trick[1].clone();
        assert!(seen.suspicious);
        assert_eq!(seen.legal, None, "only the player knows");
    }
    assert_eq!(game.view(Some(0)).can_challenge, [1]);
    assert_eq!(game.view(Some(2)).can_challenge, [1]);
    assert!(game.view(Some(1)).can_challenge.is_empty());
    assert!(game.view(None).can_challenge.is_empty());

    // Later cards stay where they are.
    play(&mut game, "9R");
    assert_eq!(game.phase(), Phase::ChallengeWindow);
    assert_eq!(game.waiting_for(), [0, 2]);
    test(&mut game, 0, 1);
    let view = game.view(None);
    assert_eq!((view.phase, view.current_player), (Phase::Replace, Some(1)));
    assert_eq!(view.totals, [RIGHT, -SHOWN, 0]);
    assert_eq!(view.challenge_points, [RIGHT, -SHOWN, 0]);
    assert_eq!(view.trick[1].card, None);
    assert_eq!(view.trick[1].challenged_by, Some(0));
    assert_eq!(view.known_cards[1], parse_cards("9G").unwrap());
    assert_eq!(view.hand_sizes, [1, 2, 1]);
    assert_eq!(view.winning, Some(2));

    // Only legal cards can take its place.
    let choices = game.view(Some(1)).choices;
    assert_eq!(choices.len(), 1);
    assert_eq!(choices[0].card.to_string(), "3R");
    let again = PlayerAction::Replace {
        player: 1,
        card: "9G".parse().unwrap(),
        named: None,
    };
    assert_eq!(refuse(&mut game, again), GameError::MustFollow(Color::Red));
    let busy = PlayerAction::Challenge {
        player: 2,
        target: 1,
    };
    assert_eq!(refuse(&mut game, busy), GameError::NothingToChallenge);
    replace(&mut game, "3R");
    let view = game.view(None);
    assert_eq!(
        view.tricks[0].winner,
        Some(2),
        "nothing is left to challenge"
    );
    let play = &view.tricks[0].plays[1];
    assert_eq!(play.returned.unwrap().card.to_string(), "9G");
    assert_eq!((play.player, play.legal), (1, Some(true)));
    assert_eq!(view.known_cards[1], parse_cards("9G").unwrap());
}

#[test]
fn a_wrong_challenge_costs_the_challenger_and_settles_the_play() {
    let hands = ["7R 1G", "3B 9G", "9P 2G", "8R 3G"];
    let mut game = rig(challenges(), Color::Green, &hands, "");
    play(&mut game, "7R");
    play(&mut game, "9G");
    test(&mut game, 3, 1);
    let view = game.view(None);
    assert_eq!(view.phase, Phase::Play);
    assert_eq!(view.totals, [0, 0, 0, -WRONG]);
    assert_eq!(view.trick[1].legal, Some(true));
    assert_eq!(view.trick[1].card, Some("9G".parse().unwrap()));
    for player in [0, 2, 3] {
        assert!(game.view(Some(player)).can_challenge.is_empty());
    }
    play(&mut game, "9P");
    play(&mut game, "8R");
    // Everyone but player 2 may still doubt that one.
    assert_eq!(game.waiting_for(), [0, 1, 3]);
    let early = PlayerAction::Play {
        player: 1,
        card: "3B".parse().unwrap(),
        named: None,
    };
    assert!(matches!(refuse(&mut game, early), GameError::WrongPhase(_)));
    pass(&mut game, 3);
    assert_eq!(game.waiting_for(), [0, 1]);
    let again = PlayerAction::Pass { player: 3 };
    assert_eq!(refuse(&mut game, again), GameError::AlreadyPassed);
    let late = PlayerAction::Challenge {
        player: 3,
        target: 2,
    };
    assert_eq!(refuse(&mut game, late), GameError::AlreadyPassed);
    let own = PlayerAction::Pass { player: 2 };
    assert_eq!(refuse(&mut game, own), GameError::NothingToChallenge);
    pass(&mut game, 0);
    assert_eq!(
        game.timeout_action(1).unwrap(),
        Some(PlayerAction::Pass { player: 1 })
    );
    assert_eq!(game.timeout_action(0).unwrap(), None);
    pass(&mut game, 1);
    assert_eq!(game.view(None).tricks[0].winner, Some(1));
    assert_eq!(game.view(None).tricks[0].plays[2].legal, None);
}

#[test]
fn only_leaving_the_led_color_is_suspicious() {
    let hands = ["Mad 1G", "Bonus 9G", "7R 2G", "Wild 8R"];
    let mut game = rig(challenges(), Color::Green, &hands, "");
    // No color is led yet, so anything goes.
    for text in ["Mad", "Bonus", "7R", "Wild:red:low"] {
        play(&mut game, text);
        if game.phase() == Phase::Play && !game.view(None).trick.is_empty() {
            assert!(!game.view(None).trick.last().unwrap().suspicious);
        }
    }
    assert_eq!(game.view(None).tricks.len(), 1, "no challenge window");
    let nothing = PlayerAction::Challenge {
        player: 0,
        target: 2,
    };
    assert_eq!(refuse(&mut game, nothing), GameError::NothingToChallenge);
}

#[test]
fn action_cards_are_beyond_suspicion_if_they_are_always_allowed() {
    let options = RuleOptions {
        action_cards: ActionCards::AnyTime,
        ..challenges()
    };
    let hands = ["7R 1G", "Mad 9R", "Wild 9R", "5B 8R"];
    let mut game = rig(options, Color::Green, &hands, "");
    play(&mut game, "7R");
    play(&mut game, "Mad");
    play(&mut game, "Wild:blue:high");
    assert!(game.view(None).trick.iter().all(|p| !p.suspicious));
    play(&mut game, "5B");
    assert_eq!(game.view(Some(0)).can_challenge, [3]);
}

#[test]
fn only_the_challenger_sees_the_hand() {
    let hands = ["7R 1G 2P", "3R 9G Mad", "9R 2G 4P"];
    let mut game = rig(challenges(), Color::Green, &hands, "");
    play(&mut game, "7R");
    play(&mut game, "9G");
    challenge(&mut game, 2, 1);

    // Everything waits for the answer.
    let view = game.view(None);
    assert_eq!((view.phase, view.waiting_for), (Phase::Answer, vec![1]));
    let asked = view.challenge.unwrap();
    assert_eq!((asked.challenger, asked.target), (2, 1));
    assert_eq!(view.trick[1].legal, None);
    assert_eq!(view.totals, [0, 0, 0]);
    assert!(game.view(Some(1)).choices.is_empty());
    assert!(matches!(
        refuse_play(&mut game, "3R"),
        GameError::WrongPhase(_)
    ));
    let other = PlayerAction::Answer {
        player: 2,
        show: true,
    };
    refuse(&mut game, other);
    // Running out of time shows the hand, so that it hints at nothing.
    assert_eq!(
        game.timeout_action(1).unwrap(),
        Some(PlayerAction::Answer {
            player: 1,
            show: true
        })
    );

    answer(&mut game, true);
    let hand = |game: &Game, viewer| game.view(viewer).seen_hands[1].clone();
    assert_eq!(hand(&game, Some(2)), parse_cards("3R Mad 9G").ok());
    for viewer in [None, Some(0), Some(1)] {
        assert_eq!(hand(&game, viewer), None);
        assert_eq!(game.view(viewer).known_cards[1], parse_cards("9G").unwrap());
        let returned = game.view(viewer).trick[1].returned.unwrap();
        assert_eq!(returned.legal, Some(false), "the verdict is for all");
    }
    replace(&mut game, "3R");
    assert_eq!(hand(&game, Some(2)), parse_cards("Mad 9G").ok());
    refuse(&mut game, other);
}

#[test]
fn giving_in_does_not_tell_whether_the_play_was_legal() {
    let table = |hand: &str| {
        let hands = ["7R 1G 2P", hand, "9R 2G 4P"];
        let mut game = rig(challenges(), Color::Green, &hands, "");
        play(&mut game, "7R");
        play(&mut game, "9G");
        challenge(&mut game, 2, 1);
        answer(&mut game, false);
        game
    };
    let (mut liar, mut innocent) = (table("3R 9G Mad"), table("3B 9G Mad"));
    for viewer in [None, Some(0), Some(2)] {
        let view = innocent.view(viewer);
        assert_eq!(view, liar.view(viewer));
        assert_eq!(view.phase, Phase::Replace);
        assert_eq!(view.challenge_points, [0, -GAVE_IN, RIGHT]);
        assert_eq!(view.trick[1].answer, Some(Answer::GaveIn));
        assert_eq!(view.trick[1].returned.unwrap().legal, None);
        assert!(view.seen_hands.iter().all(Option::is_none));
    }
    let own = |game: &Game| game.view(Some(1)).trick[1].returned.unwrap().legal;
    assert_eq!((own(&liar), own(&innocent)), (Some(false), Some(true)));

    // An innocent player may put the same card back.
    assert_eq!(innocent.view(Some(1)).choices.len(), 3);
    replace(&mut innocent, "9G");
    assert!(innocent.view(None).known_cards[1].is_empty());
    assert!(innocent.view(Some(2)).can_challenge.is_empty());
    assert_eq!(innocent.view(Some(1)).choices.len(), 0);
    let reputation = |game: &Game| game.with_strategy_view(0, |v| v.reputations[1]);
    assert_eq!(reputation(&innocent).proven_honest, 1);
    replace(&mut liar, "3R");
    assert_eq!(reputation(&liar).proven_lies, 1);
}

#[test]
fn undoing_a_change_puts_its_cards_back() {
    let hands = ["7R 1G", "3R Change", "Change 9Y", "4B 2G"];
    let mut game = rig(challenges(), Color::Green, &hands, "Mad 6Y 5B 3G");
    play(&mut game, "7R");
    play(&mut game, "Change");
    assert_eq!(game.view(None).trump, Some(Color::Yellow));
    play(&mut game, "Change");
    assert_eq!(game.view(None).trump, Some(Color::Blue));
    test(&mut game, 0, 1);

    // The later Change now turns up the first cards instead. The next one has
    // been seen by everyone, and nothing new has.
    let view = game.view(None);
    assert_eq!(view.trump, Some(Color::Yellow));
    assert_eq!(view.turned_up, parse_cards("0G Mad 6Y").unwrap());
    assert_eq!(view.stock_known, parse_cards("5B").unwrap());
    assert_eq!(view.trick[2].turned_up, parse_cards("Mad 6Y").unwrap());
    assert_eq!(view.stock_count, 2);
    replace(&mut game, "3R");
    assert_eq!(game.view(None).trump, Some(Color::Yellow));
    test(&mut game, 3, 2);
    assert_eq!(game.view(None).totals, [RIGHT, -SHOWN, 0, -WRONG]);
}

#[test]
fn undoing_the_only_change_brings_the_old_trump_back() {
    let hands = ["7R 1G", "3R Change", "4G 9Y"];
    let mut game = rig(challenges(), Color::Green, &hands, "6Y 5B");
    play(&mut game, "7R");
    play(&mut game, "Change");
    play(&mut game, "4G");
    test(&mut game, 2, 1);
    let view = game.view(None);
    assert_eq!((view.trump, view.winning), (Some(Color::Green), Some(2)));
    assert_eq!(view.stock_known, parse_cards("6Y").unwrap());
    replace(&mut game, "3R");
    pass(&mut game, 0);
    pass(&mut game, 1);
    assert_eq!(game.view(None).tricks[0].winner, Some(2));
    // Played again, it turns up the same card.
    play(&mut game, "9Y");
    play(&mut game, "1G");
    play(&mut game, "Change");
    assert_eq!(game.phase(), Phase::ChallengeWindow);
    assert_eq!(game.view(None).trump, Some(Color::Yellow));
}

#[test]
fn undoing_an_out_brings_the_trump_and_its_cards_back() {
    let hands = ["7R 1G", "3R Out", "4G 9Y"];
    let mut game = rig(challenges(), Color::Green, &hands, "6Y 5B");
    play(&mut game, "7R");
    play(&mut game, "Out");
    play(&mut game, "4G");
    assert_eq!(game.view(None).winning, Some(0));
    assert!(game.view(None).turned_up.is_empty());
    test(&mut game, 0, 1);
    let view = game.view(None);
    assert_eq!((view.trump, view.winning), (Some(Color::Green), Some(2)));
    assert_eq!(view.turned_up, parse_cards("0G").unwrap());
    assert!(view.stock_known.is_empty());
}

#[test]
fn a_chosen_trump_stands_when_an_earlier_card_goes() {
    let options = RuleOptions {
        change_rage: ChangeRage::Choose,
        ..challenges()
    };
    let hands = ["7R 1G", "3R Change", "Change 9Y"];
    let mut game = rig(options, Color::Green, &hands, "");
    play(&mut game, "7R");
    play(&mut game, "Change:blue");
    play(&mut game, "Change:green");
    test(&mut game, 0, 1);
    assert_eq!(game.view(None).trump, Some(Color::Green));
}

#[test]
fn a_wild_keeps_its_number_when_another_is_taken_back() {
    let hands = ["7R 1G", "3R Wild", "Wild 9Y", "8R 2G"];
    let mut game = rig(challenges(), Color::Green, &hands, "");
    play(&mut game, "7R");
    play(&mut game, "Wild:blue:high");
    play(&mut game, "Wild:blue:high");
    assert_eq!(numbers(&game), [None, Some(16), Some(17)]);
    test(&mut game, 0, 1);
    assert_eq!(numbers(&game), [None, None, Some(17)]);
    // The gap does not count, but the other Wild does.
    let blue = game.view(None).wild_numbers[Color::Blue as usize];
    assert_eq!((blue.low, blue.high), (-1, 18));
    replace(&mut game, "Wild:red:high");
    assert_eq!(numbers(&game), [None, Some(16), Some(17)]);
    assert_eq!(game.view(None).winning, Some(1));
}

#[test]
fn a_replacement_wild_goes_past_the_wilds_on_the_table() {
    for (end, expected, winner) in [("high", 17, 1), ("low", -1, 2)] {
        let hands = ["7R 1G", "3R Wild", "Wild 9Y"];
        let mut game = rig(challenges(), Color::Green, &hands, "");
        play(&mut game, "7R");
        play(&mut game, "Wild:blue:high");
        play(&mut game, "Wild:red:high");
        assert_eq!(numbers(&game), [None, Some(16), Some(16)]);
        test(&mut game, 2, 1);
        replace(&mut game, &format!("Wild:red:{end}"));
        let trick = game.view(None).tricks[0].clone();
        assert_eq!(trick.plays[1].named.unwrap().number, Some(expected));
        assert_eq!(trick.winner, Some(winner));
    }
}

#[test]
fn challenge_points_stay_in_the_score_of_the_round() {
    let mut game = rig(challenges(), Color::Green, &["7R", "3B"], "");
    play(&mut game, "7R");
    play(&mut game, "3B");
    test(&mut game, 0, 1);
    assert_eq!(game.phase(), Phase::RoundOver);
    let view = game.view(None);
    let points: Vec<i32> = view.results[0].iter().map(|r| r.points).collect();
    // Player 0 missed a bid of zero with one trick, and accused wrongly.
    assert_eq!(points, [1 - 5 - WRONG, 10]);
    assert_eq!(view.results[0][0].challenge_points, -WRONG);
    assert_eq!(view.totals, points);
    assert!(game.waiting_for().is_empty());
}

/// Throws action cards whenever it holds one, legal or not, and challenges
/// everything.
struct Brawler;

impl Strategy for Brawler {
    fn name(&self) -> &'static str {
        "Brawler"
    }
    fn describe(&self) -> crate::strategy::StrategyDescription {
        unreachable!()
    }
    fn choose_bid(&self, _: &StrategyView, _: &mut dyn rand::Rng) -> usize {
        1
    }
    fn choose_play(&self, view: &StrategyView, rng: &mut dyn rand::Rng) -> PlayChoice {
        let actions: Vec<_> = view.choices.iter().filter(|c| c.card.is_action()).collect();
        match actions.len() {
            0 => view.choices[rng.random_range(0..view.choices.len())],
            n => *actions[rng.random_range(0..n)],
        }
    }
    fn choose_challenge(&self, _: &StrategyView, _: usize, _: &mut dyn rand::Rng) -> bool {
        true
    }
    fn shows_hand(&self, _: &StrategyView, rng: &mut dyn rand::Rng) -> bool {
        rng.random()
    }
}

#[test]
fn views_and_bots_do_not_depend_on_hidden_cards() {
    let mut checked = 0;
    let mut settled_later = 0;
    let (mut saw_hand, mut gave_in) = (0, 0);
    for (number, options) in RuleOptions::all().into_iter().enumerate() {
        let bots = strategies_for(&options);
        let players = 2 + number % 7;
        let names = vec!["x".to_string(); players];
        let mut game = Game::new(options, names.clone(), number as u64).unwrap();
        let mut log = Vec::new();
        let table: Vec<&dyn Strategy> = (0..players)
            .map(|seat| match seat {
                0 | 1 => &Brawler,
                _ => bots[seat % bots.len()].as_ref(),
            })
            .collect();
        let mut count = 0_usize;
        while !game.is_over() {
            if game.phase() == Phase::RoundOver {
                game.apply(PlayerAction::ContinueToNextRound).unwrap();
                log.push(PlayerAction::ContinueToNextRound);
                continue;
            }
            count += 1;
            if count.is_multiple_of(5) || matches!(game.phase(), Phase::Answer | Phase::Replace) {
                for viewer in std::iter::once(None).chain((0..players).map(Some)) {
                    let mut twin =
                        Game::replay(options, names.clone(), number as u64, log.clone()).unwrap();
                    twin.scramble_hidden(viewer, count as u64);
                    assert_ne!(twin.snapshot(), game.snapshot());
                    assert_eq!(twin.view(viewer), game.view(viewer));
                    let Some(player) = viewer else { continue };
                    let text = |g: &Game| {
                        g.with_strategy_view(player, |v| serde_json::to_string(v).unwrap())
                    };
                    assert_eq!(text(&twin), text(&game));
                    if !game.waiting_for().contains(&player)
                        && game.can_challenge(player).is_empty()
                    {
                        continue;
                    }
                    for bot in &bots {
                        assert_eq!(
                            twin.bot_action(player, bot.as_ref()),
                            game.bot_action(player, bot.as_ref()),
                        );
                        checked += 1;
                    }
                    let view = game.view(viewer);
                    saw_hand += usize::from(view.seen_hands.iter().any(Option::is_some));
                    let hidden = |p: &PublicPlay| p.returned.is_some_and(|r| r.legal.is_none());
                    gave_in += usize::from(view.trick.iter().any(hidden));
                    settled_later += usize::from(!game.round.stock_known().is_empty());
                }
            }
            let action = game.next_bot_action(|seat| Some(table[seat])).unwrap();
            log.push(action.unwrap());
            game.apply(action.unwrap()).unwrap();
        }
    }
    assert!(checked > 5000, "{checked}");
    assert!(settled_later > 0);
    assert!(saw_hand > 100 && gave_in > 100, "{saw_hand} {gave_in}");
}

#[test]
fn a_trick_of_action_cards_goes_to_the_first_or_is_discarded() {
    let hands = ["Bonus 3R", "Out 4R", "Mad 5R"];
    let mut usual = rig(RuleOptions::default(), Color::Blue, &hands, "1G");
    let discard = RuleOptions {
        action_tricks: ActionTricks::Nobody,
        ..RuleOptions::default()
    };
    let mut house = rig(discard, Color::Blue, &hands, "1G");
    for game in [&mut usual, &mut house] {
        play(game, "Bonus");
        play(game, "Out");
    }
    assert_eq!(usual.view(None).winning, Some(0));
    assert_eq!(house.view(None).winning, None);
    play(&mut usual, "Mad");
    play(&mut house, "Mad");
    let view = usual.view(None);
    assert_eq!((view.tricks[0].winner, view.bonus_won[0]), (Some(0), 1));

    let view = house.view(None);
    assert_eq!(view.tricks[0].winner, None);
    assert_eq!(view.tricks_won, [0, 0, 0]);
    assert_eq!((view.bonus_won, view.mad_won), (vec![0; 3], vec![0; 3]));
    // The Out still counts, and the same player leads again.
    assert_eq!((view.trump, view.current_player), (None, Some(0)));
    for card in ["3R", "4R", "5R"] {
        play(&mut house, card);
    }
    assert_eq!(house.view(None).tricks_won, [0, 0, 1]);
    assert_eq!(house.phase(), Phase::RoundOver);
}

#[test]
fn a_round_can_end_with_a_discarded_trick() {
    let discard = RuleOptions {
        action_tricks: ActionTricks::Nobody,
        ..RuleOptions::default()
    };
    let mut game = rig(discard, Color::Blue, &["Mad", "Bonus"], "1G");
    play(&mut game, "Mad");
    play(&mut game, "Bonus");
    assert_eq!(game.phase(), Phase::RoundOver);
    // Both bid zero.
    assert_eq!(game.totals(), [10, 10]);
}

#[test]
fn snapshots_mention_a_later_setting_only_when_it_is_changed() {
    let names = vec!["x".to_string(); 2];
    let rules = |options| {
        let game = Game::new(options, names.clone(), 1).unwrap();
        serde_json::to_string(&game.snapshot()).unwrap()
    };
    let usual = r#""rules":{"ruleset":"fair_play","scoring":"miss_costs_five","action_cards":"when_cannot_follow","change_rage":"flip"},"#;
    assert!(rules(RuleOptions::default()).contains(usual));
    let discard = RuleOptions {
        action_tricks: ActionTricks::Nobody,
        ..RuleOptions::default()
    };
    assert!(rules(discard).contains(r#""action_tricks":"nobody"},"#));
}
