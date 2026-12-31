//! Accounts integration against the crate's in-process fake: signing in,
//! revocation, matchmaking, rated ledger delivery, forfeits and history.

mod common;

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use common::*;
use game_accounts::client::unix_now;
use game_accounts::fake::FakeAccounts;
use game_accounts::protocol::{
    HistoryEnd, HistorySeatKind, MatchSource, RoomStart, Seat, SeatEnd, SeatResult, TimeControl,
};
use game_accounts::{
    AccessClaims, AccountKind, AccountsClient, AccountsEvent, BotProfile, EventEnvelope,
    OutcomeKind, Terminal,
};
use rage_core::game::{ENGINE_REV, Game, Phase, PlayerAction};
use rage_core::rules::RuleOptions;
use rage_core::strategies::{all_strategies, strategy_by_name};
use rage_server::accounts::{Accounts, SeatAccount, open_match};
use rage_server::lobby::Lobby;
use rage_server::queue::{CreateRoom, QueuedStart};
use rage_server::room::{Role, SharedRoom};
use rage_server::store::{LedgerMode, Store};
use rage_server::{local_history, queue, resume};
use serde_json::{Value, json};
use uuid::Uuid;

const RATED: &str = "rage:ffa";
const CASUAL: &str = "rage:casual";
const ISSUER: &str = "https://games.danteb.com";

struct Env {
    dir: tempfile::TempDir,
    fake: Arc<FakeAccounts>,
    accounts: Arc<Accounts>,
}

impl Env {
    async fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        // The game's own store must create its tables first (shared game.db).
        drop(Store::open_dir(dir.path()).unwrap());
        let path = dir.path().join("game.db");
        let url = format!(
            "sqlite:{}?mode=rwc",
            path.display().to_string().replace('\\', "/")
        );
        let store = game_accounts::Store::connect(&url).await.unwrap();
        let fake = Arc::new(FakeAccounts::default());
        fake.set_bots(
            all_strategies()
                .iter()
                .map(|s| s.name())
                .map(|s| BotProfile {
                    strategy: s.to_string(),
                    strategy_version: "1".into(),
                    account_id: Uuid::new_v4(),
                    name: format!("{s}Bot"),
                })
                .collect(),
        );
        let now = unix_now();
        let client = AccountsClient::with_transport(ISSUER, "rage", store, fake.clone(), now)
            .await
            .unwrap();
        client
            .apply_event(
                EventEnvelope {
                    seq: 1,
                    event: AccountsEvent::Snapshot {
                        revoked_sids: vec![],
                        suspended_accounts: vec![],
                        keys: fake.issuer.jwks(),
                    },
                },
                now,
            )
            .await
            .unwrap();
        client.refresh_bots().await.unwrap();
        let accounts = Arc::new(Accounts::new(client, ISSUER));
        accounts.reload_bots().await;
        Self {
            dir,
            fake,
            accounts,
        }
    }

    fn lobby(&self) -> Lobby {
        persistent_lobby(self.dir.path()).with_accounts(Some(self.accounts.clone()))
    }

    fn claims(&self, name: &str) -> AccessClaims {
        let now = unix_now();
        AccessClaims {
            iss: ISSUER.into(),
            sub: Uuid::new_v4(),
            sid: Uuid::new_v4(),
            aud: "rage".into(),
            kind: AccountKind::Full,
            name: name.into(),
            flag: None,
            iat: now,
            exp: now + 600,
            kv: 1,
        }
    }

    fn player(&self, name: &str) -> (game_accounts::auth::Player, String) {
        let token = self.fake.issuer.issue(&self.claims(name));
        (self.accounts.verify(&token).unwrap(), token)
    }

    async fn deliver(&self) {
        for _ in 0..50 {
            self.accounts.client.deliver_once(unix_now()).await.unwrap();
        }
    }
}

/// `players` signed-in people matched into a rated room, opened and started.
async fn start_rated(env: &Env, lobby: &Lobby, players: u16) -> (SharedRoom, Uuid) {
    let request_id = Uuid::new_v4();
    let seats: Vec<Seat> = (0..players)
        .map(|i| Seat {
            seat: i,
            account_id: Uuid::new_v4(),
            bot: false,
        })
        .collect();
    let code = lobby
        .create_queue_room(CreateRoom {
            request_id,
            seats: seats.clone(),
            pool: RATED.into(),
            variant: String::new(),
            rules_version: ENGINE_REV.to_string(),
            rated: true,
            time_control: TimeControl::Realtime { turn_secs: 60 },
            start: RoomStart::OnJoin,
            join_deadline: None,
        })
        .unwrap();
    let room = lobby.get_room(&code).unwrap();
    let mut g = room.lock().await;
    let q = g.queue.clone().unwrap();
    assert_eq!(q.mode, LedgerMode::Rated);
    let accounts: Vec<SeatAccount> = seats
        .iter()
        .map(|s| SeatAccount {
            account_id: s.account_id,
            bot: false,
            guest: false,
        })
        .collect();
    let mut open = open_match(
        q.local_ref,
        q.mode,
        g.rules,
        &code,
        &accounts,
        g.turn_timer_secs,
    );
    open.source = MatchSource::Queue;
    open.request_id = Some(request_id);
    env.accounts
        .client
        .open_queued_match(open, q.join_deadline)
        .await
        .unwrap();
    for i in 0..g.players.len() {
        g.connect(Role::Seat(i));
    }
    g.start_game(Some(QueuedStart {
        mode: q.mode,
        local_ref: q.local_ref,
    }))
    .unwrap();
    assert_eq!(g.ledger, Some(LedgerMode::Rated));
    drop(g);
    (room, q.local_ref)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rated_games_report_their_result() {
    let env = Env::new().await;
    let lobby = env.lobby();
    for players in [2, 4, 8] {
        let (room, local_ref) = start_rated(&env, &lobby, players).await;
        assert!(room.lock().await.rules.may_be_rated());
        play_to_end(&room).await;
        env.deliver().await;

        let m = env.fake.match_state(local_ref).expect("match delivered");
        assert_eq!(
            (m.open.pool.as_str(), m.open.variant.as_str()),
            (RATED, "standard")
        );
        assert!(m.open.rated);
        assert_eq!(m.open.seats.len(), players as usize);
        assert!(m.open.seats.iter().all(|s| !s.bot), "rated is humans only");
        assert!(m.outcomes.is_empty());
        let Some(Terminal::Result(r)) = m.terminal else {
            panic!("expected a result, got {:?}", m.terminal)
        };
        let g = room.lock().await;
        let totals = g.game.as_ref().unwrap().totals();
        for p in &r.placements {
            let ahead = totals.iter().filter(|&&t| t > totals[p.seat as usize]);
            assert_eq!(p.place as usize, ahead.count() + 1);
        }
        let h = env.fake.history(local_ref).unwrap();
        assert_eq!((h.pool.as_str(), h.rated), (RATED, true));
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rated_game_resumes_with_accounts_and_lost_game_is_abandoned() {
    let env = Env::new().await;
    let local_ref = {
        let lobby = env.lobby();
        let (room, local_ref) = start_rated(&env, &lobby, 4).await;
        steps(&room, 20).await;
        local_ref
    };

    // Restart: the game comes back rated with its accounts bound.
    let lobby = env.lobby();
    let restored = resume::restore_rooms(&lobby);
    assert_eq!(restored.len(), 1);
    {
        let g = restored[0].lock().await;
        assert_eq!(g.ledger, Some(LedgerMode::Rated));
        assert!(g.players.iter().all(|p| p.account.is_some()));
    }
    let state = new_state(lobby);
    resume::recover_ledger(&state, &env.accounts).await;
    env.deliver().await;
    assert!(env.fake.match_state(local_ref).unwrap().terminal.is_none());

    // A restart where the game can't come back abandons it.
    let state = new_state(env.lobby());
    resume::recover_ledger(&state, &env.accounts).await;
    env.deliver().await;
    assert!(matches!(
        env.fake.match_state(local_ref).unwrap().terminal,
        Some(Terminal::Abandon { .. })
    ));
}

/// Seat 0 leaves on their own turn.
async fn seat_0_leaves(room: &SharedRoom, grace: Duration) {
    until_turn(room, 0, Phase::Play).await;
    let mut g = room.lock().await;
    g.timing.forfeit_grace = grace;
    g.players[0].conn = None;
    g.players[0].disconnected_at = Some(Instant::now());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rated_disconnect_forfeits_only_while_penalties_allowed() {
    const GRACE: Duration = Duration::from_millis(300);
    let env = Env::new().await;
    let lobby = env.lobby();
    let (room, local_ref) = start_rated(&env, &lobby, 4).await;
    env.accounts.override_penalties_allowed(Some(false));
    seat_0_leaves(&room, GRACE).await;

    // Accounts unhealthy: the grace runs out but nothing is recorded and
    // the seat stays theirs (the turn timer plays it instead).
    tokio::time::sleep(GRACE + Duration::from_millis(100)).await;
    {
        let mut g = room.lock().await;
        g.observe_penalty_health();
        assert_eq!(g.forfeit_if_due(), Ok(None));
        assert_eq!(g.forfeit_pending(), None);
        assert!(g.players[0].is_human());
    }

    // Health recovers: the grace restarts in full from the recovery.
    env.accounts.override_penalties_allowed(Some(true));
    {
        let mut g = room.lock().await;
        g.observe_penalty_health();
        assert_eq!(g.forfeit_if_due(), Ok(None));
        assert_eq!(g.forfeit_pending(), Some(0));
    }
    tokio::time::sleep(GRACE / 2).await;
    assert_eq!(room.lock().await.forfeit_if_due(), Ok(None));
    tokio::time::sleep(GRACE / 2 + Duration::from_millis(100)).await;
    {
        let mut g = room.lock().await;
        assert_eq!(g.forfeit_if_due(), Ok(Some(0)));
        assert!(!g.players[0].is_human(), "a bot plays out the seat");
        assert!(g.players[0].account.is_some(), "still the rated player");
        // Coming back does not undo it.
        g.connect(Role::Seat(0));
        let seq = g.action_log.len() as u64;
        let action = good_move(game(&g), 0);
        assert!(g.act(0, seq, action).is_err());
    }
    env.deliver().await;
    let m = env.fake.match_state(local_ref).unwrap();
    assert!(
        m.outcomes
            .iter()
            .any(|o| o.seat == 0 && o.kind == OutcomeKind::Disconnect)
    );

    // The bot finishes the game; whoever forfeited is last, however it does.
    play_to_end(&room).await;
    env.deliver().await;
    match env.fake.match_state(local_ref).unwrap().terminal {
        Some(Terminal::Result(r)) => {
            let p = r.placements.iter().find(|p| p.seat == 0).unwrap();
            assert_eq!(p.place, 4);
        }
        other => panic!("expected result, got {other:?}"),
    }
    let h = env.fake.history(local_ref).unwrap();
    assert_eq!(h.seats[0].kind, HistorySeatKind::Full, "still their seat");
    assert_eq!(h.seats[0].end, SeatEnd::Forfeit);
    assert_eq!(
        (h.seats[0].place, h.seats[0].result),
        (Some(4), SeatResult::Loss)
    );
    assert!(
        h.seats[1..]
            .iter()
            .all(|s| s.end == SeatEnd::OpponentForfeit)
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_forfeit_survives_a_restart() {
    let env = Env::new().await;
    env.accounts.override_penalties_allowed(Some(true));
    let code = {
        let lobby = env.lobby();
        let (room, _) = start_rated(&env, &lobby, 3).await;
        seat_0_leaves(&room, Duration::ZERO).await;
        let mut g = room.lock().await;
        assert_eq!(g.forfeit_if_due(), Ok(Some(0)));
        g.code.clone()
    };
    let lobby = env.lobby();
    resume::restore_rooms(&lobby);
    let room = lobby.get_room(&code).unwrap();
    let g = room.lock().await;
    assert_eq!(g.forfeits.len(), 1);
    assert!(!g.players[0].is_human() && g.players[0].account.is_some());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rated_reap_waits_for_penalties_and_restarts_grace() {
    const GRACE: Duration = Duration::from_millis(300);
    const LONG: Duration = Duration::from_secs(600);
    let env = Env::new().await;
    let lobby = env.lobby();
    let (room, local_ref) = start_rated(&env, &lobby, 4).await;
    let code = {
        let mut g = room.lock().await;
        for p in &mut g.players {
            p.conn = None;
        }
        g.code.clone()
    };

    env.accounts.override_penalties_allowed(Some(false));
    tokio::time::sleep(GRACE + Duration::from_millis(100)).await;
    lobby.cleanup_stale_rooms(LONG, GRACE);
    assert!(lobby.get_room(&code).is_some(), "kept during the outage");

    env.accounts.override_penalties_allowed(Some(true));
    lobby.cleanup_stale_rooms(LONG, GRACE);
    assert!(
        lobby.get_room(&code).is_some(),
        "grace restarts on recovery"
    );
    tokio::time::sleep(GRACE + Duration::from_millis(100)).await;
    lobby.cleanup_stale_rooms(LONG, GRACE);
    assert!(lobby.get_room(&code).is_none(), "reaped after a full grace");
    env.deliver().await;
    assert!(matches!(
        env.fake.match_state(local_ref).unwrap().terminal,
        Some(Terminal::Abandon { .. })
    ));
}

/// Games against bots never count for rating: a host room reports casual at
/// most, and there is no way to ask for rated.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn host_rooms_are_casual_and_guests_go_unreported() {
    let env = Env::new().await;
    let lobby = env.lobby();
    let (alice, _) = env.player("Alice");
    for (rules, variant) in [(fair(), "standard"), (challenges(), "custom")] {
        let room = casual(&lobby, rules, Some(&alice), &["Counter", "Random"]).await;
        assert_eq!(room.lock().await.ledger, Some(LedgerMode::Casual));
        let local_ref = local_ref_of(&room).await;
        play_to_end(&room).await;
        env.deliver().await;
        let m = env.fake.match_state(local_ref).unwrap();
        assert!(!m.open.rated);
        assert_eq!(
            (m.open.pool.as_str(), m.open.variant.as_str()),
            (CASUAL, variant)
        );
        assert_eq!(m.open.config["rules"], json!(rules));
        assert_eq!(m.open.source, MatchSource::Room);
    }
    let mut claims = env.claims("Guest");
    claims.kind = AccountKind::Guest;
    let guest = env
        .accounts
        .verify(&env.fake.issuer.issue(&claims))
        .unwrap();
    let before = env.fake.history_count();
    for player in [Some(&guest), None] {
        let room = casual(&lobby, fair(), player, &["Counter"]).await;
        play_to_end(&room).await;
    }
    env.deliver().await;
    assert_eq!(env.fake.history_count(), before);
}

/// A started host room: `player` in seat 0, then bots.
async fn casual(
    lobby: &Lobby,
    rules: RuleOptions,
    player: Option<&game_accounts::auth::Player>,
    bots: &[&str],
) -> SharedRoom {
    let (code, _, _) = lobby
        .create_room("Someone", bots.len() + 1, rules, player)
        .unwrap();
    let room = lobby.get_room(&code).unwrap();
    let mut g = room.lock().await;
    add_bots(&mut g, bots);
    g.start_game(None).unwrap();
    drop(g);
    room
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn hello_binds_seat_and_revocation_closes_with_4401() {
    let env = Env::new().await;
    let addr = serve(new_state(env.lobby())).await;
    let http = reqwest::Client::new();
    let base = format!("http://{addr}/api");

    let meta: Value = http
        .get(format!("{base}/meta"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(meta["accounts"]["public_url"], ISSUER);
    assert_eq!(meta["accounts"]["rated_pool"], RATED);

    let alice = env.claims("Alice");
    let alice_token = env.fake.issuer.issue(&alice);
    let mallory_token = env.fake.issuer.issue(&env.claims("Mallory"));

    let bad = http
        .post(format!("{base}/rooms"))
        .bearer_auth("not-a-jwt")
        .json(&json!({"player_name": "x", "num_players": 4, "rules": {"ruleset": "challenges"}}))
        .send()
        .await
        .unwrap();
    assert_eq!(bad.status(), 401);

    let created: Value = http
        .post(format!("{base}/rooms"))
        .bearer_auth(&alice_token)
        .json(&json!({"player_name": "spoofed", "num_players": 4, "rules": {"ruleset": "challenges"}}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let code = created["room_code"].as_str().unwrap();
    let seat = created["session_token"].as_str().unwrap();

    // The seat's token alone is not enough: another account is refused.
    let mut ws = Client::connect_as(addr, code, seat, &mallory_token).await;
    assert_eq!(ws.closed().await, 1008);
    let mut ws = Client::connect(addr, code, seat).await;
    assert_eq!(ws.closed().await, 1008);
    assert!(ws.log.is_empty());

    let mut ws = Client::connect_as(addr, code, seat, &alice_token).await;
    let state = ws.wait_for("RoomState").await;
    assert_eq!(state["state"]["players"][0]["name"], "Alice");

    let rooms: Value = http
        .get(format!("{base}/me/rooms"))
        .bearer_auth(&alice_token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(rooms[0]["room_code"], code);
    assert_eq!(rooms[0]["session_token"], seat);

    env.accounts
        .client
        .apply_event(
            EventEnvelope {
                seq: 2,
                event: AccountsEvent::Revoked {
                    sid: alice.sid,
                    until: unix_now() + 600,
                },
            },
            unix_now(),
        )
        .await
        .unwrap();
    assert_eq!(ws.closed().await, 4401);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_party_link_knows_an_account_but_not_a_borrowed_seat() {
    let env = Env::new().await;
    let lobby = env.lobby();
    let party = Uuid::new_v4();
    let (alice, _) = env.player("Alice");
    let (bob, _) = env.player("Bob");
    let (_, token, seat, _) = lobby
        .join_party(party, "", None, Some(&alice))
        .await
        .unwrap();
    assert_eq!(seat, Some(0));
    // Alice again, from another device.
    let (_, again, seat, created) = lobby
        .join_party(party, "", None, Some(&alice))
        .await
        .unwrap();
    assert!(again == token && seat == Some(0) && !created);
    // Bob, in the browser Alice used.
    let (_, other, seat, _) = lobby
        .join_party(party, "", Some(token.as_str()), Some(&bob))
        .await
        .unwrap();
    assert!(other != token && seat == Some(1));
}

/// Ask with exactly this `Authorization` header, or with none.
async fn ask(
    addr: SocketAddr,
    path: &str,
    header: Option<&str>,
    body: Option<Value>,
) -> (u16, Value) {
    let http = reqwest::Client::new();
    let url = format!("http://{addr}/api{path}");
    let mut req = match body {
        Some(body) => http.post(url).json(&body),
        None => http.get(url),
    };
    if let Some(header) = header {
        req = req.header("Authorization", header);
    }
    let res = req.send().await.unwrap();
    let status = res.status().as_u16();
    let text = res.text().await.unwrap();
    let body = serde_json::from_str(&text).unwrap_or(Value::String(text));
    (status, body)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_name_is_enough_for_a_casual_table() {
    let env = Env::new().await;
    let (state, addr) = spawn_state(env.lobby()).await;
    let named = |name: &str| json!({ "player_name": name, "num_players": 3 });
    let (status, room) = post(addr, "/rooms", named("Ann")).await;
    assert_eq!(status, 200, "{room}");
    let code = text(&room, "room_code");
    let mut ann = Client::connect(addr, &code, &text(&room, "session_token")).await;
    let join = format!("/rooms/{code}/join");
    let (status, seat) = post(addr, &join, named("Bob")).await;
    assert_eq!(status, 200, "{seat}");
    let mut bob = Client::connect(addr, &code, &text(&seat, "session_token")).await;
    let carol = env.fake.issuer.issue(&env.claims("Carol"));
    let (_, seat) = ask(
        addr,
        &join,
        Some(&format!("Bearer {carol}")),
        Some(named("")),
    )
    .await;
    let mut carol = Client::connect_as(addr, &code, &text(&seat, "session_token"), &carol).await;
    let (status, _) = post(addr, &format!("/rooms/{code}/spectate"), named("Eve")).await;
    assert_eq!(status, 200);

    ann.send(json!({ "type": "StartGame" })).await;
    let state_of_bob = bob.wait_for("GameState").await;
    assert_eq!(
        state_of_bob["state"]["player_names"],
        json!(["Ann", "Bob", "Carol"])
    );
    carol.wait_for("GameState").await;
    let g = state.lobby.get_room(&code).unwrap();
    let g = g.lock().await;
    assert_eq!(g.ledger, None, "not everyone has an account");
    let known: Vec<bool> = g.players.iter().map(|p| p.account.is_some()).collect();
    assert_eq!(known, [false, false, true]);
    drop(g);

    let party = format!("/party/{}", Uuid::new_v4());
    let (status, seat) = post(addr, &party, named("Mom")).await;
    assert_eq!((status, &seat["created"]), (200, &json!(true)));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_bad_sign_in_is_refused_and_does_not_become_a_name() {
    let env = Env::new().await;
    let (state, addr) = spawn_state(env.lobby()).await;
    let body = json!({ "player_name": "Ann", "num_players": 2 });
    let (_, room) = post(addr, "/rooms", body.clone()).await;
    let code = text(&room, "room_code");
    let mut old = env.claims("Ann");
    old.iat -= 7200;
    old.exp -= 7200;
    let expired = format!("Bearer {}", env.fake.issuer.issue(&old));
    let bare = env.fake.issuer.issue(&env.claims("Ann"));
    let paths = [
        "/rooms".to_string(),
        format!("/rooms/{code}/join"),
        format!("/rooms/{code}/spectate"),
        format!("/party/{}", Uuid::new_v4()),
    ];
    for path in &paths {
        for header in [
            expired.as_str(),
            "Bearer garbage",
            "Bearer ",
            "",
            "Basic QTpC",
            &bare,
        ] {
            let (status, _) = ask(addr, path, Some(header), Some(body.clone())).await;
            assert_eq!(status, 401, "{path} {header:?}");
        }
    }
    assert_eq!(state.lobby.rooms.len(), 1);
    let room = state.lobby.get_room(&code).unwrap();
    let room = room.lock().await;
    assert!(room.spectators.is_empty() && !room.players[1].is_human());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_belongs_to_an_account_is_not_for_a_name() {
    let env = Env::new().await;
    let (state, addr) = spawn_state(env.lobby()).await;
    let body = json!({ "player_name": "Alice", "num_players": 3 });

    // A seat that was matched, whoever says it is theirs.
    let alice = env.claims("Alice");
    let humans = [alice.sub, Uuid::new_v4()];
    let event = create_room_event(Uuid::new_v4(), &humans, &[], RATED, true, None);
    queue::handle_event(&state, &env.accounts, event).await;
    let code = text(&acks(&env)[0].1, "room_code");
    let (status, why) = post(addr, &format!("/rooms/{code}/join"), body.clone()).await;
    let reserved = json!("That table is reserved for matched players");
    assert_eq!((status, why), (400, reserved));

    // An account's seat: neither its session nor its name opens it.
    let access = env.fake.issuer.issue(&alice);
    let header = format!("Bearer {access}");
    let (_, room) = ask(addr, "/rooms", Some(&header), Some(body.clone())).await;
    let code = text(&room, "room_code");
    let session = text(&room, "session_token");
    let mut thief = Client::connect(addr, &code, &session).await;
    assert_eq!(thief.closed().await, 1008);
    assert!(thief.log.is_empty());
    let (_, other) = post(addr, &format!("/rooms/{code}/join"), body).await;
    assert_ne!(other["session_token"], room["session_token"]);
    let mut owner = Client::connect_as(addr, &code, &session, &access).await;
    owner.wait_for("RoomState").await;

    assert_eq!(ask(addr, "/me/rooms", None, None).await.0, 401);
    let game = local_game_body(Uuid::new_v4(), 7);
    assert_eq!(post(addr, "/history/local", game).await.0, 401);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_replay_is_offered_only_to_those_who_may_see_it() {
    let env = Env::new().await;
    let lobby = env.lobby();
    let (alice, _) = env.player("Alice");
    let (carol, _) = env.player("Carol");
    for with_account in [true, false] {
        let (code, ..) = lobby
            .create_room("Ann", 2, fair(), with_account.then_some(&alice))
            .unwrap();
        lobby.join_room(&code, "Bob", None).await.unwrap();
        lobby.spectate_room(&code, "", Some(&carol)).await.unwrap();
        let room = lobby.get_room(&code).unwrap();
        room.lock().await.start_game(None).unwrap();
        play_to_end(&room).await;
        let g = room.lock().await;
        assert!(g.last_replay_ref.is_some());
        let offered = [Role::Seat(0), Role::Seat(1), Role::Spectator(0)].map(|role| {
            let message = serde_json::to_value(g.room_message(role)).unwrap();
            !message["state"]["last_replay_ref"].is_null()
        });
        assert_eq!(offered, [true, !with_account, !with_account]);
    }
}

/// Until this server has heard from accounts, it cannot tell a good token from
/// a bad one. Nobody loses anything over that.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn while_accounts_is_out_of_reach_players_are_told_to_try_again() {
    let env = Env::new().await;
    let lobby = env.lobby();
    let (alice, token) = env.player("Alice");
    let finished = casual(&lobby, fair(), Some(&alice), &["Counter"]).await;
    play_to_end(&finished).await;
    let replay = format!("/replays/{}", local_ref_of(&finished).await);
    let (_state, addr) = spawn_state(lobby).await;
    let header = format!("Bearer {token}");
    let body = json!({ "player_name": "Ann", "num_players": 2 });
    let (_, room) = ask(addr, "/rooms", Some(&header), Some(body.clone())).await;
    let (code, session) = (text(&room, "room_code"), text(&room, "session_token"));

    let verifier = env.accounts.client.verifier();
    verifier.require_snapshot().unwrap();

    let busy = (503, json!("accounts_unreachable"));
    let join = format!("/rooms/{code}/join");
    let unknown = format!("/replays/{}", Uuid::new_v4());
    let link = format!("{replay}/share");
    for (path, body) in [
        ("/rooms", Some(body.clone())),
        (&join, Some(body.clone())),
        ("/me/rooms", None),
        (&replay, None),
        (&unknown, None),
        ("/shares", None),
        (&link, None),
        (&link, Some(json!({}))),
    ] {
        assert_eq!(ask(addr, path, Some(&header), body).await, busy, "{path}");
    }
    let game = local_game_body(Uuid::new_v4(), 7);
    let (status, res) = ask(addr, "/history/local", Some(&header), Some(game)).await;
    assert_eq!((status, &res["error"]), (503, &busy.1));
    let mut ws = Client::connect_as(addr, &code, &session, &token).await;
    assert_eq!(ws.closed().await, 1013);
    let mut ws = Client::connect(addr, &code, &session).await;
    assert_eq!(ws.closed().await, 1008, "no token at all");

    // Names do as well as ever.
    assert_eq!(post(addr, "/rooms", body).await.0, 200);

    let snapshot = EventEnvelope {
        seq: 2,
        event: AccountsEvent::Snapshot {
            revoked_sids: vec![],
            suspended_accounts: vec![],
            keys: env.fake.issuer.jwks(),
        },
    };
    let applied = env.accounts.client.apply_event(snapshot, unix_now()).await;
    applied.unwrap();
    let mut ws = Client::connect_as(addr, &code, &session, &token).await;
    ws.wait_for("RoomState").await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn without_accounts_nothing_changes() {
    let addr = serve(new_state(Lobby::new(10))).await;
    let http = reqwest::Client::new();
    let base = format!("http://{addr}/api");
    let meta: Value = http
        .get(format!("{base}/meta"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(meta.get("accounts").is_none());
    let me = http.get(format!("{base}/me/rooms")).send().await.unwrap();
    assert_eq!(me.status(), 404);
    // A Bearer header is ignored rather than rejected.
    let created = http
        .post(format!("{base}/rooms"))
        .bearer_auth("whatever")
        .json(&json!({"player_name": "Bob", "num_players": 2}))
        .send()
        .await
        .unwrap();
    assert!(created.status().is_success());
}

#[test]
fn bot_manifest_covers_every_strategy() {
    let manifest: Value =
        serde_json::from_str(include_str!("../../bots.json")).expect("bots.json parses");
    assert_eq!(manifest["game"], "rage");
    let bots = manifest["bots"].as_array().unwrap();
    let listed: Vec<_> = bots
        .iter()
        .map(|b| b["strategy"].as_str().unwrap())
        .collect();
    let all = all_strategies();
    let expected: Vec<_> = all.iter().map(|s| s.name()).collect();
    assert_eq!(listed, expected);
    for b in bots {
        let name = b["name"].as_str().unwrap();
        assert!((3..=20).contains(&name.len()), "{name}");
        assert!(
            name.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        );
    }
}

async fn spawn_state(lobby: Lobby) -> (rage_server::AppState, SocketAddr) {
    let state = new_state(lobby);
    let addr = serve(state.clone()).await;
    (state, addr)
}

fn create_room_event(
    request_id: Uuid,
    humans: &[Uuid],
    bots: &[Uuid],
    pool: &str,
    rated: bool,
    join_deadline: Option<i64>,
) -> AccountsEvent {
    let seats = humans
        .iter()
        .map(|id| (id, false))
        .chain(bots.iter().map(|id| (id, true)))
        .enumerate()
        .map(|(i, (id, bot))| Seat {
            seat: i as u16,
            account_id: *id,
            bot,
        })
        .collect();
    AccountsEvent::CreateRoom {
        request_id,
        seats,
        pool: pool.into(),
        rules_version: ENGINE_REV.to_string(),
        variant: "standard".into(),
        rated,
        time_control: TimeControl::Realtime { turn_secs: 60 },
        start: RoomStart::OnJoin,
        join_deadline,
    }
}

/// The room-request acks posted so far, as `(request_id path, body)`.
fn acks(env: &Env) -> Vec<(String, Value)> {
    env.fake
        .calls()
        .into_iter()
        .filter(|(m, p, _)| m == "POST" && p.starts_with("/internal/v1/room-requests/"))
        .map(|(_, p, b)| (p, b.unwrap_or_default()))
        .collect()
}

async fn join_queue_seat(
    http: &reqwest::Client,
    addr: SocketAddr,
    code: &str,
    access: &str,
) -> Client {
    let joined: Value = http
        .post(format!("http://{addr}/api/rooms/{code}/join"))
        .bearer_auth(access)
        .json(&json!({"player_name": "ignored"}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    Client::connect_as(
        addr,
        code,
        joined["session_token"].as_str().unwrap(),
        access,
    )
    .await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn queue_room_opens_with_accounts_once_everyone_joins() {
    let env = Env::new().await;
    let (state, addr) = spawn_state(env.lobby()).await;
    let http = reqwest::Client::new();
    let alice = env.claims("Alice");
    let bob = env.claims("Bob");
    let request_id = Uuid::new_v4();
    let bots = [
        env.accounts.bot_account("Counter").unwrap(),
        env.accounts.bot_account("Random").unwrap(),
    ];
    let event = create_room_event(
        request_id,
        &[alice.sub, bob.sub],
        &bots,
        CASUAL,
        false,
        None,
    );
    queue::handle_event(&state, &env.accounts, event.clone()).await;
    // A redelivered request gets the same room.
    queue::handle_event(&state, &env.accounts, event).await;
    let acks = acks(&env);
    assert_eq!(acks.len(), 2);
    assert!(acks[0].0.ends_with(&request_id.to_string()));
    assert_eq!(acks[0].1["state"], "created");
    assert_eq!(acks[0].1, acks[1].1);
    let code = acks[0].1["room_code"].as_str().unwrap().to_string();
    assert_eq!(state.lobby.rooms.len(), 1);

    // Seats are reserved: a stranger can't take one.
    let mallory = env.fake.issuer.issue(&env.claims("Mallory"));
    let refused = http
        .post(format!("http://{addr}/api/rooms/{code}/join"))
        .bearer_auth(&mallory)
        .json(&json!({"player_name": "m"}))
        .send()
        .await
        .unwrap();
    assert_eq!(refused.status(), 400);

    let alice_token = env.fake.issuer.issue(&alice);
    let mut a = join_queue_seat(&http, addr, &code, &alice_token).await;
    let lobby_state = a.wait_for("RoomState").await;
    assert_eq!(lobby_state["state"]["queue"], "waiting");
    assert_eq!(lobby_state["state"]["players"][0]["name"], "Alice");
    // Host controls are locked.
    a.send(json!({"type": "StartGame"})).await;
    let e = a.wait_for("Error").await;
    assert_eq!(e["code"], "queue_room");
    assert!(
        env.fake
            .calls()
            .iter()
            .all(|(m, p, _)| !(m == "PUT" && p.contains("/matches/")))
    );

    let bob_token = env.fake.issuer.issue(&bob);
    // The page finds a matched seat through "your tables", without joining.
    let tables: Value = http
        .get(format!("http://{addr}/api/me/rooms"))
        .bearer_auth(&bob_token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let session = tables[0]["session_token"].as_str().unwrap();
    let mut b = Client::connect_as(addr, &code, session, &bob_token).await;
    a.wait_for("GameState").await;
    b.wait_for("GameState").await;

    let room = state.lobby.get_room(&code).unwrap();
    assert_eq!(room.lock().await.players[1].name, "Bob");
    let local_ref: Uuid = {
        let g = room.lock().await;
        assert_eq!(g.ledger, Some(LedgerMode::Casual));
        g.local_ref.clone().unwrap().parse().unwrap()
    };
    let m = env.fake.match_state(local_ref).expect("match opened");
    assert_eq!(m.open.source, MatchSource::Queue);
    assert_eq!(m.open.request_id, Some(request_id));
    assert_eq!(m.open.pool, CASUAL);
    assert!(!m.open.rated);
    assert_eq!(m.open.seats.len(), 4);
    assert!(m.open.seats[2].bot && m.open.seats[3].bot);

    // The first turn is published as a snapshot.
    let mut turn = false;
    for _ in 0..50 {
        turn = env
            .fake
            .calls()
            .iter()
            .any(|(_, p, _)| p.ends_with(&format!("{local_ref}/turn")));
        if turn {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(turn, "turn snapshot posted: {:?}", env.fake.calls());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn matched_bots_have_names_of_their_own() {
    let env = Env::new().await;
    let (state, addr) = spawn_state(env.lobby()).await;
    let http = reqwest::Client::new();
    let person = env.claims("mia");
    let bot = env.accounts.bot_account("Counter").unwrap();
    let event = create_room_event(
        Uuid::new_v4(),
        &[person.sub],
        &[bot, bot, bot],
        CASUAL,
        false,
        None,
    );
    queue::handle_event(&state, &env.accounts, event).await;
    let code = acks(&env)[0].1["room_code"].as_str().unwrap().to_string();
    let room = state.lobby.get_room(&code).unwrap();
    let names = |g: &rage_server::room::Room| -> Vec<String> {
        g.players.iter().map(|p| p.name.clone()).collect()
    };
    assert_eq!(
        names(&*room.lock().await),
        ["Player 1", "Mia", "Leo", "Zoe"]
    );

    // The person's real name arrives with them, before the game starts.
    let token = env.fake.issuer.issue(&person);
    let mut c = join_queue_seat(&http, addr, &code, &token).await;
    let view = c.wait_for("GameState").await;
    let table = ["mia", "Max", "Leo", "Zoe"];
    assert_eq!(view["state"]["player_names"], json!(table));
    {
        let g = room.lock().await;
        assert_eq!(names(&g), table);
        for seat in &g.seat_records()[1..] {
            assert_eq!(seat.bot_strategy.as_deref(), Some("Counter"));
            assert_eq!(seat.account_id, Some(bot));
        }
    }
    let restarted = env.lobby();
    resume::restore_rooms(&restarted);
    let room = restarted.get_room(&code).unwrap();
    assert_eq!(names(&*room.lock().await), table);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn queue_room_closes_on_conflict_cancel_and_deadline() {
    let env = Env::new().await;
    let (state, _) = spawn_state(env.lobby()).await;
    let bot = env.accounts.bot_account("Counter").unwrap();

    // 409 on open: the room closes.
    let alice = env.claims("Alice");
    let event = create_room_event(
        Uuid::new_v4(),
        &[alice.sub],
        &[bot, bot, bot],
        CASUAL,
        false,
        None,
    );
    queue::handle_event(&state, &env.accounts, event).await;
    let code = acks(&env)[0].1["room_code"].as_str().unwrap().to_string();
    let room = state.lobby.get_room(&code).unwrap();
    room.lock().await.players[0].conn = Some(1);
    env.fake.fail_next(409);
    queue::maybe_start(&state, &room).await;
    for _ in 0..100 {
        if state.lobby.get_room(&code).is_none() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(state.lobby.get_room(&code).is_none());
    assert!(state.lobby.sessions.is_empty());

    // CancelRoom before everyone arrives.
    let request_id = Uuid::new_v4();
    let event = create_room_event(
        request_id,
        &[Uuid::new_v4()],
        &[bot, bot, bot],
        CASUAL,
        false,
        None,
    );
    queue::handle_event(&state, &env.accounts, event).await;
    assert_eq!(state.lobby.rooms.len(), 1);
    queue::handle_event(
        &state,
        &env.accounts,
        AccountsEvent::CancelRoom { request_id },
    )
    .await;
    assert!(state.lobby.rooms.is_empty());

    // Nobody shows up before the join deadline.
    let humans: Vec<Uuid> = (0..4).map(|_| Uuid::new_v4()).collect();
    let event = create_room_event(
        Uuid::new_v4(),
        &humans,
        &[],
        RATED,
        true,
        Some(unix_now() + 1),
    );
    queue::handle_event(&state, &env.accounts, event).await;
    assert_eq!(state.lobby.rooms.len(), 1);
    tokio::time::sleep(Duration::from_millis(2500)).await;
    assert!(state.lobby.rooms.is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn queue_room_refuses_bad_requests() {
    let env = Env::new().await;
    let (state, _) = spawn_state(env.lobby()).await;
    let bot = env.accounts.bot_account("Counter").unwrap();
    let human = Uuid::new_v4();
    // Only the default settings are matched.
    let mut mismatched = create_room_event(
        Uuid::new_v4(),
        &[human, Uuid::new_v4()],
        &[],
        RATED,
        true,
        None,
    );
    if let AccountsEvent::CreateRoom { variant, .. } = &mut mismatched {
        *variant = "custom".into();
    }
    let cases = [
        create_room_event(
            Uuid::new_v4(),
            &[human],
            &[bot, bot, bot],
            CASUAL,
            true,
            None,
        ),
        create_room_event(Uuid::new_v4(), &[human], &[], CASUAL, false, None),
        create_room_event(Uuid::new_v4(), &[human], &[bot; 8], CASUAL, false, None),
        // Fibber does not play with the default settings.
        create_room_event(
            Uuid::new_v4(),
            &[human],
            &[env.accounts.bot_account("Fibber").unwrap()],
            CASUAL,
            false,
            None,
        ),
        mismatched,
        create_room_event(
            Uuid::new_v4(),
            &[human, human],
            &[bot, bot],
            CASUAL,
            false,
            None,
        ),
        create_room_event(
            Uuid::new_v4(),
            &[human],
            &[bot, bot, Uuid::new_v4()],
            CASUAL,
            false,
            None,
        ),
        create_room_event(
            Uuid::new_v4(),
            &[human],
            &[bot, bot, bot],
            CASUAL,
            false,
            Some(unix_now() - 1),
        ),
        // Rated with any bot seat: humans vs bots is never rated.
        create_room_event(
            Uuid::new_v4(),
            &[human, Uuid::new_v4()],
            &[bot, bot],
            RATED,
            true,
            None,
        ),
    ];
    for event in cases {
        queue::handle_event(&state, &env.accounts, event).await;
    }
    let acks = acks(&env);
    assert_eq!(acks.len(), 9);
    assert!(acks.iter().all(|(_, b)| b["state"] == "failed"), "{acks:?}");
    assert_eq!(acks[8].1["reason"], "bot_present", "{acks:?}");
    assert!(state.lobby.rooms.is_empty());
}

async fn local_ref_of(room: &SharedRoom) -> Uuid {
    room.lock()
        .await
        .local_ref
        .clone()
        .unwrap()
        .parse()
        .unwrap()
}

/// Alice (full), someone without an account and a bot.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn history_covers_every_kind_of_seat() {
    let env = Env::new().await;
    let lobby = env.lobby();
    let (alice, _) = env.player("Alice");
    let (code, _, _) = lobby
        .create_room("x", 3, challenges(), Some(&alice))
        .unwrap();
    lobby.join_room(&code, "Anon", None).await.unwrap();
    let room = lobby.get_room(&code).unwrap();
    {
        let mut g = room.lock().await;
        add_bots(&mut g, &["Counter"]);
        g.start_game(None).unwrap();
        assert_eq!(g.ledger, None, "not every seat has an account");
    }
    let local_ref = local_ref_of(&room).await;
    play_to_end(&room).await;
    env.deliver().await;

    let h = env.fake.history(local_ref).expect("history delivered");
    assert_eq!(h.end, HistoryEnd::Completed);
    assert!(!h.rated);
    assert_eq!(h.pool, CASUAL);
    assert_eq!(h.variant, "custom");
    assert_eq!(h.facets["ruleset"], json!("challenges"));
    assert_eq!(h.facets["num_players"], json!(3));
    assert_eq!(h.metadata["rounds"], json!(10));
    assert!(h.replay.available);
    assert_eq!(h.seats[0].kind, HistorySeatKind::Full);
    assert_eq!(h.seats[0].account_id, Some(alice.id));
    assert_eq!(h.seats[1].kind, HistorySeatKind::Anonymous);
    assert_eq!(h.seats[1].account_id, None);
    assert_eq!(h.seats[2].kind, HistorySeatKind::Bot);
    assert!(h.seats[2].account_id.is_some(), "bot account bound");
    let best = h
        .seats
        .iter()
        .map(|s| s.score.unwrap())
        .fold(f64::MIN, f64::max);
    for s in &h.seats {
        assert_eq!(s.place == Some(1), s.score == Some(best), "highest wins");
        assert_eq!(s.scores["rounds"], 10.0);
    }
    let tricks: f64 = h.seats.iter().map(|s| s.scores["tricks"]).sum();
    assert_eq!(tricks, 55.0);
    let text = serde_json::to_string(&h).unwrap();
    assert!(!text.contains("seed") && !text.contains("session"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn reaped_game_is_abandoned_with_replay() {
    let env = Env::new().await;
    let lobby = env.lobby();
    let (alice, _) = env.player("Alice");
    let room = casual(&lobby, fair(), Some(&alice), &["Counter"]).await;
    let code = room.lock().await.code.clone();
    let local_ref = local_ref_of(&room).await;
    steps(&room, 10).await;
    for p in &mut room.lock().await.players {
        p.conn = None;
    }
    tokio::time::sleep(Duration::from_millis(50)).await;
    lobby.cleanup_stale_rooms(Duration::from_secs(600), Duration::from_millis(10));
    assert!(lobby.get_room(&code).is_none());
    assert!(
        lobby
            .store
            .replay_bundle(&local_ref.to_string())
            .unwrap()
            .is_some()
    );
    env.deliver().await;
    let h = env.fake.history(local_ref).unwrap();
    assert_eq!(h.end, HistoryEnd::Abandoned);
    assert!(h.replay.available);
    assert!(h.seats.iter().all(|s| s.result == SeatResult::None));
}

/// `/api/replays/{local_ref}` for an account game: participants only, and
/// everyone else gets 404. Live games are 404.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn replay_endpoint_requires_a_seated_account() {
    let env = Env::new().await;
    let lobby = env.lobby();
    let (alice, alice_token) = env.player("Alice");
    let (_, other_token) = env.player("Mallory");
    let room = casual(&lobby, fair(), Some(&alice), &["Counter"]).await;
    let anon_room = casual(&lobby, fair(), None, &["Counter"]).await;
    let local_ref = local_ref_of(&room).await;
    let anon_ref = local_ref_of(&anon_room).await;
    let (_state, addr) = spawn_state(lobby).await;
    let http = reqwest::Client::new();
    let get = |r: Uuid, token: Option<&str>| {
        let mut req = http.get(format!("http://{addr}/api/replays/{r}"));
        if let Some(t) = token {
            req = req.bearer_auth(t);
        }
        req.send()
    };
    assert_eq!(
        get(local_ref, Some(&alice_token)).await.unwrap().status(),
        404,
        "live"
    );
    play_to_end(&room).await;
    play_to_end(&anon_room).await;
    assert_eq!(get(local_ref, None).await.unwrap().status(), 404);
    assert_eq!(
        get(local_ref, Some(&other_token)).await.unwrap().status(),
        404
    );
    assert_eq!(get(local_ref, Some("garbage")).await.unwrap().status(), 404);
    let ok = get(local_ref, Some(&alice_token)).await.unwrap();
    assert_eq!(ok.status(), 200);
    let body: Value = ok.json().await.unwrap();
    assert_eq!(
        body["replay_format"],
        json!(rage_server::bundle::REPLAY_FORMAT)
    );
    assert_eq!(
        get(anon_ref, None).await.unwrap().status(),
        200,
        "anonymous stays open"
    );
}

/// The replay endpoint fails closed when the game's seat record is
/// missing (404) or unreadable (500), even for a game that was anonymous.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn replay_endpoint_fails_closed_without_seat_record() {
    let env = Env::new().await;
    let lobby = env.lobby();
    let mut refs = vec![];
    for _ in 0..2 {
        let room = casual(&lobby, fair(), None, &["Counter"]).await;
        let r = local_ref_of(&room).await;
        play_to_end(&room).await;
        refs.push(r);
    }
    let (_state, addr) = spawn_state(lobby).await;
    let get = |r: Uuid| reqwest::get(format!("http://{addr}/api/replays/{r}"));
    assert_eq!(get(refs[0]).await.unwrap().status(), 200);

    let db = rusqlite::Connection::open(env.dir.path().join("game.db")).unwrap();
    db.execute(
        "DELETE FROM game_rooms WHERE local_ref = ?1",
        [refs[0].to_string()],
    )
    .unwrap();
    db.execute(
        "UPDATE game_rooms SET seats = 'not json' WHERE local_ref = ?1",
        [refs[1].to_string()],
    )
    .unwrap();
    assert_eq!(get(refs[0]).await.unwrap().status(), 404, "missing record");
    assert_eq!(
        get(refs[1]).await.unwrap().status(),
        500,
        "unreadable record"
    );
}

// ---------------------------------------------------------------------------
// Browser-played games (`POST /api/history/local`)
// ---------------------------------------------------------------------------

/// A finished local game against Greedy and Monk.
fn local_game_body(client_game_id: Uuid, seed: u64) -> Value {
    let names = ["You", "Counter", "Monk"].map(String::from).to_vec();
    let mut game = Game::new(challenges(), names, seed).unwrap();
    let bot = strategy_by_name("Counter").unwrap();
    let mut actions = vec![];
    while !game.is_over() {
        let a = match game.phase() {
            Phase::RoundOver => PlayerAction::ContinueToNextRound,
            _ => {
                let bots = |_| Some(bot.as_ref());
                game.next_bot_action(bots).unwrap().unwrap()
            }
        };
        game.apply(a).unwrap();
        actions.push(a);
    }
    json!({
        "schema": 1,
        "client_game_id": client_game_id,
        "rules_rev": ENGINE_REV,
        "engine_build": "wasm-test",
        "started_at": rfc3339(unix_now() - 300),
        "ended_at": rfc3339(unix_now()),
        "human_seat": 0,
        "record": {
            "rules": { "ruleset": "challenges" },
            "seed": seed,
            "seats": [
                { "name": "You" },
                { "name": "Counter", "strategy": "Counter" },
                { "name": "Monk", "strategy": "Monk" },
            ],
            "actions": actions,
        }
    })
}

fn rfc3339(secs: i64) -> String {
    chrono::DateTime::from_timestamp(secs, 0)
        .unwrap()
        .to_rfc3339()
}

async fn post_local(
    http: &reqwest::Client,
    addr: SocketAddr,
    token: Option<&str>,
    body: &Value,
) -> (u16, Value) {
    let mut req = http
        .post(format!("http://{addr}/api/history/local"))
        .body(serde_json::to_vec(body).unwrap())
        .header("content-type", "application/json");
    if let Some(t) = token {
        req = req.bearer_auth(t);
    }
    let res = req.send().await.unwrap();
    let status = res.status().as_u16();
    (status, res.json().await.unwrap_or(Value::Null))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn local_game_is_verified_stored_and_reported() {
    let env = Env::new().await;
    let (_state, addr) = spawn_state(env.lobby()).await;
    let http = reqwest::Client::new();
    let claims = env.claims("Alice");
    let token = env.fake.issuer.issue(&claims);
    let other = env.fake.issuer.issue(&env.claims("Mallory"));
    let id = Uuid::new_v4();
    let body = local_game_body(id, 42);

    let (status, res) = post_local(&http, addr, Some(&token), &body).await;
    assert_eq!(status, 200, "{res}");
    assert_eq!(res["status"], "stored");
    let local_ref: Uuid = res["local_ref"].as_str().unwrap().parse().unwrap();
    assert_eq!(local_ref, local_history::local_ref(claims.sub, id));
    assert_eq!(res["replay_url"], format!("/replay/{local_ref}"));

    // Same body again: duplicate. A different body for the same id: 409.
    let (status, res) = post_local(&http, addr, Some(&token), &body).await;
    assert_eq!((status, res["status"].as_str()), (200, Some("duplicate")));
    let mut changed = body.clone();
    changed["engine_build"] = json!("other");
    assert_eq!(post_local(&http, addr, Some(&token), &changed).await.0, 409);
    // The same client id from another account is a different game.
    assert_eq!(post_local(&http, addr, Some(&other), &body).await.0, 200);

    env.deliver().await;
    let h = env.fake.history(local_ref).expect("history delivered");
    assert_eq!(h.end, HistoryEnd::Completed);
    assert!(!h.rated);
    assert_eq!(h.pool, CASUAL);
    assert_eq!(h.facets["mode"], json!("local"));
    assert_eq!(h.facets["num_players"], json!(3));
    assert!(h.replay.available);
    assert_eq!(h.seats.len(), 3);
    assert_eq!(h.seats[0].kind, HistorySeatKind::Full);
    assert_eq!(h.seats[0].account_id, Some(claims.sub));
    for (s, strategy) in [(1, "Counter"), (2, "Monk")] {
        let seat = &h.seats[s];
        assert_eq!(seat.kind, HistorySeatKind::Bot);
        assert_eq!(seat.bot.as_ref().unwrap().strategy, strategy);
        assert_eq!(
            seat.account_id,
            env.accounts.bot_account(strategy),
            "bot account linked"
        );
        assert!(seat.account_id.is_some());
    }
    assert!(h.seats.iter().any(|s| s.place == Some(1)));
    assert!(h.duration_secs >= 299 && h.duration_secs <= 310);

    // Replay: the submitter only.
    let get = |t: Option<&str>| {
        let mut req = http.get(format!("http://{addr}/api/replays/{local_ref}"));
        if let Some(t) = t {
            req = req.bearer_auth(t);
        }
        req.send()
    };
    assert_eq!(get(Some(&token)).await.unwrap().status(), 200);
    assert_eq!(get(Some(&other)).await.unwrap().status(), 404);
    assert_eq!(get(None).await.unwrap().status(), 404);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_local_bot_does_not_share_the_name_of_the_account() {
    let env = Env::new().await;
    let (_state, addr) = spawn_state(env.lobby()).await;
    let token = env.fake.issuer.issue(&env.claims("Mia"));
    let mut body = local_game_body(Uuid::new_v4(), 42);
    body["record"]["seats"][1]["name"] = json!("Mia");
    body["record"]["seats"][2]["name"] = json!("Leo");
    let (status, res) = post_local(&reqwest::Client::new(), addr, Some(&token), &body).await;
    assert_eq!(status, 200, "{res}");
    env.deliver().await;
    let local_ref = res["local_ref"].as_str().unwrap().parse().unwrap();
    let h = env.fake.history(local_ref).unwrap();
    let names: Vec<_> = h.seats.iter().map(|s| s.display_name.as_deref()).collect();
    assert_eq!(names, [Some("Mia"), Some("Zoe"), Some("Leo")]);
    assert_eq!(h.seats[1].bot.as_ref().unwrap().strategy, "Counter");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn local_game_auth_guest_and_rejections() {
    let env = Env::new().await;
    let (_state, addr) = spawn_state(env.lobby()).await;
    let http = reqwest::Client::new();
    let token = env.fake.issuer.issue(&env.claims("Alice"));
    let body = local_game_body(Uuid::new_v4(), 7);

    assert_eq!(post_local(&http, addr, None, &body).await.0, 401);
    assert_eq!(post_local(&http, addr, Some("garbage"), &body).await.0, 401);

    let mut guest = env.claims("Guest");
    guest.kind = AccountKind::Guest;
    let guest = env.fake.issuer.issue(&guest);
    let (status, res) = post_local(&http, addr, Some(&guest), &body).await;
    assert_eq!((status, res), (200, json!({ "status": "ignored" })));

    let reject = |mutate: &dyn Fn(&mut Value)| {
        let mut b = local_game_body(Uuid::new_v4(), 7);
        mutate(&mut b);
        b
    };
    // Unfinished.
    let unfinished = reject(&|b| {
        b["record"]["actions"].as_array_mut().unwrap().pop();
    });
    let (status, res) = post_local(&http, addr, Some(&token), &unfinished).await;
    assert_eq!((status, &res["error"]), (422, &json!("invalid_record")));
    // Illegal: a different seed makes the logged moves illegal.
    let illegal = reject(&|b| b["record"]["seed"] = json!(8));
    assert_eq!(post_local(&http, addr, Some(&token), &illegal).await.0, 422);
    // Pass-and-play (two humans) and no human are rejected.
    let two_humans = reject(&|b| b["record"]["seats"][1] = json!({ "name": "Me too" }));
    assert_eq!(
        post_local(&http, addr, Some(&token), &two_humans).await.0,
        422
    );
    let wrong_seat = reject(&|b| b["human_seat"] = json!(1));
    assert_eq!(
        post_local(&http, addr, Some(&token), &wrong_seat).await.0,
        422
    );
    let fibber = reject(&|b| {
        b["record"]["rules"] = json!({});
        b["record"]["seats"][1]["strategy"] = json!("Fibber");
    });
    assert_eq!(post_local(&http, addr, Some(&token), &fibber).await.0, 422);
    for rules in [
        reject(&|b| b["rules_rev"] = json!(ENGINE_REV + 1)),
        reject(&|b| b["record"]["rules"] = json!({ "ruleset": "house" })),
    ] {
        let (status, res) = post_local(&http, addr, Some(&token), &rules).await;
        assert_eq!((status, &res["error"]), (422, &json!("unsupported_rules")));
    }
    assert_eq!(env.fake.history_count(), 0);
    env.deliver().await;
    assert_eq!(env.fake.history_count(), 0, "nothing stored or reported");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn local_game_submissions_are_rate_limited() {
    let env = Env::new().await;
    let (_state, addr) = spawn_state(env.lobby()).await;
    let http = reqwest::Client::new();
    let token = env.fake.issuer.issue(&env.claims("Alice"));
    let junk = json!({ "schema": 1 });
    for _ in 0..local_history::RATE_LIMIT {
        assert_eq!(post_local(&http, addr, Some(&token), &junk).await.0, 422);
    }
    assert_eq!(post_local(&http, addr, Some(&token), &junk).await.0, 429);
    let other = env.fake.issuer.issue(&env.claims("Bob"));
    assert_eq!(post_local(&http, addr, Some(&other), &junk).await.0, 422);
}

// ---------------------------------------------------------------------------
// Shared replays
// ---------------------------------------------------------------------------

/// One HTTP answer: status, headers and raw text.
async fn request(
    addr: SocketAddr,
    method: &str,
    path: &str,
    token: Option<&str>,
) -> (u16, reqwest::header::HeaderMap, String) {
    let url = format!("http://{addr}{path}");
    let mut req = reqwest::Client::new().request(method.parse().unwrap(), url);
    if let Some(token) = token {
        req = req.bearer_auth(token);
    }
    let res = req.send().await.unwrap();
    let (status, headers) = (res.status().as_u16(), res.headers().clone());
    (status, headers, res.text().await.unwrap())
}

/// The link after a share request, which must work.
async fn share(addr: SocketAddr, method: &str, game: Uuid, token: &str) -> Option<String> {
    let path = format!("/api/replays/{game}/share");
    let (status, headers, text) = request(addr, method, &path, Some(token)).await;
    assert_eq!(status, 200, "{method}: {text}");
    assert_eq!(headers["cache-control"], "private, no-store");
    let body: Value = serde_json::from_str(&text).unwrap();
    body["url"].as_str().map(String::from)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn players_share_a_replay_with_links_of_their_own() {
    let env = Env::new().await;
    let lobby = env.lobby();
    let (alice, alice_token) = env.player("Alice");
    let (_, stranger) = env.player("Mallory");
    let mut claims = env.claims("Guest-Gwendolyn");
    claims.kind = AccountKind::Guest;
    let guest_token = env.fake.issuer.issue(&claims);
    let guest = env.accounts.verify(&guest_token).unwrap();

    let (code, _, _) = lobby
        .create_room("x", 4, challenges(), Some(&alice))
        .unwrap();
    lobby.join_room(&code, "", Some(&guest)).await.unwrap();
    lobby.join_room(&code, "Zebulon", None).await.unwrap();
    let room = lobby.get_room(&code).unwrap();
    let (bot_name, sessions) = {
        let mut g = room.lock().await;
        add_bots(&mut g, &["Counter"]);
        g.start_game(None).unwrap();
        let tokens = g.players.iter().filter_map(|p| p.session_token.as_ref());
        let sessions: Vec<String> = tokens.map(|t| t.as_str().to_string()).collect();
        (g.players[3].name.clone(), sessions)
    };
    assert_eq!(sessions.len(), 3);
    let game = local_ref_of(&room).await;
    let anonymous = casual(&lobby, fair(), None, &["Counter"]).await;
    let anonymous_game = local_ref_of(&anonymous).await;
    let (_state, addr) = spawn_state(lobby).await;

    let missing = request(addr, "GET", "/api/replays/nothing", Some(&alice_token)).await;
    let refused = async |method: &str, game: Uuid, token: Option<&str>| {
        let path = format!("/api/replays/{game}/share");
        let (status, _, text) = request(addr, method, &path, token).await;
        assert_eq!((status, &text), (404, &missing.2), "{method} {token:?}");
    };
    for method in ["GET", "POST", "DELETE"] {
        refused(method, game, Some(&alice_token)).await;
    }
    while step_with(&room, careless_move).await {}
    play_to_end(&anonymous).await;
    for method in ["GET", "POST", "DELETE"] {
        for token in [None, Some("garbage"), Some(stranger.as_str())] {
            refused(method, game, token).await;
        }
        refused(method, anonymous_game, Some(&alice_token)).await;
        refused(method, Uuid::new_v4(), Some(&alice_token)).await;
    }

    assert_eq!(share(addr, "GET", game, &alice_token).await, None);
    let alices = share(addr, "POST", game, &alice_token).await.unwrap();
    assert_eq!(
        share(addr, "POST", game, &alice_token).await.unwrap(),
        alices
    );
    assert_eq!(
        share(addr, "GET", game, &alice_token).await.unwrap(),
        alices
    );
    assert_eq!(share(addr, "GET", game, &guest_token).await, None);
    let guests = share(addr, "POST", game, &guest_token).await.unwrap();
    assert_ne!(guests, alices);
    assert!(!alices.contains(&game.to_string()));

    let everyone = ["Alice", "Guest-Gwendolyn", "Zebulon"];
    for (link, seat, names) in [
        (&alices, 0, ["Alice", "Player 2", "Player 3", &bot_name]),
        (
            &guests,
            1,
            ["Player 1", "Guest-Gwendolyn", "Player 3", &bot_name],
        ),
    ] {
        let (status, headers, text) = request(addr, "GET", &format!("/api{link}"), None).await;
        assert_eq!(status, 200);
        assert_eq!(headers["cache-control"], "no-store");
        assert_eq!(headers["referrer-policy"], "no-referrer");
        assert!(
            headers["x-robots-tag"]
                .to_str()
                .unwrap()
                .contains("noindex")
        );
        let body: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(body["shared_by"], seat);
        assert_eq!(body["history"]["player_names"], json!(names));
        for (i, name) in names.iter().enumerate() {
            assert_eq!(body["seats"][i]["display_name"], *name);
            assert_eq!(body["save"]["seats"][i]["name"], *name);
        }
        assert_eq!(body["history"]["rounds"].as_array().unwrap().len(), 10);

        let mut secrets = vec![code.clone(), game.to_string(), game.simple().to_string()];
        secrets.extend(sessions.clone());
        let bots = env.accounts.client.bots().await.unwrap();
        let ids = bots.iter().map(|b| b.account_id);
        secrets.extend(ids.chain([alice.id, guest.id]).map(|id| id.to_string()));
        let others = everyone.iter().filter(|name| **name != names[seat]);
        secrets.extend(others.map(|name| name.to_string()));
        for secret in secrets {
            assert!(!text.contains(&secret), "{secret} is in the public copy");
        }
    }

    // Each account finds its own links in one list, and nobody else's.
    let shares = async |token: Option<&str>| request(addr, "GET", "/api/shares", token).await;
    for (token, links) in [
        (&alice_token, json!({ game.to_string(): alices })),
        (&guest_token, json!({ game.to_string(): guests })),
        (&stranger, json!({})),
    ] {
        let (status, headers, text) = shares(Some(token.as_str())).await;
        assert_eq!(status, 200);
        assert_eq!(headers["cache-control"], "private, no-store");
        let body: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(body, json!({ "shares": links }));
    }
    for token in [None, Some("garbage")] {
        assert_eq!(shares(token).await.0, 401);
    }

    // Stopping one leaves the other, and the old link never comes back.
    assert_eq!(share(addr, "DELETE", game, &alice_token).await, None);
    assert_eq!(share(addr, "GET", game, &alice_token).await, None);
    assert_eq!(shares(Some(&alice_token)).await.2, r#"{"shares":{}}"#);
    let status = async |link: &str| request(addr, "GET", &format!("/api{link}"), None).await.0;
    assert_eq!((status(&alices).await, status(&guests).await), (404, 200));
    let renewed = share(addr, "POST", game, &alice_token).await.unwrap();
    assert_ne!(renewed, alices);
    assert_eq!((status(&alices).await, status(&renewed).await), (404, 200));
    let (dead, headers, text) = request(addr, "GET", &format!("/api{alices}"), None).await;
    let unknown = format!("/api/shared/{}", "0".repeat(40));
    let unknown = request(addr, "GET", &unknown, None).await;
    assert_eq!((dead, text), (unknown.0, unknown.2));
    assert_eq!(headers["cache-control"], "no-store");
    assert_eq!(status(&format!("/shared/{game}")).await, 404);

    // Accounts being away changes nothing. Alice deleting her account does.
    env.accounts.client.verifier().require_snapshot().unwrap();
    assert_eq!((status(&renewed).await, status(&guests).await), (200, 200));
    let apply = |seq, event| {
        let envelope = EventEnvelope { seq, event };
        env.accounts.client.apply_event(envelope, unix_now())
    };
    let snapshot = AccountsEvent::Snapshot {
        revoked_sids: vec![],
        suspended_accounts: vec![],
        keys: env.fake.issuer.jwks(),
    };
    apply(0, snapshot).await.unwrap();
    let deleted = AccountsEvent::Suspended {
        account_id: alice.id,
    };
    apply(0, deleted).await.unwrap();
    assert_eq!((status(&renewed).await, status(&guests).await), (404, 200));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_unreadable_replay_is_not_shared_but_its_link_can_be_stopped() {
    let env = Env::new().await;
    let lobby = env.lobby();
    let (alice, token) = env.player("Alice");
    let room = casual(&lobby, fair(), Some(&alice), &["Counter"]).await;
    let game = local_ref_of(&room).await;
    play_to_end(&room).await;
    let (_state, addr) = spawn_state(lobby).await;
    let link = share(addr, "POST", game, &token).await.unwrap();

    let db = rusqlite::Connection::open(env.dir.path().join("game.db")).unwrap();
    db.execute("UPDATE game_replays SET bundle = CAST('{}' AS BLOB)", [])
        .unwrap();
    let (status, _, text) = request(addr, "GET", &format!("/api{link}"), None).await;
    assert_eq!(status, 422);
    assert!(text.contains("another version"));
    assert_eq!(share(addr, "GET", game, &token).await, Some(link));
    assert_eq!(share(addr, "DELETE", game, &token).await, None);
    let path = format!("/api/replays/{game}/share");
    for method in ["GET", "POST"] {
        assert_eq!(request(addr, method, &path, Some(&token)).await.0, 404);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn shared_replays_are_rate_limited() {
    let env = Env::new().await;
    let (_state, addr) = spawn_state(env.lobby()).await;
    let http = reqwest::Client::new();
    let url = format!("http://{addr}/api/shared/{}", "0".repeat(40));
    let from = async |ip: &str| {
        let req = http.get(&url).header("x-forwarded-for", ip);
        req.send().await.unwrap().status().as_u16()
    };
    for _ in 0..rage_server::limits::MAX_SHARED_VIEWS {
        assert_eq!(from("8.8.8.8").await, 404);
    }
    assert_eq!(from("8.8.8.8").await, 429);
    assert_eq!(from("9.9.9.9").await, 404);
}

/// The history has games played on a device too. People name the bots there as they like.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_shared_game_from_a_device_keeps_only_names_that_come_with_the_game() {
    let env = Env::new().await;
    let (_state, addr) = spawn_state(env.lobby()).await;
    for (player, typed, shown) in [
        ("Alice", ["Mia", "Monk"], ["Mia", "Monk"]),
        ("Alice", ["Grandma Jo", "Leo"], ["Computer 2", "Leo"]),
        (
            "Computer 2",
            ["Grandma Jo", "mia@example.com"],
            ["Computer 2 (1)", "Computer 3"],
        ),
        (
            "Alice",
            ["Computer 3", "Mia Jones"],
            ["Computer 2", "Computer 3"],
        ),
    ] {
        let (account, token) = env.player(player);
        let (_, stranger) = env.player("Mallory");
        let id = Uuid::new_v4();
        let mut body = local_game_body(id, 42);
        body["engine_build"] = json!("build-of-Zebulon");
        body["record"]["seats"][0]["name"] = json!("Typed-Tina");
        for (i, name) in typed.iter().enumerate() {
            body["record"]["seats"][i + 1]["name"] = json!(name);
        }
        let (status, res) = post_local(&reqwest::Client::new(), addr, Some(&token), &body).await;
        assert_eq!(status, 200, "{res}");
        let game: Uuid = text(&res, "local_ref").parse().unwrap();
        let path = format!("/api/replays/{game}/share");
        for token in [None, Some(stranger.as_str())] {
            assert_eq!(request(addr, "POST", &path, token).await.0, 404);
        }
        assert_eq!(share(addr, "GET", game, &token).await, None);
        let link = share(addr, "POST", game, &token).await.unwrap();
        let listed = request(addr, "GET", "/api/shares", Some(&token)).await.2;
        assert!(listed.contains(&link));

        let (status, _, public) = request(addr, "GET", &format!("/api{link}"), None).await;
        assert_eq!(status, 200);
        let copy: Value = serde_json::from_str(&public).unwrap();
        let names = [player, shown[0], shown[1]];
        assert_eq!(copy["history"]["player_names"], json!(names));
        for (i, name) in names.iter().enumerate() {
            assert_eq!(copy["seats"][i]["display_name"], *name);
            assert_eq!(copy["save"]["seats"][i]["name"], *name);
        }
        let mut secrets = vec![game.to_string(), id.to_string(), account.id.to_string()];
        let words = [
            "LOCAL",
            "Zebulon",
            "Typed-Tina",
            "Grandma",
            "example.com",
            "Jones",
        ];
        secrets.extend(words.map(String::from));
        for secret in secrets {
            assert!(!public.contains(&secret), "{secret} is in the public copy");
        }
        assert_eq!(share(addr, "DELETE", game, &token).await, None);
        assert_eq!(
            request(addr, "GET", &format!("/api{link}"), None).await.0,
            404
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn without_accounts_nothing_is_shared() {
    let dir = tempfile::tempdir().unwrap();
    let (_state, addr) = spawn_state(persistent_lobby(dir.path())).await;
    let link = format!("/api/shared/{}", "0".repeat(40));
    let game = format!("/api/replays/{}/share", Uuid::new_v4());
    for path in ["/api/shares", &link, &game] {
        assert_eq!(request(addr, "GET", path, None).await.0, 404, "{path}");
    }
}
