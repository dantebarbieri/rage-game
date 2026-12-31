//! The public copy of a finished game, for anyone who has a link to it.
//!
//! Every struct is taken apart field by field, so a field added to a replay
//! later does not compile here until someone decides whether to publish it.

use game_accounts::share::{SharedSeat, shared_names};
use rage_core::game::PlayerAction;
use rage_core::history::{
    GameHistory, PlayRecord, PlayerResult, ReturnedCard, RoundHistory, TrickRecord,
};
use rage_core::rules::RuleOptions;
use rage_core::save::{SAVE_FORMAT, SAVE_NOTICE, SavedGame, Seat};
use rage_core::strategies::strategy_by_name;
use serde::Serialize;
use uuid::Uuid;

use crate::accounts::GAME_ID;
use crate::bot_names::{BOT_NAMES, same_name};
use crate::bundle::{REPLAY_FORMAT, ReplayBundle, ReplaySeat};
use crate::history::is_human;
use crate::store::{GameConfig, SeatRecord};

#[derive(Debug, Serialize)]
pub struct PublicSeat {
    pub seat: usize,
    pub display_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bot_strategy: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub forfeited: bool,
    pub place: Option<u16>,
    pub total: i32,
}

#[derive(Debug, Serialize)]
pub struct PublicReplay {
    pub replay_format: u32,
    pub game: &'static str,
    pub rules_rev: u32,
    pub engine_build: String,
    pub rules: RuleOptions,
    pub turn_timer_secs: Option<u64>,
    pub rated: bool,
    pub finished: bool,
    /// The seat of whoever made the link.
    pub shared_by: usize,
    pub seats: Vec<PublicSeat>,
    pub save: SavedGame,
    pub history: GameHistory,
}

/// `None` if `sharer` was not a person in this game, or if this version cannot
/// read the stored replay.
pub fn build(
    bundle: &[u8],
    records: &[SeatRecord],
    config: &GameConfig,
    sharer: Uuid,
) -> Option<PublicReplay> {
    let ReplayBundle {
        replay_format,
        game: _,
        rules_rev,
        engine_build,
        rules,
        turn_timer_secs,
        rated,
        finished,
        seats,
        save,
        history,
    } = serde_json::from_slice(bundle).ok()?;
    if replay_format != REPLAY_FORMAT
        || seats.len() != records.len()
        || save.seats.len() != records.len()
    {
        return None;
    }
    let shared_by = (0..records.len())
        .find(|&i| is_human(&records[i], config, i) && records[i].account_id == Some(sharer))?;
    // Strategies are only ever ones this version has, never whatever text was stored.
    let known = |strategy: &Option<String>| {
        strategy
            .as_deref()
            .is_none_or(|s| strategy_by_name(s).is_ok())
    };
    if !seats.iter().all(|s| known(&s.bot_strategy))
        || !save.seats.iter().all(|s| known(&s.strategy))
    {
        return None;
    }
    let bots = bot_names(records, config, shared_by);
    let visible: Vec<SharedSeat> = records
        .iter()
        .enumerate()
        .map(|(i, record)| SharedSeat {
            name: bots[i].as_deref().unwrap_or(&record.name),
            public: i == shared_by || !is_human(record, config, i),
        })
        .collect();
    let names = shared_names(&visible);

    let seats = seats
        .into_iter()
        .zip(&names)
        .enumerate()
        .map(|(i, (seat, name))| {
            let ReplaySeat {
                seat: _,
                account_id: _,
                display_name: _,
                bot_strategy,
                forfeited,
                place,
                total,
            } = seat;
            PublicSeat {
                seat: i,
                display_name: name.clone(),
                bot_strategy,
                forfeited,
                place,
                total,
            }
        })
        .collect();
    let SavedGame {
        format: _,
        notice: _,
        version,
        engine_rev,
        rules: save_rules,
        seed,
        seats: save_seats,
        actions,
    } = save;
    let save = SavedGame {
        format: SAVE_FORMAT.into(),
        notice: SAVE_NOTICE.into(),
        version,
        engine_rev,
        rules: save_rules,
        seed,
        seats: save_seats
            .into_iter()
            .zip(&names)
            .map(|(Seat { name: _, strategy }, name)| Seat {
                name: name.clone(),
                strategy,
            })
            .collect(),
        actions,
    };
    let GameHistory {
        engine_rev,
        rules: history_rules,
        seed,
        player_names: _,
        rounds,
        totals,
        winners,
    } = history;
    rounds.iter().for_each(only_the_game);
    let history = GameHistory {
        engine_rev,
        rules: history_rules,
        seed,
        player_names: names,
        rounds,
        totals,
        winners,
    };
    Some(PublicReplay {
        replay_format,
        game: GAME_ID,
        rules_rev,
        engine_build,
        rules,
        turn_timer_secs,
        rated,
        finished,
        shared_by,
        seats,
        save,
        history,
    })
}

/// What each bot is called in public, and `None` for people. In a game from someone's device
/// they may have named the bots after anyone, so only names that come with the game are kept.
fn bot_names(records: &[SeatRecord], config: &GameConfig, shared_by: usize) -> Vec<Option<String>> {
    let ours = |name: &str| BOT_NAMES.contains(&name) || strategy_by_name(name).is_ok();
    let mut taken = vec![records[shared_by].name.clone()];
    let mut names: Vec<Option<String>> = Vec::new();
    for (i, record) in records.iter().enumerate() {
        let kept = !is_human(record, config, i) && ours(&record.name);
        names.push(kept.then(|| record.name.clone()));
        taken.extend(names[i].clone());
    }
    for (i, record) in records.iter().enumerate() {
        if is_human(record, config, i) || names[i].is_some() {
            continue;
        }
        let number = i + 1;
        let free = std::iter::once(format!("Computer {number}"))
            .chain((1..).map(|n| format!("Computer {number} ({n})")))
            .find(|name| !taken.iter().any(|t| same_name(t.trim(), name)));
        taken.extend(free.clone());
        names[i] = free;
    }
    names
}

/// Does nothing. It names every field of a round, all of them cards, seats and numbers, so
/// that a new one does not compile until someone decides whether to publish it.
fn only_the_game(round: &RoundHistory) {
    let RoundHistory {
        round: _,
        dealer: _,
        deck: _,
        dealt_hands: _,
        opening: _,
        tricks,
        results,
        totals: _,
        actions,
    } = round;
    for trick in tricks {
        let TrickRecord {
            leader: _,
            plays,
            led: _,
            trump: _,
            winner: _,
        } = trick;
        for play in plays {
            let PlayRecord {
                player: _,
                card: _,
                named: _,
                turned_up: _,
                trump_after: _,
                suspicious: _,
                legal: _,
                challenged_by: _,
                answer: _,
                returned,
            } = play;
            if let Some(returned) = returned {
                let ReturnedCard {
                    card: _,
                    named: _,
                    legal: _,
                } = returned;
            }
        }
    }
    for result in results {
        let PlayerResult {
            bid: _,
            tricks: _,
            bonus: _,
            mad: _,
            challenge_points: _,
            points: _,
        } = result;
    }
    for action in actions {
        match action {
            PlayerAction::Bid {
                player: _,
                tricks: _,
            }
            | PlayerAction::Play {
                player: _,
                card: _,
                named: _,
            }
            | PlayerAction::Challenge {
                player: _,
                target: _,
            }
            | PlayerAction::Answer { player: _, show: _ }
            | PlayerAction::Pass { player: _ }
            | PlayerAction::Replace {
                player: _,
                card: _,
                named: _,
            }
            | PlayerAction::ContinueToNextRound => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bundle::{self, new_game};
    use rage_core::rules::Ruleset;

    /// Ben was away too long, so a bot has his seat and his name is on a "Bot".
    #[test]
    fn a_forfeited_seat_still_hides_its_person() {
        let (ann, ben, bot) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let seat = |name: &str, strategy: Option<&str>, account_id| SeatRecord {
            name: name.into(),
            kind: if strategy.is_some() { "Bot" } else { "Human" }.into(),
            bot_strategy: strategy.map(Into::into),
            session_token: None,
            account_id,
            guest: false,
        };
        let records = [
            seat("Player 2", None, Some(ann)),
            seat("Benedict", Some("Counter"), Some(ben)),
            seat("Mia", Some("Counter"), Some(bot)),
            seat("Zebulon", None, None),
        ];
        let config = GameConfig {
            seed: 7.into(),
            rules: RuleOptions {
                ruleset: Ruleset::Challenges,
                ..RuleOptions::default()
            },
            num_players: 4,
            creator: 0,
            turn_timer_secs: None,
            ledger: None,
            started_at: None,
            forfeits: vec![(1, 100)],
            human_actions: 1,
            party: None,
        };
        let mut game = new_game(&records, &config).unwrap();
        let random = strategy_by_name("Random").unwrap();
        let mut actions = vec![];
        while !game.is_over() {
            let action = match game.waiting_for().first() {
                Some(&seat) => {
                    let action = game.bot_action(seat, random.as_ref()).unwrap();
                    action.unwrap_or(PlayerAction::Pass { player: seat })
                }
                None => PlayerAction::ContinueToNextRound,
            };
            game.apply(action).unwrap();
            actions.push(action);
        }
        let stored = bundle::build(&records, &config, &actions).unwrap();

        let copy = build(&stored, &records, &config, ann).unwrap();
        let names = ["Player 2", "Player 2 (1)", "Mia", "Player 4"];
        assert_eq!(copy.history.player_names, names);
        assert!(copy.save.seats.iter().map(|s| &s.name).eq(&names));
        assert!(copy.seats.iter().map(|s| &s.display_name).eq(&names));
        assert!(copy.seats[1].forfeited);
        assert_eq!(copy.shared_by, 0);
        // It plays exactly as before.
        assert_eq!(copy.save.game().unwrap().history(), copy.history);
        assert_eq!(copy.save.game().unwrap().totals(), game.totals());
        let text = serde_json::to_string(&copy).unwrap();
        for secret in ["Benedict", "Zebulon", "account"] {
            assert!(!text.contains(secret), "{secret}");
        }
        for id in [ann, ben, bot] {
            assert!(!text.contains(&id.to_string()));
        }

        assert!(build(&stored, &records, &config, bot).is_none());
        assert!(build(&stored, &records[1..], &config, ann).is_none());
        let stored = String::from_utf8(stored).unwrap();

        // Before there was a choice about tricks of action cards, nothing was stored about it.
        let older = stored.replace(",\"action_tricks\":\"first_card\"", "");
        assert!(older.len() < stored.len());
        let older = build(older.as_bytes(), &records, &config, ann).unwrap();
        assert_eq!(serde_json::to_string(&older).unwrap(), text);

        // Whatever else finds its way into a stored replay stays there.
        let odd = stored.replace(
            "\"seats\":[{",
            "\"chat\":\"hidden\",\"seats\":[{\"email\":\"hidden\",",
        );
        assert!(odd.len() > stored.len());
        let odd = build(odd.as_bytes(), &records, &config, ann).unwrap();
        assert_eq!(serde_json::to_string(&odd).unwrap(), text);

        let unknown = stored.replace("\"Counter\"", "\"Benedict\"");
        assert!(build(unknown.as_bytes(), &records, &config, ann).is_none());
        let newer = stored.replacen("\"replay_format\":1", "\"replay_format\":2", 1);
        assert!(build(newer.as_bytes(), &records, &config, ann).is_none());
    }
}
