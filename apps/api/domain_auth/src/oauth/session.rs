//! Browser sign-in handoff from the web login page to the consent page (R2, D1).
//!
//! `POST /oauth/session` takes the GoTrue access token the user just obtained and sets
//! it as the short-lived HttpOnly cookie `oauth_session`, scoped to `/oauth`. The
//! authorization endpoint reads it; it is cleared once a code is issued.

use std::sync::Arc;

use axum::{
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Extension, Form,
};
use serde::Deserialize;

use crate::validate_supabase_token;

use super::rate_limit::{ClientAddr, RateLimiter};
use super::OAuthConfig;

pub const SESSION_COOKIE: &str = "oauth_session";
const SESSION_MAX_AGE_SECS: i64 = 600;
const RETURN_TO_PREFIX: &str = "/oauth/authorize?";

/// The value of cookie `name`, across every `Cookie` header.
pub fn cookie_value<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    let prefix = format!("{name}=");
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .find_map(|part| part.trim().strip_prefix(prefix.as_str()))
}

/// The verified GoTrue subject: `Authorization: Bearer` first (non-browser use), then
/// the `oauth_session` cookie.
pub async fn session_sub(cfg: &OAuthConfig, headers: &HeaderMap) -> Option<String> {
    let bearer = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "));
    let token = bearer.or_else(|| cookie_value(headers, SESSION_COOKIE))?;
    validate_supabase_token(token, &cfg.gotrue)
        .await
        .ok()
        .map(|c| c.sub)
}

fn cookie(cfg: &OAuthConfig, value: &str, max_age: i64) -> String {
    let secure = if cfg.secure_cookies { "; Secure" } else { "" };
    format!("{SESSION_COOKIE}={value}; Path=/oauth; HttpOnly; SameSite=Lax; Max-Age={max_age}{secure}")
}

/// `Set-Cookie` value that removes `oauth_session`.
pub fn clear_session_cookie(cfg: &OAuthConfig) -> String {
    cookie(cfg, "", 0)
}

/// The origin the web login page posts from: the login URL's own origin when it is
/// absolute, else the issuer origin (same-origin deployment).
fn login_origin(cfg: &OAuthConfig) -> String {
    url::Url::parse(&cfg.login_url)
        .map(|u| u.origin().ascii_serialization())
        .unwrap_or_else(|_| cfg.issuer_origin.clone())
}

fn origin_ok(cfg: &OAuthConfig, headers: &HeaderMap) -> bool {
    headers
        .get(header::ORIGIN)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|o| o.eq_ignore_ascii_case(&login_origin(cfg)))
}

fn return_to_ok(return_to: &str) -> bool {
    return_to.starts_with(RETURN_TO_PREFIX) && !return_to.chars().any(char::is_control)
}

#[derive(Deserialize)]
pub struct SessionForm {
    pub access_token: String,
    pub return_to: String,
}

impl std::fmt::Debug for SessionForm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SessionForm")
            .field("access_token", &"[REDACTED]")
            .field("return_to", &self.return_to)
            .finish()
    }
}

fn refuse(status: StatusCode, reason: &'static str) -> Response {
    tracing::warn!(reason, "oauth session handoff refused");
    (status, reason).into_response()
}

/// `POST /oauth/session`: Origin must be the login page's origin (login CSRF guard),
/// `return_to` must be an authorization request, and the token must validate.
pub async fn create_session(
    Extension(cfg): Extension<Arc<OAuthConfig>>,
    Extension(limiter): Extension<Arc<RateLimiter>>,
    ClientAddr(peer): ClientAddr,
    headers: HeaderMap,
    Form(form): Form<SessionForm>,
) -> Response {
    if !limiter.allow(&cfg, &headers, peer, "session") {
        return (StatusCode::TOO_MANY_REQUESTS, "too many requests").into_response();
    }
    if !origin_ok(&cfg, &headers) {
        return refuse(StatusCode::FORBIDDEN, "origin not allowed");
    }
    if !return_to_ok(&form.return_to) {
        return refuse(StatusCode::BAD_REQUEST, "invalid return_to");
    }
    let Ok(claims) = validate_supabase_token(&form.access_token, &cfg.gotrue).await else {
        return refuse(StatusCode::UNAUTHORIZED, "invalid token");
    };
    let max_age = SESSION_MAX_AGE_SECS.min(claims.exp - chrono::Utc::now().timestamp());
    if max_age <= 0 {
        return refuse(StatusCode::UNAUTHORIZED, "invalid token");
    }
    tracing::info!(sub = %claims.sub, "oauth session handoff");
    (
        StatusCode::SEE_OTHER,
        [
            (header::LOCATION, form.return_to),
            (header::SET_COOKIE, cookie(&cfg, &form.access_token, max_age)),
        ],
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    #[test]
    fn cookie_value_reads_any_cookie_header() {
        let mut headers = HeaderMap::new();
        headers.append(header::COOKIE, HeaderValue::from_static("a=1; oauth_session=tok"));
        assert_eq!(cookie_value(&headers, SESSION_COOKIE), Some("tok"));
        assert_eq!(cookie_value(&headers, "oauth_csrf"), None);
    }

    #[test]
    fn return_to_must_be_an_authorization_request() {
        assert!(return_to_ok("/oauth/authorize?client_id=x"));
        assert!(!return_to_ok("https://evil.example/"));
        assert!(!return_to_ok("/admin"));
        assert!(!return_to_ok("//evil.example/oauth/authorize?"));
        assert!(!return_to_ok("/oauth/authorize?x=1\r\nSet-Cookie: a=b"));
    }
}
