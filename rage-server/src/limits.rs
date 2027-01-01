//! Bounds on what one client can make the server do.

use std::collections::{HashMap, VecDeque};
use std::hash::Hash;
use std::net::{IpAddr, SocketAddr};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use axum::http::HeaderMap;

/// Largest WebSocket message accepted. The biggest real one, a `Hello` with an
/// accounts token, is about 1 KB.
pub const MAX_WS_MESSAGE: usize = 4 * 1024;
/// Largest ordinary request body.
pub const MAX_BODY: usize = 4 * 1024;
pub const MAX_NAME_CHARS: usize = 20;
pub const MAX_SPECTATORS: usize = 30;
/// Messages one socket may send per [`MESSAGE_WINDOW`]. Play needs a few a second at most.
pub const MAX_MESSAGES: usize = 100;
pub const MESSAGE_WINDOW: Duration = Duration::from_secs(10);
/// Rooms one address may create, and joins it may try, per [`IP_WINDOW`].
pub const MAX_CREATES: usize = 30;
pub const MAX_JOINS: usize = 120;
/// Replay links one address may turn on or off, and shared replays it may open.
pub const MAX_SHARES: usize = 120;
pub const MAX_SHARED_VIEWS: usize = 300;
pub const IP_WINDOW: Duration = Duration::from_secs(600);

/// Counts events per key over a sliding window.
pub struct Limiter<K> {
    limit: usize,
    window: Duration,
    hits: Mutex<HashMap<K, VecDeque<Instant>>>,
}

impl<K: Eq + Hash> Limiter<K> {
    pub fn new(limit: usize, window: Duration) -> Self {
        Self {
            limit,
            window,
            hits: Mutex::new(HashMap::new()),
        }
    }

    /// Record an event; `false` when the key is over its limit.
    pub fn allow(&self, key: K) -> bool {
        self.allow_at(key, Instant::now())
    }

    pub fn allow_at(&self, key: K, now: Instant) -> bool {
        let mut hits = self.hits.lock().unwrap_or_else(|p| p.into_inner());
        let old = |t: &Instant| now.saturating_duration_since(*t) >= self.window;
        hits.retain(|_, q| q.back().is_some_and(|t| !old(t)));
        let q = hits.entry(key).or_default();
        while q.front().is_some_and(old) {
            q.pop_front();
        }
        if q.len() >= self.limit {
            return false;
        }
        q.push_back(now);
        true
    }
}

fn is_private(ip: &IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => ip.is_private() || ip.is_loopback() || ip.is_link_local(),
        IpAddr::V6(ip) => ip.is_loopback() || ip.is_unique_local() || ip.is_unicast_link_local(),
    }
}

/// Who a request came from. Behind the reverse proxies the peer is a private
/// address, and each proxy appends the address it saw to `X-Forwarded-For`, so
/// the last public one there is the client. Anything before it is unproven.
pub fn client_ip(headers: &HeaderMap, peer: SocketAddr) -> IpAddr {
    let peer = peer.ip().to_canonical();
    if !is_private(&peer) {
        return peer;
    }
    let chain: Vec<IpAddr> = headers
        .get_all("x-forwarded-for")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .filter_map(|part| part.trim().parse::<IpAddr>().ok())
        .map(|ip| ip.to_canonical())
        .collect();
    let public = chain.iter().rev().find(|ip| !is_private(ip));
    let ip = *public.or(chain.first()).unwrap_or(&peer);
    match ip {
        // One household usually controls a whole /64.
        IpAddr::V6(v6) if !is_private(&ip) => {
            let mut parts = v6.segments();
            parts[4..].fill(0);
            IpAddr::V6(parts.into())
        }
        ip => ip,
    }
}

/// A display name fit to show other players, or `None` if nothing is left.
pub fn clean_name(name: &str) -> Option<String> {
    let visible: String = name
        .chars()
        .filter(|c| {
            // Direction overrides and invisible characters can fake other names.
            !c.is_control()
                && !matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
        })
        .collect();
    let words: Vec<&str> = visible.split_whitespace().collect();
    let name: String = words.join(" ").chars().take(MAX_NAME_CHARS).collect();
    let name = name.trim_end().to_string();
    (!name.is_empty()).then_some(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_slide_per_key() {
        let l = Limiter::new(2, Duration::from_secs(10));
        let t = Instant::now();
        assert!(l.allow_at(1, t) && l.allow_at(1, t));
        assert!(!l.allow_at(1, t));
        assert!(l.allow_at(2, t));
        assert!(l.allow_at(1, t + Duration::from_secs(10)));
    }

    #[test]
    fn a_client_cannot_choose_its_own_address() {
        let ip = |peer: &str, forwarded: &str| {
            let mut headers = HeaderMap::new();
            if !forwarded.is_empty() {
                headers.insert("x-forwarded-for", forwarded.parse().unwrap());
            }
            client_ip(&headers, format!("{peer}:1").parse().unwrap()).to_string()
        };
        assert_eq!(ip("172.18.0.4", "9.9.9.9, 8.8.8.8, 172.18.0.2"), "8.8.8.8");
        assert_eq!(ip("172.18.0.4", "192.168.1.7, 172.18.0.2"), "192.168.1.7");
        assert_eq!(ip("172.18.0.4", ""), "172.18.0.4");
        assert_eq!(ip("8.8.4.4", "9.9.9.9"), "8.8.4.4", "not behind a proxy");
        assert_eq!(ip("172.18.0.4", "2001:db8:1:2:3:4:5:6"), "2001:db8:1:2::");
    }

    #[test]
    fn names_are_trimmed_and_visible() {
        assert_eq!(clean_name("  Ann \n Lee "), Some("Ann Lee".into()));
        assert_eq!(clean_name("\u{202e}\u{200b} "), None);
        assert_eq!(clean_name(&"x".repeat(50)).unwrap().len(), MAX_NAME_CHARS);
    }
}
