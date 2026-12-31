use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use dashmap::DashMap;
use dashmap::mapref::entry::Entry;
use game_accounts::auth::Player;
use game_accounts::protocol::{AbandonReason, Terminal};
use rage_core::rules::RuleOptions;
use rand::RngExt;
use tokio::sync::Mutex;
use uuid::Uuid;

use crate::accounts::Accounts;
use crate::limits::{MAX_SPECTATORS, clean_name};
use crate::room::{
    MAX_PLAYERS, PlayerSlot, Role, Room, RoomPhase, SharedRoom, SlotAccount, Spectator, Timing,
};
use crate::session::SessionToken;
use crate::store::{self, LedgerStage, Store};

const ROOM_CODE_ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
const ROOM_CODE_LEN: usize = 6;
const IDLE_TIMEOUT: Duration = Duration::from_secs(30 * 60);

/// `create_room` error while the server is quiesced for a deploy; the HTTP
/// layer maps it to 503.
pub const UPDATING: &str = "updating";
pub const NO_ROOM: &str = "There is no room with that code";

/// What a party link opens. Every seat is there from the start, so nobody is
/// turned away; the host drops the empty ones before dealing.
const PARTY_SEATS: usize = MAX_PLAYERS;

pub struct Lobby {
    pub rooms: DashMap<String, SharedRoom>,
    /// Session token → room code. What the token stands for there (a seat or a
    /// spectator) is the room's business, and may change.
    pub sessions: DashMap<String, String>,
    pub max_rooms: usize,
    pub store: Arc<Store>,
    /// Accounts integration; `None` (the default) keeps anonymous play.
    pub accounts: Option<Arc<Accounts>>,
    /// Matchmaking `request_id` → room code, for idempotent `CreateRoom`.
    pub queue_requests: DashMap<Uuid, String>,
    /// Party id → room code, for as long as the room is open.
    pub parties: DashMap<Uuid, String>,
    /// Deploy drain (`game-admin drain on`): no new rooms, live games
    /// continue untouched.
    pub draining: AtomicBool,
    pub timing: Timing,
}

fn slot_account(player: Option<&Player>) -> Option<SlotAccount> {
    player.map(|p| SlotAccount {
        id: p.id,
        guest: p.guest,
    })
}

fn display_name(typed: &str, account: Option<&Player>, fallback: String) -> String {
    clean_name(account.map_or(typed, |p| &p.name)).unwrap_or(fallback)
}

impl Lobby {
    /// Lobby backed by an in-memory ledger (nothing survives a restart).
    pub fn new(max_rooms: usize) -> Self {
        Self::with_store(
            max_rooms,
            Arc::new(Store::open_in_memory().expect("in-memory sqlite")),
        )
    }

    pub fn with_store(max_rooms: usize, store: Arc<Store>) -> Self {
        Self {
            rooms: DashMap::new(),
            sessions: DashMap::new(),
            max_rooms,
            store,
            accounts: None,
            queue_requests: DashMap::new(),
            parties: DashMap::new(),
            draining: AtomicBool::new(false),
            timing: Timing::default(),
        }
    }

    pub fn is_draining(&self) -> bool {
        self.draining.load(Ordering::SeqCst)
    }

    pub fn set_draining(&self, on: bool) {
        self.draining.store(on, Ordering::SeqCst);
    }

    /// Quiesced or draining: new rooms are refused with [`UPDATING`].
    pub fn refusing_new_rooms(&self) -> bool {
        self.store.is_paused() || self.is_draining()
    }

    pub fn with_accounts(mut self, accounts: Option<Arc<Accounts>>) -> Self {
        self.accounts = accounts;
        self
    }

    pub(crate) fn generate_code(&self) -> String {
        let mut rng = rand::rng();
        loop {
            let code: String = (0..ROOM_CODE_LEN)
                .map(|_| ROOM_CODE_ALPHABET[rng.random_range(0..ROOM_CODE_ALPHABET.len())] as char)
                .collect();
            if !self.rooms.contains_key(&code) {
                return code;
            }
        }
    }

    pub(crate) fn new_room(
        &self,
        code: String,
        rules: RuleOptions,
        num_players: usize,
    ) -> Result<Room, String> {
        let mut room = Room::new(
            code,
            rules,
            num_players,
            self.store.clone(),
            self.accounts.clone(),
        )?;
        room.timing = self.timing;
        Ok(room)
    }

    pub(crate) fn check_capacity(&self) -> Result<(), String> {
        if self.rooms.len() >= self.max_rooms {
            return Err("Every table is in use. Please try again soon.".to_string());
        }
        if self.refusing_new_rooms() {
            return Err(UPDATING.to_string());
        }
        Ok(())
    }

    /// Returns `(room_code, session_token, seat)`.
    pub fn create_room(
        &self,
        player_name: &str,
        num_players: usize,
        rules: RuleOptions,
        account: Option<&Player>,
    ) -> Result<(String, SessionToken, usize), String> {
        self.open_room(player_name, num_players, rules, account, None)
    }

    fn open_room(
        &self,
        player_name: &str,
        num_players: usize,
        rules: RuleOptions,
        account: Option<&Player>,
        party: Option<Uuid>,
    ) -> Result<(String, SessionToken, usize), String> {
        self.check_capacity()?;
        let code = self.generate_code();
        let mut room = self.new_room(code.clone(), rules, num_players)?;
        room.party = party;
        let token = SessionToken::new();
        room.players[0] = PlayerSlot::human(
            display_name(player_name, account, "Player 1".into()),
            token.clone(),
            slot_account(account),
        );
        self.rooms.insert(code.clone(), Arc::new(Mutex::new(room)));
        self.sessions
            .insert(token.as_str().to_string(), code.clone());
        Ok((code, token, 0))
    }

    pub async fn join_room(
        &self,
        code: &str,
        player_name: &str,
        account: Option<&Player>,
    ) -> Result<(SessionToken, usize), String> {
        let room = self.get_room(code).ok_or(NO_ROOM)?;
        let mut room = room.lock().await;
        if room.closed.is_some() {
            return Err(NO_ROOM.to_string());
        }

        // A signed-in player who already holds a seat gets it back (any
        // phase), e.g. from another device or after clearing storage.
        if let Some(player) = account
            && let Some((slot, token)) = room.players.iter().enumerate().find_map(|(i, p)| {
                let mine = p.account.is_some_and(|a| a.id == player.id);
                Some((i, p.session_token.clone().filter(|_| mine)?))
            })
        {
            return Ok((token, slot));
        }

        if room.phase != RoomPhase::Lobby {
            return Err("That game has already started".to_string());
        }
        if room.queue.is_some() {
            return Err("That table is reserved for matched players".to_string());
        }
        let slot = room.free_slot().ok_or("That table is full")?;
        let token = SessionToken::new();
        room.players[slot] = PlayerSlot::human(
            display_name(player_name, account, format!("Player {}", slot + 1)),
            token.clone(),
            slot_account(account),
        );
        room.name_bots();
        room.touch();
        room.room_changed();
        self.sessions
            .insert(token.as_str().to_string(), code.to_string());
        Ok((token, slot))
    }

    /// The open room of a party link.
    pub fn party_room(&self, party: Uuid) -> Option<String> {
        let code = self.parties.get(&party)?.clone();
        self.rooms.contains_key(&code).then_some(code)
    }

    /// Take a seat at the party's room, opening one if there is none. `session`
    /// gets back the place it holds there. Returns `(room_code, session_token,
    /// seat, created)`, without a seat for someone who was watching.
    pub async fn join_party(
        &self,
        party: Uuid,
        player_name: &str,
        session: Option<&str>,
        account: Option<&Player>,
    ) -> Result<(String, SessionToken, Option<usize>, bool), String> {
        loop {
            // The entry stays locked while a room is opened, so people who
            // arrive together get the same one.
            let code = match self.parties.entry(party) {
                Entry::Occupied(e) if self.rooms.contains_key(e.get()) => e.get().clone(),
                entry => {
                    let (code, token, seat) = self.open_room(
                        player_name,
                        PARTY_SEATS,
                        RuleOptions::default(),
                        account,
                        Some(party),
                    )?;
                    entry.insert(code.clone());
                    return Ok((code, token, Some(seat), true));
                }
            };
            if let Some(session) = session
                && let Some(seat) = self.held_place(&code, session, account).await
            {
                return Ok((code, session.to_string().into(), seat, false));
            }
            match self.join_room(&code, player_name, account).await {
                // It closed in the meantime, so open another.
                Err(e) if e == NO_ROOM => {}
                joined => return joined.map(|(token, seat)| (code, token, Some(seat), false)),
            }
        }
    }

    /// The seat `session` holds in a room, or `Some(None)` if it is watching.
    /// A different signed-in account does not get it.
    async fn held_place(
        &self,
        code: &str,
        session: &str,
        account: Option<&Player>,
    ) -> Option<Option<usize>> {
        let room = self.session_room(session, code)?;
        let room = room.lock().await;
        let (seat, owner) = match room.role_of(session)? {
            Role::Seat(i) => (Some(i), room.players[i].account),
            Role::Spectator(i) => (None, room.spectators[i].account),
        };
        let theirs = match (owner, account) {
            (Some(owner), Some(player)) => owner.id == player.id,
            _ => true,
        };
        (room.closed.is_none() && theirs).then_some(seat)
    }

    /// Join a room to watch, at any time.
    pub async fn spectate_room(
        &self,
        code: &str,
        player_name: &str,
        account: Option<&Player>,
    ) -> Result<SessionToken, String> {
        let room = self.get_room(code).ok_or(NO_ROOM)?;
        let mut room = room.lock().await;
        if room.closed.is_some() {
            return Err(NO_ROOM.to_string());
        }
        if room.spectators.len() >= MAX_SPECTATORS {
            return Err("Too many people are watching".to_string());
        }
        let token = SessionToken::new();
        let name = display_name(player_name, account, "Guest".into());
        room.spectators.push(Spectator {
            name,
            session_token: token.clone(),
            conn: None,
            disconnected_at: Some(std::time::Instant::now()),
            account: slot_account(account),
        });
        room.room_changed();
        self.sessions
            .insert(token.as_str().to_string(), code.to_string());
        Ok(token)
    }

    pub fn get_room(&self, code: &str) -> Option<SharedRoom> {
        self.rooms.get(code).map(|entry| entry.clone())
    }

    /// The room a session token belongs to, if it is `code`.
    pub fn session_room(&self, token: &str, code: &str) -> Option<SharedRoom> {
        let matches = self.sessions.get(token).is_some_and(|c| *c == code);
        matches.then(|| self.get_room(code)).flatten()
    }

    fn all_rooms(&self) -> Vec<SharedRoom> {
        self.rooms.iter().map(|e| e.value().clone()).collect()
    }

    /// Lift the quiesce (optionally only generation `generation`) and credit
    /// its duration to every room's timers. Returns the pause length.
    pub async fn release_quiesce(&self, generation: Option<u64>) -> Option<Duration> {
        let q = self.store.release(generation)?;
        let paused = q
            .since
            .elapsed()
            .min(q.until.saturating_duration_since(q.since));
        for room in self.all_rooms() {
            room.lock().await.credit_pause(paused);
        }
        Some(paused)
    }

    /// Pass on host roles and free the places of people who are gone.
    pub async fn housekeeping(&self) {
        for room in self.all_rooms() {
            for token in room.lock().await.housekeeping() {
                self.sessions.remove(token.as_str());
            }
        }
    }

    /// Tell everyone in `room` why it closed and forget it.
    pub(crate) fn close_room(&self, room: &mut Room, reason: &str) {
        room.close(reason);
        for p in &room.players {
            if let Some(token) = &p.session_token {
                self.sessions.remove(token.as_str());
            }
        }
        for s in &room.spectators {
            self.sessions.remove(s.session_token.as_str());
        }
        self.rooms.remove(&room.code);
        if let Some(q) = &room.queue {
            self.queue_requests.remove(&q.request_id);
        }
        if let Some(party) = room.party {
            // Someone may already have opened the party's next room.
            self.parties.remove_if(&party, |_, code| *code == room.code);
        }
    }

    /// Remove rooms that everyone left, or that nothing has happened in for a
    /// long time. Rooms in active use are skipped until the next pass.
    pub fn cleanup_stale_rooms(&self, game_over_timeout: Duration, disconnect_timeout: Duration) {
        // Reap clocks are paused during a deploy quiesce (and credited on
        // release), so nothing is reaped while paused.
        if self.store.is_paused() {
            return;
        }
        for shared in self.all_rooms() {
            let Ok(mut room) = shared.try_lock() else {
                continue;
            };
            let idle = room.last_activity.elapsed();
            let empty = room.everyone_gone();
            let remove = match room.phase {
                RoomPhase::GameOver => (empty && idle > game_over_timeout) || idle > IDLE_TIMEOUT,
                RoomPhase::Lobby => (empty && idle > disconnect_timeout) || idle > IDLE_TIMEOUT,
                RoomPhase::InGame => empty && room.reap_due(disconnect_timeout),
            };
            if !remove {
                continue;
            }
            if room.phase == RoomPhase::InGame
                && let Err(e) = room.abandon_game(store::STATUS_ABANDONED)
            {
                tracing::warn!(room = %room.code, "could not mark a game abandoned: {e}");
            }
            self.close_room(
                &mut room,
                "This table was closed because nobody was playing",
            );
            tracing::info!(room = %room.code, "cleaned up stale room");
        }
    }
}

/// Ledger items for abandoning a game mid-play: an `Unrecoverable`
/// terminal when it reports to accounts, nothing otherwise.
pub fn abandon_stages(has_ledger: bool) -> Vec<LedgerStage> {
    if has_ledger {
        vec![LedgerStage::Terminal(Terminal::Abandon {
            reason: AbandonReason::Unrecoverable,
        })]
    } else {
        Vec::new()
    }
}
