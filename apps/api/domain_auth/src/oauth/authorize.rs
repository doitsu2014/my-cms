use axum::{
    extract::{Query, State},
    http::{header, HeaderMap, StatusCode},
    response::{Html, IntoResponse, Redirect},
    Form,
};
use domain_interface::DomainContext;
use serde::{Deserialize, Serialize};

use crate::current_roles::CurrentRoleLookup;
use crate::oauth_secrets::{generate_secret, oauth_key_from_env, OAuthSecretPurpose};
use crate::{validate_supabase_token, SupabaseAuthConfig};

use super::{mcp_resource_url, rate_limit, store, SCOPE_MCP_READ};

const WRITER: &str = "my-headless-cms-writer";
const ADMIN: &str = "my-headless-cms-administrator";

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

fn pct(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn login_redirect(headers: &HeaderMap, original_query: &str) -> axum::response::Response {
    let path = format!("/oauth/authorize?{original_query}");
    let from = pct(&path);
    let location = format!("/admin/login?from={from}");
    let _ = headers;
    Redirect::temporary(&location).into_response()
}

fn oauth_error(redirect_uri: Option<&str>, error: &str, state: Option<&str>) -> axum::response::Response {
    if let Some(uri) = redirect_uri {
        if !uri.is_empty() {
            let mut loc = format!("{uri}?error={error}");
            if let Some(s) = state {
                loc.push_str("&state=");
                loc.push_str(&pct(s));
            }
            return Redirect::temporary(&loc).into_response();
        }
    }
    (StatusCode::BAD_REQUEST, error.to_string()).into_response()
}

async fn session_sub(headers: &HeaderMap) -> Option<String> {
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
    let jwt_secret = std::env::var("SUPABASE_JWT_SECRET").ok()?;
    let aud = std::env::var("AUTHORIZATION_AUDIENCE").unwrap_or_else(|_| "authenticated".into());
    let url = std::env::var("SUPABASE_URL").unwrap_or_default();
    let config = SupabaseAuthConfig {
        supabase_url: url,
        jwt_secret,
        expected_audience: aud,
        required_roles: vec![],
    };
    validate_supabase_token(token, &config)
        .await
        .ok()
        .map(|c| c.sub)
}

fn lookup() -> Option<CurrentRoleLookup> {
    let url = std::env::var("SUPABASE_INTERNAL_URL")
        .or_else(|_| std::env::var("SUPABASE_URL"))
        .ok()?;
    let key = std::env::var("SUPABASE_SERVICE_ROLE_KEY").ok()?;
    CurrentRoleLookup::new(&url, key)
}

fn has_role(roles: &[String]) -> bool {
    roles.iter().any(|r| r == WRITER || r == ADMIN)
}

fn validate_request(q: &AuthorizeQuery) -> Result<(), &'static str> {
    if q.response_type.as_deref() != Some("code") {
        return Err("unsupported_response_type");
    }
    if q.code_challenge_method.as_deref() != Some("S256") || q.code_challenge.as_deref().unwrap_or("").is_empty()
    {
        return Err("invalid_request");
    }
    let resource = q.resource.as_deref().unwrap_or("");
    if resource != mcp_resource_url() {
        return Err("invalid_target");
    }
    let scope = q.scope.as_deref().unwrap_or("");
    if scope != SCOPE_MCP_READ {
        return Err("invalid_scope");
    }
    Ok(())
}

fn consent_html(q: &AuthorizeQuery, client_name: &str, csrf: &str) -> String {
    let state = q.state.clone().unwrap_or_default();
    format!(
        r#"<!DOCTYPE html>
<html lang="en"><head><meta charset="utf-8"><title>Allow MCP access</title></head>
<body>
<h1>Allow MCP access</h1>
<p>Client <strong>{name}</strong> wants <code>mcp:read</code> on <code>{resource}</code>.</p>
<form method="post" action="/oauth/authorize">
<input type="hidden" name="client_id" value="{client_id}">
<input type="hidden" name="redirect_uri" value="{redirect}">
<input type="hidden" name="scope" value="{scope}">
<input type="hidden" name="resource" value="{resource}">
<input type="hidden" name="code_challenge" value="{challenge}">
<input type="hidden" name="code_challenge_method" value="S256">
<input type="hidden" name="state" value="{state}">
<input type="hidden" name="csrf" value="{csrf}">
<button type="submit" name="decision" value="allow">Allow</button>
<button type="submit" name="decision" value="deny">Deny</button>
</form>
</body></html>"#,
        name = html_escape(client_name),
        resource = html_escape(&q.resource.clone().unwrap_or_default()),
        client_id = html_escape(&q.client_id.clone().unwrap_or_default()),
        redirect = html_escape(&q.redirect_uri.clone().unwrap_or_default()),
        scope = html_escape(&q.scope.clone().unwrap_or_default()),
        challenge = html_escape(&q.code_challenge.clone().unwrap_or_default()),
        state = html_escape(&state),
        csrf = html_escape(csrf),
    )
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

pub async fn authorize_get(
    State(ctx): State<DomainContext>,
    headers: HeaderMap,
    Query(q): Query<AuthorizeQuery>,
) -> axum::response::Response {
    if !rate_limit::allow(&headers, "authorize") {
        return (StatusCode::TOO_MANY_REQUESTS, "too many requests").into_response();
    }
    let original = serde_urlencoded::to_string(&q).unwrap_or_default();
    if let Err(e) = validate_request(&q) {
        return oauth_error(q.redirect_uri.as_deref(), e, q.state.as_deref());
    }
    let Some(client_id) = q.client_id.clone() else {
        return oauth_error(None, "invalid_request", q.state.as_deref());
    };
    let redirect = q.redirect_uri.clone().unwrap_or_default();
    let Ok(Some(client)) = store::get_client(ctx.conn.as_ref(), &client_id).await else {
        return oauth_error(None, "invalid_client", q.state.as_deref());
    };
    if !client.redirect_uris.iter().any(|u| u == &redirect) {
        return (StatusCode::BAD_REQUEST, "invalid redirect_uri").into_response();
    }
    let Some(sub) = session_sub(&headers).await else {
        return login_redirect(&headers, &original);
    };
    let Some(lookup) = lookup() else {
        return (StatusCode::FORBIDDEN, "access_denied").into_response();
    };
    let Some(roles) = lookup.roles(&sub).await else {
        return (StatusCode::FORBIDDEN, "access_denied").into_response();
    };
    if !has_role(&roles) {
        return (StatusCode::FORBIDDEN, "access_denied").into_response();
    }
    let Ok(csrf) = generate_secret() else {
        return (StatusCode::INTERNAL_SERVER_ERROR, "server_error").into_response();
    };
    let html = consent_html(&q, &client.name, &csrf);
    let cookie = format!("oauth_csrf={csrf}; Path=/oauth; HttpOnly; SameSite=Lax");
    (
        StatusCode::OK,
        [(header::SET_COOKIE, cookie)],
        Html(html),
    )
        .into_response()
}

pub async fn authorize_post(
    State(ctx): State<DomainContext>,
    headers: HeaderMap,
    Form(form): Form<ConsentForm>,
) -> axum::response::Response {
    if !rate_limit::allow(&headers, "authorize") {
        return (StatusCode::TOO_MANY_REQUESTS, "too many requests").into_response();
    }
    let cookie_csrf = headers.get(header::COOKIE).and_then(|v| v.to_str().ok()).and_then(|c| {
        c.split(';').find_map(|part| {
            part.trim().strip_prefix("oauth_csrf=")
        })
    });
    let Ok(key) = oauth_key_from_env() else {
        return (StatusCode::INTERNAL_SERVER_ERROR, "server_error").into_response();
    };
    let valid = cookie_csrf
        .map(|c| {
            c == form.csrf
                && key.hash(OAuthSecretPurpose::CsrfNonce, c)
                    == key.hash(OAuthSecretPurpose::CsrfNonce, &form.csrf)
        })
        .unwrap_or(false);
    if !valid || form.csrf.is_empty() {
        return (StatusCode::FORBIDDEN, "invalid csrf").into_response();
    }
    let q = AuthorizeQuery {
        response_type: Some("code".into()),
        client_id: Some(form.client_id.clone()),
        redirect_uri: Some(form.redirect_uri.clone()),
        scope: Some(form.scope.clone()),
        resource: Some(form.resource.clone()),
        code_challenge: Some(form.code_challenge.clone()),
        code_challenge_method: Some(form.code_challenge_method.clone()),
        state: form.state.clone(),
    };
    if let Err(e) = validate_request(&q) {
        return oauth_error(Some(&form.redirect_uri), e, form.state.as_deref());
    }
    let Ok(Some(client)) = store::get_client(ctx.conn.as_ref(), &form.client_id).await else {
        return oauth_error(None, "invalid_client", form.state.as_deref());
    };
    if !client.redirect_uris.iter().any(|u| u == &form.redirect_uri) {
        return (StatusCode::BAD_REQUEST, "invalid redirect_uri").into_response();
    }
    let Some(sub) = session_sub(&headers).await else {
        return login_redirect(&headers, "");
    };
    let Some(lookup) = lookup() else {
        return (StatusCode::FORBIDDEN, "access_denied").into_response();
    };
    let Some(roles) = lookup.roles(&sub).await else {
        return (StatusCode::FORBIDDEN, "access_denied").into_response();
    };
    if !has_role(&roles) {
        return oauth_error(Some(&form.redirect_uri), "access_denied", form.state.as_deref());
    }
    if form.decision != "allow" {
        return oauth_error(Some(&form.redirect_uri), "access_denied", form.state.as_deref());
    }
    let Ok(code) = generate_secret() else {
        return (StatusCode::INTERNAL_SERVER_ERROR, "server_error").into_response();
    };
    if store::insert_code(
        ctx.conn.as_ref(),
        &key,
        &code,
        &form.client_id,
        &form.redirect_uri,
        &form.resource,
        &form.scope,
        &sub,
        &form.code_challenge,
    )
    .await
    .is_err()
    {
        return (StatusCode::INTERNAL_SERVER_ERROR, "server_error").into_response();
    }
    tracing::info!(sub = %sub, client_id = %form.client_id, "oauth authorization code issued");
    let mut loc = format!(
        "{}?code={}",
        form.redirect_uri,
        pct(&code)
    );
    if let Some(s) = form.state {
        loc.push_str("&state=");
        loc.push_str(&pct(&s));
    }
    Redirect::temporary(&loc).into_response()
}
