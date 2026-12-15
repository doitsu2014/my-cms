//! MCP resource configuration, read once per router build (R5, R7). The only module of
//! this crate that reads the environment.

use std::sync::Arc;

use domain_auth::oauth::OAuthConfig;

/// OAuth settings (resource URL, metadata URL, OAuth key), the legacy `mcp_`
/// credential HMAC key and the reviewed mutation flag.
#[derive(Clone)]
pub struct McpConfig {
    pub oauth: Arc<OAuthConfig>,
    pub hmac_key: Vec<u8>,
    /// `MCP_MUTATIONS_ENABLED`, parsed once (`domain_auth::oauth::mutation_policy`).
    pub mutations_enabled: bool,
}

impl std::fmt::Debug for McpConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("McpConfig")
            .field("oauth", &self.oauth)
            .field("hmac_key", &"[REDACTED]")
            .field("mutations_enabled", &self.mutations_enabled)
            .finish()
    }
}

impl McpConfig {
    /// Build from the process environment.
    pub fn from_env() -> Result<Self, String> {
        Self::from_lookup(|name| std::env::var(name).ok())
    }

    /// Build through `lookup` (tests pass a map).
    pub fn from_lookup<F>(lookup: F) -> Result<Self, String>
    where
        F: Fn(&str) -> Option<String>,
    {
        let hmac_key = hmac_key_from_lookup(&lookup)?;
        let oauth = OAuthConfig::from_lookup(&lookup).map_err(|e| e.to_string())?;
        Ok(Self {
            mutations_enabled: oauth.mutations_enabled,
            oauth: Arc::new(oauth),
            hmac_key,
        })
    }
}

/// `MCP_CREDENTIAL_HMAC_KEY`: set, not blank, and different from `SUPABASE_JWT_SECRET`.
pub fn hmac_key_from_env() -> Result<Vec<u8>, String> {
    hmac_key_from_lookup(|name| std::env::var(name).ok())
}

fn hmac_key_from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Result<Vec<u8>, String> {
    let key = lookup("MCP_CREDENTIAL_HMAC_KEY")
        .ok_or_else(|| "MCP_CREDENTIAL_HMAC_KEY must be set".to_string())?;
    if key.trim().is_empty() {
        return Err("MCP_CREDENTIAL_HMAC_KEY must not be empty".into());
    }
    if lookup("SUPABASE_JWT_SECRET").as_deref() == Some(key.as_str()) {
        return Err("MCP_CREDENTIAL_HMAC_KEY must differ from SUPABASE_JWT_SECRET".into());
    }
    Ok(key.into_bytes())
}

/// The first of `names` that is unset.
pub fn check_required_env(names: &[&'static str]) -> Result<(), &'static str> {
    match names.iter().find(|name| std::env::var(name).is_err()) {
        Some(name) => Err(name),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn base() -> HashMap<&'static str, String> {
        HashMap::from([
            ("OAUTH_ISSUER", "http://127.0.0.1:8989".to_string()),
            ("MCP_RESOURCE_URL", "http://127.0.0.1:8989/mcp".to_string()),
            (
                "SUPABASE_JWT_SECRET",
                "gotrue-jwt-secret-not-oauth-key!!".to_string(),
            ),
            (
                "OAUTH_SECRET_KEY",
                "oauth-secret-key-32-bytes-minimum!".to_string(),
            ),
            (
                "MCP_CREDENTIAL_HMAC_KEY",
                "mcp-credential-hmac-key-32b-min!!".to_string(),
            ),
        ])
    }

    fn build(env: &HashMap<&'static str, String>) -> Result<McpConfig, String> {
        McpConfig::from_lookup(|k| env.get(k).cloned())
    }

    #[test]
    fn hmac_key_rules_keep_their_messages() {
        let mut env = base();
        env.remove("MCP_CREDENTIAL_HMAC_KEY");
        assert_eq!(
            build(&env).unwrap_err(),
            "MCP_CREDENTIAL_HMAC_KEY must be set"
        );
        env.insert("MCP_CREDENTIAL_HMAC_KEY", "   ".into());
        assert_eq!(
            build(&env).unwrap_err(),
            "MCP_CREDENTIAL_HMAC_KEY must not be empty"
        );
        env.insert(
            "MCP_CREDENTIAL_HMAC_KEY",
            env["SUPABASE_JWT_SECRET"].clone(),
        );
        assert_eq!(
            build(&env).unwrap_err(),
            "MCP_CREDENTIAL_HMAC_KEY must differ from SUPABASE_JWT_SECRET"
        );
        let ok = build(&base()).unwrap();
        assert_eq!(ok.hmac_key, b"mcp-credential-hmac-key-32b-min!!".to_vec());
    }

    #[test]
    fn mutation_flag_is_parsed_once_and_fails_closed() {
        let mut env = base();
        assert!(!build(&env).unwrap().mutations_enabled);
        env.insert("MCP_MUTATIONS_ENABLED", "false".into());
        assert!(!build(&env).unwrap().mutations_enabled);
        env.insert("MCP_MUTATIONS_ENABLED", "true".into());
        assert!(build(&env).unwrap().mutations_enabled);
        env.insert("MCP_MUTATIONS_ENABLED", "bogus".into());
        assert_eq!(
            build(&env).unwrap_err(),
            "MCP_MUTATIONS_ENABLED must be false or true"
        );
    }
}
