//! Optional integration with the shared accounts service.
//!
//! Enabled only when `ACCOUNTS_INTERNAL_URL` is set; otherwise the server
//! behaves for anonymous players only (no ledger, no sign-in).

use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Duration;

use game_accounts::auth::{AuthError, Player};
use game_accounts::client::AccountsClient;
use game_accounts::protocol::{
    MatchResult, MatchSource, OpenMatch, Placement, Seat, Terminal, TimeControl,
};
use rage_core::game::ENGINE_REV;
use rage_core::rules::RuleOptions;
use uuid::Uuid;

use crate::store::LedgerMode;

pub const GAME_ID: &str = "rage";

pub const RATED_POOL: &str = "rage:ffa";
pub const CASUAL_POOL: &str = "rage:casual";
/// The settings of rated games and of matchmaking.
pub const VARIANT: &str = "standard";

pub fn pool(mode: LedgerMode) -> &'static str {
    match mode {
        LedgerMode::Rated => RATED_POOL,
        LedgerMode::Casual => CASUAL_POOL,
    }
}

/// What accounts calls the settings of a table. The details are in its config.
pub fn variant(rules: &RuleOptions) -> &'static str {
    if rules.may_be_rated() {
        VARIANT
    } else {
        "custom"
    }
}

/// Disconnect grace while it's the player's turn before a rated forfeit.
pub const FORFEIT_GRACE: Duration = Duration::from_secs(120);
/// Strategy that takes over a forfeited or empty seat. It never risks points on
/// a lie or a challenge.
pub const TAKEOVER_STRATEGY: &str = "Steady";

pub struct Accounts {
    pub client: AccountsClient,
    /// Browser-facing accounts origin, surfaced via `/api/meta`.
    pub public_url: String,
    /// strategy name → bot account id.
    bots: RwLock<HashMap<String, Uuid>>,
    /// Test hook: 0 = follow health, 1 = force off, 2 = force on.
    penalties_override: AtomicU8,
}

impl Accounts {
    pub fn new(client: AccountsClient, public_url: impl Into<String>) -> Self {
        Self {
            client,
            public_url: public_url.into().trim_end_matches('/').to_string(),
            bots: RwLock::new(HashMap::new()),
            penalties_override: AtomicU8::new(0),
        }
    }

    /// Connect from the environment, or `Ok(None)` when
    /// `ACCOUNTS_INTERNAL_URL` is unset.
    pub async fn from_env() -> Result<Option<Arc<Self>>, String> {
        match std::env::var("ACCOUNTS_INTERNAL_URL") {
            Ok(url) if !url.trim().is_empty() => {}
            _ => return Ok(None),
        }
        if std::env::var("STATE_DIR").is_ok_and(|d| d.trim().is_empty())
            || std::env::var("STATE_DIR").is_err()
        {
            return Err("ACCOUNTS_INTERNAL_URL requires STATE_DIR".to_string());
        }
        let public_url = std::env::var("ACCOUNTS_PUBLIC_URL")
            .map_err(|_| "ACCOUNTS_PUBLIC_URL must be set".to_string())?;
        let client = AccountsClient::from_env()
            .await
            .map_err(|e| e.to_string())?;
        let accounts = Arc::new(Self::new(client, public_url));
        accounts.reload_bots().await;
        Ok(Some(accounts))
    }

    /// Reload the bot-account map from the client's cache (which the
    /// client's background task refreshes).
    pub async fn reload_bots(&self) {
        match self.client.bots().await {
            Ok(bots) => {
                let map = bots
                    .into_iter()
                    .map(|b| (b.strategy, b.account_id))
                    .collect();
                *self.bots.write().unwrap_or_else(|p| p.into_inner()) = map;
            }
            Err(e) => tracing::warn!("could not load bot accounts: {e}"),
        }
    }

    pub fn bot_account(&self, strategy: &str) -> Option<Uuid> {
        self.bots
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .get(strategy)
            .copied()
    }

    /// Strategy played by a bot account (reverse of [`Self::bot_account`]).
    pub fn bot_strategy(&self, account_id: Uuid) -> Option<String> {
        self.bots
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .iter()
            .find(|(_, id)| **id == account_id)
            .map(|(s, _)| s.clone())
    }

    pub fn verify(&self, token: &str) -> Result<Player, AuthError> {
        self.client.verify(token)
    }

    /// Penalties (forfeits) only while the accounts service is healthy,
    /// so its outage never costs a player.
    pub fn penalties_allowed(&self) -> bool {
        match self.penalties_override.load(Ordering::Relaxed) {
            1 => false,
            2 => true,
            _ => self.client.penalties_allowed(),
        }
    }

    /// Test hook: pin [`Self::penalties_allowed`] (`None` follows health).
    #[doc(hidden)]
    pub fn override_penalties_allowed(&self, allowed: Option<bool>) {
        let v = match allowed {
            None => 0,
            Some(false) => 1,
            Some(true) => 2,
        };
        self.penalties_override.store(v, Ordering::Relaxed);
    }
}

/// Parse `Authorization: Bearer <token>`.
pub fn bearer(header: Option<&str>) -> Option<&str> {
    header?
        .strip_prefix("Bearer ")
        .map(str::trim)
        .filter(|t| !t.is_empty())
}

/// What the ledger needs to know about one seat when a game starts.
#[derive(Debug, Clone)]
pub struct SeatAccount {
    pub account_id: Uuid,
    pub bot: bool,
    pub guest: bool,
}

/// Decide whether a host-created game is reported. Host rooms are only ever
/// casual, and only when every seat has an account: rated games come solely
/// from matchmaking.
pub fn ledger_mode(seats: &[Option<SeatAccount>]) -> Option<LedgerMode> {
    seats
        .iter()
        .all(Option::is_some)
        .then_some(LedgerMode::Casual)
}

/// What accounts is told when a game starts. It must never include the seed:
/// whoever learns that knows every card still to come.
pub fn open_match(
    local_ref: Uuid,
    mode: LedgerMode,
    rules: RuleOptions,
    room_code: &str,
    seats: &[SeatAccount],
    turn_timer_secs: Option<u64>,
) -> OpenMatch {
    OpenMatch {
        local_ref,
        pool: pool(mode).to_string(),
        rules_version: ENGINE_REV.to_string(),
        source: MatchSource::Room,
        request_id: None,
        room_code: room_code.to_string(),
        seats: seats
            .iter()
            .enumerate()
            .map(|(i, s)| Seat {
                seat: i as u16,
                account_id: s.account_id,
                bot: s.bot,
            })
            .collect(),
        time_control: TimeControl::Realtime {
            turn_secs: turn_timer_secs.unwrap_or(0).min(u32::MAX as u64) as u32,
        },
        rated: mode == LedgerMode::Rated,
        variant: variant(&rules).to_string(),
        config: serde_json::json!({ "rules": rules, "num_players": seats.len() }),
    }
}

/// Final places: highest total first, ties sharing a place (1, 1, 3), then
/// forfeiters with the earliest last. `forfeits` is `(seat, at)`.
pub fn placements(totals: &[i32], forfeits: &[(usize, i64)]) -> Vec<Placement> {
    let gone = |seat: usize| forfeits.iter().find(|(s, _)| *s == seat).map(|(_, at)| *at);
    let stayed = totals.len() - forfeits.len();
    (0..totals.len())
        .map(|seat| {
            let ahead = match gone(seat) {
                None => (0..totals.len())
                    .filter(|&s| gone(s).is_none() && totals[s] > totals[seat])
                    .count(),
                Some(at) => stayed + forfeits.iter().filter(|(_, other)| *other > at).count(),
            };
            Placement {
                seat: seat as u16,
                place: ahead as u16 + 1,
            }
        })
        .collect()
}

pub fn result_terminal(
    placements: Vec<Placement>,
    started_at: i64,
    ended_at: i64,
    moves: u64,
) -> Terminal {
    Terminal::Result(MatchResult {
        placements,
        ended_at,
        duration_secs: ended_at.saturating_sub(started_at).max(0) as u64,
        moves,
        extra: serde_json::json!({}),
    })
}

/// Check a rated result against the shared rules the accounts service ingests
/// with, so a placement bug is caught here rather than parked as a rejected
/// delivery.
pub fn validate_rated_result(
    rules: RuleOptions,
    seats: &[SeatAccount],
    forfeits: &[(usize, i64)],
    placements: &[Placement],
) -> Result<(), String> {
    use game_ratings::results as r;
    if !rules.may_be_rated() {
        return Err("these settings are not rated".to_string());
    }
    // The pinned crate has no Rage pool yet. Skyjo's has the same rules for
    // results: two to eight players, each for themselves.
    let pool = r::Pool::Skyjo;
    let frozen: Vec<r::FrozenSeat> = seats
        .iter()
        .enumerate()
        .map(|(i, s)| r::FrozenSeat {
            seat: i as u16,
            account_id: s.account_id.to_string(),
            kind: match (s.bot, s.guest) {
                (true, _) => r::AccountKind::Bot,
                (false, true) => r::AccountKind::Guest,
                (false, false) => r::AccountKind::Full,
            },
        })
        .collect();
    let outcomes: Vec<r::SeatOutcome> = forfeits
        .iter()
        .map(|(seat, at)| r::SeatOutcome {
            seat: *seat as u16,
            outcome: r::SeatOutcomeKind::Disconnect,
            at: *at,
        })
        .collect();
    let placements: Vec<r::Placement> = placements
        .iter()
        .map(|p| r::Placement {
            seat: p.seat,
            place: p.place as usize,
        })
        .collect();
    r::validate_placements(pool, &frozen, &outcomes, &placements, false).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn places(totals: &[i32], forfeits: &[(usize, i64)]) -> Vec<u16> {
        placements(totals, forfeits)
            .iter()
            .map(|p| p.place)
            .collect()
    }

    #[test]
    fn highest_total_wins_and_ties_share_a_place() {
        assert_eq!(places(&[-5, 20, 20, -30], &[]), vec![3, 1, 1, 4]);
    }

    #[test]
    fn forfeiters_rank_last_and_the_earliest_is_lowest() {
        assert_eq!(
            places(&[20, 90, 50, 80], &[(3, 10), (1, 20)]),
            vec![2, 3, 1, 4]
        );
        assert_eq!(places(&[5, 9], &[(0, 10), (1, 10)]), vec![1, 1]);
    }

    fn seat(bot: bool) -> SeatAccount {
        SeatAccount {
            account_id: Uuid::new_v4(),
            bot,
            guest: false,
        }
    }

    #[test]
    fn host_rooms_are_casual_once_everyone_has_an_account() {
        assert_eq!(
            ledger_mode(&[Some(seat(false)), Some(seat(true))]),
            Some(LedgerMode::Casual)
        );
        assert_eq!(ledger_mode(&[Some(seat(false)), None]), None);
    }

    #[test]
    fn rated_results_pass_the_shared_validator() {
        for n in 2..=8 {
            let seats: Vec<_> = (0..n).map(|_| seat(false)).collect();
            let totals: Vec<i32> = (0..n).map(|i| 10 * (i / 2) - 20).collect();
            for forfeits in [vec![], vec![(0, 10), (1, 20)]] {
                let result = placements(&totals, &forfeits);
                validate_rated_result(RuleOptions::default(), &seats, &forfeits, &result).unwrap();
            }
        }
        let seats = [seat(false), seat(false)];
        let wrong = placements(&[20, 10], &[]);
        assert!(validate_rated_result(RuleOptions::default(), &seats, &[(0, 5)], &wrong).is_err());
        let right = placements(&[20, 10], &[]);
        for rules in RuleOptions::all().into_iter().skip(1) {
            assert!(validate_rated_result(rules, &seats, &[], &right).is_err());
        }
    }

    #[test]
    fn accounts_never_hears_the_seed() {
        let open = open_match(
            Uuid::new_v4(),
            LedgerMode::Rated,
            RuleOptions::default(),
            "ABCDEF",
            &[seat(false), seat(false)],
            Some(60),
        );
        assert!(!serde_json::to_string(&open).unwrap().contains("seed"));
    }
}
