//! One socket per player or spectator, and the driver that moves each game on.
//!
//! A socket never forwards messages meant for anyone else: it wakes when its
//! room changes and asks the room for its own player's view.

use std::time::{Duration, Instant};

use axum::extract::ws::{CloseFrame, Message, WebSocket};
use futures::stream::{SplitSink, SplitStream};
use futures::{SinkExt, StreamExt};
use game_accounts::auth::{AuthError, Player, REVOKED_CLOSE_CODE, TokenVerifier};
use game_accounts::client::unix_now;
use game_accounts::protocol::EventEnvelope;
use tokio::sync::broadcast;

use crate::AppState;
use crate::limits::{Limiter, MESSAGE_WINDOW, clean_name};
use crate::messages::{ClientMessage, ServerMessage};
use crate::room::{PAUSED, Revision, Role, RoomPhase, STALE, SharedRoom, Tick};
use crate::store::PAUSED_RETRY_MS;

/// How long a new socket may take to say who it is.
const HELLO_TIMEOUT: Duration = Duration::from_secs(5);
/// Presence heartbeat; accounts expires presence after 45 s without one.
const PRESENCE_INTERVAL: Duration = Duration::from_secs(20);
/// Browsers answer pings even in a background tab, so silence for
/// [`SILENCE`] means the connection is dead.
const PING_INTERVAL: Duration = Duration::from_secs(15);
const SILENCE: Duration = Duration::from_secs(45);
const SEND_TIMEOUT: Duration = Duration::from_secs(10);
const CLOSE_TIMEOUT: Duration = Duration::from_secs(2);

/// Policy violation: a bad first frame, a bad accounts token or too many
/// messages.
pub const CLOSE_POLICY: u16 = 1008;
/// "Service restart": tells clients to reconnect promptly. Their game will be
/// waiting once the new process has resumed it.
pub const CLOSE_SERVICE_RESTART: u16 = 1012;
/// "Try again later": this server has to hear from accounts before it can check
/// anyone's sign-in. That says nothing about the player.
pub const CLOSE_TRY_AGAIN: u16 = 1013;
/// The session or its room no longer exists. Reconnecting cannot help.
pub const CLOSE_GONE: u16 = 4404;
/// The same seat was opened in another tab or on another device.
pub const CLOSE_REPLACED: u16 = 4409;

type Tx = SplitSink<WebSocket, Message>;
type Events = broadcast::Receiver<EventEnvelope>;
type Close = (u16, &'static str);

const GONE: Close = (CLOSE_GONE, "this seat no longer exists");

async fn first_text(rx: &mut SplitStream<WebSocket>) -> Option<String> {
    loop {
        match rx.next().await {
            Some(Ok(Message::Text(t))) => return Some(t.to_string()),
            Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
            _ => return None,
        }
    }
}

/// Check the first frame. Returns the session, its room and, on an account's
/// seat, the verified account.
async fn hello(
    rx: &mut SplitStream<WebSocket>,
    state: &AppState,
    code: &str,
) -> Result<(String, SharedRoom, Option<(Player, Events)>), Close> {
    let first = tokio::time::timeout(HELLO_TIMEOUT, first_text(rx)).await;
    let Some(text) = first.ok().flatten() else {
        return Err((CLOSE_POLICY, "hello required"));
    };
    let Ok(ClientMessage::Hello { session, token }) = serde_json::from_str(&text) else {
        return Err((CLOSE_POLICY, "hello required"));
    };
    let room = state.lobby.session_room(&session, code).ok_or(GONE)?;
    let (seat_account, accounts) = {
        let g = room.lock().await;
        let account = match g.role_of(&session).ok_or(GONE)? {
            Role::Seat(i) => g.players[i].account,
            Role::Spectator(i) => g.spectators[i].account,
        };
        (account, g.accounts.clone())
    };
    let Some((seat_account, accounts)) = seat_account.zip(accounts) else {
        return Ok((session, room, None));
    };
    // The session alone is not enough for an account's seat.
    let events = accounts.client.events();
    match accounts.verify(token.as_deref().unwrap_or_default()) {
        Ok(player) if player.id == seat_account.id => Ok((session, room, Some((player, events)))),
        Ok(_) => Err((CLOSE_POLICY, "seat belongs to another account")),
        Err(AuthError::Revoked) => Err((REVOKED_CLOSE_CODE, "session revoked")),
        Err(e) if token.is_some() && crate::try_again(&e) => {
            Err((CLOSE_TRY_AGAIN, "accounts is reconnecting"))
        }
        Err(_) => Err((CLOSE_POLICY, "sign-in required")),
    }
}

pub async fn handle_ws(ws: WebSocket, state: AppState, code: String) {
    let (mut tx, mut rx) = ws.split();
    let (session, room, mut authed) = match hello(&mut rx, &state, &code).await {
        Ok(ok) => ok,
        Err(close) => return send_close(&mut tx, &mut rx, close).await,
    };
    let (conn, mut changes) = {
        let mut g = room.lock().await;
        let Some(role) = g.role_of(&session) else {
            drop(g);
            return send_close(&mut tx, &mut rx, GONE).await;
        };
        // Matchmaking knows accounts, not names, so its seats start with a placeholder.
        if let (Role::Seat(i), Some((player, _))) = (&role, &authed)
            && g.queue.is_some()
            && g.phase == RoomPhase::Lobby
            && let Some(name) = clean_name(&player.name)
        {
            g.players[*i].name = name;
            g.name_bots();
            g.room_changed();
        }
        (g.connect(role), g.subscribe())
    };
    crate::queue::maybe_start(&state, &room).await;

    let mut socket = Socket {
        room: room.clone(),
        session: session.clone(),
        conn,
        sent: None,
    };
    let mut shutdown = state.shutdown.subscribe();
    // Signed-in seats report presence while connected; it expires on the
    // accounts side when the heartbeats stop.
    let account = authed.as_ref().map(|(p, _)| p.id);
    let mut presence = tokio::time::interval(PRESENCE_INTERVAL);
    let mut ping = tokio::time::interval(PING_INTERVAL);
    let mut heard = Instant::now();
    let limiter = Limiter::new(state.message_limit, MESSAGE_WINDOW);
    changes.mark_changed();

    let close: Option<Close> = loop {
        tokio::select! {
            _ = shutdown.changed() => break Some((CLOSE_SERVICE_RESTART, "server restarting")),
            changed = changes.changed() => {
                if changed.is_err() {
                    break Some(GONE);
                }
                let now = *changes.borrow_and_update();
                match socket.updates(now).await {
                    Ok(messages) => {
                        let mut ok = true;
                        for m in &messages {
                            ok = ok && send_msg(&mut tx, m).await;
                        }
                        if !ok {
                            break None;
                        }
                    }
                    Err((goodbye, close)) => {
                        if let Some(reason) = goodbye {
                            send_msg(&mut tx, &ServerMessage::Kicked { reason }).await;
                        }
                        break Some(close);
                    }
                }
            }
            _ = presence.tick(), if account.is_some() => {
                if let Some(account_id) = account {
                    send_presence(&room, account_id).await;
                }
            }
            _ = ping.tick() => {
                if heard.elapsed() > SILENCE || !send(&mut tx, Message::Ping(Vec::new().into())).await {
                    break None;
                }
            }
            ev = next_event(&mut authed) => {
                if matches!(ev, Err(broadcast::error::RecvError::Closed)) {
                    // Accounts client gone; stop watching rather than spin.
                    authed = None;
                } else if let Some((player, _)) = &authed
                    && revoked(ev, player, &room).await
                {
                    break Some((REVOKED_CLOSE_CODE, "session revoked"));
                }
            }
            msg = rx.next() => {
                heard = Instant::now();
                match msg {
                    Some(Ok(Message::Text(text))) => {
                        if !limiter.allow(()) {
                            break Some((CLOSE_POLICY, "too many messages"));
                        }
                        if let Some(reply) = handle_message(&text, &state, &room, &session, conn).await
                            && !send_msg(&mut tx, &reply).await
                        {
                            break None;
                        }
                    }
                    Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break None,
                    _ => {}
                }
            }
        }
    };
    room.lock().await.disconnect(&session, conn);
    if let Some(close) = close {
        send_close(&mut tx, &mut rx, close).await;
    }
}

struct Socket {
    room: SharedRoom,
    session: String,
    conn: u64,
    /// The revision this client last heard about.
    sent: Option<Revision>,
}

impl Socket {
    /// Messages that bring this client up to date, or why it has to go.
    async fn updates(
        &mut self,
        now: Revision,
    ) -> Result<Vec<ServerMessage>, (Option<String>, Close)> {
        let g = self.room.lock().await;
        let kicked = |reason: &str| (Some(reason.to_string()), GONE);
        if let Some(reason) = &g.closed {
            return Err(kicked(reason));
        }
        let role = g
            .role_of(&self.session)
            .ok_or_else(|| kicked("The host removed you from the table"))?;
        if g.conn_of(role) != Some(self.conn) {
            return Err((None, (CLOSE_REPLACED, "opened somewhere else")));
        }
        let mut out = Vec::new();
        if self.sent.is_none_or(|s| s.room != now.room) {
            out.push(g.room_message(role));
        }
        if self.sent.is_none_or(|s| s.game != now.game)
            && let Some(m) = g.game_message(role)
        {
            out.push(m);
        }
        self.sent = Some(now);
        Ok(out)
    }
}

fn err(code: &str, message: impl Into<String>) -> ServerMessage {
    ServerMessage::Error {
        code: code.to_string(),
        message: message.into(),
    }
}

/// Handle one message. The return value goes to the sender alone; everyone
/// else hears about changes through the room.
async fn handle_message(
    text: &str,
    state: &AppState,
    room: &SharedRoom,
    session: &str,
    conn: u64,
) -> Option<ServerMessage> {
    use ClientMessage as M;
    let Ok(msg) = serde_json::from_str::<M>(text) else {
        return Some(err("invalid_message", "That message made no sense"));
    };
    if matches!(msg, M::Ping) {
        return Some(ServerMessage::Pong);
    }
    let mut g = room.lock().await;
    let role = g.role_of(session)?;
    if g.conn_of(role) != Some(conn) {
        return None;
    }
    let seat = match role {
        Role::Seat(seat) => seat,
        Role::Spectator(_) if matches!(msg, M::TakeSlot { .. }) => usize::MAX,
        Role::Spectator(_) => return Some(err("spectator_only", "You are only watching")),
    };
    let playing = matches!(
        msg,
        M::Action { .. } | M::Challenge { .. } | M::Pass { .. } | M::Ready { .. }
    );
    if g.queue.is_some() && !playing {
        // After a matched game the room becomes an ordinary one.
        if !(g.phase == RoomPhase::GameOver && matches!(msg, M::ReturnToLobby)) {
            return Some(err("queue_room", "Matched tables cannot be changed"));
        }
    }
    let anyone = playing || matches!(msg, M::TakeSlot { .. } | M::BecomeSpectator);
    if !anyone && seat != g.creator {
        return Some(err("not_host", "Only the host can do that"));
    }
    let result = match msg {
        M::Ping | M::Hello { .. } => Ok(()),
        M::ConfigureSlot { slot, player_type } => g.configure_slot(slot, &player_type),
        M::SetNumPlayers { num_players } => g.set_num_players(num_players),
        M::SetRules { rules } => g.set_rules(rules),
        M::SetTurnTimer { secs } => g.set_turn_timer(secs),
        M::KickPlayer { slot } => g.kick_player(slot).map(|token| {
            if let Some(token) = token {
                state.lobby.sessions.remove(token.as_str());
            }
        }),
        M::PromoteHost { slot } => g.promote_host(slot),
        M::StartGame => {
            let started = g.start_game(None);
            if started.is_ok() {
                drive(room.clone());
            }
            started
        }
        M::ReturnToLobby => g.return_to_lobby(),
        M::TakeSlot { slot } => g.take_slot(role, slot),
        M::BecomeSpectator => g.become_spectator(seat),
        M::Action { seq, action } => g.act(seat, seq, action),
        M::Challenge {
            round,
            trick,
            target,
        } => g.challenge(seat, (round, trick), target),
        M::Pass { round, trick } => g.pass(seat, (round, trick)),
        M::Ready { round } => g.set_ready(seat, round),
    };
    match result {
        Ok(()) => None,
        Err(e) if e == PAUSED => Some(ServerMessage::Paused {
            retry_after_ms: PAUSED_RETRY_MS,
        }),
        Err(e) if e == STALE => Some(err(STALE, "The game has moved on since then")),
        Err(e) => Some(err("refused", e)),
    }
}

/// Run a game: bots, clocks, forfeits and the pause between rounds. One
/// task per game, asleep until the next thing is due or the room changes.
pub fn drive(room: SharedRoom) {
    tokio::spawn(async move {
        let mut changes = room.lock().await.subscribe();
        loop {
            changes.mark_unchanged();
            let tick = room.lock().await.tick();
            let wait = match tick {
                Ok(Tick::Done) => return,
                Ok(Tick::Acted) => Duration::ZERO,
                Ok(Tick::Wait(d)) => d,
                Err(e) if e == PAUSED => Duration::from_millis(PAUSED_RETRY_MS),
                Err(e) => {
                    tracing::error!("a game could not move on: {e}");
                    // Something else may be changing the room all the while.
                    tokio::time::sleep(Duration::from_secs(1)).await;
                    continue;
                }
            };
            tokio::select! {
                _ = tokio::time::sleep(wait) => {}
                _ = changes.changed() => {}
            }
        }
    });
}

/// Best-effort presence for a connected, signed-in player.
async fn send_presence(room: &SharedRoom, account_id: uuid::Uuid) {
    let (accounts, update) = {
        let g = room.lock().await;
        let Some(accounts) = g.accounts.clone() else {
            return;
        };
        if !g
            .players
            .iter()
            .any(|p| p.account.is_some_and(|a| a.id == account_id))
        {
            return;
        }
        let in_game = g.phase == RoomPhase::InGame;
        let update = game_accounts::protocol::PresenceUpdate {
            account_id,
            state: if in_game { "playing" } else { "in_lobby" }.to_string(),
            room_code: Some(g.code.clone()),
            joinable: g.phase == RoomPhase::Lobby && g.queue.is_none() && g.free_slot().is_some(),
        };
        (accounts, update)
    };
    tokio::spawn(async move {
        if let Err(e) = accounts.client.presence(update).await {
            tracing::debug!("presence not sent: {e}");
        }
    });
}

/// Next accounts event for an authenticated socket; never resolves for an
/// anonymous one.
async fn next_event(
    authed: &mut Option<(Player, Events)>,
) -> Result<EventEnvelope, broadcast::error::RecvError> {
    match authed {
        Some((_, rx)) => rx.recv().await,
        None => std::future::pending().await,
    }
}

/// Whether an accounts event ends this player's session (revoked or
/// suspended). After a lag, re-check the admission state directly.
async fn revoked(
    ev: Result<EventEnvelope, broadcast::error::RecvError>,
    player: &Player,
    room: &SharedRoom,
) -> bool {
    let now = unix_now();
    match ev {
        Ok(env) => TokenVerifier::closes_player(&env.event, player, now),
        Err(broadcast::error::RecvError::Lagged(_)) => {
            let accounts = room.lock().await.accounts.clone();
            accounts.is_some_and(|a| !a.client.verifier().admitted_player_allowed(player, now))
        }
        Err(broadcast::error::RecvError::Closed) => false,
    }
}

async fn send(tx: &mut Tx, msg: Message) -> bool {
    matches!(
        tokio::time::timeout(SEND_TIMEOUT, tx.send(msg)).await,
        Ok(Ok(()))
    )
}

async fn send_msg(tx: &mut Tx, msg: &ServerMessage) -> bool {
    let json = serde_json::to_string(msg).expect("a message serializes");
    send(tx, Message::Text(json.into())).await
}

/// Close, then wait for the browser to do the same. Hanging up with anything
/// still unread would reset the connection and could lose the close code.
async fn send_close(tx: &mut Tx, rx: &mut SplitStream<WebSocket>, (code, reason): Close) {
    let frame = CloseFrame {
        code,
        reason: reason.into(),
    };
    send(tx, Message::Close(Some(frame))).await;
    let answer = async { while let Some(Ok(_)) = rx.next().await {} };
    let _ = tokio::time::timeout(CLOSE_TIMEOUT, answer).await;
}
