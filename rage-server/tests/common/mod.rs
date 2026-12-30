#![allow(dead_code)]

use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use futures::{SinkExt, StreamExt};
use rage_core::game::{Game, Phase, PlayerAction};
use rage_core::rules::{RuleOptions, Ruleset};
use rage_core::strategies::strategy_by_name;
use rage_server::lobby::Lobby;
use rage_server::room::{Room, RoomPhase, SharedRoom, Tick, Timing};
use rage_server::store::Store;
use rage_server::{AppState, AppStateInner, build_app};
use serde_json::{Value, json};
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::protocol::Message;

pub fn fair() -> RuleOptions {
    RuleOptions::default()
}

pub fn challenges() -> RuleOptions {
    RuleOptions {
        ruleset: Ruleset::Challenges,
        ..fair()
    }
}

pub fn rulesets() -> [RuleOptions; 2] {
    [fair(), challenges()]
}

/// No pauses, so games run as fast as the engine.
pub fn instant(mut lobby: Lobby) -> Lobby {
    lobby.timing = Timing {
        bot_delay: Duration::ZERO,
        trick_pause: Duration::ZERO,
        challenge_pause: Duration::ZERO,
        round_break: Duration::ZERO,
        ..Timing::default()
    };
    lobby
}

pub fn persistent_lobby(dir: &Path) -> Lobby {
    instant(Lobby::with_store(
        10,
        Arc::new(Store::open_dir(dir).unwrap()),
    ))
}

/// Alice in seat 0 and bots after her. Returns `(code, session)`. Nothing
/// drives the game; see [`step`].
pub async fn start_game(lobby: &Lobby, rules: RuleOptions, bots: &[&str]) -> (String, String) {
    let (code, token, _) = lobby
        .create_room("Alice", bots.len() + 1, rules, None)
        .unwrap();
    let room = lobby.get_room(&code).unwrap();
    let mut g = room.lock().await;
    add_bots(&mut g, bots);
    g.start_game(None).unwrap();
    (code, token.as_str().to_string())
}

pub fn add_bots(room: &mut Room, bots: &[&str]) {
    let first = room.num_players() - bots.len();
    for (i, bot) in bots.iter().enumerate() {
        room.configure_slot(first + i, &format!("Bot:{bot}"))
            .unwrap();
    }
}

/// A sensible, honest move for `seat`, which never challenges.
pub fn good_move(game: &Game, seat: usize) -> PlayerAction {
    game.timeout_action(seat).unwrap().expect("their turn")
}

/// A move that may well break the rules of Challenges.
pub fn careless_move(game: &Game, seat: usize) -> PlayerAction {
    let random = strategy_by_name("Random").unwrap();
    match game.bot_action(seat, random.as_ref()).unwrap() {
        Some(play @ (PlayerAction::Bid { .. } | PlayerAction::Play { .. })) => play,
        _ => match good_move(game, seat) {
            PlayerAction::Answer { player, .. } => PlayerAction::Answer {
                player,
                show: game.action_count().is_multiple_of(2),
            },
            action => action,
        },
    }
}

pub fn trick_place(game: &Game) -> (usize, usize) {
    let view = game.view(None);
    (view.round, view.tricks.len())
}

pub fn game(room: &Room) -> &Game {
    room.game.as_ref().unwrap()
}

/// `seat` makes `action`, the way the page would send it.
pub fn person_acts(room: &mut Room, seat: usize, action: PlayerAction) -> Result<(), String> {
    let (seq, trick) = (game(room).action_count(), trick_place(game(room)));
    match action {
        PlayerAction::Challenge { target, .. } => room.challenge(seat, trick, target),
        PlayerAction::Pass { .. } => room.pass(seat, trick),
        action => room.act(seat, seq, action),
    }
}

/// Advance one action, with people moving as `pick` says. `false` once the game
/// is over.
pub async fn step_with(room: &SharedRoom, pick: fn(&Game, usize) -> PlayerAction) -> bool {
    let mut g = room.lock().await;
    if g.phase != RoomPhase::InGame {
        return false;
    }
    let waiting = game(&g).waiting_for();
    match waiting.into_iter().find(|&s| g.players[s].is_human()) {
        Some(seat) => {
            let action = pick(game(&g), seat);
            person_acts(&mut g, seat, action).unwrap();
        }
        None => assert_eq!(g.tick().unwrap(), Tick::Acted),
    }
    true
}

pub async fn step(room: &SharedRoom) -> bool {
    step_with(room, good_move).await
}

pub async fn steps(room: &SharedRoom, n: usize) {
    for _ in 0..n {
        assert!(step(room).await, "game ended too early");
    }
}

pub async fn play_to_end(room: &SharedRoom) {
    for _ in 0..50_000 {
        if !step(room).await {
            return;
        }
    }
    panic!("game did not finish");
}

/// Play until `seat` is up in `phase`.
pub async fn until_turn(room: &SharedRoom, seat: usize, phase: Phase) {
    loop {
        {
            let g = room.lock().await;
            if game(&g).current_player() == Some(seat) && game(&g).phase() == phase {
                return;
            }
        }
        assert!(step(room).await, "game ended first");
    }
}

pub fn new_state(lobby: Lobby) -> AppState {
    let mut state = AppStateInner::new(lobby);
    // Tests play far faster than people do.
    state.message_limit = usize::MAX;
    Arc::new(state)
}

pub async fn serve(state: AppState) -> SocketAddr {
    let app = build_app(state, None);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap();
    });
    addr
}

type Socket =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

/// A browser, more or less. Keeps every message it was ever sent.
pub struct Client {
    pub ws: Socket,
    pub log: Vec<String>,
    pub room: Value,
    pub game: Value,
}

impl Client {
    pub async fn open(addr: SocketAddr, code: &str) -> Self {
        let (ws, _) = connect_async(format!("ws://{addr}/api/rooms/{code}/ws"))
            .await
            .unwrap();
        Self {
            ws,
            log: Vec::new(),
            room: Value::Null,
            game: Value::Null,
        }
    }

    pub async fn connect(addr: SocketAddr, code: &str, session: &str) -> Self {
        let mut client = Self::open(addr, code).await;
        client
            .send(json!({ "type": "Hello", "session": session }))
            .await;
        client
    }

    pub async fn connect_as(addr: SocketAddr, code: &str, session: &str, token: &str) -> Self {
        let mut client = Self::open(addr, code).await;
        client
            .send(json!({ "type": "Hello", "session": session, "token": token }))
            .await;
        client
    }

    pub async fn send(&mut self, v: Value) {
        // A send to a socket the server just closed shows up in `next`.
        let _ = self.ws.send(Message::Text(v.to_string())).await;
    }

    /// The next message, or the close code.
    pub async fn next(&mut self) -> Result<Value, u16> {
        loop {
            let msg = tokio::time::timeout(Duration::from_secs(10), self.ws.next())
                .await
                .expect("timed out waiting for a message");
            match msg {
                Some(Ok(Message::Text(t))) => {
                    let v: Value = serde_json::from_str(&t).unwrap();
                    self.log.push(t);
                    match v["type"].as_str() {
                        Some("RoomState") => self.room = v.clone(),
                        Some("GameState") => self.game = v.clone(),
                        _ => {}
                    }
                    return Ok(v);
                }
                Some(Ok(Message::Close(f))) => return Err(f.map_or(0, |f| f.code.into())),
                Some(Ok(_)) => {}
                None | Some(Err(_)) => return Err(0),
            }
        }
    }

    pub async fn until(&mut self, what: &str, f: impl Fn(&Value) -> bool) -> Value {
        for _ in 0..5_000 {
            match self.next().await {
                Ok(v) if f(&v) => return v,
                Ok(_) => {}
                Err(code) => panic!("closed with {code} while waiting for {what}"),
            }
        }
        panic!("never saw {what}");
    }

    pub async fn wait_for(&mut self, kind: &str) -> Value {
        self.until(kind, |v| v["type"] == kind).await
    }

    /// Everything until the socket closes; returns the close code.
    pub async fn closed(&mut self) -> u16 {
        loop {
            if let Err(code) = self.next().await {
                return code;
            }
        }
    }

    pub fn seq(&self) -> u64 {
        self.game["seq"].as_u64().unwrap()
    }
}

pub async fn post(addr: SocketAddr, path: &str, body: Value) -> (u16, Value) {
    let res = reqwest::Client::new()
        .post(format!("http://{addr}/api{path}"))
        .json(&body)
        .send()
        .await
        .unwrap();
    let status = res.status().as_u16();
    let text = res.text().await.unwrap();
    let body = serde_json::from_str(&text).unwrap_or(Value::String(text));
    (status, body)
}

pub fn text(v: &Value, key: &str) -> String {
    v[key].as_str().unwrap().to_string()
}
