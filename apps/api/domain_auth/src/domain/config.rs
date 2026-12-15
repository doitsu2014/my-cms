//! OAuth / MCP configuration, read once per router build (R5).
//!
//! This is the only module of the authorization server that reads the environment. Role
//! lookup is deliberately not part of it: the role lookup reads its own env per
//! call (R5 exception 1).

use std::net::IpAddr;
use std::sync::Arc;

use crate::domain::secrets::{validate_oauth_issuer, OAuthSecretKey};
use crate::SupabaseAuthConfig;

pub const SCOPE_MCP_READ: &str = "mcp:read";
/// Scope of the admin site's tokens (first-party `cms-admin`); not advertised for `/mcp`.
pub const SCOPE_CMS_API: &str = "cms:api";
pub const CODE_TTL_SECS: i64 = 600;
pub const ACCESS_TTL_SECS: i64 = 3600;
pub const REFRESH_TTL_SECS: i64 = 8 * 3600;

const DEFAULT_LOGIN_URL: &str = "/admin/login";
const DEFAULT_RATE_LIMIT_PER_MINUTE: usize = 30;

/// Snapshot of the authorization-server settings.
#[derive(Clone)]
pub struct OAuthConfig {
    /// `OAUTH_ISSUER` without a trailing slash.
    pub issuer: String,
    /// `scheme://host[:port]` of the issuer.
    pub issuer_origin: String,
    /// `MCP_RESOURCE_URL`, the only resource this server issues tokens for.
    pub resource_url: String,
    /// `CMS_API_RESOURCE_URL` (default `OAUTH_ISSUER`): the audience of admin API tokens.
    pub api_resource_url: String,
    /// The origin the web admin runs on: the origin of an absolute `OAUTH_LOGIN_URL`,
    /// else the issuer origin (same-origin deployment).
    pub web_origin: String,
    /// `<issuer>/.well-known/oauth-protected-resource/mcp`.
    pub resource_metadata_url: String,
    /// `OAUTH_LOGIN_URL` or `/admin/login`.
    pub login_url: String,
    /// Cookies carry `Secure` (issuer is https).
    pub secure_cookies: bool,
    /// The bind is proxied (non-loopback `HOST`): the rightmost `X-Forwarded-For`
    /// entry is the client address.
    pub trust_forwarded_for: bool,
    pub rate_limit_per_minute: usize,
    pub key: Arc<OAuthSecretKey>,
    /// `MCP_MUTATIONS_ENABLED`, parsed once with [`mutation_policy`].
    pub mutations_enabled: bool,
    /// GoTrue JWT validation settings (`SUPABASE_URL`, `SUPABASE_JWT_SECRET`,
    /// `AUTHORIZATION_AUDIENCE`).
    pub gotrue: SupabaseAuthConfig,
}

impl std::fmt::Debug for OAuthConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OAuthConfig")
            .field("issuer", &self.issuer)
            .field("resource_url", &self.resource_url)
            .field("api_resource_url", &self.api_resource_url)
            .field("web_origin", &self.web_origin)
            .field("login_url", &self.login_url)
            .field("secure_cookies", &self.secure_cookies)
            .field("trust_forwarded_for", &self.trust_forwarded_for)
            .field("rate_limit_per_minute", &self.rate_limit_per_minute)
            .field("mutations_enabled", &self.mutations_enabled)
            .field("key", &self.key)
            .field("gotrue_jwt_secret", &"[REDACTED]")
            .finish()
    }
}

/// Why the OAuth configuration could not be built.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OAuthConfigError {
    MissingEnv(&'static str),
    Invalid(String),
}

impl std::fmt::Display for OAuthConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MissingEnv(name) => write!(f, "missing required env var {name}"),
            Self::Invalid(reason) => f.write_str(reason),
        }
    }
}

impl std::error::Error for OAuthConfigError {}

fn is_loopback_bind(host: &str) -> bool {
    host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

fn origin_of(url: &reqwest::Url) -> String {
    url.origin().ascii_serialization()
}

/// Resource URL (`name`) must parse and, behind a proxy, be https.
fn validate_resource(name: &str, resource: &str, proxied: bool) -> Result<(), OAuthConfigError> {
    let url = reqwest::Url::parse(resource)
        .map_err(|_| OAuthConfigError::Invalid(format!("{name} is not a valid URL")))?;
    match url.scheme() {
        "https" => Ok(()),
        "http" if !proxied => Ok(()),
        _ => Err(OAuthConfigError::Invalid(format!(
            "{name} must be https when the gateway is proxied"
        ))),
    }
}

/// The origin of an absolute login URL, else the issuer origin.
fn web_origin_of(login_url: &str, issuer_origin: &str) -> String {
    reqwest::Url::parse(login_url)
        .map(|u| origin_of(&u))
        .unwrap_or_else(|_| issuer_origin.to_string())
}

impl OAuthConfig {
    /// Read the configuration from the process environment.
    pub fn from_env() -> Result<Self, OAuthConfigError> {
        Self::from_lookup(|name| std::env::var(name).ok())
    }

    /// Read the configuration through `lookup` (tests pass a map).
    pub fn from_lookup<F>(lookup: F) -> Result<Self, OAuthConfigError>
    where
        F: Fn(&str) -> Option<String>,
    {
        let required = |name: &'static str| lookup(name).ok_or(OAuthConfigError::MissingEnv(name));
        let issuer = required("OAUTH_ISSUER")?.trim_end_matches('/').to_string();
        let resource_url = required("MCP_RESOURCE_URL")?;
        let jwt_secret = required("SUPABASE_JWT_SECRET")?;
        required("OAUTH_SECRET_KEY")?;
        let supabase_url = lookup("SUPABASE_URL").unwrap_or_default();
        validate_oauth_issuer(&issuer, &supabase_url)
            .map_err(|e| OAuthConfigError::Invalid(e.into()))?;
        let issuer_url = reqwest::Url::parse(&issuer)
            .map_err(|_| OAuthConfigError::Invalid("OAUTH_ISSUER is not a valid URL".into()))?;
        let bind = lookup("HOST").unwrap_or_else(|| "127.0.0.1".to_string());
        let proxied = !is_loopback_bind(&bind);
        if proxied && issuer_url.scheme() != "https" {
            return Err(OAuthConfigError::Invalid(
                "OAUTH_ISSUER must be https when the gateway is proxied".into(),
            ));
        }
        validate_resource("MCP_RESOURCE_URL", &resource_url, proxied)?;
        let api_resource_url = lookup("CMS_API_RESOURCE_URL").unwrap_or_else(|| issuer.clone());
        validate_resource("CMS_API_RESOURCE_URL", &api_resource_url, proxied)?;
        if api_resource_url == resource_url {
            return Err(OAuthConfigError::Invalid(
                "CMS_API_RESOURCE_URL must differ from MCP_RESOURCE_URL".into(),
            ));
        }
        let key = oauth_key_from_lookup(&lookup).map_err(|e| OAuthConfigError::Invalid(e.into()))?;
        let mutations_enabled = mutation_policy(lookup("MCP_MUTATIONS_ENABLED").as_deref())
            .map_err(|e| OAuthConfigError::Invalid(e.into()))?;
        let rate_limit_per_minute = lookup("OAUTH_RATE_LIMIT_PER_MINUTE")
            .and_then(|s| s.parse().ok())
            .unwrap_or(DEFAULT_RATE_LIMIT_PER_MINUTE);
        let issuer_origin = origin_of(&issuer_url);
        let login_url = lookup("OAUTH_LOGIN_URL").unwrap_or_else(|| DEFAULT_LOGIN_URL.to_string());
        Ok(Self {
            web_origin: web_origin_of(&login_url, &issuer_origin),
            api_resource_url,
            issuer_origin,
            resource_metadata_url: format!("{issuer}/.well-known/oauth-protected-resource/mcp"),
            secure_cookies: issuer_url.scheme() == "https",
            login_url,
            trust_forwarded_for: proxied,
            rate_limit_per_minute,
            mutations_enabled,
            key: Arc::new(key),
            gotrue: SupabaseAuthConfig {
                supabase_url,
                jwt_secret,
                expected_audience: lookup("AUTHORIZATION_AUDIENCE")
                    .unwrap_or_else(|| "authenticated".to_string()),
                required_roles: vec![],
            },
            issuer,
            resource_url,
        })
    }
}

/// Reviewed mutation policy: unset/`false` keep writes off; `true` is a valid
/// operator choice after human sign-off. Malformed values fail closed.
pub fn mutation_policy(value: Option<&str>) -> Result<bool, &'static str> {
    match value {
        None | Some("false") => Ok(false),
        Some("true") => Ok(true),
        Some(_) => Err("MCP_MUTATIONS_ENABLED must be false or true"),
    }
}

/// Build the AS HMAC key from env. Fails if missing, short, or reused.
pub fn oauth_key_from_env() -> Result<OAuthSecretKey, &'static str> {
    oauth_key_from_lookup(&|name: &str| std::env::var(name).ok())
}

fn oauth_key_from_lookup<F>(lookup: &F) -> Result<OAuthSecretKey, &'static str>
where
    F: Fn(&str) -> Option<String>,
{
    let key = lookup("OAUTH_SECRET_KEY").ok_or("missing OAUTH_SECRET_KEY")?;
    let legacy = lookup("MCP_CREDENTIAL_HMAC_KEY").unwrap_or_default();
    let gotrue = lookup("SUPABASE_JWT_SECRET").unwrap_or_default();
    OAuthSecretKey::new(key.as_bytes(), legacy.as_bytes(), gotrue.as_bytes())
}

/// The first of `names` that is unset.
pub fn check_required_env(names: &[&'static str]) -> Result<(), &'static str> {
    match names.iter().find(|name| std::env::var(name).is_err()) {
        Some(name) => Err(name),
        None => Ok(()),
    }
}

/// An https configuration for unit tests; `proxied` picks a non-loopback bind.
#[cfg(test)]
pub(crate) fn test_config(proxied: bool) -> OAuthConfig {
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn base() -> HashMap<&'static str, String> {
        HashMap::from([
            ("OAUTH_ISSUER", "http://127.0.0.1:8989/".to_string()),
            ("MCP_RESOURCE_URL", "http://127.0.0.1:8989/mcp".to_string()),
            ("SUPABASE_JWT_SECRET", "gotrue-jwt-secret-not-oauth-key!!".to_string()),
            ("OAUTH_SECRET_KEY", "oauth-secret-key-32-bytes-minimum!".to_string()),
            ("SUPABASE_URL", "http://127.0.0.1:54321".to_string()),
        ])
    }

    fn build(env: &HashMap<&'static str, String>) -> Result<OAuthConfig, OAuthConfigError> {
        OAuthConfig::from_lookup(|k| env.get(k).cloned())
    }

    #[test]
    fn loopback_defaults() {
        let cfg = build(&base()).unwrap();
        assert_eq!(cfg.issuer, "http://127.0.0.1:8989");
        assert_eq!(cfg.issuer_origin, "http://127.0.0.1:8989");
        assert_eq!(
            cfg.resource_metadata_url,
            "http://127.0.0.1:8989/.well-known/oauth-protected-resource/mcp"
        );
        assert_eq!(cfg.login_url, "/admin/login");
        assert!(!cfg.secure_cookies);
        assert!(!cfg.trust_forwarded_for);
        assert_eq!(cfg.rate_limit_per_minute, 30);
        assert_eq!(cfg.gotrue.expected_audience, "authenticated");
    }

    #[test]
    fn missing_resource_url_has_no_loopback_fallback() {
        let mut env = base();
        env.remove("MCP_RESOURCE_URL");
        assert_eq!(build(&env).unwrap_err(), OAuthConfigError::MissingEnv("MCP_RESOURCE_URL"));
    }

    #[test]
    fn proxied_bind_requires_https_issuer_and_resource() {
        let mut env = base();
        env.insert("HOST", "0.0.0.0".into());
        env.insert("OAUTH_ISSUER", "http://cms.example".into());
        let err = build(&env).unwrap_err().to_string();
        assert!(err.contains("OAUTH_ISSUER"), "{err}");
        env.insert("OAUTH_ISSUER", "https://cms.example".into());
        env.insert("MCP_RESOURCE_URL", "http://cms.example/mcp".into());
        let err = build(&env).unwrap_err().to_string();
        assert!(err.contains("MCP_RESOURCE_URL"), "{err}");
        env.insert("MCP_RESOURCE_URL", "https://cms.example/mcp".into());
        let cfg = build(&env).unwrap();
        assert!(cfg.secure_cookies);
        assert!(cfg.trust_forwarded_for);
        assert_eq!(cfg.issuer_origin, "https://cms.example");
    }

    #[test]
    fn mutations_flag_is_one_definition_and_fails_closed() {
        let mut env = base();
        assert!(!build(&env).unwrap().mutations_enabled);
        env.insert("MCP_MUTATIONS_ENABLED", "true".into());
        assert!(build(&env).unwrap().mutations_enabled);
        env.insert("MCP_MUTATIONS_ENABLED", "TRUE".into());
        assert_eq!(
            build(&env).unwrap_err().to_string(),
            "MCP_MUTATIONS_ENABLED must be false or true"
        );
    }

    #[test]
    fn api_resource_defaults_to_issuer_and_must_differ_from_mcp() {
        let cfg = build(&base()).unwrap();
        assert_eq!(cfg.api_resource_url, "http://127.0.0.1:8989");
        let mut env = base();
        env.insert("CMS_API_RESOURCE_URL", "http://127.0.0.1:8989/mcp".into());
        let err = build(&env).unwrap_err().to_string();
        assert!(err.contains("CMS_API_RESOURCE_URL must differ"), "{err}");
        let mut env = base();
        env.insert("HOST", "0.0.0.0".into());
        env.insert("OAUTH_ISSUER", "https://cms.example".into());
        env.insert("MCP_RESOURCE_URL", "https://cms.example/mcp".into());
        env.insert("CMS_API_RESOURCE_URL", "http://cms.example/api".into());
        let err = build(&env).unwrap_err().to_string();
        assert!(err.contains("CMS_API_RESOURCE_URL must be https"), "{err}");
    }

    #[test]
    fn web_origin_follows_an_absolute_login_url() {
        assert_eq!(build(&base()).unwrap().web_origin, "http://127.0.0.1:8989");
        let mut env = base();
        env.insert("OAUTH_LOGIN_URL", "https://admin.example.com/admin/login".into());
        assert_eq!(build(&env).unwrap().web_origin, "https://admin.example.com");
    }

    #[test]
    fn debug_redacts_secrets() {
        let shown = format!("{:?}", build(&base()).unwrap());
        assert!(!shown.contains("gotrue-jwt-secret-not-oauth-key!!"));
        assert!(!shown.contains("oauth-secret-key-32-bytes-minimum!"));
    }
}
