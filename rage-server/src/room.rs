//! One room: its seats, its settings and the game in play.
//!
//! Everything a socket sends is built here for one receiver at a time (see
//! [`Room::game_message`]), so no other player's view ever exists on its way to
//! them.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rage_core::game::{ENGINE_REV, Game, Phase, PlayerAction};
use rage_core::rules::{RuleOptions, Rules};
use rage_core::seed::GameSeed;
use rage_core::strategy::Strategy;
use tokio::sync::watch;
use uuid::Uuid;

use crate::accounts::{self, Accounts, SeatAccount};
use crate::blocking::blocking;
use crate::bot_names::{BOT_NAMES, free_name, same_name};
use crate::bundle::{self, REPLAY_FORMAT};
use crate::history::{self, HistoryInput};
use crate::messages::{LobbyPlayer, LobbySpectator, PlayerSlotType, RoomLobbyState, ServerMessage};
use crate::queue::QueuedStart;
use crate::session::SessionToken;
use crate::store::{
    self, ActionRecord, FinishRecord, GameConfig, GameRoomRecord, LedgerMode, LedgerStage,
    PAUSED_RETRY_MS, SeatRecord, Store,
};
use crate::strategies;

pub const MIN_PLAYERS: usize = Rules::MIN_PLAYERS;
pub const MAX_PLAYERS: usize = Rules::MAX_PLAYERS;

/// Error for a commit refused because the server is quiesced for a deploy.
/// Callers turn it into `ServerMessage::Paused` and retry.
pub const PAUSED: &str = "paused";
/// Error for an action decided on an older state, such as a double click.
pub const STALE: &str = "stale";

const LOBBY_KICK: Duration = Duration::from_secs(60);
/// People waiting for a party go back to their messages, or lock their phone.
const PARTY_LOBBY_KICK: Duration = Duration::from_secs(600);
const HOST_PROMOTE: Duration = Duration::from_secs(10);
const SPECTATOR_KICK: Duration = Duration::from_secs(300);
/// How often to look again while something other than the clock may change.
const POLL: Duration = Duration::from_secs(1);

/// How long things take. Shortened by tests.
#[derive(Debug, Clone, Copy)]
pub struct Timing {
    /// Before a bot moves.
    pub bot_delay: Duration,
    /// The same once a trick has ended or a challenge was settled, for everyone
    /// to see what happened.
    pub trick_pause: Duration,
    /// The same while a person may challenge the newest play.
    pub challenge_pause: Duration,
    /// How long a finished trick can be challenged, for everyone together.
    pub challenge_window: Duration,
    /// To answer a challenge.
    pub answer: Duration,
    /// Longest pause to read the scores between rounds.
    pub round_break: Duration,
    /// With the turn timer off, how long an absent player holds up the table.
    pub absent: Duration,
    /// Before an absent player forfeits a rated game on their own turn.
    pub forfeit_grace: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            bot_delay: Duration::from_millis(900),
            trick_pause: Duration::from_millis(2500),
            challenge_pause: Duration::from_secs(3),
            challenge_window: Duration::from_secs(8),
            answer: Duration::from_secs(15),
            round_break: Duration::from_secs(60),
            absent: Duration::from_secs(120),
            forfeit_grace: accounts::FORFEIT_GRACE,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoomPhase {
    Lobby,
    InGame,
    GameOver,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlotAccount {
    pub id: Uuid,
    pub guest: bool,
}

#[derive(Debug, Clone)]
pub struct PlayerSlot {
    pub name: String,
    pub slot_type: PlayerSlotType,
    pub session_token: Option<SessionToken>,
    /// The socket serving this seat. A newer one replaces it.
    pub conn: Option<u64>,
    pub disconnected_at: Option<Instant>,
    /// Accounts identity of a signed-in human.
    pub account: Option<SlotAccount>,
    /// Let a turn run out while absent, so a bot plays until they return.
    pub away: bool,
}

impl PlayerSlot {
    fn empty() -> Self {
        Self {
            name: String::new(),
            slot_type: PlayerSlotType::Empty,
            session_token: None,
            conn: None,
            disconnected_at: None,
            account: None,
            away: false,
        }
    }

    pub fn human(name: String, token: SessionToken, account: Option<SlotAccount>) -> Self {
        Self {
            name,
            slot_type: PlayerSlotType::Human,
            session_token: Some(token),
            disconnected_at: Some(Instant::now()),
            account,
            ..Self::empty()
        }
    }

    pub fn is_human(&self) -> bool {
        self.slot_type == PlayerSlotType::Human
    }

    pub fn connected(&self) -> bool {
        self.conn.is_some()
    }
}

#[derive(Debug, Clone)]
pub struct Spectator {
    pub name: String,
    pub session_token: SessionToken,
    pub conn: Option<u64>,
    pub disconnected_at: Option<Instant>,
    pub account: Option<SlotAccount>,
}

/// Who a session token stands for right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Seat(usize),
    Spectator(usize),
}

/// Counts changes, so each socket knows which messages it owes its client.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Revision {
    pub room: u64,
    pub game: u64,
}

/// What the driver should do next.
#[derive(Debug, PartialEq, Eq)]
pub enum Tick {
    Acted,
    Wait(Duration),
    /// No game is running.
    Done,
}

pub struct Room {
    pub code: String,
    pub phase: RoomPhase,
    pub rules: RuleOptions,
    pub turn_timer_secs: Option<u64>,
    pub creator: usize,
    pub players: Vec<PlayerSlot>,
    pub spectators: Vec<Spectator>,
    pub timing: Timing,
    pub last_activity: Instant,
    changes: watch::Sender<Revision>,
    next_conn: u64,
    /// Why the room closed. Sockets pass it on and hang up.
    pub closed: Option<String>,

    pub store: Arc<Store>,
    pub accounts: Option<Arc<Accounts>>,
    /// Set for rooms created by accounts matchmaking.
    pub queue: Option<crate::queue::QueueInfo>,
    /// Set for rooms opened by a party link.
    pub party: Option<Uuid>,

    pub game: Option<Game>,
    /// Secret until the game is over.
    seed: GameSeed,
    /// Every action applied, in order. Replaying them from the seed gives the
    /// same game.
    pub action_log: Vec<PlayerAction>,
    /// Ledger key of the current (or last) game.
    pub local_ref: Option<String>,
    pub last_replay_ref: Option<String>,
    /// The accounts that may see that replay. Anyone may if there are none.
    replay_viewers: Vec<Uuid>,
    /// How the current game reports to accounts.
    pub ledger: Option<LedgerMode>,
    pub started_at: Option<i64>,
    /// Actions in the current game made by a human (history gate).
    pub human_actions: u64,
    /// `(seat, unix_at)` of seats that forfeited this game.
    pub forfeits: Vec<(usize, i64)>,
    /// Seats done with the scores of the round just played.
    pub ready: BTreeSet<usize>,
    /// When the current step, or the pause between rounds, began.
    pub step_start: Instant,
    /// The step began with the end of a trick.
    trick_ended: bool,
    /// Number of actions at which no bot wanted to do anything.
    bots_declined: Option<u64>,
    /// Last turn-snapshot revision sent to accounts.
    turn_rev: u64,
    /// When penalties last became allowed again after an accounts outage:
    /// graces restart in full from here.
    penalties_up_since: Option<Instant>,
    /// Penalties were seen disallowed and have not been seen allowed since.
    penalties_down: bool,
}

pub type SharedRoom = Arc<tokio::sync::Mutex<Room>>;

/// The round and the number of finished tricks in it, which together name the
/// trick on the table.
fn trick_place(game: &Game) -> (usize, usize) {
    let view = game.view(None);
    (view.round, view.tricks.len())
}

fn check_players(n: usize) -> Result<(), String> {
    if (MIN_PLAYERS..=MAX_PLAYERS).contains(&n) {
        Ok(())
    } else {
        Err(format!("Rage takes {MIN_PLAYERS} to {MAX_PLAYERS} players"))
    }
}

fn store_error(e: &rusqlite::Error, what: &str) -> String {
    if store::is_paused_error(e) {
        return PAUSED.to_string();
    }
    tracing::error!("{what}: {e}");
    "The server could not save that. Please try again.".to_string()
}

impl Room {
    pub fn new(
        code: String,
        rules: RuleOptions,
        num_players: usize,
        store: Arc<Store>,
        accounts: Option<Arc<Accounts>>,
    ) -> Result<Self, String> {
        check_players(num_players)?;
        Ok(Room {
            code,
            phase: RoomPhase::Lobby,
            rules,
            turn_timer_secs: Some(60),
            creator: 0,
            players: vec![PlayerSlot::empty(); num_players],
            spectators: Vec::new(),
            timing: Timing::default(),
            last_activity: Instant::now(),
            changes: watch::Sender::new(Revision::default()),
            next_conn: 0,
            closed: None,
            store,
            accounts,
            queue: None,
            party: None,
            game: None,
            seed: GameSeed::Number(0),
            action_log: Vec::new(),
            local_ref: None,
            last_replay_ref: None,
            replay_viewers: Vec::new(),
            ledger: None,
            started_at: None,
            human_actions: 0,
            forfeits: Vec::new(),
            ready: BTreeSet::new(),
            step_start: Instant::now(),
            trick_ended: false,
            bots_declined: None,
            turn_rev: 0,
            penalties_up_since: None,
            penalties_down: false,
        })
    }

    pub fn num_players(&self) -> usize {
        self.players.len()
    }

    pub fn touch(&mut self) {
        self.last_activity = Instant::now();
    }

    pub fn phase_label(&self) -> &'static str {
        match self.phase {
            RoomPhase::Lobby => "lobby",
            RoomPhase::InGame => "in_game",
            RoomPhase::GameOver => "game_over",
        }
    }

    // ─── Telling sockets ─────────────────────────────────────────────

    pub fn subscribe(&self) -> watch::Receiver<Revision> {
        self.changes.subscribe()
    }

    pub fn room_changed(&self) {
        self.changes.send_modify(|r| r.room += 1);
    }

    pub fn game_changed(&self) {
        self.changes.send_modify(|r| r.game += 1);
    }

    pub fn close(&mut self, reason: &str) {
        self.closed = Some(reason.to_string());
        self.room_changed();
    }

    /// The game as `role` may see it. This is the only way game state leaves
    /// the server while a game is running.
    pub fn game_message(&self, role: Role) -> Option<ServerMessage> {
        let game = self.game.as_ref()?;
        let seat = match role {
            Role::Seat(seat) => Some(seat),
            Role::Spectator(_) => None,
        };
        let millis = |d: Duration| d.as_millis() as u64;
        let hold = self.trick_ended.then(|| {
            let since = self.active_elapsed(self.step_start);
            millis(self.timing.trick_pause.saturating_sub(since))
        });
        Some(ServerMessage::GameState {
            state: Box::new(game.view(seat)),
            seq: game.action_count(),
            deadline_ms: self.time_left().map(millis),
            hold_ms: hold.filter(|&ms| ms > 0),
            ready: self.ready.iter().copied().collect(),
        })
    }

    pub fn room_message(&self, role: Role) -> ServerMessage {
        ServerMessage::RoomState {
            you: match role {
                Role::Seat(seat) => Some(seat),
                Role::Spectator(_) => None,
            },
            state: RoomLobbyState {
                last_replay_ref: self.replay_for(role),
                ..self.lobby_state()
            },
        }
    }

    /// The last game's replay, if `role` may open it. The rule is that of
    /// [`crate::history::replay_viewers`].
    fn replay_for(&self, role: Role) -> Option<String> {
        let account = match role {
            Role::Seat(i) => self.players[i].account,
            Role::Spectator(i) => self.spectators[i].account,
        };
        let allowed = self.replay_viewers.is_empty()
            || account.is_some_and(|a| self.replay_viewers.contains(&a.id));
        self.last_replay_ref.clone().filter(|_| allowed)
    }

    pub fn lobby_state(&self) -> RoomLobbyState {
        RoomLobbyState {
            room_code: self.code.clone(),
            phase: self.phase_label().to_string(),
            players: self
                .players
                .iter()
                .enumerate()
                .map(|(i, p)| LobbyPlayer {
                    slot: i,
                    name: p.name.clone(),
                    player_type: p.slot_type.clone(),
                    connected: p.connected(),
                    away: p.away,
                    stand_in: p.away.then_some(accounts::TAKEOVER_STRATEGY),
                    forfeited: self.forfeits.iter().any(|(s, _)| *s == i),
                })
                .collect(),
            spectators: self
                .spectators
                .iter()
                .map(|s| LobbySpectator {
                    name: s.name.clone(),
                    connected: s.conn.is_some(),
                })
                .collect(),
            num_players: self.num_players(),
            rules: self.rules,
            creator: self.creator,
            turn_timer_secs: self.turn_timer_secs,
            last_replay_ref: self.last_replay_ref.clone(),
            ledger: self.ledger,
            queue: self.queue.as_ref().map(|q| q.status.label().to_string()),
            party: self.party,
        }
    }

    // ─── People coming and going ─────────────────────────────────────

    pub fn role_of(&self, token: &str) -> Option<Role> {
        let is = |t: &SessionToken| t.as_str() == token;
        self.players
            .iter()
            .position(|p| p.session_token.as_ref().is_some_and(is))
            .map(Role::Seat)
            .or_else(|| {
                self.spectators
                    .iter()
                    .position(|s| is(&s.session_token))
                    .map(Role::Spectator)
            })
    }

    fn conn_mut(&mut self, role: Role) -> (&mut Option<u64>, &mut Option<Instant>) {
        match role {
            Role::Seat(i) => {
                let p = &mut self.players[i];
                (&mut p.conn, &mut p.disconnected_at)
            }
            Role::Spectator(i) => {
                let s = &mut self.spectators[i];
                (&mut s.conn, &mut s.disconnected_at)
            }
        }
    }

    pub fn conn_of(&self, role: Role) -> Option<u64> {
        match role {
            Role::Seat(i) => self.players[i].conn,
            Role::Spectator(i) => self.spectators[i].conn,
        }
    }

    /// A socket takes over the place a token stands for.
    pub fn connect(&mut self, role: Role) -> u64 {
        self.next_conn += 1;
        let id = self.next_conn;
        let (conn, gone) = self.conn_mut(role);
        *conn = Some(id);
        *gone = None;
        if let Role::Seat(seat) = role {
            self.players[seat].away = false;
            self.bots_declined = None;
        }
        self.touch();
        self.room_changed();
        id
    }

    /// The socket `conn` ended. Does nothing if a newer one has the place.
    pub fn disconnect(&mut self, token: &str, conn: u64) {
        let Some(role) = self.role_of(token) else {
            return;
        };
        if self.conn_of(role) != Some(conn) {
            return;
        }
        let (slot, gone) = self.conn_mut(role);
        *slot = None;
        *gone = Some(Instant::now());
        self.touch();
        self.room_changed();
    }

    pub fn everyone_gone(&self) -> bool {
        self.players.iter().all(|p| !p.connected())
    }

    /// Undo what absence has made stale: pass on the host's role, free lobby
    /// seats and drop spectators. Returns session tokens to forget.
    pub fn housekeeping(&mut self) -> Vec<SessionToken> {
        if self.is_paused() {
            return Vec::new();
        }
        let gone_for =
            |at: Option<Instant>, limit: Duration| at.is_some_and(|t| t.elapsed() >= limit);
        let mut dropped = Vec::new();
        let host = &self.players[self.creator];
        if (!host.is_human() || gone_for(host.disconnected_at, HOST_PROMOTE))
            && let Some(next) = self
                .players
                .iter()
                .position(|p| p.is_human() && p.connected())
        {
            self.creator = next;
            self.room_changed();
        }
        // Matchmaking seats stay reserved until the join deadline.
        if self.phase == RoomPhase::Lobby && self.queue.is_none() {
            let limit = self.party.map_or(LOBBY_KICK, |_| PARTY_LOBBY_KICK);
            for i in 0..self.players.len() {
                let p = &self.players[i];
                if i != self.creator && p.is_human() && gone_for(p.disconnected_at, limit) {
                    dropped.extend(self.players[i].session_token.take());
                    self.players[i] = PlayerSlot::empty();
                    self.room_changed();
                }
            }
        }
        let before = self.spectators.len();
        self.spectators.retain(|s| {
            let stay = !gone_for(s.disconnected_at, SPECTATOR_KICK);
            if !stay {
                dropped.push(s.session_token.clone());
            }
            stay
        });
        if self.spectators.len() != before {
            self.room_changed();
        }
        dropped
    }

    // ─── Lobby settings ──────────────────────────────────────────────

    fn in_lobby(&self) -> Result<(), String> {
        if self.phase == RoomPhase::Lobby {
            Ok(())
        } else {
            Err("That can only change between games".to_string())
        }
    }

    fn slot(&self, slot: usize) -> Result<&PlayerSlot, String> {
        self.players.get(slot).ok_or("No such seat".to_string())
    }

    fn changed(&mut self) -> Result<(), String> {
        self.touch();
        self.room_changed();
        Ok(())
    }

    pub fn free_slot(&self) -> Option<usize> {
        let at = |f: fn(&PlayerSlotType) -> bool| self.players.iter().position(|p| f(&p.slot_type));
        at(|t| *t == PlayerSlotType::Empty)
            .or_else(|| at(|t| matches!(t, PlayerSlotType::Bot { .. })))
    }

    /// Give every bot a name of its own. One that has it keeps it, unless a
    /// person at the table has the same. Call this after anyone's name changes
    /// in the lobby; during a game names stay as they are.
    pub fn name_bots(&mut self) {
        for i in 0..self.players.len() {
            if !matches!(self.players[i].slot_type, PlayerSlotType::Bot { .. }) {
                continue;
            }
            let others = self.players.iter().enumerate().filter(|(j, _)| *j != i);
            let taken: Vec<&str> = others.map(|(_, p)| p.name.as_str()).collect();
            let name = self.players[i].name.as_str();
            if !BOT_NAMES.contains(&name) || taken.iter().any(|t| same_name(name, t)) {
                self.players[i].name = free_name(&taken).to_string();
            }
        }
    }

    pub fn configure_slot(&mut self, slot: usize, player_type: &str) -> Result<(), String> {
        self.in_lobby()?;
        if self.slot(slot)?.is_human() {
            return Err("Someone is sitting there".to_string());
        }
        self.players[slot] = if player_type == "Empty" {
            PlayerSlot::empty()
        } else if let Some(name) = player_type.strip_prefix("Bot:") {
            strategies::for_rules(name, self.rules)?;
            PlayerSlot {
                // Another bot in the same seat keeps the name.
                name: std::mem::take(&mut self.players[slot].name),
                slot_type: PlayerSlotType::Bot {
                    strategy: name.to_string(),
                },
                ..PlayerSlot::empty()
            }
        } else {
            return Err(format!("Unknown player type: {player_type}"));
        };
        self.name_bots();
        self.changed()
    }

    pub fn set_rules(&mut self, rules: RuleOptions) -> Result<(), String> {
        self.in_lobby()?;
        for p in &self.players {
            if let PlayerSlotType::Bot { strategy } = &p.slot_type {
                strategies::for_rules(strategy, rules)
                    .map_err(|e| format!("{e}. Swap that bot first."))?;
            }
        }
        self.rules = rules;
        self.changed()
    }

    pub fn set_num_players(&mut self, n: usize) -> Result<(), String> {
        self.in_lobby()?;
        check_players(n)?;
        // Shrink by dropping empty seats, wherever they are.
        while self.players.len() > n {
            let empty = self
                .players
                .iter()
                .rposition(|p| p.slot_type == PlayerSlotType::Empty)
                .ok_or("Free a seat first")?;
            self.players.remove(empty);
            if self.creator > empty {
                self.creator -= 1;
            }
        }
        self.players.resize(n, PlayerSlot::empty());
        self.changed()
    }

    pub fn set_turn_timer(&mut self, secs: Option<u64>) -> Result<(), String> {
        self.in_lobby()?;
        if secs.is_some_and(|s| !(10..=600).contains(&s)) {
            return Err("The turn timer must be 10 to 600 seconds".to_string());
        }
        self.turn_timer_secs = secs;
        self.changed()
    }

    /// Returns the token to forget.
    pub fn kick_player(&mut self, slot: usize) -> Result<Option<SessionToken>, String> {
        self.in_lobby()?;
        self.slot(slot)?;
        if slot == self.creator {
            return Err("The host cannot be removed".to_string());
        }
        let old = std::mem::replace(&mut self.players[slot], PlayerSlot::empty());
        self.changed()?;
        Ok(old.session_token)
    }

    pub fn promote_host(&mut self, slot: usize) -> Result<(), String> {
        if !self.slot(slot)?.is_human() {
            return Err("Only a person can host".to_string());
        }
        self.creator = slot;
        self.changed()
    }

    /// Move whoever `role` is into a free seat.
    pub fn take_slot(&mut self, role: Role, slot: usize) -> Result<(), String> {
        self.in_lobby()?;
        if self.slot(slot)?.is_human() {
            return Err("That seat is taken".to_string());
        }
        match role {
            Role::Seat(from) => {
                self.players[slot] =
                    std::mem::replace(&mut self.players[from], PlayerSlot::empty());
                if self.creator == from {
                    self.creator = slot;
                }
            }
            Role::Spectator(i) => {
                let s = self.spectators.remove(i);
                self.players[slot] = PlayerSlot {
                    conn: s.conn,
                    disconnected_at: s.disconnected_at,
                    ..PlayerSlot::human(s.name, s.session_token, s.account)
                };
            }
        }
        self.name_bots();
        self.changed()
    }

    pub fn become_spectator(&mut self, seat: usize) -> Result<(), String> {
        self.in_lobby()?;
        if self.spectators.len() >= crate::limits::MAX_SPECTATORS {
            return Err("Too many people are watching".to_string());
        }
        let old = std::mem::replace(&mut self.players[seat], PlayerSlot::empty());
        self.spectators.push(Spectator {
            name: old.name,
            session_token: old.session_token.ok_or("That seat has no player")?,
            conn: old.conn,
            disconnected_at: old.disconnected_at,
            account: old.account,
        });
        // The next housekeeping passes on the host's role if need be.
        self.changed()?;
        self.housekeeping();
        Ok(())
    }

    // ─── Starting and ending ─────────────────────────────────────────

    /// Start a game. `queued` carries a matchmaking open that accounts has
    /// already acknowledged, so none is staged here.
    pub fn start_game(&mut self, queued: Option<QueuedStart>) -> Result<(), String> {
        self.in_lobby()?;
        if self
            .players
            .iter()
            .any(|p| p.slot_type == PlayerSlotType::Empty)
        {
            return Err("Fill every seat first, or remove the empty ones".to_string());
        }
        for p in &self.players {
            if let PlayerSlotType::Bot { strategy } = &p.slot_type {
                strategies::for_rules(strategy, self.rules)?;
            }
        }
        let seats: Vec<Option<SeatAccount>> =
            self.players.iter().map(|p| self.seat_account(p)).collect();
        let local_ref = queued.as_ref().map_or_else(Uuid::new_v4, |q| q.local_ref);
        let (mode, stages) = match &queued {
            Some(q) => (Some(q.mode), Vec::new()),
            None => match accounts::ledger_mode(&seats).filter(|_| self.accounts.is_some()) {
                None => (None, Vec::new()),
                Some(mode) => {
                    let seats: Vec<SeatAccount> = seats.into_iter().flatten().collect();
                    let open = accounts::open_match(
                        local_ref,
                        mode,
                        self.rules,
                        &self.code,
                        &seats,
                        self.turn_timer_secs,
                    );
                    (Some(mode), vec![LedgerStage::Open(Box::new(open))])
                }
            },
        };
        // 256 bits from the system: nobody can search for the shuffle that
        // deals the cards they hold.
        let seed = GameSeed::Key(rand::random());
        #[cfg(feature = "fixed-deal")]
        let seed = std::env::var("FIXED_DEAL").map_or(seed, |s| {
            GameSeed::Number(s.parse().expect("FIXED_DEAL must be a number"))
        });
        let config = GameConfig {
            seed,
            rules: self.rules,
            num_players: self.num_players(),
            creator: self.creator,
            turn_timer_secs: self.turn_timer_secs,
            ledger: mode,
            started_at: Some(game_accounts::client::unix_now()),
            forfeits: Vec::new(),
            human_actions: 0,
            party: self.party,
        };
        let rec = GameRoomRecord {
            local_ref: local_ref.to_string(),
            room_code: self.code.clone(),
            seats: self.seat_records(),
            config,
            rules_rev: ENGINE_REV,
            engine_build: store::engine_build(),
        };
        let game = bundle::new_game(&rec.seats, &rec.config)?;
        self.store
            .create_game(&rec, &stages)
            .map_err(|e| store_error(&e, "could not record a new game"))?;

        self.ledger = mode;
        self.started_at = rec.config.started_at;
        self.human_actions = 0;
        self.forfeits.clear();
        self.local_ref = Some(rec.local_ref);
        self.resume(seed, game, Vec::new());
        Ok(())
    }

    /// Put a game in play, new or rebuilt from the store.
    pub fn resume(&mut self, seed: GameSeed, game: Game, log: Vec<PlayerAction>) {
        self.seed = seed;
        self.game = Some(game);
        self.action_log = log;
        self.phase = RoomPhase::InGame;
        self.last_replay_ref = None;
        self.ready.clear();
        self.touch();
        self.trick_ended = false;
        self.step_begins();
        self.room_changed();
        self.game_changed();
    }

    /// Each seat's accounts identity: the signed-in human, or the bot account
    /// for the seat's strategy. All `None` without accounts.
    fn seat_account(&self, p: &PlayerSlot) -> Option<SeatAccount> {
        let accounts = self.accounts.as_ref()?;
        // A human keeps their account on a seat they forfeited to a bot.
        if let Some(a) = p.account {
            return Some(SeatAccount {
                account_id: a.id,
                bot: false,
                guest: a.guest,
            });
        }
        match &p.slot_type {
            PlayerSlotType::Bot { strategy } => {
                accounts.bot_account(strategy).map(|id| SeatAccount {
                    account_id: id,
                    bot: true,
                    guest: false,
                })
            }
            _ => None,
        }
    }

    pub fn seat_records(&self) -> Vec<SeatRecord> {
        self.players
            .iter()
            .map(|p| {
                let bot_strategy = match &p.slot_type {
                    PlayerSlotType::Bot { strategy } => Some(strategy.clone()),
                    _ => None,
                };
                SeatRecord {
                    name: p.name.clone(),
                    kind: if bot_strategy.is_some() {
                        "Bot"
                    } else {
                        "Human"
                    }
                    .to_string(),
                    bot_strategy,
                    session_token: p.session_token.as_ref().map(|t| t.as_str().to_string()),
                    account_id: self.seat_account(p).map(|a| a.account_id),
                    guest: p.account.is_some_and(|a| a.guest),
                }
            })
            .collect()
    }

    fn game_config(&self) -> GameConfig {
        GameConfig {
            seed: self.seed,
            rules: self.rules,
            num_players: self.num_players(),
            creator: self.creator,
            turn_timer_secs: self.turn_timer_secs,
            ledger: self.ledger,
            started_at: self.started_at,
            forfeits: self.forfeits.clone(),
            human_actions: self.human_actions,
            party: self.party,
        }
    }

    /// Record a running game as ended without a result: a replay when anything
    /// was played, the ledger's abandon and the history report.
    pub fn abandon_game(&mut self, status: &str) -> Result<(), String> {
        let Some(local_ref) = self.local_ref.clone() else {
            return Ok(());
        };
        let (seats, config) = (self.seat_records(), self.game_config());
        let bundle = (!self.action_log.is_empty())
            .then(|| bundle::build(&seats, &config, &self.action_log))
            .transpose()?;
        let mut stages = crate::lobby::abandon_stages(self.ledger.is_some());
        stages.extend(self.history_stage(&seats, &config, true, bundle.as_deref()));
        self.store
            .end_game_with(&local_ref, status, finish_record(&bundle), &stages)
            .map_err(|e| e.to_string())?;
        self.phase = RoomPhase::GameOver;
        Ok(())
    }

    fn history_stage(
        &self,
        seats: &[SeatRecord],
        config: &GameConfig,
        abandoned: bool,
        bundle: Option<&[u8]>,
    ) -> Option<LedgerStage> {
        self.accounts.as_ref()?;
        history::build_report(HistoryInput {
            seats,
            config,
            game: self.game.as_ref(),
            moves: self.action_log.len() as u64,
            abandoned,
            bundle,
            ended_at: game_accounts::client::unix_now(),
        })
        .map(|r| LedgerStage::History(Box::new(r)))
    }

    pub fn return_to_lobby(&mut self) -> Result<(), String> {
        if self.phase != RoomPhase::GameOver {
            return Err("The game is still going".to_string());
        }
        self.game = None;
        self.phase = RoomPhase::Lobby;
        self.queue = None;
        self.ledger = None;
        // Seats a bot took over go back to their owners.
        for (seat, _) in std::mem::take(&mut self.forfeits) {
            self.players[seat].slot_type = PlayerSlotType::Human;
        }
        self.name_bots();
        for p in &mut self.players {
            p.away = false;
            // Absent players get the usual lobby grace from now.
            if p.is_human() && !p.connected() {
                p.disconnected_at = Some(Instant::now());
            }
        }
        self.changed()
    }

    // ─── Playing ─────────────────────────────────────────────────────

    /// Apply `action` and durably record it before anyone is told about it. If
    /// the write fails the game goes back to its earlier state.
    fn commit(&mut self, actor: usize, action: PlayerAction, human: bool) -> Result<(), String> {
        if self.is_paused() {
            return Err(PAUSED.to_string());
        }
        let game = self.game.as_mut().ok_or("No game is running")?;
        let trick = trick_place(game);
        game.apply(action).map_err(|e| e.to_string())?;
        let next = trick_place(game);
        self.action_log.push(action);
        self.human_actions += u64::from(human);
        if let Err(e) = self.persist_last_action(actor) {
            self.action_log.pop();
            self.human_actions -= u64::from(human);
            let mut game = bundle::new_game(&self.seat_records(), &self.game_config())?;
            for action in &self.action_log {
                game.apply(*action).map_err(|e| e.to_string())?;
            }
            self.game = Some(game);
            return Err(e);
        }
        if human {
            self.touch();
        }
        let trick_ended = next.0 == trick.0 && next.1 > trick.1;
        // One player's pass gives the others neither more nor less time.
        if trick_ended || !matches!(action, PlayerAction::Pass { .. }) {
            self.trick_ended = trick_ended;
            self.step_begins();
        }
        self.after_commit();
        Ok(())
    }

    fn after_commit(&mut self) {
        let Some(game) = &self.game else { return };
        if game.phase() != Phase::RoundOver {
            self.ready.clear();
        }
        if game.is_over() {
            self.phase = RoomPhase::GameOver;
            self.last_replay_ref = self.local_ref.clone();
            let accounts = self.players.iter().filter_map(|p| p.account);
            self.replay_viewers = accounts.map(|a| a.id).collect();
            self.touch();
            self.room_changed();
        } else if self.ledger == Some(LedgerMode::Rated) {
            // Bots may finish a rated game that everyone left, for its result.
            self.touch();
        }
        self.game_changed();
    }

    fn persist_last_action(&self, actor: usize) -> Result<(), String> {
        let (Some(game), Some(local_ref), Some(action)) =
            (&self.game, &self.local_ref, self.action_log.last())
        else {
            return Err("No game is running".to_string());
        };
        let rec = ActionRecord {
            idx: self.action_log.len() as u64 - 1,
            actor_seat: actor,
            action_json: serde_json::to_string(action).map_err(|e| e.to_string())?,
            state_hash: bundle::state_hash(game),
        };
        let config = self.game_config();
        let mut stages = Vec::new();
        let mut bundle = None;
        if game.is_over() {
            let seats = self.seat_records();
            stages.extend(self.result_stage(game));
            bundle = Some(bundle::build(&seats, &config, &self.action_log)?);
            stages.extend(self.history_stage(&seats, &config, false, bundle.as_deref()));
        }
        self.store
            .append_action(local_ref, &rec, &config, finish_record(&bundle), &stages)
            .map_err(|e| store_error(&e, "ledger write failed"))
    }

    fn result_stage(&self, game: &Game) -> Option<LedgerStage> {
        let mode = self.ledger?;
        let now = game_accounts::client::unix_now();
        let places = accounts::placements(game.totals(), &self.forfeits);
        if mode == LedgerMode::Rated {
            let seats: Option<Vec<SeatAccount>> =
                self.players.iter().map(|p| self.seat_account(p)).collect();
            if let Some(seats) = seats
                && let Err(e) =
                    accounts::validate_rated_result(self.rules, &seats, &self.forfeits, &places)
            {
                tracing::error!(room = %self.code, "rated result failed validation: {e}");
                return crate::lobby::abandon_stages(true).pop();
            }
        }
        Some(LedgerStage::Terminal(accounts::result_terminal(
            places,
            self.started_at.unwrap_or(now),
            now,
            self.action_log.len() as u64,
        )))
    }

    /// The seat whose turn it is; `None` between rounds.
    pub fn current_player(&self) -> Option<usize> {
        self.game.as_ref()?.current_player()
    }

    /// A move by the player whose turn it is, decided on the state `seq`.
    pub fn act(&mut self, seat: usize, seq: u64, action: PlayerAction) -> Result<(), String> {
        let game = self.game.as_ref().ok_or("No game is running")?;
        if seq != game.action_count() {
            return Err(STALE.to_string());
        }
        match game.current_player() {
            None => return Err("It is nobody's turn".to_string()),
            Some(current) if current != seat => return Err("It is not your turn".to_string()),
            Some(_) => {}
        }
        if action.player() != Some(seat) {
            return Err("That is not your seat".to_string());
        }
        if matches!(
            action,
            PlayerAction::Challenge { .. } | PlayerAction::Pass { .. }
        ) {
            return Err("Challenges and passes have messages of their own".to_string());
        }
        self.person_acts(seat, action)
    }

    /// Challenge what `target` played to one particular trick. A player's card
    /// in a trick is challenged at most once, so this can only ever mean one
    /// card, however late it arrives.
    pub fn challenge(
        &mut self,
        seat: usize,
        trick: (usize, usize),
        target: usize,
    ) -> Result<(), String> {
        let game = self.game.as_ref().ok_or("No game is running")?;
        if trick_place(game) != trick || !game.can_challenge(seat).contains(&target) {
            return Err(STALE.to_string());
        }
        self.person_acts(
            seat,
            PlayerAction::Challenge {
                player: seat,
                target,
            },
        )
    }

    /// Give up challenging in one particular trick. Does nothing if that trick
    /// is over or `seat` has nothing to give up.
    pub fn pass(&mut self, seat: usize, trick: (usize, usize)) -> Result<(), String> {
        let game = self.game.as_ref().ok_or("No game is running")?;
        if game.phase() != Phase::ChallengeWindow
            || trick_place(game) != trick
            || game.can_challenge(seat).is_empty()
        {
            return Ok(());
        }
        self.person_acts(seat, PlayerAction::Pass { player: seat })
    }

    fn person_acts(&mut self, seat: usize, action: PlayerAction) -> Result<(), String> {
        if !self.players[seat].is_human() {
            return Err("A bot has taken over this seat".to_string());
        }
        self.commit(seat, action, true)
    }

    /// `seat` is done with the scores of `round`.
    pub fn set_ready(&mut self, seat: usize, round: usize) -> Result<(), String> {
        let game = self.game.as_ref().ok_or("No game is running")?;
        if game.phase() == Phase::RoundOver && game.view(None).round == round {
            self.ready.insert(seat);
            self.touch();
            self.game_changed();
        }
        // Otherwise the next round has already begun, which is what they asked.
        Ok(())
    }

    /// The bot that decides for `seat`, if any.
    fn bot_for(&self, seat: usize) -> Option<&str> {
        let p = &self.players[seat];
        match &p.slot_type {
            PlayerSlotType::Bot { strategy } => Some(strategy),
            _ if p.away => Some(accounts::TAKEOVER_STRATEGY),
            _ => None,
        }
    }

    /// Someone who is here and may challenge what the bots are about to play on.
    fn person_may_challenge(&self, game: &Game) -> bool {
        let newest = game.view(None).trick.last().map(|p| p.player);
        self.players.iter().enumerate().any(|(seat, p)| {
            let targets = || game.can_challenge(seat);
            p.is_human()
                && p.connected()
                && match game.phase() {
                    Phase::ChallengeWindow => !targets().is_empty(),
                    _ => newest.is_some_and(|n| targets().contains(&n)),
                }
        })
    }

    /// How long bots leave the table as it is before they do something.
    fn bot_pause(&self, game: &Game) -> Duration {
        let settled = matches!(self.action_log.last(), Some(PlayerAction::Answer { .. }));
        if self.person_may_challenge(game) {
            self.timing.challenge_pause
        } else if self.trick_ended || settled {
            self.timing.trick_pause
        } else {
            self.timing.bot_delay
        }
    }

    /// One move by any bot. Bots may challenge while the game waits for a person.
    /// Returns whether one of them did anything.
    fn bots_act(&mut self) -> Result<bool, String> {
        let game = self.game.as_ref().ok_or("No game is running")?;
        let bots: Vec<Option<Box<dyn Strategy>>> = (0..self.num_players())
            .map(|seat| {
                let name = self.bot_for(seat);
                name.map(|n| strategies::for_rules(n, self.rules))
                    .transpose()
            })
            .collect::<Result<_, _>>()?;
        let action = blocking(|| game.next_bot_action(|seat| bots[seat].as_deref()))
            .map_err(|e| e.to_string())?;
        let Some(action) = action else {
            self.bots_declined = Some(game.action_count());
            return Ok(false);
        };
        let seat = action.player().ok_or("a bot cannot start a round")?;
        self.commit(seat, action, false)?;
        Ok(true)
    }

    /// Move for someone who ran out of time.
    fn time_out(&mut self, seat: usize) -> Result<(), String> {
        let game = self.game.as_ref().ok_or("No game is running")?;
        let action = game
            .timeout_action(seat)
            .map_err(|e| e.to_string())?
            .ok_or("the game does not wait for them")?;
        self.commit(seat, action, false)
    }

    /// Move the game along if its time has come: bots, the clocks, rated
    /// forfeits and the pause between rounds. Called by the room's driver.
    pub fn tick(&mut self) -> Result<Tick, String> {
        let Some(game) = self
            .game
            .as_ref()
            .filter(|_| self.phase == RoomPhase::InGame)
        else {
            return Ok(Tick::Done);
        };
        if self.closed.is_some() {
            return Ok(Tick::Done);
        }
        if self.is_paused() {
            return Ok(Tick::Wait(Duration::from_millis(PAUSED_RETRY_MS)));
        }
        if game.phase() == Phase::RoundOver {
            let left = self.time_left().unwrap_or_default();
            if !left.is_zero() && !self.everyone_ready() {
                return Ok(Tick::Wait(left));
            }
            self.commit(self.creator, PlayerAction::ContinueToNextRound, false)?;
            return Ok(Tick::Acted);
        }
        let current = game.current_player();
        let waiting = game.waiting_for();
        let answering = game.phase() == Phase::Answer;
        let mut bots_in = Duration::MAX;
        if self.bots_declined != Some(game.action_count()) {
            bots_in = self
                .bot_pause(game)
                .saturating_sub(self.active_elapsed(self.step_start));
            if bots_in.is_zero() {
                if self.bots_act()? {
                    return Ok(Tick::Acted);
                }
                bots_in = Duration::MAX;
            }
        }
        if waiting.iter().all(|&seat| self.bot_for(seat).is_some()) {
            return Ok(Tick::Wait(bots_in));
        }
        let Some(seat) = current else {
            let left = self.time_left().unwrap_or_default();
            if !left.is_zero() {
                return Ok(Tick::Wait(left.min(bots_in)));
            }
            self.time_out(waiting[0])?;
            return Ok(Tick::Acted);
        };
        // Health is checked in the same step that records a forfeit.
        self.observe_penalty_health();
        if self.forfeit_if_due()?.is_some() {
            return Ok(Tick::Acted);
        }
        if self.forfeit_pending().is_some() {
            return Ok(Tick::Wait(POLL));
        }
        let absent = !self.players[seat].connected();
        let left = match self.time_left() {
            Some(left) => left,
            None if absent => {
                let gone = self.players[seat]
                    .disconnected_at
                    .unwrap_or(self.step_start);
                let since = gone.max(self.step_start);
                self.timing
                    .absent
                    .saturating_sub(self.active_elapsed(since))
            }
            None => Duration::MAX,
        };
        if !left.is_zero() {
            // An absent rated player may become liable to forfeit meanwhile.
            let left = if absent { left.min(POLL) } else { left };
            return Ok(Tick::Wait(left.min(bots_in)));
        }
        self.time_out(seat)?;
        // An answer has too short a time to conclude that someone has left.
        if absent && !answering && self.ledger != Some(LedgerMode::Rated) {
            self.players[seat].away = true;
            self.bots_declined = None;
            self.room_changed();
        }
        Ok(Tick::Acted)
    }

    /// Nobody who is here still wants to read the scores. If nobody is here,
    /// the pause runs its course.
    fn everyone_ready(&self) -> bool {
        let mut here = self
            .players
            .iter()
            .enumerate()
            .filter(|(_, p)| p.is_human() && p.connected())
            .peekable();
        here.peek().is_some() && here.all(|(i, _)| self.ready.contains(&i))
    }

    // ─── Time ────────────────────────────────────────────────────────

    fn step_begins(&mut self) {
        self.step_start = Instant::now();
        self.send_turn_snapshot();
    }

    /// Time left for the current step or the pause between rounds. `None` when
    /// nothing is being timed.
    pub fn time_left(&self) -> Option<Duration> {
        if self.phase != RoomPhase::InGame {
            return None;
        }
        let game = self.game.as_ref()?;
        let limit = match game.phase() {
            Phase::RoundOver => self.timing.round_break,
            Phase::ChallengeWindow => {
                let mut waiting = game.waiting_for().into_iter();
                if waiting.all(|seat| self.bot_for(seat).is_some()) {
                    return None;
                }
                self.timing.challenge_window
            }
            _ if self.bot_for(game.current_player()?).is_some() => return None,
            // The whole table waits for these, so the turn timer has no say.
            Phase::Answer => self.timing.answer,
            _ => Duration::from_secs(self.turn_timer_secs?),
        };
        // The players are shown the finished trick first.
        let shown = if self.trick_ended {
            self.timing.trick_pause
        } else {
            Duration::ZERO
        };
        Some((limit + shown).saturating_sub(self.active_elapsed(self.step_start)))
    }

    pub fn is_paused(&self) -> bool {
        self.store.is_paused()
    }

    /// Time since `start` minus the part of an ongoing quiesce after it, so
    /// timers freeze while paused. Completed pauses are credited by
    /// [`Room::credit_pause`].
    pub fn active_elapsed(&self, start: Instant) -> Duration {
        let elapsed = start.elapsed();
        match self.store.unreleased_quiesce() {
            Some(q) => {
                let from = q.since.max(start);
                let to = q.until.min(Instant::now());
                elapsed.saturating_sub(to.saturating_duration_since(from))
            }
            None => elapsed,
        }
    }

    /// Credit a finished quiesce of length `paused` like downtime: shift every
    /// clock forward so the pause counts against nobody.
    pub fn credit_pause(&mut self, paused: Duration) {
        let shift = |t: &mut Instant| *t = (*t + paused).min(Instant::now());
        shift(&mut self.step_start);
        shift(&mut self.last_activity);
        self.penalties_up_since.iter_mut().for_each(shift);
        let players = self
            .players
            .iter_mut()
            .filter_map(|p| p.disconnected_at.as_mut());
        players.for_each(shift);
        let watching = self
            .spectators
            .iter_mut()
            .filter_map(|s| s.disconnected_at.as_mut());
        watching.for_each(shift);
        self.game_changed();
    }

    /// Report whose turn it is to accounts, so "your turn" indicators stay
    /// current. Best effort; the client resends the latest after a restart.
    fn send_turn_snapshot(&mut self) {
        let (Some(accounts), Some(_), Some(local_ref), Some(game)) = (
            self.accounts.clone(),
            self.ledger,
            self.local_ref
                .as_deref()
                .and_then(|r| r.parse::<Uuid>().ok()),
            self.game.as_ref(),
        ) else {
            return;
        };
        let to_move: Vec<u16> = game.waiting_for().iter().map(|&s| s as u16).collect();
        if to_move.is_empty() {
            return;
        }
        let Ok(handle) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        // Wall-clock revs stay monotonic across restarts, where the client
        // would otherwise reject a reused rev with a different body.
        self.turn_rev = (self.turn_rev + 1).max(now_ms);
        let state = game_accounts::protocol::TurnState {
            rev: self.turn_rev,
            to_move,
            deadline: self
                .time_left()
                .map(|left| game_accounts::client::unix_now() + left.as_secs() as i64),
        };
        let code = self.code.clone();
        handle.spawn(async move {
            if let Err(e) = accounts.client.turn(local_ref, state).await {
                tracing::debug!(room = %code, "turn snapshot not sent: {e}");
            }
        });
    }

    // ─── Rated forfeits ──────────────────────────────────────────────

    /// Whether the accounts ledger may record a penalty now. Rooms without
    /// accounts never penalize.
    fn penalties_allowed(&self) -> bool {
        self.accounts
            .as_ref()
            .is_some_and(|a| a.penalties_allowed())
    }

    /// Sample accounts health; on the transition back to allowed, record it so
    /// graces restart in full. Returns whether penalties are allowed now.
    pub fn observe_penalty_health(&mut self) -> bool {
        let allowed = self.penalties_allowed();
        if !allowed {
            self.penalties_down = true;
        } else if self.penalties_down {
            self.penalties_down = false;
            self.penalties_up_since = Some(Instant::now());
        }
        allowed
    }

    /// Start of a penalty grace that began at `start`: never before the last
    /// recovery of accounts health.
    fn penalty_grace_start(&self, start: Instant) -> Instant {
        self.penalties_up_since.map_or(start, |t| t.max(start))
    }

    /// Seat whose rated forfeit is pending: an absent human on their own turn
    /// while penalties are allowed. The turn timer does not play for them; they
    /// get the forfeit grace to come back instead. While penalties are not
    /// allowed the timer plays their turns and nothing is recorded.
    pub fn forfeit_pending(&self) -> Option<usize> {
        if self.penalties_down
            || !self.penalties_allowed()
            || self.ledger != Some(LedgerMode::Rated)
            || self.phase != RoomPhase::InGame
        {
            return None;
        }
        let seat = self.current_player()?;
        let p = &self.players[seat];
        (p.is_human() && !p.connected()).then_some(seat)
    }

    /// Record a due forfeit and hand the seat to a bot for the rest of the
    /// game. The grace runs from the later of the disconnect, the start of the
    /// step and the last recovery of accounts health.
    pub fn forfeit_if_due(&mut self) -> Result<Option<usize>, String> {
        let Some(seat) = self.forfeit_pending() else {
            return Ok(None);
        };
        let gone = self.players[seat]
            .disconnected_at
            .unwrap_or(self.step_start);
        let since = self.penalty_grace_start(gone.max(self.step_start));
        if self.active_elapsed(since) < self.timing.forfeit_grace {
            return Ok(None);
        }
        let now = game_accounts::client::unix_now();
        self.players[seat].slot_type = PlayerSlotType::Bot {
            strategy: accounts::TAKEOVER_STRATEGY.to_string(),
        };
        self.bots_declined = None;
        self.forfeits.push((seat, now));
        let outcome = LedgerStage::Outcome(game_accounts::protocol::SeatOutcome {
            seat: seat as u16,
            kind: game_accounts::protocol::OutcomeKind::Disconnect,
            place: None,
            at: now,
        });
        let staged = self.store.stage(
            self.local_ref.as_deref().unwrap_or_default(),
            &self.game_config(),
            &self.seat_records(),
            &[outcome],
        );
        if let Err(e) = staged {
            self.players[seat].slot_type = PlayerSlotType::Human;
            self.forfeits.pop();
            return Err(store_error(&e, "could not record a forfeit"));
        }
        tracing::info!(room = %self.code, seat, "rated forfeit; a bot takes over");
        self.touch();
        self.step_begins();
        self.room_changed();
        self.game_changed();
        Ok(Some(seat))
    }

    /// Whether the reaper may abandon this game now that everyone has left. A
    /// rated reap reports a result, so it waits for accounts to be healthy and
    /// its grace restarts in full on recovery.
    pub fn reap_due(&mut self, timeout: Duration) -> bool {
        if self.ledger == Some(LedgerMode::Rated) && !self.observe_penalty_health() {
            return false;
        }
        self.penalty_grace_start(self.last_activity).elapsed() > timeout
    }
}

fn finish_record(bundle: &Option<Vec<u8>>) -> Option<FinishRecord<'_>> {
    bundle.as_deref().map(|bundle_json| FinishRecord {
        replay_format: REPLAY_FORMAT,
        rules_rev: ENGINE_REV,
        bundle_json,
    })
}
