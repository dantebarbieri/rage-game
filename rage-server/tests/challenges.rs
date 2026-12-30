//! What only happens with Challenges: moves out of turn, several at once, and a
//! window that closes by itself.

mod common;

use std::time::{Duration, Instant};

use common::*;
use rage_core::game::{Game, Phase, PlayerAction};
use rage_server::lobby::Lobby;
use rage_server::resume;
use rage_server::room::{Role, Room, RoomPhase, STALE, SharedRoom, Tick, Timing};
use serde_json::json;

/// People only, all of them connected.
async fn people(lobby: &Lobby, n: usize) -> (SharedRoom, Vec<String>) {
    let (code, host, _) = lobby.create_room("P0", n, challenges(), None).unwrap();
    let mut sessions = vec![host.as_str().to_string()];
    for i in 1..n {
        let (token, _) = lobby
            .join_room(&code, &format!("P{i}"), None)
            .await
            .unwrap();
        sessions.push(token.as_str().to_string());
    }
    let room = lobby.get_room(&code).unwrap();
    let mut g = room.lock().await;
    for seat in 0..n {
        g.connect(Role::Seat(seat));
    }
    g.start_game(None).unwrap();
    drop(g);
    (room, sessions)
}

fn lobby() -> Lobby {
    instant(Lobby::new(100))
}

/// Careless play until `wanted` holds, at a new table if a game ends first.
async fn people_until(
    lobby: &Lobby,
    n: usize,
    wanted: impl Fn(&Game) -> bool,
) -> (SharedRoom, Vec<String>) {
    for _ in 0..50 {
        let (room, sessions) = people(lobby, n).await;
        loop {
            if wanted(game(&*room.lock().await)) {
                return (room, sessions);
            }
            if !step_with(&room, careless_move).await {
                break;
            }
        }
    }
    panic!("it never came to that");
}

fn in_window(game: &Game) -> bool {
    game.phase() == Phase::ChallengeWindow
}

/// The seats whose newest card is illegal.
fn liars(game: &Game) -> Vec<usize> {
    let trick = game.snapshot().trick;
    let open = trick
        .iter()
        .filter(|p| !p.legal && p.challenged_by.is_none());
    open.map(|p| p.player).collect()
}

fn someone_else(game: &Game, target: usize) -> usize {
    (0..game.num_players())
        .find(|&p| game.can_challenge(p).contains(&target))
        .unwrap()
}

fn count(room: &Room) -> u64 {
    game(room).action_count()
}

fn totals(room: &Room) -> Vec<i32> {
    game(room).totals().to_vec()
}

#[tokio::test(flavor = "multi_thread")]
async fn everyone_can_pass_at_the_same_moment() {
    for n in [3, 8] {
        let lobby = lobby();
        let (room, sessions) =
            people_until(&lobby, n, |g| in_window(g) && g.waiting_for().len() == n).await;
        let code = room.lock().await.code.clone();
        let addr = serve(new_state(lobby)).await;
        let mut players = Vec::new();
        for session in &sessions {
            let mut p = Client::connect(addr, &code, session).await;
            p.wait_for("GameState").await;
            players.push(p);
        }
        let (seq, ended) = {
            let g = room.lock().await;
            (count(&g), g.game.as_ref().unwrap().view(None))
        };
        // Nobody has heard of anyone else's pass, and one is sent twice.
        let pass = json!({ "type": "Pass", "round": ended.round, "trick": ended.tricks.len() });
        for p in players.iter_mut().chain([]) {
            p.send(pass.clone()).await;
            p.send(pass.clone()).await;
        }
        for p in &mut players {
            p.until("the next trick", |v| v["seq"] == seq + n as u64)
                .await;
            assert!(p.log.iter().all(|m| !m.contains("\"Error\"")));
        }
        let g = room.lock().await;
        assert_ne!(trick_place(game(&g)), (ended.round, ended.tricks.len()));
        assert_eq!(g.action_log[seq as usize..].len(), n);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn of_two_challenges_to_one_card_the_first_counts() {
    for _ in 0..5 {
        let lobby = lobby();
        let (room, sessions) = people_until(&lobby, 4, |g| {
            in_window(g) && g.waiting_for().len() == 4 && !liars(g).is_empty()
        })
        .await;
        let (code, target, view, before) = {
            let g = room.lock().await;
            let target = liars(game(&g))[0];
            (
                g.code.clone(),
                target,
                game(&g).view(None),
                (count(&g), totals(&g)),
            )
        };
        let addr = serve(new_state(lobby)).await;
        let msg = json!({
            "type": "Challenge", "round": view.round, "trick": view.tricks.len(), "target": target,
        });
        let racers: Vec<_> = (0..4)
            .filter(|&seat| seat != target)
            .map(|seat| {
                let (code, session, msg) = (code.clone(), sessions[seat].clone(), msg.clone());
                tokio::spawn(async move {
                    let mut p = Client::connect(addr, &code, &session).await;
                    p.wait_for("GameState").await;
                    p.send(msg).await;
                    p.send(json!({ "type": "Ping" })).await;
                    p.wait_for("Pong").await;
                    p.log.iter().filter(|m| m.contains("\"stale\"")).count()
                })
            })
            .collect();
        let mut stale = 0;
        for racer in racers {
            stale += racer.await.unwrap();
        }
        assert_eq!(stale, 2);
        let g = room.lock().await;
        assert_eq!(count(&g), before.0 + 1);
        let hits = g.action_log[before.0 as usize..].iter();
        assert!(hits.eq([&g.action_log[before.0 as usize]]));
        let PlayerAction::Challenge {
            player: winner,
            target: hit,
        } = g.action_log[before.0 as usize]
        else {
            panic!("no challenge")
        };
        assert_eq!(hit, target);
        // The two who were late neither won nor lost anything.
        for seat in (0..4).filter(|&s| s != winner && s != target) {
            assert_eq!(totals(&g)[seat], before.1[seat]);
        }
    }
}

#[tokio::test]
async fn a_late_challenge_never_hits_another_card() {
    let lobby = lobby();
    let mut tried = 0;
    while tried < 20 {
        let (room, _) = people_until(&lobby, 3, |g| {
            in_window(g) && !g.view(None).tricks.is_empty() && !g.can_challenge(0).is_empty()
        })
        .await;
        let mut g = room.lock().await;
        let target = game(&g).can_challenge(0)[0];
        let (round, trick) = trick_place(game(&g));
        let before = (count(&g), totals(&g));
        let hand = game(&g).snapshot().hands[target].clone();
        for old in [
            (round, trick - 1),
            (round, trick + 1),
            (round + 1, trick),
            (round.wrapping_sub(1), trick),
        ] {
            assert_eq!(g.challenge(0, old, target).unwrap_err(), STALE);
            assert_eq!(g.pass(0, old), Ok(()));
        }
        for wrong in [0, 3, usize::MAX] {
            assert_eq!(g.challenge(0, (round, trick), wrong).unwrap_err(), STALE);
        }
        assert_eq!((count(&g), totals(&g)), before);
        assert_eq!(game(&g).snapshot().hands[target], hand);

        // Other moves since then do not matter if the card is still the same.
        if let Some(other) = game(&g)
            .waiting_for()
            .into_iter()
            .find(|&s| s != 0 && s != target)
        {
            g.pass(other, (round, trick)).unwrap();
        }
        g.challenge(0, (round, trick), target).unwrap();
        assert_eq!(g.challenge(0, (round, trick), target).unwrap_err(), STALE);
        tried += 1;
        drop(g);
        lobby.rooms.clear();
    }
}

#[tokio::test]
async fn challenges_and_passes_cannot_be_sent_as_ordinary_moves() {
    let lobby = lobby();
    let (room, _) = people_until(&lobby, 3, |g| {
        g.phase() == Phase::Play
            && g.current_player()
                .is_some_and(|p| !g.can_challenge(p).is_empty())
    })
    .await;
    let mut g = room.lock().await;
    let (seat, seq) = (game(&g).current_player().unwrap(), count(&g));
    let target = game(&g).can_challenge(seat)[0];
    let trick = trick_place(game(&g));
    let action = PlayerAction::Challenge {
        player: seat,
        target,
    };
    assert!(g.act(seat, seq, action).is_err());
    assert!(
        g.act(seat, seq, PlayerAction::Pass { player: seat })
            .is_err()
    );
    // Before the window there is nothing to pass on.
    assert_eq!(g.pass(seat, trick), Ok(()));
    assert_eq!(count(&g), seq);
    g.challenge(seat, trick, target).unwrap();
}

#[tokio::test]
async fn the_window_has_one_deadline_and_then_closes_for_everyone() {
    let mut lobby = lobby();
    lobby.timing = Timing::default();
    let window = lobby.timing.challenge_window;
    let (room, _) = people_until(&lobby, 4, |g| in_window(g) && g.waiting_for().len() == 4).await;
    let mut g = room.lock().await;
    g.turn_timer_secs = None;
    assert!(g.time_left().unwrap() > window - Duration::from_secs(1));
    g.step_start -= Duration::from_secs(5);
    let trick = trick_place(game(&g));
    g.pass(2, trick).unwrap();
    let left = g.time_left().unwrap();
    assert!(left <= window - Duration::from_secs(5), "a pass adds time");
    assert!(matches!(g.tick(), Ok(Tick::Wait(d)) if d <= left));

    // Someone who dropped out does not hold up the rest any longer.
    g.players[1].conn = None;
    g.players[1].disconnected_at = Some(Instant::now());
    g.step_start -= left;
    let before = (count(&g), g.human_actions, totals(&g));
    for passes in 1..=3 {
        assert_eq!(g.tick(), Ok(Tick::Acted));
        assert_eq!(count(&g), before.0 + passes);
    }
    let late = &g.action_log[before.0 as usize..];
    assert!(late.iter().all(|a| matches!(a, PlayerAction::Pass { .. })));
    assert_ne!(trick_place(game(&g)), trick);
    assert_eq!(g.human_actions, before.1);
    assert!(
        g.players.iter().all(|p| !p.away),
        "missing it costs nothing"
    );
    assert_eq!(
        g.challenge(1, trick, 0).unwrap_err(),
        STALE,
        "after the end"
    );
}

/// Someone has been challenged, in the middle of a trick, for a lie or for an
/// honest play. Returns the challenger and the target too.
async fn challenged(lobby: &Lobby, lie: bool) -> (SharedRoom, Vec<String>, usize, usize) {
    let suspected = move |g: &Game| {
        let seen = g.snapshot().trick;
        let open = |p: &&rage_core::history::PlayRecord| p.suspicious && p.legal != lie;
        let target = seen.iter().find(open).map(|p| p.player);
        target.filter(|_| g.phase() == Phase::Play)
    };
    let (room, sessions) = people_until(lobby, 4, |g| suspected(g).is_some()).await;
    let mut g = room.lock().await;
    let target = suspected(game(&g)).unwrap();
    let challenger = someone_else(game(&g), target);
    let trick = trick_place(game(&g));
    g.challenge(challenger, trick, target).unwrap();
    assert_eq!(game(&g).phase(), Phase::Answer);
    drop(g);
    (room, sessions, challenger, target)
}

fn answer(room: &mut Room, target: usize, show: bool) {
    let seq = count(room);
    let action = PlayerAction::Answer {
        player: target,
        show,
    };
    room.act(target, seq, action).unwrap();
}

#[tokio::test]
async fn an_answer_has_a_deadline_of_its_own_and_then_the_turn_starts_again() {
    for (lie, timer) in [(false, None), (true, None), (false, Some(60))] {
        let lobby = lobby();
        let (room, _, _, target) = challenged(&lobby, lie).await;
        let mut g = room.lock().await;
        g.timing = Timing::default();
        g.turn_timer_secs = timer;
        let left = g.time_left().unwrap();
        assert!(left <= g.timing.answer && left > g.timing.answer - Duration::from_secs(5));
        assert!(matches!(g.tick(), Ok(Tick::Wait(_))));
        // Not even dropping out makes a difference.
        g.players[target].conn = None;
        g.players[target].disconnected_at = Some(Instant::now());
        g.step_start -= left;
        assert_eq!(g.tick(), Ok(Tick::Acted));
        let expected = PlayerAction::Answer {
            player: target,
            show: !lie,
        };
        assert_eq!(g.action_log.last(), Some(&expected));
        assert!(!g.players[target].away);
        let next = if lie { Phase::Replace } else { Phase::Play };
        assert_eq!(game(&g).phase(), next);
        match (timer, g.time_left()) {
            (Some(secs), Some(left)) => assert!(left > Duration::from_secs(secs - 1)),
            (timer, left) => assert_eq!((timer, left), (None, None)),
        }
    }
}

#[tokio::test]
async fn nothing_else_happens_until_the_answer_is_there() {
    let lobby = lobby();
    let (room, _, challenger, target) = challenged(&lobby, true).await;
    let mut g = room.lock().await;
    let (seq, trick) = (count(&g), trick_place(game(&g)));
    for seat in 0..4 {
        for other in 0..4 {
            assert_eq!(g.challenge(seat, trick, other).unwrap_err(), STALE);
        }
        assert_eq!(g.pass(seat, trick), Ok(()));
        let show = PlayerAction::Answer {
            player: target,
            show: true,
        };
        assert_eq!(g.act(seat, seq, show).is_err(), seat != target);
        if seat == target {
            break;
        }
    }
    assert_eq!(count(&g), seq + 1);
    assert!(game(&g).view(Some(challenger)).seen_hands[target].is_some());
}

/// Every socket at the table, and what each was sent about the hand.
#[tokio::test(flavor = "multi_thread")]
async fn a_shown_hand_reaches_the_challenger_and_nobody_else() {
    let lobby = lobby();
    let (room, sessions, challenger, target) = challenged(&lobby, false).await;
    let code = room.lock().await.code.clone();
    let watcher = lobby.spectate_room(&code, "Eve", None).await.unwrap();
    let addr = serve(new_state(lobby)).await;
    let mut all: Vec<&str> = sessions.iter().map(String::as_str).collect();
    all.push(watcher.as_str());
    let (seq, hand) = {
        let g = room.lock().await;
        let view = game(&g).view(Some(target));
        (count(&g), serde_json::to_value(view.hand.unwrap()).unwrap())
    };
    let mut clients = Vec::new();
    for session in &all {
        let mut c = Client::connect(addr, &code, session).await;
        let first = c.wait_for("GameState").await;
        assert_eq!(first["state"]["challenge"]["target"], target);
        assert_eq!(
            first["state"]["seen_hands"],
            json!([null, null, null, null])
        );
        clients.push(c);
    }
    let show = json!({ "type": "answer", "player": target, "show": true });
    clients[target]
        .send(json!({ "type": "Action", "seq": seq, "action": show }))
        .await;
    for c in &mut clients {
        c.until("the answer", |v| v["seq"] == seq + 1).await;
    }
    // The same again for everyone who comes back.
    for session in &all {
        let mut c = Client::connect(addr, &code, session).await;
        c.wait_for("GameState").await;
        clients.push(c);
    }
    for (i, c) in clients.iter().enumerate() {
        let who = i % all.len();
        let expected = if who == challenger {
            hand.clone()
        } else {
            json!(null)
        };
        assert_eq!(c.game["state"]["seen_hands"][target], expected, "{who}");
        if who != challenger && who != target {
            let said = c.log.concat();
            assert!(!said.contains(&hand.to_string()), "{who} got the hand");
        }
    }
}

/// Two tables that differ only in whether the play was a lie cannot be made to
/// order, so this looks at every message about each kind instead.
#[tokio::test(flavor = "multi_thread")]
async fn giving_in_never_tells_whether_the_play_was_legal() {
    for lie in [false, true] {
        let lobby = lobby();
        let (room, sessions, _, target) = challenged(&lobby, lie).await;
        let code = room.lock().await.code.clone();
        let watcher = lobby.spectate_room(&code, "Eve", None).await.unwrap();
        let addr = serve(new_state(lobby)).await;
        let mut all: Vec<&str> = sessions.iter().map(String::as_str).collect();
        all.push(watcher.as_str());
        let mut clients = Vec::new();
        for session in &all {
            let mut c = Client::connect(addr, &code, session).await;
            c.wait_for("GameState").await;
            clients.push(c);
        }
        let place = {
            let mut g = room.lock().await;
            answer(&mut g, target, false);
            let trick = game(&g).snapshot().trick;
            trick.iter().position(|p| p.player == target).unwrap()
        };
        for session in &all {
            clients.push(Client::connect(addr, &code, session).await);
        }
        for (i, c) in clients.iter_mut().enumerate() {
            let seat = i % all.len();
            if c.game["state"]["phase"] != "replace" {
                c.until("the new state", |v| v["state"]["phase"] == "replace")
                    .await;
            }
            let state = &c.game["state"];
            let play = &state["trick"][place];
            assert_eq!(play["answer"], "gave_in");
            assert_eq!(play["legal"], json!(null));
            let known = if seat == target {
                json!(!lie)
            } else {
                json!(null)
            };
            assert_eq!(play["returned"]["legal"], known, "seat {seat}");
            assert_eq!(state["seen_hands"], json!([null, null, null, null]));
        }
    }
}

#[tokio::test]
async fn a_restart_keeps_an_open_challenge_and_a_shown_hand() {
    let dir = tempfile::tempdir().unwrap();
    let play_on = async |lobby: &Lobby| {
        resume::restore_rooms(lobby);
        let room = lobby.rooms.iter().next().unwrap().value().clone();
        room.lock().await.timing = Timing::default();
        room
    };
    let (challenger, target) = {
        let mut lobby = persistent_lobby(dir.path());
        lobby.max_rooms = 100;
        let (room, _, challenger, target) = challenged(&lobby, false).await;
        // Other tables that did not lead to anything are not of interest.
        let code = room.lock().await.code.clone();
        lobby.rooms.retain(|c, _| *c == code);
        let db = rusqlite::Connection::open(dir.path().join("game.db")).unwrap();
        db.execute("DELETE FROM game_rooms WHERE room_code != ?1", [&code])
            .unwrap();
        (challenger, target)
    };
    {
        let lobby = persistent_lobby(dir.path());
        let room = play_on(&lobby).await;
        let mut g = room.lock().await;
        assert_eq!(game(&g).phase(), Phase::Answer);
        assert!(g.time_left().unwrap() > Duration::from_secs(14));
        answer(&mut g, target, true);
    }
    let lobby = persistent_lobby(dir.path());
    let room = play_on(&lobby).await;
    let g = room.lock().await;
    for seat in 0..4 {
        let seen = &game(&g).view(Some(seat)).seen_hands[target];
        assert_eq!(seen.is_some(), seat == challenger);
    }
}

/// The caught player's turn to replace their card.
async fn caught(lobby: &Lobby) -> (SharedRoom, Vec<String>, usize) {
    let (room, sessions) = people_until(lobby, 3, |g| !liars(g).is_empty()).await;
    let mut g = room.lock().await;
    let target = liars(game(&g))[0];
    let seat = someone_else(game(&g), target);
    let trick = trick_place(game(&g));
    g.challenge(seat, trick, target).unwrap();
    answer(&mut g, target, true);
    assert_eq!(game(&g).phase(), Phase::Replace);
    assert_eq!(game(&g).current_player(), Some(target));
    drop(g);
    (room, sessions, target)
}

#[tokio::test]
async fn someone_who_drops_out_while_replacing_a_card_does_not_stop_the_game() {
    for timer in [Some(60), None] {
        let lobby = lobby();
        let (room, _, target) = caught(&lobby).await;
        let mut g = room.lock().await;
        g.turn_timer_secs = timer;
        g.players[target].conn = None;
        g.players[target].disconnected_at = Some(Instant::now());
        assert!(matches!(g.tick(), Ok(Tick::Wait(_))));
        let long_ago = Instant::now() - Duration::from_secs(timer.unwrap_or(120) + 1);
        g.step_start = long_ago;
        g.players[target].disconnected_at = Some(long_ago);
        assert_eq!(g.tick(), Ok(Tick::Acted));
        assert!(
            matches!(g.action_log.last(), Some(PlayerAction::Replace { player, .. }) if *player == target)
        );
        assert_ne!(game(&g).phase(), Phase::Replace);
        assert!(g.players[target].away, "a bot plays until they are back");
        g.connect(Role::Seat(target));
        assert!(!g.players[target].away);
    }
}

#[tokio::test]
async fn a_restart_while_replacing_a_card_loses_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (code, session, target, view) = {
        let lobby = persistent_lobby(dir.path());
        let (room, sessions, target) = loop {
            // This server takes ten tables.
            lobby.rooms.clear();
            if let Ok(found) = tokio::time::timeout(Duration::from_secs(20), caught(&lobby)).await {
                break found;
            }
        };
        let g = room.lock().await;
        let view = game(&g).view(Some(target));
        (g.code.clone(), sessions[target].clone(), target, view)
    };
    let lobby = persistent_lobby(dir.path());
    resume::restore_rooms(&lobby);
    let room = lobby.get_room(&code).unwrap();
    let mut g = room.lock().await;
    assert_eq!(g.role_of(&session), Some(Role::Seat(target)));
    assert_eq!(game(&g).view(Some(target)), view);
    let choice = view.choices[0];
    let seq = count(&g);
    let replace = PlayerAction::Replace {
        player: target,
        card: choice.card,
        named: choice.named,
    };
    g.act(target, seq, replace).unwrap();
}

/// Alice and a bot that is up next, with a card of Alice's on the table.
async fn bot_to_play_on(rules: rage_core::rules::RuleOptions, suspicious: bool) -> SharedRoom {
    let lobby = lobby();
    for _ in 0..90 {
        let (code, _, _) = lobby.create_room("Ann", 3, rules, None).unwrap();
        lobby.join_room(&code, "Bob", None).await.unwrap();
        let room = lobby.get_room(&code).unwrap();
        {
            let mut g = room.lock().await;
            add_bots(&mut g, &["Monk"]);
            g.start_game(None).unwrap();
            g.connect(Role::Seat(0));
            g.connect(Role::Seat(1));
        }
        loop {
            {
                let mut g = room.lock().await;
                let view = game(&g).view(None);
                let newest = view.trick.last();
                if view.current_player == Some(2)
                    && newest.is_some_and(|p| p.suspicious == suspicious)
                {
                    g.timing = Timing::default();
                    g.step_start = Instant::now();
                    drop(g);
                    return room;
                }
            }
            if !step_with(&room, careless_move).await {
                break;
            }
        }
        lobby.rooms.clear();
    }
    panic!("it never came to that");
}

#[tokio::test]
async fn bots_leave_people_time_to_challenge_and_only_then() {
    let timing = Timing::default();
    let wait = |g: &mut Room| match g.tick() {
        Ok(Tick::Wait(d)) => d,
        other => panic!("{other:?}"),
    };
    for (rules, suspicious) in [(fair(), false), (challenges(), false)] {
        let room = bot_to_play_on(rules, suspicious).await;
        assert!(wait(&mut *room.lock().await) <= timing.bot_delay);
    }
    let room = bot_to_play_on(challenges(), true).await;
    let mut g = room.lock().await;
    assert!(wait(&mut g) > timing.trick_pause);
    // There is nobody to wait for.
    for p in &mut g.players {
        p.conn = None;
    }
    assert!(wait(&mut g) <= timing.bot_delay);
}

/// Timing must not tell a lie from an honest play.
#[tokio::test]
async fn the_wait_is_the_same_whether_or_not_the_play_was_a_lie() {
    let mut seen = [false; 2];
    while seen.contains(&false) {
        let room = bot_to_play_on(challenges(), true).await;
        let mut g = room.lock().await;
        let lie = !liars(game(&g)).is_empty();
        seen[usize::from(lie)] = true;
        let Ok(Tick::Wait(left)) = g.tick() else {
            panic!("too early")
        };
        let whole = g.timing.challenge_pause;
        assert!(left <= whole && left > whole - Duration::from_millis(500));
    }
}

#[tokio::test]
async fn a_bot_challenges_out_of_turn_and_is_not_asked_twice() {
    let lobby = lobby();
    let mut challenged = false;
    for _ in 0..40 {
        let (code, _) = start_game(&lobby, challenges(), &["Skeptic", "Fibber"]).await;
        let room = lobby.get_room(&code).unwrap();
        loop {
            {
                let mut g = room.lock().await;
                if g.phase != RoomPhase::InGame {
                    break;
                }
                g.players[0].conn = Some(1);
                if game(&g).phase() == Phase::Play && game(&g).current_player() == Some(0) {
                    let before = count(&g);
                    match g.tick().unwrap() {
                        Tick::Acted => {
                            assert!(matches!(
                                g.action_log.last(),
                                Some(PlayerAction::Challenge { .. })
                            ));
                            challenged = true;
                            continue;
                        }
                        // Until Alice's time is up, not until a bot thinks again.
                        Tick::Wait(d) => assert!(d > Duration::from_secs(50)),
                        Tick::Done => unreachable!(),
                    }
                    assert_eq!(count(&g), before);
                }
            }
            step(&room).await;
        }
        lobby.rooms.clear();
        if challenged {
            return;
        }
    }
    panic!("Skeptic never doubted Fibber");
}

/// Eight people and nobody else, every move over their own socket.
#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn a_full_table_plays_a_whole_game() {
    for rules in rulesets() {
        let state = new_state(lobby());
        let addr = serve(state.clone()).await;
        let new = json!({ "player_name": "P0", "num_players": 8, "rules": rules });
        let (_, created) = post(addr, "/rooms", new).await;
        let code = text(&created, "room_code");
        let mut sessions = vec![text(&created, "session_token")];
        for i in 1..8 {
            let who = json!({ "player_name": format!("P{i}") });
            let (_, joined) = post(addr, &format!("/rooms/{code}/join"), who).await;
            sessions.push(text(&joined, "session_token"));
        }
        let mut players = Vec::new();
        for (seat, session) in sessions.iter().enumerate() {
            let mut p = Client::connect(addr, &code, session).await;
            p.wait_for("RoomState").await;
            players.push(tokio::spawn(play_seat(p, seat)));
        }
        for player in players {
            player.await.unwrap();
        }
        let room = state.lobby.get_room(&code).unwrap();
        let g = room.lock().await;
        assert_eq!(g.phase, RoomPhase::GameOver);
        assert_eq!(game(&g).view(None).results.len(), 10);
        assert!(game(&g).history().verify().unwrap());
    }
}

/// Plays one seat knowing only what the server sent it.
async fn play_seat(mut p: Client, seat: usize) {
    if seat == 0 {
        p.send(json!({ "type": "StartGame" })).await;
    }
    let mut moves = 0;
    loop {
        let v = p.wait_for("GameState").await;
        let (seq, view) = (&v["seq"], &v["state"]);
        let (round, trick) = (&view["round"], view["tricks"].as_array().unwrap().len());
        if view["phase"] == "game_over" {
            return;
        }
        moves += 1;
        let mine = view["current_player"] == seat;
        let pick = |list: &serde_json::Value| {
            let list = list.as_array().unwrap();
            list.get(moves % list.len().max(1)).cloned()
        };
        let msg = match view["phase"].as_str().unwrap() {
            "round_over" => json!({ "type": "Ready", "round": round }),
            "challenge_window" => match pick(&view["can_challenge"]) {
                Some(target) if moves % 7 == 0 => {
                    json!({ "type": "Challenge", "round": round, "trick": trick, "target": target })
                }
                Some(_) => json!({ "type": "Pass", "round": round, "trick": trick }),
                None => continue,
            },
            "bid" if mine => json!({ "type": "Action", "seq": seq, "action": {
                "type": "bid", "player": seat, "tricks": 1,
            } }),
            "answer" if mine => json!({ "type": "Action", "seq": seq, "action": {
                "type": "answer", "player": seat, "show": moves % 2 == 0,
            } }),
            "play" | "replace" if mine => {
                let choice = pick(&view["choices"]).unwrap();
                json!({ "type": "Action", "seq": seq, "action": {
                    "type": view["phase"], "player": seat,
                    "card": choice["card"], "named": choice["named"],
                } })
            }
            _ => continue,
        };
        p.send(msg).await;
    }
}
