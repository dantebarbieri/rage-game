//! Nobody is ever sent anything that depends on a card they may not know, or on
//! whether an unchallenged play was legal.
//!
//! Plays full games over real sockets, keeping every message each player and a
//! spectator receives. Then, for each one, it changes everything hidden from
//! that person at random and checks that they would have been sent exactly the
//! same bytes.

mod common;

use std::io::Write;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::*;
use rage_core::game::{Game, PlayerAction};
use rage_core::rules::RuleOptions;
use rage_core::seed::GameSeed;
use rage_server::lobby::Lobby;
use rage_server::room::RoomPhase;
use rage_server::store::Store;
use serde_json::{Value, json};

#[derive(Clone, Default)]
struct Logs(Arc<Mutex<Vec<u8>>>);

impl Write for Logs {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn keys(v: &Value) -> Vec<&str> {
    v.as_object().unwrap().keys().map(String::as_str).collect()
}

fn is_over(v: &Value) -> bool {
    v["type"] == "GameState" && v["state"]["phase"] == "game_over"
}

struct Played {
    /// Everything each viewer was sent.
    logs: Vec<(Option<usize>, Vec<String>)>,
    /// Bodies of ordinary requests made while the game was on.
    http: Vec<String>,
    names: Vec<String>,
    seed: GameSeed,
    actions: Vec<PlayerAction>,
    sessions: Vec<String>,
    replay_ref: String,
}

async fn play(rules: RuleOptions, dir: &std::path::Path) -> Played {
    let mut lobby = persistent_lobby(dir);
    lobby.timing.bot_delay = Duration::from_millis(1);
    lobby.timing.challenge_pause = Duration::from_millis(1);
    let state = new_state(lobby);
    let addr = serve(state.clone()).await;
    let (_, created) = post(
        addr,
        "/rooms",
        json!({ "player_name": "Alice", "num_players": 4, "rules": rules }),
    )
    .await;
    let code = text(&created, "room_code");
    let (_, joined) = post(
        addr,
        &format!("/rooms/{code}/join"),
        json!({ "player_name": "Bob" }),
    )
    .await;
    let (_, watching) = post(
        addr,
        &format!("/rooms/{code}/spectate"),
        json!({ "player_name": "Eve" }),
    )
    .await;
    let sessions: Vec<String> = [&created, &joined, &watching]
        .iter()
        .map(|v| text(v, "session_token"))
        .collect();
    let mut players = vec![
        Client::connect(addr, &code, &sessions[0]).await,
        Client::connect(addr, &code, &sessions[1]).await,
    ];
    let mut watcher = Client::connect(addr, &code, &sessions[2]).await;
    let watcher = tokio::spawn(async move {
        watcher.until("the end", is_over).await;
        watcher
    });
    for (slot, bot) in [(2, "Counter"), (3, "Random")] {
        let msg =
            json!({ "type": "ConfigureSlot", "slot": slot, "player_type": format!("Bot:{bot}") });
        players[0].send(msg).await;
    }
    players[0].send(json!({ "type": "StartGame" })).await;

    let room = state.lobby.get_room(&code).unwrap();
    let mut http = Vec::new();
    let mut logs = Vec::new();
    let mut rejoined = 0;
    let mut moves = 0;
    for p in &mut players {
        p.wait_for("GameState").await;
    }
    let replay_ref = room.lock().await.local_ref.clone().unwrap();
    loop {
        let (turn, over) = {
            let g = room.lock().await;
            let game = game(&g);
            let turn = game.waiting_for().into_iter().find(|&s| s < 2);
            let turn = turn.filter(|_| g.phase == RoomPhase::InGame);
            (
                turn.map(|s| (s, game.action_count(), next_move(game, s, moves))),
                g.phase == RoomPhase::GameOver,
            )
        };
        if over {
            break;
        }
        let Some((seat, seq, action)) = turn else {
            tokio::time::sleep(Duration::from_millis(1)).await;
            continue;
        };
        let seen = |p: &Client| p.game["seq"].as_u64().unwrap();
        while seen(&players[seat]) < seq {
            players[seat].wait_for("GameState").await;
        }
        let view = &players[seat].game["state"];
        let place = (&view["round"], view["tricks"].as_array().unwrap().len());
        let msg = match action {
            PlayerAction::Challenge { target, .. } => json!({
                "type": "Challenge", "round": place.0, "trick": place.1, "target": target,
            }),
            PlayerAction::Pass { .. } => {
                json!({ "type": "Pass", "round": place.0, "trick": place.1 })
            }
            action => json!({ "type": "Action", "seq": seq, "action": action }),
        };
        moves += 1;
        // The other player tries the same move, sends nonsense and doubts a card
        // that is not there.
        let other = 1 - seat;
        players[other].send(msg.clone()).await;
        players[other]
            .send(json!({ "type": "Action", "seq": seq, "action": { "type": "peek" } }))
            .await;
        if moves % 3 == 0 {
            players[other]
                .send(json!({ "type": "Challenge", "round": 3, "trick": 9, "target": seat }))
                .await;
        }
        // Now and then somebody's connection drops and they come back.
        if moves % 20 == 0 {
            let mut old = std::mem::replace(
                &mut players[other],
                Client::connect(addr, &code, &sessions[other]).await,
            );
            assert_eq!(old.closed().await, 4409);
            logs.push((Some(other), old.log));
            players[other].wait_for("GameState").await;
            rejoined += 1;
        }
        if moves % 15 == 0 {
            for path in [
                format!("/rooms/{code}"),
                "/meta".into(),
                format!("/replays/{replay_ref}"),
            ] {
                let res = reqwest::get(format!("http://{addr}/api{path}"))
                    .await
                    .unwrap();
                let status = res.status();
                let body = res.text().await.unwrap();
                // The other player's message may have ended the game by now.
                if room.lock().await.phase == RoomPhase::GameOver {
                    break;
                }
                assert_eq!(status == 404, path.starts_with("/replays"), "{path}");
                http.push(body);
            }
        }
        players[seat].send(msg).await;
        while seen(&players[seat]) == seq {
            players[seat].wait_for("GameState").await;
        }
    }
    assert!(rejoined > 1);
    for p in &mut players {
        if !is_over(&p.game) {
            p.until("the end", is_over).await;
        }
    }
    let watcher = watcher.await.unwrap();
    let [a, b]: [Client; 2] = players.try_into().ok().unwrap();
    logs.extend([(Some(0), a.log), (Some(1), b.log), (None, watcher.log)]);

    let g = room.lock().await;
    let bundle = reqwest::get(format!("http://{addr}/api/replays/{replay_ref}"))
        .await
        .unwrap();
    assert_eq!(bundle.status(), 200, "open once the game is over");
    let game = g.game.as_ref().unwrap();
    Played {
        logs,
        http,
        names: g.players.iter().map(|p| p.name.clone()).collect(),
        seed: game.seed(),
        actions: g.action_log.clone(),
        sessions,
        replay_ref,
    }
}

/// Careless, and now and then a challenge.
fn next_move(game: &Game, seat: usize, moves: usize) -> PlayerAction {
    match game.can_challenge(seat).first() {
        Some(&target) if moves.is_multiple_of(5) => PlayerAction::Challenge {
            player: seat,
            target,
        },
        _ => careless_move(game, seat),
    }
}

/// Check every captured message against the same game with everything hidden from
/// its receiver changed. Returns how many of them had something to hide.
fn check(played: &Played, rules: RuleOptions) -> usize {
    let mut game = Game::new(rules, played.names.clone(), played.seed).unwrap();
    let mut captured: Vec<Vec<(Option<usize>, Value)>> = vec![vec![]; played.actions.len() + 1];
    for (viewer, log) in &played.logs {
        for text in log {
            let v: Value = serde_json::from_str(text).unwrap();
            match v["type"].as_str().unwrap() {
                "GameState" => {
                    captured[v["seq"].as_u64().unwrap() as usize].push((*viewer, v));
                }
                "RoomState" => {
                    assert_eq!(v["you"].as_u64().map(|s| s as usize), *viewer);
                    let state = v["state"].as_object().unwrap();
                    for key in state.keys() {
                        // Everything a room says, none of it about cards.
                        assert!(
                            [
                                "room_code",
                                "phase",
                                "players",
                                "spectators",
                                "num_players",
                                "rules",
                                "creator",
                                "turn_timer_secs",
                                "last_replay_ref"
                            ]
                            .contains(&key.as_str()),
                            "{key}"
                        );
                    }
                }
                "Error" => {
                    let code = v["code"].as_str().unwrap();
                    assert!(
                        ["refused", "stale", "invalid_message"].contains(&code),
                        "{v}"
                    );
                    if code == "refused" {
                        let m = v["message"].as_str().unwrap();
                        assert!(
                            ["It is not your turn", "It is nobody's turn"].contains(&m),
                            "{m}"
                        );
                    }
                }
                other => panic!("unexpected message {other}"),
            }
        }
    }
    let mut hidden = 0;
    // Hands shown, and given up without being shown: honest plays and lies.
    let mut answers = [0; 3];
    for (seq, messages) in captured.iter().enumerate() {
        for (viewer, v) in messages {
            for key in keys(v) {
                assert!(["type", "state", "seq", "deadline_ms", "hold_ms", "ready"].contains(&key));
            }
            let mut twin = Game::replay(
                rules,
                played.names.clone(),
                played.seed,
                played.actions[..seq].to_vec(),
            )
            .unwrap();
            twin.scramble_hidden(*viewer, seq as u64 * 31 + viewer.map_or(7, |v| v as u64));
            assert_ne!(twin.snapshot(), game.snapshot());
            hidden += 1;
            assert_eq!(
                serde_json::to_string(&v["state"]).unwrap(),
                serde_json::to_string(&serde_json::to_value(twin.view(*viewer)).unwrap()).unwrap(),
                "message {seq} to {viewer:?} depends on something hidden"
            );
        }
        if let Some(action) = played.actions.get(seq) {
            if let PlayerAction::Answer { player, show } = *action {
                let trick = game.snapshot().trick;
                let lie = trick.iter().any(|p| p.player == player && !p.legal);
                answers[if show { 0 } else { 1 + usize::from(lie) }] += 1;
            }
            game.apply(*action).unwrap();
        }
    }
    if rules != fair() {
        assert!(
            !answers.contains(&0),
            "not every answer came up: {answers:?}"
        );
    }
    hidden
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn no_message_depends_on_anything_hidden() {
    let logs = Logs::default();
    let sink = logs.clone();
    tracing_subscriber::fmt()
        .with_env_filter("info,rage_server=trace")
        .with_writer(move || sink.clone())
        .init();
    for rules in rulesets() {
        let dir = tempfile::tempdir().unwrap();
        let played = play(rules, dir.path()).await;
        let hidden = check(&played, rules);
        assert!(hidden > 300, "only {hidden} messages checked");

        let GameSeed::Key(key) = played.seed else {
            panic!("online games need a full-size seed");
        };
        let hex: String = key.iter().map(|b| format!("{b:02x}")).collect();
        let printed = String::from_utf8(logs.0.lock().unwrap().clone()).unwrap();
        assert!(!printed.contains("legal") && !printed.contains("show"));
        let mut heard: Vec<(Option<usize>, &String)> = Vec::new();
        for (viewer, log) in &played.logs {
            heard.extend(log.iter().map(|t| (*viewer, t)));
        }
        heard.extend(played.http.iter().chain([&printed]).map(|t| (None, t)));
        for (viewer, said) in heard {
            assert!(!said.contains(&hex), "the seed got out: {said}");
            for session in &played.sessions {
                assert!(!said.contains(session.as_str()), "a session got out");
            }
            let over = said.contains("\"last_replay_ref\"");
            assert!(over || !said.contains(&played.replay_ref), "{viewer:?}");
        }
    }
}

/// `export-replays` and the replay endpoint say nothing about a game in play.
#[tokio::test]
async fn unfinished_games_are_never_exported() {
    let dir = tempfile::tempdir().unwrap();
    let lobby = persistent_lobby(dir.path());
    let (code, _) = start_game(&lobby, fair(), &["Counter"]).await;
    let room = lobby.get_room(&code).unwrap();
    steps(&room, 40).await;
    let out = tempfile::tempdir().unwrap();
    let store = Store::open_read_only(dir.path()).unwrap();
    let report = rage_server::compat::export_replays(&store, out.path()).unwrap();
    assert_eq!((report.stored, report.rebuilt), (0, 0));
    assert_eq!(std::fs::read_dir(out.path()).unwrap().count(), 0);
}

#[tokio::test]
async fn seeds_are_random_and_full_size() {
    let lobby = Lobby::new(10);
    let mut seen = std::collections::HashSet::new();
    for _ in 0..5 {
        let (code, _) = start_game(&lobby, fair(), &["Random"]).await;
        let room = lobby.get_room(&code).unwrap();
        let seed = room.lock().await.game.as_ref().unwrap().seed();
        let GameSeed::Key(key) = seed else {
            panic!("a guessable seed")
        };
        assert!(seen.insert(key));
        assert!(!format!("{seed:?}").contains(&format!("{:02x}{:02x}", key[0], key[1])));
    }
}
