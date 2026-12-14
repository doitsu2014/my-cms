//! Host / TLS policy for the OAuth and MCP routes (R3), the same rules as the backup
//! routes: a loopback bind accepts only loopback `Host` names on the configured port; a
//! proxied bind accepts only the issuer / resource authorities and requires exactly one
//! `X-Forwarded-Proto: https` from the proxy.

use std::sync::Arc;

use axum::{
    extract::{Request, State},
    http::{StatusCode, Uri},
    middleware::Next,
    response::{IntoResponse, Response},
    Json,
};
use domain_backup::domain::config::{is_loopback_bind, Transport};
use domain_backup::domain::policy::{
    allowlisted_host_allowed, forwarded_https, loopback_host_allowed,
};

/// The transport decision and allowed hosts, read once when the routers are composed.
#[derive(Debug, Clone)]
pub(crate) struct OAuthIngress {
    transport: Transport,
    port: u16,
    allowed_hosts: Vec<String>,
}

fn authority(url: &str) -> Option<String> {
    let uri: Uri = url.parse().ok()?;
    let host = uri.host()?.to_ascii_lowercase();
    Some(match uri.port_u16() {
        Some(port) => format!("{host}:{port}"),
        None => host,
    })
}

impl OAuthIngress {
    pub(crate) fn load<F>(bind_host: &str, lookup: F) -> Self
    where
        F: Fn(&str) -> Option<String>,
    {
        let transport = if is_loopback_bind(bind_host) {
            Transport::Loopback
        } else {
            Transport::Proxied
        };
        let port = lookup("PORT").and_then(|p| p.parse().ok()).unwrap_or(8989);
        let allowed_hosts = ["OAUTH_ISSUER", "MCP_RESOURCE_URL"]
            .into_iter()
            .filter_map(|name| lookup(name).as_deref().and_then(authority))
            .collect();
        Self {
            transport,
            port,
            allowed_hosts,
        }
    }

    fn check(&self, request: &Request) -> Result<(), &'static str> {
        let headers = request.headers();
        let host_ok = match self.transport {
            Transport::Loopback => loopback_host_allowed(headers, self.port),
            Transport::Proxied => allowlisted_host_allowed(headers, &self.allowed_hosts),
        };
        if !host_ok {
            return Err("HOST_NOT_ALLOWED");
        }
        if self.transport == Transport::Proxied && !forwarded_https(headers) {
            return Err("TLS_REQUIRED");
        }
        Ok(())
    }
}

/// Paths owned by the authorization server and the MCP resource.
fn guarded(path: &str) -> bool {
    path == "/oauth"
        || path.starts_with("/oauth/")
        || path == "/.well-known/oauth-authorization-server"
        || path == "/.well-known/oauth-protected-resource/mcp"
        || path == "/mcp"
}

/// Refuse OAuth / MCP requests whose `Host` or forwarded scheme breaks the policy.
pub(crate) async fn oauth_ingress_guard(
    State(ingress): State<Arc<OAuthIngress>>,
    request: Request,
    next: Next,
) -> Response {
    if guarded(request.uri().path()) {
        if let Err(reason) = ingress.check(&request) {
            tracing::warn!(reason, path = request.uri().path(), "oauth ingress refused");
            return (StatusCode::FORBIDDEN, Json(serde_json::json!({ "error": reason })))
                .into_response();
        }
    }
    next.run(request).await
}
