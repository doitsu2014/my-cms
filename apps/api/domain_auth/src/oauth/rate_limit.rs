//! Per-router sliding-window rate limiter for the OAuth endpoints (R9).
//!
//! Limits are per gateway instance (not shared across replicas). The client key is
//! the rightmost `X-Forwarded-For` entry only when the bind is proxied (the trusted
//! proxy appends the real peer last); otherwise the TCP peer address.

use std::collections::{HashMap, VecDeque};
use std::convert::Infallible;
use std::net::SocketAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use axum::extract::{ConnectInfo, FromRequestParts};
use axum::http::{request::Parts, HeaderMap};

use super::OAuthConfig;

const WINDOW: Duration = Duration::from_secs(60);
const MAX_KEYS: usize = 10_000;

#[derive(Debug, Default)]
struct Buckets {
    by_key: HashMap<String, VecDeque<Instant>>,
    last_sweep: Option<Instant>,
}

impl Buckets {
    /// Drop every bucket with no request inside the window.
    fn sweep(&mut self, now: Instant, window: Duration) {
        self.by_key.retain(|_, hits| {
            prune(hits, now, window);
            !hits.is_empty()
        });
        self.last_sweep = Some(now);
    }
}

fn prune(hits: &mut VecDeque<Instant>, now: Instant, window: Duration) {
    while hits.front().is_some_and(|t| now.duration_since(*t) >= window) {
        hits.pop_front();
    }
}

/// Fail-closed sliding window keyed by `route:client`.
#[derive(Debug)]
pub struct RateLimiter {
    limit: usize,
    window: Duration,
    max_keys: usize,
    buckets: Mutex<Buckets>,
}

impl RateLimiter {
    /// `limit` requests per minute per key, at most 10 000 keys.
    pub fn new(limit: usize) -> Self {
        Self::with_window(limit, WINDOW, MAX_KEYS)
    }

    pub fn with_window(limit: usize, window: Duration, max_keys: usize) -> Self {
        Self {
            limit,
            window,
            max_keys,
            buckets: Mutex::new(Buckets::default()),
        }
    }

    /// True if the request is allowed. Idle keys are swept once per window; a new key
    /// at the key cap triggers a sweep and is refused if the cap still holds.
    pub fn check(&self, route: &str, client: &str) -> bool {
        let Ok(mut buckets) = self.buckets.lock() else {
            return false;
        };
        let now = Instant::now();
        if buckets
            .last_sweep
            .is_none_or(|t| now.duration_since(t) >= self.window)
        {
            buckets.sweep(now, self.window);
        }
        let key = format!("{route}:{client}");
        if !buckets.by_key.contains_key(&key) && buckets.by_key.len() >= self.max_keys {
            buckets.sweep(now, self.window);
            if buckets.by_key.len() >= self.max_keys {
                return false;
            }
        }
        let hits = buckets.by_key.entry(key).or_default();
        prune(hits, now, self.window);
        if hits.len() >= self.limit {
            return false;
        }
        hits.push_back(now);
        true
    }

    /// `check` with the client key derived from the request.
    pub fn allow(
        &self,
        cfg: &OAuthConfig,
        headers: &HeaderMap,
        peer: Option<SocketAddr>,
        route: &str,
    ) -> bool {
        self.check(route, &client_key(cfg, headers, peer))
    }

    #[cfg(test)]
    fn key_count(&self) -> usize {
        self.buckets.lock().unwrap().by_key.len()
    }
}

/// Rightmost `X-Forwarded-For` entry when the bind is proxied, else the TCP peer,
/// else `"unknown"`.
pub fn client_key(cfg: &OAuthConfig, headers: &HeaderMap, peer: Option<SocketAddr>) -> String {
    if cfg.trust_forwarded_for {
        let forwarded = headers
            .get_all("x-forwarded-for")
            .iter()
            .filter_map(|v| v.to_str().ok())
            .flat_map(|v| v.split(','))
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .last();
        if let Some(ip) = forwarded {
            return ip.to_string();
        }
    }
    peer.map_or_else(|| "unknown".to_string(), |p| p.ip().to_string())
}

/// The TCP peer when the server was started with connect info (tests using
/// `oneshot` have none).
#[derive(Debug, Clone, Copy)]
pub struct ClientAddr(pub Option<SocketAddr>);

impl<S: Send + Sync> FromRequestParts<S> for ClientAddr {
    type Rejection = Infallible;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        Ok(Self(
            parts
                .extensions
                .get::<ConnectInfo<SocketAddr>>()
                .map(|c| c.0),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    fn cfg(proxied: bool) -> OAuthConfig {
        let host = if proxied { "0.0.0.0" } else { "127.0.0.1" };
        OAuthConfig::from_lookup(|k| match k {
            "OAUTH_ISSUER" => Some("https://cms.example".into()),
            "MCP_RESOURCE_URL" => Some("https://cms.example/mcp".into()),
            "SUPABASE_JWT_SECRET" => Some("gotrue-jwt-secret-not-oauth-key!!".into()),
            "OAUTH_SECRET_KEY" => Some("oauth-secret-key-32-bytes-minimum!".into()),
            "HOST" => Some(host.into()),
            _ => None,
        })
        .unwrap()
    }

    fn xff(value: &str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert("x-forwarded-for", HeaderValue::from_str(value).unwrap());
        headers
    }

    #[test]
    fn idle_keys_are_removed_after_window() {
        let limiter = RateLimiter::with_window(5, Duration::from_millis(20), 100);
        assert!(limiter.check("token", "a"));
        assert_eq!(limiter.key_count(), 1);
        std::thread::sleep(Duration::from_millis(30));
        assert!(limiter.check("token", "b"));
        assert_eq!(limiter.key_count(), 1, "idle key a was swept");
    }

    #[test]
    fn new_keys_refused_at_max_keys() {
        let limiter = RateLimiter::with_window(5, Duration::from_secs(60), 2);
        assert!(limiter.check("token", "a"));
        assert!(limiter.check("token", "b"));
        assert!(!limiter.check("token", "c"), "third key refused at the cap");
        assert!(limiter.check("token", "a"), "known keys keep working");
    }

    #[test]
    fn limit_is_per_key_and_window() {
        let limiter = RateLimiter::with_window(2, Duration::from_secs(60), 100);
        assert!(limiter.check("token", "a"));
        assert!(limiter.check("token", "a"));
        assert!(!limiter.check("token", "a"));
        assert!(limiter.check("authorize", "a"));
    }

    #[test]
    fn forwarded_for_ignored_when_not_trusted() {
        let cfg = cfg(false);
        assert!(!cfg.trust_forwarded_for);
        let peer: SocketAddr = "10.0.0.7:5555".parse().unwrap();
        let a = client_key(&cfg, &xff("1.1.1.1"), Some(peer));
        let b = client_key(&cfg, &xff("2.2.2.2"), Some(peer));
        assert_eq!(a, b);
        assert_eq!(a, "10.0.0.7");
        let limiter = RateLimiter::with_window(1, Duration::from_secs(60), 100);
        assert!(limiter.allow(&cfg, &xff("1.1.1.1"), None, "token"));
        assert!(
            !limiter.allow(&cfg, &xff("2.2.2.2"), None, "token"),
            "different X-Forwarded-For values share one bucket"
        );
    }

    #[test]
    fn rightmost_forwarded_for_is_key_when_trusted() {
        let cfg = cfg(true);
        assert!(cfg.trust_forwarded_for);
        assert_eq!(client_key(&cfg, &xff("1.1.1.1, 2.2.2.2"), None), "2.2.2.2");
        let peer: SocketAddr = "10.0.0.7:5555".parse().unwrap();
        assert_eq!(client_key(&cfg, &HeaderMap::new(), Some(peer)), "10.0.0.7");
        assert_eq!(client_key(&cfg, &HeaderMap::new(), None), "unknown");
    }
}
