//! MCP resource configuration, read once per router build (R5).

use std::sync::Arc;

use domain_auth::oauth::OAuthConfig;

use crate::credentials::hmac_key_from_env;

/// OAuth settings (resource URL, metadata URL, OAuth key) plus the legacy `mcp_`
/// credential HMAC key.
#[derive(Clone)]
pub struct McpConfig {
    pub oauth: Arc<OAuthConfig>,
    pub hmac_key: Vec<u8>,
}

impl std::fmt::Debug for McpConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("McpConfig")
            .field("oauth", &self.oauth)
            .field("hmac_key", &"[REDACTED]")
            .finish()
    }
}

impl McpConfig {
    /// Build from the process environment.
    pub fn from_env() -> Result<Self, String> {
        let oauth = OAuthConfig::from_env().map_err(|e| e.to_string())?;
        let hmac_key = hmac_key_from_env()?;
        Ok(Self {
            oauth: Arc::new(oauth),
            hmac_key,
        })
    }
}
