//! Authorization endpoint rules: request shape, client and redirect checks, the live
//! role check, and code issue.
//!
//! Nothing is ever redirected to a `redirect_uri` until the client exists and the URI
//! exactly matches one it registered (R11a).

use sea_orm::ConnectionTrait;
use serde::{Deserialize, Serialize};

use crate::domain::config::{OAuthConfig, SCOPE_CMS_API, SCOPE_MCP_READ};
use crate::domain::error::OAuthError;
use crate::domain::secrets::generate_secret;
use crate::infra::oauth_store::{self as store, OauthClient};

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

    /// Protocol checks. Third-party clients may ask only for the MCP resource and
    /// `mcp:read`, exactly as before; the first-party client only for the CMS API (or
    /// nothing, and the server binds it).
    pub fn validate(&self, cfg: &OAuthConfig, first_party: bool) -> Result<(), &'static str> {
        if self.response_type != "code" {
            return Err("unsupported_response_type");
        }
        if self.code_challenge_method != "S256" || self.code_challenge.is_empty() {
            return Err("invalid_request");
        }
        let (resource_ok, scope_ok) = if first_party {
            (
                self.resource.is_empty() || self.resource == cfg.api_resource_url,
                self.scope.is_empty() || self.scope == SCOPE_CMS_API,
            )
        } else {
            (
                self.resource == cfg.resource_url,
                self.scope == SCOPE_MCP_READ,
            )
        };
        if !resource_ok {
            return Err("invalid_target");
        }
        if !scope_ok {
            return Err("invalid_scope");
        }
        Ok(())
    }
}

/// Why the client checks refused a request, before any redirect is allowed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClientRefusal {
    /// No such client: answer a page, never a redirect.
    UnknownClient,
    /// The redirect URI is not one the client registered: answer a page.
    RedirectMismatch,
    /// The client and redirect are verified; the protocol error may be redirected.
    Protocol(&'static str),
    /// The client lookup failed.
    Store,
}

/// Client, exact redirect match and protocol checks, in that order. For the first-party
/// client the request is bound to the CMS API resource and `cms:api` scope.
pub async fn check_client(
    conn: &impl ConnectionTrait,
    cfg: &OAuthConfig,
    req: &mut AuthorizationRequest,
) -> Result<OauthClient, ClientRefusal> {
    let client = match store::get_client(conn, &req.client_id).await {
        Ok(Some(client)) => client,
        Ok(None) => {
            tracing::warn!(reason = "unknown_client", "oauth authorize refused");
            return Err(ClientRefusal::UnknownClient);
        }
        Err(_) => return Err(ClientRefusal::Store),
    };
    if !client.redirect_uris.iter().any(|u| u == &req.redirect_uri) {
        tracing::warn!(reason = "redirect_mismatch", "oauth authorize refused");
        return Err(ClientRefusal::RedirectMismatch);
    }
    req.validate(cfg, client.first_party)
        .map_err(ClientRefusal::Protocol)?;
    if client.first_party {
        req.resource = cfg.api_resource_url.clone();
        req.scope = SCOPE_CMS_API.to_string();
    }
    Ok(client)
}

/// Current writer / administrator role, logged with a reason code on denial.
pub async fn role_allowed(sub: &str) -> bool {
    crate::domain::roles::current_roles_if_writer(sub)
        .await
        .is_ok()
}

/// Constant-time byte comparison (CSRF double submit).
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Store a fresh single-use code for a verified request and return it.
pub async fn issue_code(
    conn: &impl ConnectionTrait,
    cfg: &OAuthConfig,
    req: &AuthorizationRequest,
    sub: &str,
) -> Result<String, OAuthError> {
    let code = generate_secret().map_err(|_| OAuthError::ServerError("authorize: rng"))?;
    let new_code = store::NewCode {
        code: &code,
        client_id: &req.client_id,
        redirect_uri: &req.redirect_uri,
        resource: &req.resource,
        scope: &req.scope,
        sub,
        code_challenge: &req.code_challenge,
    };
    store::insert_code(conn, &cfg.key, &new_code)
        .await
        .map_err(|_| OAuthError::ServerError("authorize: insert code"))?;
    tracing::info!(sub = %sub, client_id = %req.client_id, "oauth authorization code issued");
    Ok(code)
}
