//! `GET` / `POST /oauth/authorize`: consent page and code issue.
//!
//! Nothing is ever redirected to a `redirect_uri` until the client exists and the URI
//! exactly matches one it registered (R11a); until then errors are a 400 page.

use std::sync::Arc;

use axum::{
    extract::{Query, State},
    http::{header, HeaderMap, StatusCode},
    response::{Html, IntoResponse, Redirect, Response},
    Extension, Form,
};
use domain_interface::DomainContext;
use serde::{Deserialize, Serialize};

use crate::current_roles::{has_writer_or_admin, CurrentRoleLookup};
use crate::oauth_secrets::generate_secret;
use crate::validate_supabase_token;

use super::consent_page::{consent_html, error_html};
use super::rate_limit::{ClientAddr, RateLimiter};
use super::store::{self, OauthClient};
use super::{OAuthConfig, SCOPE_MCP_READ};

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct AuthorizeQuery {
    pub response_type: Option<String>,
    pub client_id: Option<String>,
    pub redirect_uri: Option<String>,
    pub scope: Option<String>,
    pub resource: Option<String>,
    pub code_challenge: Option<String>,
    pub code_challenge_method: Option<String>,
    pub state: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct ConsentForm {
    pub client_id: String,
    pub redirect_uri: String,
    pub scope: String,
    pub resource: String,
    pub code_challenge: String,
    pub code_challenge_method: String,
    pub state: Option<String>,
    pub csrf: String,
    pub decision: String,
}

/// An authorization request from the query (GET) or the consent form (POST).
#[derive(Debug, Clone, Default)]
pub struct AuthorizationRequest {
    pub response_type: String,
    pub client_id: String,
    pub redirect_uri: String,
    pub scope: String,
    pub resource: String,
    pub code_challenge: String,
    pub code_challenge_method: String,
    pub state: Option<String>,
}

impl From<AuthorizeQuery> for AuthorizationRequest {
    fn from(q: AuthorizeQuery) -> Self {
        Self {
            response_type: q.response_type.unwrap_or_default(),
            client_id: q.client_id.unwrap_or_default(),
            redirect_uri: q.redirect_uri.unwrap_or_default(),
            scope: q.scope.unwrap_or_default(),
            resource: q.resource.unwrap_or_default(),
            code_challenge: q.code_challenge.unwrap_or_default(),
            code_challenge_method: q.code_challenge_method.unwrap_or_default(),
            state: q.state,
        }
    }
}

impl From<&ConsentForm> for AuthorizationRequest {
    fn from(f: &ConsentForm) -> Self {
        Self {
            response_type: "code".into(),
            client_id: f.client_id.clone(),
            redirect_uri: f.redirect_uri.clone(),
            scope: f.scope.clone(),
            resource: f.resource.clone(),
            code_challenge: f.code_challenge.clone(),
            code_challenge_method: f.code_challenge_method.clone(),
            state: f.state.clone().filter(|s| !s.is_empty()),
        }
    }
}

impl AuthorizationRequest {
    /// The `/oauth/authorize?` query that reproduces this request.
    pub fn to_query(&self) -> String {
        let mut q = url::form_urlencoded::Serializer::new(String::new());
        q.append_pair("response_type", &self.response_type)
            .append_pair("client_id", &self.client_id)
            .append_pair("redirect_uri", &self.redirect_uri)
            .append_pair("scope", &self.scope)
            .append_pair("resource", &self.resource)
            .append_pair("code_challenge", &self.code_challenge)
            .append_pair("code_challenge_method", &self.code_challenge_method);
        if let Some(state) = &self.state {
            q.append_pair("state", state);
        }
        q.finish()
    }

    fn validate(&self, cfg: &OAuthConfig) -> Result<(), &'static str> {
        if self.response_type != "code" {
            return Err("unsupported_response_type");
        }
        if self.code_challenge_method != "S256" || self.code_challenge.is_empty() {
            return Err("invalid_request");
        }
        if self.resource != cfg.resource_url {
            return Err("invalid_target");
        }
        if self.scope != SCOPE_MCP_READ {
            return Err("invalid_scope");
        }
        Ok(())
    }
}

/// What a request that passed every check carries forward.
#[derive(Debug)]
pub struct Preflight {
    pub client: OauthClient,
    pub sub: String,
}

fn page(status: StatusCode, title: &str, detail: &str) -> Response {
    (status, Html(error_html(title, detail))).into_response()
}

fn too_many() -> Response {
    (StatusCode::TOO_MANY_REQUESTS, "too many requests").into_response()
}

fn server_error(context: &'static str) -> Response {
    tracing::error!(context, "oauth authorize server error");
    page(StatusCode::INTERNAL_SERVER_ERROR, "Server error", "Try again later.")
}

/// Append `params` to `uri`, keeping any query it already has.
pub fn redirect_with(uri: &str, params: &[(&str, &str)]) -> Response {
    let Ok(mut url) = url::Url::parse(uri) else {
        return page(StatusCode::BAD_REQUEST, "Invalid request", "invalid redirect_uri");
    };
    {
        let mut pairs = url.query_pairs_mut();
        for (k, v) in params {
            pairs.append_pair(k, v);
        }
    }
    Redirect::temporary(url.as_str()).into_response()
}

fn redirect_error(req: &AuthorizationRequest, error: &str) -> Response {
    let mut params = vec![("error", error)];
    if let Some(state) = &req.state {
        params.push(("state", state));
    }
    redirect_with(&req.redirect_uri, &params)
}

fn login_redirect(cfg: &OAuthConfig, query: &str) -> Response {
    let from: String =
        url::form_urlencoded::byte_serialize(format!("/oauth/authorize?{query}").as_bytes())
            .collect();
    let sep = if cfg.login_url.contains('?') { '&' } else { '?' };
    Redirect::temporary(&format!("{}{sep}from={from}", cfg.login_url)).into_response()
}

async fn session_sub(cfg: &OAuthConfig, headers: &HeaderMap) -> Option<String> {
    let bearer = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "));
    let cookie = headers.get(header::COOKIE).and_then(|v| v.to_str().ok()).and_then(|c| {
        c.split(';').find_map(|part| {
            let part = part.trim();
            part.strip_prefix("sb-access-token=")
                .or_else(|| part.strip_prefix("access_token="))
        })
    });
    let token = bearer.or(cookie)?;
    validate_supabase_token(token, &cfg.gotrue)
        .await
        .ok()
        .map(|c| c.sub)
}

/// Current writer / administrator role, logged with a reason code on denial.
async fn role_allowed(sub: &str) -> bool {
    let Some(lookup) = CurrentRoleLookup::from_env() else {
        tracing::warn!(reason = "role_lookup_unconfigured", "oauth authorize denied");
        return false;
    };
    let Some(roles) = lookup.roles(sub).await else {
        tracing::warn!(sub = %sub, reason = "role_lookup_denied", "oauth authorize denied");
        return false;
    };
    if !has_writer_or_admin(&roles) {
        tracing::warn!(sub = %sub, reason = "role_missing", "oauth authorize denied");
        return false;
    }
    true
}

/// Client, exact redirect match, protocol checks, session and role, in that order.
pub async fn preflight(
    ctx: &DomainContext,
    cfg: &OAuthConfig,
    headers: &HeaderMap,
    req: &AuthorizationRequest,
) -> Result<Preflight, Response> {
    let client = match store::get_client(ctx.conn.as_ref(), &req.client_id).await {
        Ok(Some(client)) => client,
        Ok(None) => {
            tracing::warn!(reason = "unknown_client", "oauth authorize refused");
            return Err(page(StatusCode::BAD_REQUEST, "Invalid request", "unknown client"));
        }
        Err(_) => return Err(server_error("authorize: client lookup")),
    };
    if !client.redirect_uris.iter().any(|u| u == &req.redirect_uri) {
        tracing::warn!(reason = "redirect_mismatch", "oauth authorize refused");
        return Err(page(StatusCode::BAD_REQUEST, "Invalid request", "invalid redirect_uri"));
    }
    if let Err(error) = req.validate(cfg) {
        return Err(redirect_error(req, error));
    }
    let Some(sub) = session_sub(cfg, headers).await else {
        return Err(login_redirect(cfg, &req.to_query()));
    };
    if !role_allowed(&sub).await {
        return Err(page(StatusCode::FORBIDDEN, "Access denied", "access_denied"));
    }
    Ok(Preflight { client, sub })
}

fn csrf_cookie(cfg: &OAuthConfig, csrf: &str) -> String {
    let secure = if cfg.secure_cookies { "; Secure" } else { "" };
    format!("oauth_csrf={csrf}; Path=/oauth; HttpOnly; SameSite=Lax{secure}")
}

pub async fn authorize_get(
    State(ctx): State<DomainContext>,
    Extension(cfg): Extension<Arc<OAuthConfig>>,
    Extension(limiter): Extension<Arc<RateLimiter>>,
    ClientAddr(peer): ClientAddr,
    headers: HeaderMap,
    Query(q): Query<AuthorizeQuery>,
) -> Response {
    if !limiter.allow(&cfg, &headers, peer, "authorize") {
        return too_many();
    }
    let req = AuthorizationRequest::from(q);
    let pre = match preflight(&ctx, &cfg, &headers, &req).await {
        Ok(pre) => pre,
        Err(response) => return response,
    };
    let Ok(csrf) = generate_secret() else {
        return server_error("authorize: rng");
    };
    let html = consent_html(&req, &pre.client, &csrf);
    (
        StatusCode::OK,
        [(header::SET_COOKIE, csrf_cookie(&cfg, &csrf))],
        Html(html),
    )
        .into_response()
}

fn cookie_value<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    let prefix = format!("{name}=");
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .find_map(|part| part.trim().strip_prefix(prefix.as_str()))
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// The double-submit CSRF value: cookie and form must match and be non-empty.
fn csrf_valid(headers: &HeaderMap, form_csrf: &str) -> bool {
    cookie_value(headers, "oauth_csrf")
        .is_some_and(|c| !c.is_empty() && constant_time_eq(c.as_bytes(), form_csrf.as_bytes()))
}

/// A cross-site POST carries a foreign `Origin`; no `Origin` is allowed (older clients).
fn origin_allowed(cfg: &OAuthConfig, headers: &HeaderMap) -> bool {
    match headers.get(header::ORIGIN).map(|v| v.to_str()) {
        None => true,
        Some(Ok(origin)) => origin.eq_ignore_ascii_case(&cfg.issuer_origin),
        Some(Err(_)) => false,
    }
}

async fn issue_code(
    ctx: &DomainContext,
    cfg: &OAuthConfig,
    req: &AuthorizationRequest,
    sub: &str,
) -> Response {
    let Ok(code) = generate_secret() else {
        return server_error("authorize: rng");
    };
    let new_code = store::NewCode {
        code: &code,
        client_id: &req.client_id,
        redirect_uri: &req.redirect_uri,
        resource: &req.resource,
        scope: &req.scope,
        sub,
        code_challenge: &req.code_challenge,
    };
    if store::insert_code(ctx.conn.as_ref(), &cfg.key, &new_code).await.is_err() {
        return server_error("authorize: insert code");
    }
    tracing::info!(sub = %sub, client_id = %req.client_id, "oauth authorization code issued");
    let mut params = vec![("code", code.as_str())];
    if let Some(state) = &req.state {
        params.push(("state", state));
    }
    redirect_with(&req.redirect_uri, &params)
}

pub async fn authorize_post(
    State(ctx): State<DomainContext>,
    Extension(cfg): Extension<Arc<OAuthConfig>>,
    Extension(limiter): Extension<Arc<RateLimiter>>,
    ClientAddr(peer): ClientAddr,
    headers: HeaderMap,
    Form(form): Form<ConsentForm>,
) -> Response {
    if !limiter.allow(&cfg, &headers, peer, "authorize") {
        return too_many();
    }
    if !origin_allowed(&cfg, &headers) {
        tracing::warn!(reason = "foreign_origin", "oauth consent refused");
        return page(StatusCode::FORBIDDEN, "Forbidden", "origin not allowed");
    }
    if !csrf_valid(&headers, &form.csrf) {
        return page(StatusCode::FORBIDDEN, "Forbidden", "invalid csrf");
    }
    let req = AuthorizationRequest::from(&form);
    let pre = match preflight(&ctx, &cfg, &headers, &req).await {
        Ok(pre) => pre,
        Err(response) => return response,
    };
    if form.decision != "allow" {
        return redirect_error(&req, "access_denied");
    }
    issue_code(&ctx, &cfg, &req, &pre.sub).await
}
