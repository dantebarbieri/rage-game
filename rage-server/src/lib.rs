//! `rage-server`: axum and WebSocket multiplayer host for Rage.
//!
//! The binary in `main.rs` is a thin bootstrap; everything testable lives
//! here so integration tests can import and spin up a server in-process.

#[cfg(all(feature = "fixed-deal", not(debug_assertions)))]
compile_error!("`fixed-deal` makes every deal predictable. It is only for the browser tests.");

pub mod accounts;
pub mod admin;
pub mod blocking;
pub mod bot_names;
pub mod bundle;
pub mod calibration;
pub mod compat;
pub mod history;
pub mod limits;
pub mod lobby;
pub mod local_history;
pub mod messages;
pub mod queue;
pub mod resume;
pub mod room;
pub mod session;
pub mod store;
pub mod strategies;
pub mod ws;

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

use axum::Router;
use axum::extract::{ConnectInfo, DefaultBodyLimit, Path, State, WebSocketUpgrade};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::response::{Json, Response};
use axum::routing::{get, post};
use game_accounts::auth::AuthError;
use tower_http::compression::CompressionLayer;
use tower_http::cors::CorsLayer;

use limits::Limiter;
use lobby::{Lobby, NO_ROOM};
use messages::{
    AccountsMeta, CreateRoomRequest, JoinRoomRequest, MetaResponse, MyRoom, PartyRequest,
    PartyResponse, PlayerSlotType, RoomInfoResponse, SeatResponse,
};
use rage_core::game::ENGINE_REV;

pub struct AppStateInner {
    pub lobby: Lobby,
    /// Flipped to `true` on SIGTERM/Ctrl-C; open sockets close with 1012.
    pub shutdown: tokio::sync::watch::Sender<bool>,
    /// `POST /api/history/local` per-account limiter.
    pub local_history_limit: Limiter<uuid::Uuid>,
    /// Rooms created, and joins tried, per client address.
    pub create_limit: Limiter<IpAddr>,
    pub join_limit: Limiter<IpAddr>,
    /// Messages one socket may send per [`limits::MESSAGE_WINDOW`].
    pub message_limit: usize,
}

impl AppStateInner {
    pub fn new(lobby: Lobby) -> Self {
        Self {
            lobby,
            create_limit: Limiter::new(limits::MAX_CREATES, limits::IP_WINDOW),
            join_limit: Limiter::new(limits::MAX_JOINS, limits::IP_WINDOW),
            message_limit: limits::MAX_MESSAGES,
            shutdown: tokio::sync::watch::channel(false).0,
            local_history_limit: Limiter::new(
                local_history::RATE_LIMIT,
                local_history::RATE_WINDOW,
            ),
        }
    }
}

pub type AppState = Arc<AppStateInner>;

pub fn build_app(state: AppState, cors_origin: Option<HeaderValue>) -> Router {
    let api_routes: Router<AppState> = Router::new()
        .route("/rooms", post(create_room))
        .route("/rooms/{code}", get(room_info))
        .route("/rooms/{code}/join", post(join_room))
        .route("/rooms/{code}/spectate", post(spectate_room))
        .route("/rooms/{code}/ws", get(ws_upgrade))
        .route("/party/{party_id}", get(party_info).post(join_party))
        .route("/replays/{local_ref}", get(replay_bundle))
        .route(
            "/history/local",
            post(submit_local_game).layer(DefaultBodyLimit::max(local_history::MAX_BODY_BYTES)),
        )
        .route("/me/rooms", get(my_rooms))
        .route("/meta", get(meta));

    let mut app = Router::new()
        .nest("/api", api_routes)
        .layer(DefaultBodyLimit::max(limits::MAX_BODY))
        .layer(CompressionLayer::new());

    if let Some(origin) = cors_origin {
        let cors = CorsLayer::new()
            .allow_origin(origin)
            .allow_methods([Method::GET, Method::POST])
            .allow_headers([header::CONTENT_TYPE, header::AUTHORIZATION]);
        app = app.layer(cors);
    }

    app.with_state(state)
}

/// The answer while tokens cannot be checked because accounts is out of reach.
/// That says nothing about the player, so they should simply try again.
pub const ACCOUNTS_UNREACHABLE: &str = "accounts_unreachable";

/// Whether a token was refused only because this server has to hear from
/// accounts first.
pub fn try_again(e: &AuthError) -> bool {
    matches!(e, AuthError::NeedsSnapshot | AuthError::UnknownKey)
}

/// The signed-in player from `Authorization: Bearer`, or `None` for someone who
/// plays by name and sends no such header. Anything else in it is a 401, so that
/// nobody loses their account without noticing. Always `None` without accounts.
fn request_player(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<Option<game_accounts::auth::Player>, (StatusCode, String)> {
    let Some(accounts) = &state.lobby.accounts else {
        return Ok(None);
    };
    let Some(header) = headers.get(header::AUTHORIZATION) else {
        return Ok(None);
    };
    accounts::bearer(header.to_str().ok())
        .ok_or(AuthError::InvalidToken)
        .and_then(|token| accounts.verify(token))
        .map(Some)
        .map_err(|e| match e {
            e if try_again(&e) => (
                StatusCode::SERVICE_UNAVAILABLE,
                ACCOUNTS_UNREACHABLE.to_string(),
            ),
            e => (StatusCode::UNAUTHORIZED, e.to_string()),
        })
}

type Refusal = (StatusCode, String);

fn too_many() -> Refusal {
    (
        StatusCode::TOO_MANY_REQUESTS,
        "Too many tries. Please wait a few minutes.".to_string(),
    )
}

fn refusal(e: String) -> Refusal {
    let status = match e.as_str() {
        lobby::UPDATING => StatusCode::SERVICE_UNAVAILABLE,
        NO_ROOM => StatusCode::NOT_FOUND,
        _ => StatusCode::BAD_REQUEST,
    };
    (status, e)
}

/// Room codes are shown in capitals but may be typed any way.
fn room_code(code: String) -> String {
    code.trim().to_ascii_uppercase()
}

async fn create_room(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(req): Json<CreateRoomRequest>,
) -> Result<Json<SeatResponse>, Refusal> {
    if !state.create_limit.allow(limits::client_ip(&headers, peer)) {
        return Err(too_many());
    }
    let player = request_player(&state, &headers)?;
    let (room_code, token, seat) = state
        .lobby
        .create_room(
            &req.player_name,
            req.num_players,
            req.rules,
            player.as_ref(),
        )
        .map_err(refusal)?;
    Ok(Json(SeatResponse {
        room_code,
        session_token: token.as_str().to_string(),
        player_index: Some(seat),
    }))
}

async fn room_info(
    State(state): State<AppState>,
    Path(code): Path<String>,
) -> Result<Json<RoomInfoResponse>, Refusal> {
    let room = state
        .lobby
        .get_room(&room_code(code))
        .ok_or_else(|| refusal(NO_ROOM.to_string()))?;
    Ok(Json(describe(&*room.lock().await)))
}

fn describe(room: &room::Room) -> RoomInfoResponse {
    let players_joined = room
        .players
        .iter()
        .filter(|p| p.slot_type != PlayerSlotType::Empty)
        .count();
    RoomInfoResponse {
        room_code: room.code.clone(),
        num_players: room.num_players(),
        rules: room.rules,
        players_joined,
        joinable: room.phase == room::RoomPhase::Lobby
            && room.queue.is_none()
            && room.free_slot().is_some(),
        phase: room.phase_label().to_string(),
    }
}

async fn join_room(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Path(code): Path<String>,
    headers: HeaderMap,
    Json(req): Json<JoinRoomRequest>,
) -> Result<Json<SeatResponse>, Refusal> {
    if !state.join_limit.allow(limits::client_ip(&headers, peer)) {
        return Err(too_many());
    }
    let player = request_player(&state, &headers)?;
    let room_code = room_code(code);
    let (token, seat) = state
        .lobby
        .join_room(&room_code, &req.player_name, player.as_ref())
        .await
        .map_err(refusal)?;
    Ok(Json(SeatResponse {
        room_code,
        session_token: token.as_str().to_string(),
        player_index: Some(seat),
    }))
}

fn party_id(id: &str) -> Result<uuid::Uuid, Refusal> {
    id.parse()
        .map_err(|_| refusal("This party link is not complete".to_string()))
}

/// The party's table, so that someone who cannot get a seat can watch.
async fn party_info(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<RoomInfoResponse>, Refusal> {
    let room = state
        .lobby
        .party_room(party_id(&id)?)
        .and_then(|code| state.lobby.get_room(&code))
        .ok_or_else(|| refusal(NO_ROOM.to_string()))?;
    Ok(Json(describe(&*room.lock().await)))
}

async fn join_party(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Json(req): Json<PartyRequest>,
) -> Result<Json<PartyResponse>, Refusal> {
    let party = party_id(&id)?;
    let limit = match state.lobby.party_room(party) {
        Some(_) => &state.join_limit,
        None => &state.create_limit,
    };
    if !limit.allow(limits::client_ip(&headers, peer)) {
        return Err(too_many());
    }
    let player = request_player(&state, &headers)?;
    let (room_code, token, player_index, created) = state
        .lobby
        .join_party(
            party,
            &req.player_name,
            req.session_token.as_deref(),
            player.as_ref(),
        )
        .await
        .map_err(refusal)?;
    Ok(Json(PartyResponse {
        seat: SeatResponse {
            room_code,
            session_token: token.as_str().to_string(),
            player_index,
        },
        created,
    }))
}

async fn spectate_room(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Path(code): Path<String>,
    headers: HeaderMap,
    Json(req): Json<JoinRoomRequest>,
) -> Result<Json<SeatResponse>, Refusal> {
    if !state.join_limit.allow(limits::client_ip(&headers, peer)) {
        return Err(too_many());
    }
    let player = request_player(&state, &headers)?;
    let room_code = room_code(code);
    let token = state
        .lobby
        .spectate_room(&room_code, &req.player_name, player.as_ref())
        .await
        .map_err(refusal)?;
    Ok(Json(SeatResponse {
        room_code,
        session_token: token.as_str().to_string(),
        player_index: None,
    }))
}

/// The room is checked after the upgrade, with the session: a browser cannot
/// see why an upgrade was refused, but it can read a close code.
async fn ws_upgrade(
    State(state): State<AppState>,
    Path(code): Path<String>,
    ws: WebSocketUpgrade,
) -> Response {
    ws.max_message_size(limits::MAX_WS_MESSAGE)
        .max_frame_size(limits::MAX_WS_MESSAGE)
        .on_upgrade(move |socket| ws::handle_ws(socket, state, room_code(code)))
}

/// Host promotion, freed seats and the reaper, for as long as the server runs.
pub fn spawn_maintenance(state: AppState) {
    use std::time::Duration;
    tokio::spawn(async move {
        let mut second = tokio::time::interval(Duration::from_secs(1));
        let mut minute = tokio::time::interval(Duration::from_secs(60));
        loop {
            tokio::select! {
                _ = second.tick() => state.lobby.housekeeping().await,
                _ = minute.tick() => state
                    .lobby
                    .cleanup_stale_rooms(Duration::from_secs(300), Duration::from_secs(600)),
            }
        }
    });
}

/// Replay bundle for a finished game. 404 while the game is still
/// live or if the ref is unknown. When any human seat had an account, the
/// request must carry `Authorization: Bearer <game token>` for one of those
/// accounts; anyone else gets the same 404, so the replay's existence is
/// not revealed. All-anonymous games stay open (the ref is the capability).
/// While tokens cannot be checked, 503 takes the place of every 404.
async fn replay_bundle(
    State(state): State<AppState>,
    Path(local_ref): Path<String>,
    headers: HeaderMap,
) -> Result<Response, (StatusCode, String)> {
    let player = request_player(&state, &headers);
    let not_found = || match &player {
        Err(e) if e.0 == StatusCode::SERVICE_UNAVAILABLE => e.clone(),
        _ => (StatusCode::NOT_FOUND, "Replay not found".to_string()),
    };
    let store = state.lobby.store.clone();
    let lookup_ref = local_ref.clone();
    let (bundle, seats) = tokio::task::spawn_blocking(move || {
        let Some(bundle) = store.replay_bundle(&lookup_ref)? else {
            return Ok::<_, rusqlite::Error>((None, None));
        };
        Ok((Some(bundle), store.game_seats(&lookup_ref)?))
    })
    .await
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
    .map_err(|e| {
        tracing::error!(%local_ref, "replay seat lookup failed: {e}");
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            "Replay lookup failed".to_string(),
        )
    })?;
    let bundle = bundle.ok_or_else(not_found)?;
    // Fail closed: without the seat record we can't tell who may view it.
    let Some((seats, config)) = seats else {
        tracing::warn!(%local_ref, "replay bundle without a game record; refusing");
        return Err(not_found());
    };
    let viewers = history::replay_viewers(&seats, &config);
    if !viewers.is_empty() {
        let known = player.as_ref().ok().and_then(Option::as_ref);
        if !known.is_some_and(|p| viewers.contains(&p.id)) {
            return Err(not_found());
        }
    }
    Ok(Response::builder()
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::CACHE_CONTROL, "private, no-store")
        .header(header::VARY, "Authorization")
        .body(axum::body::Body::from(bundle))
        .expect("static response parts"))
}

async fn meta(State(state): State<AppState>) -> Json<MetaResponse> {
    Json(MetaResponse {
        engine_rev: ENGINE_REV,
        accounts: state.lobby.accounts.as_ref().map(|a| AccountsMeta {
            public_url: a.public_url.clone(),
            rated_pool: accounts::RATED_POOL.to_string(),
            casual_pool: accounts::CASUAL_POOL.to_string(),
            variant: accounts::VARIANT.to_string(),
            rules_version: ENGINE_REV.to_string(),
        }),
    })
}

/// Rooms where the signed-in account holds a seat, so a player can get back
/// into their game from any device. 404 without accounts.
async fn my_rooms(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Vec<MyRoom>>, (StatusCode, String)> {
    if state.lobby.accounts.is_none() {
        return Err((
            StatusCode::NOT_FOUND,
            "Accounts are not enabled".to_string(),
        ));
    }
    let player = request_player(&state, &headers)?
        .ok_or((StatusCode::UNAUTHORIZED, "Sign in required".to_string()))?;
    let rooms: Vec<_> = state
        .lobby
        .rooms
        .iter()
        .map(|e| e.value().clone())
        .collect();
    let mut out = Vec::new();
    for room in rooms {
        let room = room.lock().await;
        for (i, p) in room.players.iter().enumerate() {
            if p.account.is_some_and(|a| a.id == player.id)
                && let Some(token) = &p.session_token
            {
                out.push(MyRoom {
                    room_code: room.code.clone(),
                    phase: room.phase_label().to_string(),
                    rules: room.rules,
                    player_index: i,
                    session_token: token.as_str().to_string(),
                });
            }
        }
    }
    Ok(Json(out))
}

/// `POST /api/history/local`: verify, store and report a finished
/// browser-played game (see `local_history`).
async fn submit_local_game(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    use local_history::{Rejection, StoreOutcome};
    use serde_json::json;
    let err = |code: StatusCode, e: &str| (code, Json(json!({ "error": e })));
    let Some(accounts) = state.lobby.accounts.clone() else {
        return Err(err(StatusCode::NOT_FOUND, "accounts_disabled"));
    };
    let token = accounts::bearer(
        headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok()),
    )
    .ok_or_else(|| err(StatusCode::UNAUTHORIZED, "unauthorized"))?;
    let player = accounts.verify(token).map_err(|e| match e {
        e if try_again(&e) => err(StatusCode::SERVICE_UNAVAILABLE, ACCOUNTS_UNREACHABLE),
        _ => err(StatusCode::UNAUTHORIZED, "unauthorized"),
    })?;
    if player.guest {
        return Ok(Json(json!({ "status": "ignored" })));
    }
    let received = game_accounts::client::unix_now();
    if !state.local_history_limit.allow(player.id) {
        return Err(err(StatusCode::TOO_MANY_REQUESTS, "rate_limited"));
    }
    let invalid = || err(StatusCode::UNPROCESSABLE_ENTITY, "invalid_record");
    let sub: local_history::LocalSubmission =
        serde_json::from_slice(&body).map_err(|_| invalid())?;
    let local_ref = local_history::local_ref(player.id, sub.client_game_id);
    let sha = local_history::body_sha256(&body);
    let store = state.lobby.store.clone();
    let ok = |status: &str| {
        Json(json!({
            "status": status,
            "local_ref": local_ref,
            "replay_url": format!("/replay/{local_ref}"),
        }))
    };
    let conflict = || err(StatusCode::CONFLICT, "conflict");
    let internal = |e: String| {
        tracing::error!(%local_ref, "local game submission failed: {e}");
        err(StatusCode::INTERNAL_SERVER_ERROR, "internal")
    };
    let outcome = tokio::task::spawn_blocking(move || {
        match store.local_submission(&local_ref.to_string()) {
            Ok(Some(h)) if h == sha => return Ok(Ok(StoreOutcome::Duplicate)),
            Ok(Some(_)) => return Ok(Ok(StoreOutcome::Conflict)),
            Ok(None) => {}
            Err(e) => return Err(e.to_string()),
        }
        let verified =
            match local_history::verify(&sub, &player, Some(&accounts), local_ref, received) {
                Ok(v) => v,
                Err(r) => return Ok(Err(r)),
            };
        local_history::store(&store, &verified, player.id, &sha)
            .map(Ok)
            .map_err(|e| {
                if store::is_paused_error(&e) {
                    "paused".to_string()
                } else {
                    e.to_string()
                }
            })
    })
    .await
    .map_err(|e| internal(e.to_string()))?;
    match outcome {
        Ok(Ok(StoreOutcome::Stored)) => Ok(ok("stored")),
        Ok(Ok(StoreOutcome::Duplicate)) => Ok(ok("duplicate")),
        Ok(Ok(StoreOutcome::Conflict)) => Err(conflict()),
        Ok(Err(Rejection::UnsupportedRules)) => {
            Err(err(StatusCode::UNPROCESSABLE_ENTITY, "unsupported_rules"))
        }
        Ok(Err(Rejection::InvalidRecord(why))) => {
            tracing::info!(%local_ref, "rejected local game: {why}");
            Err(invalid())
        }
        Err(e) if e == "paused" => Err(err(StatusCode::SERVICE_UNAVAILABLE, "updating")),
        Err(e) => Err(internal(e)),
    }
}
