//! Party links: one address that leads a group to one table.

mod common;

use std::net::SocketAddr;
use std::time::{Duration, Instant};

use common::*;
use futures::future::join_all;
use rage_server::limits;
use rage_server::lobby::Lobby;
use rage_server::resume;
use rage_server::room::Role;
use rage_server::store::LedgerMode;
use serde_json::{Value, json};
use uuid::Uuid;

async fn open(addr: SocketAddr, party: Uuid, name: &str) -> (u16, Value) {
    post(
        addr,
        &format!("/party/{party}"),
        json!({ "player_name": name }),
    )
    .await
}

async fn info(addr: SocketAddr, party: Uuid) -> (u16, Value) {
    let res = reqwest::get(format!("http://{addr}/api/party/{party}"))
        .await
        .unwrap();
    let status = res.status().as_u16();
    (status, res.json().await.unwrap_or_default())
}

#[tokio::test]
async fn the_first_person_opens_a_table_and_the_rest_join_it() {
    let state = new_state(instant(Lobby::new(10)));
    let addr = serve(state.clone()).await;
    let party = Uuid::new_v4();
    assert_eq!(info(addr, party).await.0, 404);

    let (status, mom) = open(addr, party, "Mom").await;
    assert_eq!(status, 200, "{mom}");
    assert_eq!(
        (&mom["created"], &mom["player_index"]),
        (&json!(true), &json!(0))
    );
    let code = text(&mom, "room_code");
    for (i, name) in ["Dad", "Ann", "Ben", "Cy", "Di", "Eve", "Flo"]
        .iter()
        .enumerate()
    {
        let (status, next) = open(addr, party, name).await;
        assert_eq!(status, 200, "{next}");
        assert_eq!(text(&next, "room_code"), code);
        assert_eq!(
            (&next["created"], &next["player_index"]),
            (&json!(false), &json!(i + 1))
        );
    }
    let (status, refused) = open(addr, party, "Late").await;
    assert_eq!((status, refused), (400, json!("That table is full")));
    let (_, table) = info(addr, party).await;
    assert_eq!(
        (&table["room_code"], &table["joinable"]),
        (&json!(code), &json!(false))
    );

    let other = open(addr, Uuid::new_v4(), "Zoe").await.1;
    assert_ne!(text(&other, "room_code"), code);
}

#[tokio::test]
async fn two_people_can_play_and_later_ones_are_told_it_started() {
    let state = new_state(instant(Lobby::new(10)));
    let addr = serve(state.clone()).await;
    let party = Uuid::new_v4();
    let (_, mom) = open(addr, party, "Mom").await;
    open(addr, party, "Dad").await;
    let code = text(&mom, "room_code");
    let mut host = Client::connect(addr, &code, &text(&mom, "session_token")).await;
    host.send(json!({ "type": "SetNumPlayers", "num_players": 2 }))
        .await;
    host.send(json!({ "type": "StartGame" })).await;
    host.wait_for("GameState").await;
    let room = state.lobby.get_room(&code).unwrap();
    assert_ne!(room.lock().await.ledger, Some(LedgerMode::Rated));

    let (status, refused) = open(addr, party, "Late").await;
    assert_eq!(
        (status, refused),
        (400, json!("That game has already started"))
    );
    assert_eq!(info(addr, party).await.1["room_code"], json!(code));
}

#[tokio::test(flavor = "multi_thread")]
async fn people_who_arrive_together_get_one_table() {
    let state = new_state(Lobby::new(100));
    let addr = serve(state.clone()).await;
    for _ in 0..10 {
        state.lobby.rooms.clear();
        let party = Uuid::new_v4();
        let all = join_all((0..8).map(|_| open(addr, party, "Me"))).await;
        let created = all.iter().filter(|(_, v)| v["created"] == true).count();
        assert_eq!(created, 1, "{all:?}");
        assert_eq!(state.lobby.rooms.len(), 1);
        let mut seats: Vec<_> = all
            .iter()
            .map(|(_, v)| v["player_index"].as_u64().unwrap())
            .collect();
        seats.sort_unstable();
        assert_eq!(seats, [0, 1, 2, 3, 4, 5, 6, 7]);
    }
}

#[tokio::test]
async fn a_browser_gets_its_own_place_back() {
    let state = new_state(instant(Lobby::new(10)));
    let addr = serve(state.clone()).await;
    let party = Uuid::new_v4();
    let path = format!("/party/{party}");
    open(addr, party, "Mom").await;
    let (_, dad) = open(addr, party, "Dad").await;
    let (code, session) = (text(&dad, "room_code"), text(&dad, "session_token"));
    let again = json!({ "player_name": "Dad", "session_token": session });
    let (_, back) = post(addr, &path, again.clone()).await;
    assert_eq!(back, dad);

    // Even while only watching.
    let room = state.lobby.get_room(&code).unwrap();
    room.lock().await.become_spectator(1).unwrap();
    let (_, back) = post(addr, &path, again.clone()).await;
    assert_eq!(back["session_token"], json!(session));
    assert_eq!(back.get("player_index"), None);

    // A place that was given up in the lobby is replaced by a new one.
    room.lock().await.take_slot(Role::Spectator(0), 1).unwrap();
    let token = room.lock().await.kick_player(1).unwrap().unwrap();
    state.lobby.sessions.remove(token.as_str());
    let (_, back) = post(addr, &path, again).await;
    assert_eq!(back["player_index"], 1);
    assert_ne!(back["session_token"], json!(session));
}

#[tokio::test]
async fn someone_away_keeps_their_seat_for_ten_minutes_unless_the_host_removes_it() {
    let lobby = instant(Lobby::new(10));
    let party = Uuid::new_v4();
    let (code, ..) = lobby.join_party(party, "Mom", None, None).await.unwrap();
    let (_, dad, ..) = lobby.join_party(party, "Dad", None, None).await.unwrap();
    let room = lobby.get_room(&code).unwrap();
    room.lock().await.connect(Role::Seat(0));
    let away = |secs| Some(Instant::now() - Duration::from_secs(secs));

    room.lock().await.players[1].disconnected_at = away(590);
    lobby.housekeeping().await;
    let session = Some(dad.as_str());
    let back = lobby.join_party(party, "Dad", session, None).await.unwrap();
    assert!(back.1 == dad && back.2 == Some(1));

    room.lock().await.players[1].disconnected_at = away(601);
    lobby.housekeeping().await;
    assert_eq!(lobby.party_room(party), Some(code));
    let back = lobby.join_party(party, "Dad", session, None).await.unwrap();
    assert!(back.1 != dad && back.2 == Some(1));

    // The game need not wait for him.
    let mut g = room.lock().await;
    g.kick_player(1).unwrap();
    g.configure_slot(1, "Bot:Counter").unwrap();
    g.set_num_players(2).unwrap();
    g.start_game(None).unwrap();
}

#[tokio::test]
async fn a_link_outlives_its_table() {
    let state = new_state(Lobby::new(10));
    let addr = serve(state.clone()).await;
    let party = Uuid::new_v4();
    let (_, first) = open(addr, party, "Mom").await;
    state
        .lobby
        .cleanup_stale_rooms(Duration::ZERO, Duration::ZERO);
    assert!(state.lobby.rooms.is_empty() && state.lobby.parties.is_empty());
    let (_, next) = open(addr, party, "Dad").await;
    assert_eq!(next["created"], true);
    assert_ne!(next["room_code"], first["room_code"]);
}

#[tokio::test]
async fn a_link_still_leads_to_its_game_after_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let party = Uuid::new_v4();
    let code = {
        let lobby = persistent_lobby(dir.path());
        let (code, ..) = lobby.join_party(party, "Mom", None, None).await.unwrap();
        lobby.join_party(party, "Dad", None, None).await.unwrap();
        let room = lobby.get_room(&code).unwrap();
        let mut g = room.lock().await;
        g.set_num_players(2).unwrap();
        g.start_game(None).unwrap();
        drop(g);
        steps(&room, 5).await;
        code
    };
    let lobby = persistent_lobby(dir.path());
    assert_eq!(resume::restore_rooms(&lobby).len(), 1);
    assert_eq!(lobby.party_room(party), Some(code));
    let late = lobby.join_party(party, "Late", None, None).await;
    assert_eq!(late.unwrap_err(), "That game has already started");
}

#[tokio::test]
async fn bad_links_and_floods_are_refused_and_a_drain_only_stops_new_tables() {
    let state = new_state(Lobby::new(1000));
    let addr = serve(state.clone()).await;
    for id in ["42", "ABCDEF", "00000000-0000-4000-8000-00000000000g"] {
        let (status, _) = post(addr, &format!("/party/{id}"), json!({})).await;
        assert_eq!(status, 400, "{id}");
    }
    assert!(state.lobby.rooms.is_empty());

    let party = Uuid::new_v4();
    open(addr, party, "Mom").await;
    state.lobby.set_draining(true);
    assert_eq!(open(addr, party, "Dad").await.0, 200);
    assert_eq!(
        open(addr, Uuid::new_v4(), "Zoe").await,
        (503, json!("updating"))
    );
    state.lobby.set_draining(false);

    let mut last = 0;
    for _ in 0..limits::MAX_CREATES {
        last = open(addr, Uuid::new_v4(), "Zoe").await.0;
    }
    assert_eq!(last, 429);
    assert_eq!(open(addr, party, "Ann").await.0, 200);
}
