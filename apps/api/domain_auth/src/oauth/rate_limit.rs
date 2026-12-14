use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use axum::http::HeaderMap;

static BUCKETS: OnceLock<Mutex<HashMap<String, Vec<Instant>>>> = OnceLock::new();

fn limit() -> usize {
    std::env::var("OAUTH_RATE_LIMIT_PER_MINUTE")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(30)
}

fn client_key(headers: &HeaderMap, route: &str) -> String {
    let ip = headers
        .get("x-forwarded-for")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.split(',').next())
        .unwrap_or("unknown")
        .trim();
    format!("{route}:{ip}")
}

/// Fail-closed sliding window. Returns true if the request is allowed.
pub fn allow(headers: &HeaderMap, route: &str) -> bool {
    let Ok(mut map) = BUCKETS
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
    else {
        return false;
    };
    let now = Instant::now();
    let window = Duration::from_secs(60);
    let key = client_key(headers, route);
    let entry = map.entry(key).or_default();
    entry.retain(|t| now.duration_since(*t) < window);
    if entry.len() >= limit() {
        return false;
    }
    entry.push(now);
    true
}
