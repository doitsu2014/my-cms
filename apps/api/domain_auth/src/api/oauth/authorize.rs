//! `GET` / `POST /oauth/authorize` adapter: consent page and code redirect.
//!
//! Nothing is ever redirected to a `redirect_uri` until the client exists and the URI
//! exactly matches one it registered (R11a); until then errors are a 400 page.

use std::sync::Arc;

use axum::{
    extract::{Query, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Redirect, Response},
    Extension, Form,
};
use domain_interface::DomainContext;

use crate::domain::config::OAuthConfig;
use crate::domain::error::OAuthError;
use crate::domain::secrets::generate_secret;
use crate::handlers::oauth::authorize::{
    check_client, constant_time_eq, issue_code as store_code, role_allowed, AuthorizationRequest,
    AuthorizeQuery, ClientRefusal, ConsentForm,
};
use crate::infra::oauth_store::OauthClient;

use super::consent_page::{
    consent_html, error_page, granted_html, login_href, shell, Action, ConsentView, ErrorKind,
};
use super::rate_limit::{ClientAddr, RateLimiter};
use super::session::{clear_session_cookie, cookie_value, session_identity};

/// What a request that passed every check carries forward.
#[derive(Debug)]
pub struct Preflight {
    pub client: OauthClient,
    pub sub: String,
    pub email: Option<String>,
}

const MAX_CLIENT_NAME_CHARS: usize = 100;

fn too_many() -> Response {
    error_page(ErrorKind::TooMany, None)
}

/// A 500 page. "Retry" is offered only once the client and redirect URI are verified.
fn server_error(context: &'static str, verified: Option<&AuthorizationRequest>) -> Response {
    tracing::error!(context, "oauth authorize server error");
    error_page(
        ErrorKind::ServerError,
        verified.map(|req| Action::retry(&req.to_query())),
    )
}

/// `uri` with `params` appended, keeping any query it already has.
fn forward_url(uri: &str, params: &[(&str, &str)]) -> Option<String> {
    let mut url = url::Url::parse(uri).ok()?;
    {
        let mut pairs = url.query_pairs_mut();
        for (k, v) in params {
            pairs.append_pair(k, v);
        }
    }
    Some(url.into())
}

/// Redirect to `uri` with `params` appended, keeping any query it already has.
pub fn redirect_with(uri: &str, params: &[(&str, &str)]) -> Response {
    match forward_url(uri, params) {
        Some(url) => Redirect::temporary(&url).into_response(),
        None => error_page(ErrorKind::InvalidLink, None),
    }
}

fn redirect_error(req: &AuthorizationRequest, error: &str) -> Response {
    let mut params = vec![("error", error)];
    if let Some(state) = &req.state {
        params.push(("state", state));
    }
    redirect_with(&req.redirect_uri, &params)
}

/// To the login page, returning to this request. The client's self-declared name rides
/// along outside `from`, truncated, for display as text only (S1a).
fn login_redirect(cfg: &OAuthConfig, query: &str, client_name: Option<&str>) -> Response {
    let mut url = login_href(&cfg.login_url, &format!("/oauth/authorize?{query}"), false);
    if let Some(client_name) = client_name {
        let name: String = client_name.chars().take(MAX_CLIENT_NAME_CHARS).collect();
        let name: String = url::form_urlencoded::byte_serialize(name.as_bytes()).collect();
        url.push_str("&client_name=");
        url.push_str(&name);
    }
    Redirect::temporary(&url).into_response()
}

/// Client, exact redirect match, protocol checks, session and role, in that order.
/// The error is the finished response (axum early-return idiom).
#[allow(clippy::result_large_err)]
pub async fn preflight(
    ctx: &DomainContext,
    cfg: &OAuthConfig,
    headers: &HeaderMap,
    req: &mut AuthorizationRequest,
) -> Result<Preflight, Response> {
    let client = match check_client(ctx.conn.as_ref(), cfg, req).await {
        Ok(client) => client,
        Err(ClientRefusal::UnknownClient | ClientRefusal::RedirectMismatch) => {
            return Err(error_page(ErrorKind::InvalidLink, None))
        }
        Err(ClientRefusal::Protocol(error)) => return Err(redirect_error(req, error)),
        Err(ClientRefusal::Store) => return Err(server_error("authorize: client lookup", None)),
    };
    let Some((sub, email)) = session_identity(cfg, headers).await else {
        let name = (!client.first_party).then_some(client.name.as_str());
        return Err(login_redirect(cfg, &req.to_query(), name));
    };
    if !role_allowed(&sub).await {
        let action = Action::use_another_account(&cfg.login_url, &req.to_query());
        return Err(error_page(ErrorKind::NoAccess, Some(action)));
    }
    Ok(Preflight { client, sub, email })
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
    let mut req = AuthorizationRequest::from(q);
    let pre = match preflight(&ctx, &cfg, &headers, &mut req).await {
        Ok(pre) => pre,
        Err(response) => return response,
    };
    if pre.client.first_party {
        // No consent and no CSRF cookie: the code can only go to the fixed same-origin
        // callback, which checks `state`, and redeeming it needs the PKCE verifier (D6).
        return issue_code(&ctx, &cfg, &req, &pre, Handoff::Redirect).await;
    }
    let Ok(csrf) = generate_secret() else {
        return server_error("authorize: rng", Some(&req));
    };
    let view = ConsentView {
        email: pre.email.as_deref(),
        csrf: &csrf,
        mutations_enabled: cfg.mutations_enabled,
        login_url: &cfg.login_url,
    };
    let mut response = shell(
        StatusCode::OK,
        "Allow access",
        &consent_html(&req, &pre.client, view),
    );
    if let Ok(cookie) = csrf_cookie(&cfg, &csrf).parse::<HeaderValue>() {
        response.headers_mut().append(header::SET_COOKIE, cookie);
    }
    response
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

/// How a freshly issued code reaches the client.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Handoff {
    /// The S4 "Access granted" page (third-party Allow).
    GrantedPage,
    /// 307 to the callback (first-party GET).
    Redirect,
    /// 303 to the callback (first-party POST), so the browser does not re-POST.
    RedirectAfterPost,
}

/// Issue a code for a verified request and hand it to the client at the registered
/// `redirect_uri?code&state`.
async fn issue_code(
    ctx: &DomainContext,
    cfg: &OAuthConfig,
    req: &AuthorizationRequest,
    pre: &Preflight,
    handoff: Handoff,
) -> Response {
    let code = match store_code(ctx.conn.as_ref(), cfg, req, &pre.sub).await {
        Ok(code) => code,
        Err(OAuthError::ServerError(context)) => return server_error(context, Some(req)),
        Err(_) => return server_error("authorize: issue code", Some(req)),
    };
    let mut params = vec![("code", code.as_str())];
    if let Some(state) = &req.state {
        params.push(("state", state));
    }
    let Some(url) = forward_url(&req.redirect_uri, &params) else {
        return error_page(ErrorKind::InvalidLink, None);
    };
    let mut response = match handoff {
        Handoff::GrantedPage => granted_html(&pre.client.name, &url),
        Handoff::Redirect => Redirect::temporary(&url).into_response(),
        Handoff::RedirectAfterPost => Redirect::to(&url).into_response(),
    };
    if let Ok(clear) = clear_session_cookie(cfg).parse::<HeaderValue>() {
        response.headers_mut().append(header::SET_COOKIE, clear);
    }
    response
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
        return error_page(ErrorKind::PageExpired, None);
    }
    if !csrf_valid(&headers, &form.csrf) {
        tracing::warn!(reason = "invalid_csrf", "oauth consent refused");
        return error_page(ErrorKind::PageExpired, None);
    }
    let mut req = AuthorizationRequest::from(&form);
    let pre = match preflight(&ctx, &cfg, &headers, &mut req).await {
        Ok(pre) => pre,
        Err(response) => return response,
    };
    if form.decision != "allow" {
        return redirect_error(&req, "access_denied");
    }
    let handoff = if pre.client.first_party {
        Handoff::RedirectAfterPost
    } else {
        Handoff::GrantedPage
    };
    issue_code(&ctx, &cfg, &req, &pre, handoff).await
}
