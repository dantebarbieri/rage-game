//! Tables, turns and timers, mostly over real sockets.

mod common;

use std::time::{Duration, Instant};

use common::*;
use rage_core::game::{Phase, PlayerAction};
use rage_core::rules::RuleOptions;
use rage_server::limits;
use rage_server::lobby::Lobby;
use rage_server::messages::PlayerSlotType;
use rage_server::room::{Role, Room, RoomPhase, STALE, Tick, Timing};
use rage_server::{AppStateInner, ws};
use serde_json::json;

fn lobby() -> Lobby {
    instant(Lobby::new(10))
}

/// Alice hosts, Bob joins; both connected, with the game not yet started.
async fn table(lobby: Lobby, rules: RuleOptions) -> (rage_server::AppState, Table) {
    let state = new_state(lobby);
    let addr = serve(state.clone()).await;
    let new = json!({ "player_name": "Alice", "num_players": 2, "rules": rules });
    let (status, created) = post(addr, "/rooms", new).await;
    assert_eq!(status, 200, "{created}");
    let code = text(&created, "room_code");
    let (_, joined) = post(
        addr,
        &format!("/rooms/{}/join", code.to_lowercase()),
        json!({ "player_name": "Bob" }),
    )
    .await;
    assert_eq!(joined["player_index"], 1);
    let sessions = [
        text(&created, "session_token"),
        text(&joined, "session_token"),
    ];
    let a = Client::connect(addr, &code, &sessions[0]).await;
    let mut b = Client::connect(addr, &code, &sessions[1]).await;
    b.wait_for("RoomState").await;
    let t = Table { addr, code, a, b };
    (state, t)
}

struct Table {
    addr: std::net::SocketAddr,
    code: String,
    a: Client,
    b: Client,
}

#[tokio::test]
async fn a_table_is_set_up_and_played() {
    for rules in rulesets() {
        let (state, mut t) = table(lobby(), rules).await;
        // Only the host may change things.
        t.b.send(json!({ "type": "StartGame" })).await;
        assert_eq!(t.b.wait_for("Error").await["code"], "not_host");
        t.a.send(json!({ "type": "SetTurnTimer", "secs": 5 })).await;
        assert_eq!(t.a.wait_for("Error").await["code"], "refused");
        t.a.send(json!({ "type": "StartGame" })).await;
        t.a.wait_for("GameState").await;
        t.b.wait_for("GameState").await;
        assert_eq!(t.a.game["state"]["hand"].as_array().unwrap().len(), 10);
        assert_eq!(t.a.game["state"]["rules"], json!(rules));

        let room = state.lobby.get_room(&t.code).unwrap();
        play_to_end(&room).await;
        let g = room.lock().await;
        assert_eq!(g.phase, RoomPhase::GameOver);
        assert_eq!(g.last_replay_ref, g.local_ref);
    }
}

#[tokio::test]
async fn a_table_can_be_played_again() {
    let (state, mut t) = table(lobby(), fair()).await;
    let room = state.lobby.get_room(&t.code).unwrap();
    for _ in 0..2 {
        t.a.send(json!({ "type": "StartGame" })).await;
        t.a.wait_for("GameState").await;
        t.a.send(json!({ "type": "ReturnToLobby" })).await;
        t.a.until("a refusal", |v| v["code"] == "refused").await;
        play_to_end(&room).await;
        t.a.send(json!({ "type": "ReturnToLobby" })).await;
        t.a.until("the lobby", |v| v["state"]["phase"] == "lobby")
            .await;
    }
}

#[tokio::test]
async fn duplicate_and_stale_moves_do_nothing() {
    let (state, mut t) = table(lobby(), fair()).await;
    t.a.send(json!({ "type": "StartGame" })).await;
    let room = state.lobby.get_room(&t.code).unwrap();
    t.a.wait_for("GameState").await;
    until_turn(&room, 0, Phase::Bid).await;
    let seq = room.lock().await.game.as_ref().unwrap().action_count();
    let bid = json!({ "type": "Action", "seq": seq, "action": { "type": "bid", "player": 0, "tricks": 2 } });
    // A double click: both arrive, one counts.
    t.a.send(bid.clone()).await;
    t.a.send(bid.clone()).await;
    t.a.until("a refusal", |v| v["code"] == STALE).await;
    let count = |g: &rage_server::room::Room| g.game.as_ref().unwrap().action_count();
    assert_eq!(count(&*room.lock().await), seq + 1);

    // The same bid sent again a round later, when bidding is right again.
    until_turn(&room, 0, Phase::Play).await;
    step(&room).await;
    until_turn(&room, 0, Phase::Bid).await;
    let before = count(&*room.lock().await);
    t.a.send(bid).await;
    t.a.until("a refusal", |v| v["code"] == STALE).await;
    assert_eq!(count(&*room.lock().await), before);

    // Moves that are not for them to make.
    let mut g = room.lock().await;
    let bid = |player, tricks| PlayerAction::Bid { player, tricks };
    for action in [
        PlayerAction::ContinueToNextRound,
        PlayerAction::Pass { player: 0 },
        bid(1, 0),
        bid(0, 10),
    ] {
        assert!(g.act(0, before, action).is_err(), "{action:?}");
    }
    let refused = g.act(1, before, bid(1, 0));
    assert_eq!(refused.unwrap_err(), "It is not your turn");
    assert_eq!(count(&g), before);
}

#[tokio::test]
async fn a_turn_that_runs_out_is_played_by_steady() {
    let lobby = lobby();
    let (code, _) = start_game(&lobby, fair(), &["Counter"]).await;
    let room = lobby.get_room(&code).unwrap();
    for phase in [Phase::Bid, Phase::Play] {
        until_turn(&room, 0, phase).await;
        let mut g = room.lock().await;
        g.players[0].conn = Some(1);
        assert!(matches!(g.tick(), Ok(Tick::Wait(_))), "not yet");
        g.step_start -= Duration::from_secs(65);
        let (before, by_hand) = (g.action_log.len(), g.human_actions);
        let expected = good_move(game(&g), 0);
        assert_eq!(g.tick(), Ok(Tick::Acted));
        assert_eq!(g.action_log[before..], [expected]);
        assert!(!g.players[0].away, "still here, only slow");
        assert_eq!(g.human_actions, by_hand);
    }
}

#[tokio::test]
async fn a_finished_trick_stays_for_a_while_and_costs_nobody_time() {
    let mut lobby = lobby();
    lobby.timing = Timing::default();
    let (code, _) = start_game(&lobby, fair(), &["Counter"]).await;
    let room = lobby.get_room(&code).unwrap();
    let mut g = room.lock().await;
    g.players[0].conn = Some(1);
    let sent = |g: &Room| serde_json::to_value(g.game_message(Role::Seat(0))).unwrap();
    let timing = g.timing;
    let mut leaders = [false; 2];
    while leaders.contains(&false) {
        let ended = trick_place(game(&g)).1;
        // Whoever moves, nothing else has happened yet.
        while trick_place(game(&g)).1 == ended {
            match game(&g).current_player().unwrap() {
                0 => {
                    let action = good_move(game(&g), 0);
                    person_acts(&mut g, 0, action).unwrap();
                }
                _ => {
                    assert!(matches!(g.tick(), Ok(Tick::Wait(_))));
                    g.step_start -= timing.trick_pause;
                    assert_eq!(g.tick(), Ok(Tick::Acted));
                }
            }
        }
        let message = sent(&g);
        assert!(message["hold_ms"].as_u64().unwrap() > 2000);
        assert_eq!(message["state"]["trick"], json!([]));
        let Some(leader) = game(&g).current_player() else {
            panic!("no round ended yet")
        };
        leaders[leader] = true;
        if leader == 0 {
            assert!(message["deadline_ms"].as_u64().unwrap() > 60_000);
        } else {
            // Longer than before an ordinary move.
            g.step_start -= timing.bot_delay;
            assert!(matches!(g.tick(), Ok(Tick::Wait(_))));
        }
        g.step_start -= timing.trick_pause;
        assert_eq!(sent(&g).get("hold_ms"), None);
        if trick_place(game(&g)).1 == 9 {
            return;
        }
        g.step_start = Instant::now();
    }
}

#[tokio::test]
async fn an_absent_player_hands_over_to_a_bot_and_takes_back_over() {
    let lobby = lobby();
    let (code, session) = start_game(&lobby, fair(), &["Counter"]).await;
    let room = lobby.get_room(&code).unwrap();
    until_turn(&room, 0, Phase::Play).await;
    let mut g = room.lock().await;
    g.step_start -= Duration::from_secs(65);
    assert_eq!(g.tick(), Ok(Tick::Acted));
    assert!(g.players[0].away);
    assert_eq!(g.lobby_state().players[0].stand_in, Some("Steady"));
    // From here the game plays itself, across rounds, without anyone.
    while g.game.as_ref().unwrap().view(None).round < 2 {
        assert_eq!(g.tick(), Ok(Tick::Acted));
    }
    let role = g.role_of(&session).unwrap();
    g.connect(role);
    assert!(!g.players[0].away);
    assert_eq!(g.lobby_state().players[0].stand_in, None);
    drop(g);
    until_turn(&room, 0, Phase::Play).await;
    assert!(matches!(room.lock().await.tick(), Ok(Tick::Wait(_))));
}

#[tokio::test]
async fn without_a_timer_an_absent_player_still_cannot_stall_the_table() {
    let lobby = lobby();
    let (code, _) = start_game(&lobby, challenges(), &["Counter"]).await;
    let room = lobby.get_room(&code).unwrap();
    until_turn(&room, 0, Phase::Play).await;
    let mut g = room.lock().await;
    g.turn_timer_secs = None;
    let long_ago = std::time::Instant::now() - Duration::from_secs(121);
    g.step_start = long_ago;
    g.players[0].conn = Some(1);
    g.players[0].disconnected_at = None;
    assert_eq!(g.tick(), Ok(Tick::Wait(Duration::MAX)), "they are thinking");
    g.players[0].conn = None;
    g.players[0].disconnected_at = Some(std::time::Instant::now());
    assert!(matches!(g.tick(), Ok(Tick::Wait(_))), "just dropped");
    g.players[0].disconnected_at = Some(long_ago);
    assert_eq!(g.tick(), Ok(Tick::Acted));
    assert!(g.players[0].away);
}

#[tokio::test]
async fn the_next_round_waits_only_for_people_who_are_here() {
    let mut lobby = lobby();
    lobby.timing.round_break = Duration::from_secs(60);
    let (state, mut t) = table(lobby, fair()).await;
    t.a.send(json!({ "type": "StartGame" })).await;
    t.a.wait_for("GameState").await;
    let room = state.lobby.get_room(&t.code).unwrap();
    until_round_over(&room).await;
    let round = |g: &rage_server::room::Room| g.game.as_ref().unwrap().view(None).round;
    t.a.send(json!({ "type": "Ready", "round": 0 })).await;
    t.b.until("Alice ready", |v| v["ready"] == json!([0])).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(round(&*room.lock().await), 0, "Bob is still reading");
    t.b.send(json!({ "type": "Ready", "round": 0 })).await;
    t.b.until("round two", |v| v["state"]["round"] == 1).await;

    // Bob leaves; Alice alone decides. A late "ready" for round one is ignored.
    until_round_over(&room).await;
    t.a.send(json!({ "type": "Ready", "round": 0 })).await;
    drop(t.b);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(round(&*room.lock().await), 1);
    t.a.send(json!({ "type": "Ready", "round": 1 })).await;
    t.a.until("round three", |v| v["state"]["round"] == 2).await;

    // Nobody answers: the pause ends by itself.
    until_round_over(&room).await;
    let mut g = room.lock().await;
    assert!(matches!(g.tick(), Ok(Tick::Wait(_))));
    g.step_start -= Duration::from_secs(65);
    assert_eq!(g.tick(), Ok(Tick::Acted));
    assert_eq!(round(&g), 3);
}

async fn until_round_over(room: &rage_server::room::SharedRoom) {
    while game(&*room.lock().await).phase() != Phase::RoundOver {
        step(room).await;
    }
}

#[tokio::test]
async fn sockets_must_say_who_they_are() {
    let (state, mut t) = table(lobby(), fair()).await;
    for (hello, close) in [
        (
            json!({ "type": "Hello", "session": "nope" }),
            ws::CLOSE_GONE,
        ),
        (json!({ "type": "StartGame" }), ws::CLOSE_POLICY),
    ] {
        let mut c = Client::open(t.addr, &t.code).await;
        c.send(hello).await;
        assert_eq!(c.closed().await, close);
        assert!(c.log.is_empty());
    }
    // A session only opens its own table.
    let (_, other) = post(
        t.addr,
        "/rooms",
        json!({ "player_name": "Eve", "num_players": 2 }),
    )
    .await;
    let mut c = Client::connect(t.addr, &t.code, &text(&other, "session_token")).await;
    assert_eq!(c.closed().await, ws::CLOSE_GONE);
    let bad = json!({ "player_name": "Eve", "num_players": 2, "rules": { "ruleset": "house" } });
    assert_eq!(post(t.addr, "/rooms", bad).await.0, 422);
    // A removed player is told so.
    t.a.send(json!({ "type": "KickPlayer", "slot": 1 })).await;
    t.b.wait_for("Kicked").await;
    assert_eq!(t.b.closed().await, ws::CLOSE_GONE);
    assert_eq!(state.lobby.sessions.len(), 2);
}

#[tokio::test]
async fn floods_and_large_messages_are_cut_off() {
    let state = std::sync::Arc::new(AppStateInner::new(lobby()));
    let addr = serve(state.clone()).await;
    let new = json!({ "player_name": "Alice", "num_players": 2 });
    let (_, created) = post(addr, "/rooms", new.clone()).await;
    let (code, session) = (text(&created, "room_code"), text(&created, "session_token"));
    let mut c = Client::connect(addr, &code, &session).await;
    for _ in 0..=limits::MAX_MESSAGES {
        c.send(json!({ "type": "Ping" })).await;
    }
    assert_eq!(c.closed().await, ws::CLOSE_POLICY);
    let mut c = Client::connect(addr, &code, &session).await;
    c.wait_for("RoomState").await;
    c.send(json!({ "type": "Ping", "x": "x".repeat(limits::MAX_WS_MESSAGE) }))
        .await;
    c.closed().await;

    let long = json!({ "player_name": "x".repeat(limits::MAX_BODY), "num_players": 2 });
    assert_eq!(post(addr, "/rooms", long).await.0, 413);
    let mut statuses = Vec::new();
    for _ in 0..limits::MAX_CREATES {
        statuses.push(post(addr, "/rooms", new.clone()).await.0);
    }
    assert_eq!(statuses[8], 200);
    assert_eq!(statuses[9], 400, "ten tables is this server's limit");
    assert_eq!(statuses.last(), Some(&429));
}

#[tokio::test]
async fn seats_move_and_bots_follow_the_rules() {
    let lobby = lobby();
    let (code, token, _) = lobby.create_room(" Alice ", 3, fair(), None).unwrap();
    assert!(lobby.create_room("x", 9, fair(), None).is_err());
    assert!(lobby.create_room("x", 1, fair(), None).is_err());
    let room = lobby.get_room(&code).unwrap();
    {
        let mut g = room.lock().await;
        assert_eq!(g.players[0].name, "Alice");
        assert!(g.configure_slot(1, "Bot:Fibber").is_err());
        g.set_rules(challenges()).unwrap();
        g.configure_slot(1, "Bot:Fibber").unwrap();
        assert!(g.set_rules(fair()).is_err(), "Fibber would be stranded");
        assert!(g.start_game(None).is_err(), "an empty seat");
        g.take_slot(Role::Seat(0), 2).unwrap();
        assert_eq!(
            (g.creator, g.role_of(token.as_str())),
            (2, Some(Role::Seat(2)))
        );
        g.set_num_players(2).unwrap();
        assert_eq!(g.creator, 1, "the empty seat went, not the host's");
        assert!(g.configure_slot(1, "Empty").is_err());
    }
    // A joiner may replace a bot, and can step out to watch and back in.
    let (bob, seat) = lobby.join_room(&code, "Bob", None).await.unwrap();
    assert_eq!(seat, 0);
    assert!(lobby.join_room(&code, "Cy", None).await.is_err());
    let mut g = room.lock().await;
    g.become_spectator(0).unwrap();
    assert_eq!(g.role_of(bob.as_str()), Some(Role::Spectator(0)));
    assert_eq!(g.players[0].slot_type, PlayerSlotType::Empty);
    g.take_slot(Role::Spectator(0), 0).unwrap();
    assert_eq!(g.role_of(bob.as_str()), Some(Role::Seat(0)));
}

#[tokio::test]
async fn bots_make_way_for_the_names_of_people() {
    let lobby = lobby();
    let (code, _, _) = lobby.create_room("LEO", 5, fair(), None).unwrap();
    let room = lobby.get_room(&code).unwrap();
    let names = |g: &rage_server::room::Room| -> Vec<String> {
        g.players.iter().map(|p| p.name.clone()).collect()
    };
    {
        let mut g = room.lock().await;
        for slot in 1..4 {
            g.configure_slot(slot, "Bot:Random").unwrap();
        }
        assert_eq!(names(&g), ["LEO", "Mia", "Zoe", "Max", ""]);
        g.configure_slot(1, "Empty").unwrap();
        g.configure_slot(2, "Bot:Counter").unwrap();
        assert_eq!(names(&g), ["LEO", "", "Zoe", "Max", ""]);
    }
    lobby.join_room(&code, "zoe", None).await.unwrap();
    assert_eq!(names(&*room.lock().await), ["LEO", "zoe", "Mia", "Max", ""]);
    // Someone who was watching sits down.
    lobby.spectate_room(&code, "Max", None).await.unwrap();
    let mut g = room.lock().await;
    g.take_slot(Role::Spectator(0), 4).unwrap();
    assert_eq!(names(&g), ["LEO", "zoe", "Mia", "Eva", "Max"]);
}

#[tokio::test]
async fn hosts_pass_on_and_empty_tables_are_cleared() {
    let lobby = lobby();
    let (code, _, _) = lobby.create_room("Alice", 2, fair(), None).unwrap();
    lobby.join_room(&code, "Bob", None).await.unwrap();
    let room = lobby.get_room(&code).unwrap();
    {
        let mut g = room.lock().await;
        g.connect(Role::Seat(1));
        g.players[0].disconnected_at = Some(std::time::Instant::now() - Duration::from_secs(61));
    }
    lobby.housekeeping().await;
    {
        let mut g = room.lock().await;
        assert_eq!(g.creator, 1);
        assert_eq!(g.players[0].slot_type, PlayerSlotType::Empty);
        g.players[1].conn = None;
    }
    assert_eq!(lobby.sessions.len(), 1);
    lobby.cleanup_stale_rooms(Duration::ZERO, Duration::ZERO);
    assert!(lobby.rooms.is_empty() && lobby.sessions.is_empty());
}
