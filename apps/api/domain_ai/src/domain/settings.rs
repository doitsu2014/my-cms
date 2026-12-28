//! Provider settings types, validation and public metadata projection.

use chrono::{DateTime, FixedOffset};
use secret_crypto::SealedSecret;
use serde::{Deserialize, Serialize};

use crate::domain::error::AiError;
use crate::domain::provider::{is_valid_model_id, normalize_endpoint, Provider, Transport};

pub const AI_PROVIDER_KEY_CONTEXT: &str = "ai.provider_settings:1:api_key";
pub const MAX_API_KEY_BYTES: usize = 4096;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderSettings {
    pub provider: Provider,
    pub endpoint_url: String,
    pub model: String,
}

impl Default for ProviderSettings {
    fn default() -> Self {
        Self {
            provider: Provider::OpenAi,
            endpoint_url: Provider::OpenAi.default_endpoint().to_owned(),
            model: String::new(),
        }
    }
}

/// One persisted settings row, including the sealed credential metadata (never plaintext).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderSettingsRecord {
    pub settings: ProviderSettings,
    pub credential: Option<SealedSecret>,
    pub credential_updated_at: Option<DateTime<FixedOffset>>,
    pub updated_at: DateTime<FixedOffset>,
    pub updated_by: String,
}

impl ProviderSettingsRecord {
    /// Public metadata for administrators: never includes ciphertext or key material.
    pub fn view(&self, key_storage_available: bool) -> SettingsView {
        SettingsView {
            provider: self.settings.provider,
            endpoint_url: self.settings.endpoint_url.clone(),
            model: self.settings.model.clone(),
            has_credential: self.credential.is_some(),
            credential_key_id: self.credential.as_ref().map(|sealed| sealed.key_id.clone()),
            credential_updated_at: self.credential_updated_at,
            key_storage_available,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsView {
    pub provider: Provider,
    pub endpoint_url: String,
    pub model: String,
    pub has_credential: bool,
    pub credential_key_id: Option<String>,
    pub credential_updated_at: Option<DateTime<FixedOffset>>,
    pub key_storage_available: bool,
}

impl SettingsView {
    pub fn default_view(key_storage_available: bool) -> Self {
        Self {
            provider: Provider::OpenAi,
            endpoint_url: Provider::OpenAi.default_endpoint().to_owned(),
            model: String::new(),
            has_credential: false,
            credential_key_id: None,
            credential_updated_at: None,
            key_storage_available,
        }
    }
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SettingsUpdate {
    pub provider: Provider,
    pub endpoint_url: String,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub api_key: Option<String>,
}

impl std::fmt::Debug for SettingsUpdate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SettingsUpdate")
            .field("provider", &self.provider)
            .field("endpoint_url", &self.endpoint_url)
            .field("model", &self.model)
            .field("api_key", &self.api_key.as_ref().map(|_| "<redacted>"))
            .finish()
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct ValidatedSettingsUpdate {
    pub provider: Provider,
    pub endpoint_url: String,
    /// `None` keeps the existing model; `Some("")` clears it; `Some(model)` sets it.
    pub model: Option<String>,
    /// Trimmed, non-blank new API key held in memory only.
    pub new_api_key: Option<String>,
}

impl std::fmt::Debug for ValidatedSettingsUpdate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ValidatedSettingsUpdate")
            .field("provider", &self.provider)
            .field("endpoint_url", &self.endpoint_url)
            .field("model", &self.model)
            .field(
                "new_api_key",
                &self.new_api_key.as_ref().map(|_| "<redacted>"),
            )
            .finish()
    }
}

impl SettingsUpdate {
    /// Validates provider endpoint, model and optional write-only API key.
    pub fn validate(&self, transport: Transport) -> Result<ValidatedSettingsUpdate, AiError> {
        let endpoint_url = normalize_endpoint(self.provider, &self.endpoint_url, transport)
            .map_err(|_| AiError::Validation("The provider endpoint URL is invalid."))?;
        let model = match &self.model {
            None => None,
            Some(raw) => {
                let trimmed = raw.trim();
                if trimmed.is_empty() {
                    Some(String::new())
                } else if is_valid_model_id(trimmed) {
                    Some(trimmed.to_owned())
                } else {
                    return Err(AiError::Validation(
                        "The model identifier must be 1 to 128 characters using letters, digits, and . _ : / @ -.",
                    ));
                }
            }
        };
        let new_api_key = match &self.api_key {
            None => None,
            Some(raw) => {
                let trimmed = raw.trim();
                if trimmed.is_empty() {
                    None
                } else if trimmed.len() > MAX_API_KEY_BYTES {
                    return Err(AiError::Validation("The API key is too long."));
                } else {
                    Some(trimmed.to_owned())
                }
            }
        };
        Ok(ValidatedSettingsUpdate {
            provider: self.provider,
            endpoint_url,
            model,
            new_api_key,
        })
    }
}

impl ValidatedSettingsUpdate {
    /// Resolves the concrete settings to persist, keeping the existing model when absent.
    pub fn resolve_settings(&self, existing: Option<&ProviderSettings>) -> ProviderSettings {
        let model = self
            .model
            .clone()
            .unwrap_or_else(|| existing.map(|s| s.model.clone()).unwrap_or_default());
        ProviderSettings {
            provider: self.provider,
            endpoint_url: self.endpoint_url.clone(),
            model,
        }
    }
}

/// Parses a settings JSON body mapping unknown fields and malformed JSON to validation errors.
pub fn parse_settings_update(body: &[u8]) -> Result<SettingsUpdate, AiError> {
    serde_json::from_slice(body)
        .map_err(|_| AiError::Validation("The provider settings payload is invalid."))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::provider::MAX_MODEL_ID_LEN;
    use chrono::Utc;
    use secret_crypto::MasterKey;

    fn update(json: serde_json::Value) -> Result<SettingsUpdate, AiError> {
        parse_settings_update(json.to_string().as_bytes())
    }

    #[test]
    fn settings_update_accepts_valid_payload_and_keeps_blank_key() {
        let parsed = update(serde_json::json!({
            "provider": "openai",
            "endpointUrl": "https://api.openai.com/",
            "model": " gpt-5 ",
            "apiKey": "   "
        }))
        .expect("parse");
        let validated = parsed.validate(Transport::Proxied).expect("valid");
        assert_eq!(validated.provider, Provider::OpenAi);
        assert_eq!(validated.endpoint_url, "https://api.openai.com/v1");
        assert_eq!(validated.model.as_deref(), Some("gpt-5"));
        assert!(validated.new_api_key.is_none());
    }

    #[test]
    fn settings_update_denies_unknown_fields_and_invalid_provider() {
        assert!(update(serde_json::json!({
            "provider": "openai",
            "endpointUrl": "https://api.openai.com/v1",
            "extra": true
        }))
        .is_err());
        assert!(update(serde_json::json!({
            "provider": "other",
            "endpointUrl": "https://api.openai.com/v1"
        }))
        .is_err());
        assert!(parse_settings_update(b"not json").is_err());
    }

    #[test]
    fn settings_validation_rejects_bad_endpoint_model_and_long_key() {
        let bad_endpoint = SettingsUpdate {
            provider: Provider::OpenAi,
            endpoint_url: "http://169.254.169.254/latest".into(),
            model: None,
            api_key: None,
        };
        assert!(matches!(
            bad_endpoint.validate(Transport::Proxied),
            Err(AiError::Validation(_))
        ));
        let bad_model = SettingsUpdate {
            provider: Provider::OpenAi,
            endpoint_url: "https://api.openai.com/v1".into(),
            model: Some("bad model".into()),
            api_key: None,
        };
        assert!(matches!(
            bad_model.validate(Transport::Proxied),
            Err(AiError::Validation(_))
        ));
        let long_model = SettingsUpdate {
            provider: Provider::OpenAi,
            endpoint_url: "https://api.openai.com/v1".into(),
            model: Some("a".repeat(MAX_MODEL_ID_LEN + 1)),
            api_key: None,
        };
        assert!(matches!(
            long_model.validate(Transport::Proxied),
            Err(AiError::Validation(_))
        ));
        let long_key = SettingsUpdate {
            provider: Provider::OpenAi,
            endpoint_url: "https://api.openai.com/v1".into(),
            model: None,
            api_key: Some("k".repeat(MAX_API_KEY_BYTES + 1)),
        };
        assert!(matches!(
            long_key.validate(Transport::Proxied),
            Err(AiError::Validation(_))
        ));
    }

    #[test]
    fn absent_model_keeps_existing_and_empty_model_clears() {
        let existing = ProviderSettings {
            provider: Provider::OpenAi,
            endpoint_url: "https://api.openai.com/v1".into(),
            model: "gpt-existing".into(),
        };
        let keep = SettingsUpdate {
            provider: Provider::Anthropic,
            endpoint_url: "https://api.anthropic.com".into(),
            model: None,
            api_key: None,
        }
        .validate(Transport::Proxied)
        .expect("valid")
        .resolve_settings(Some(&existing));
        assert_eq!(keep.provider, Provider::Anthropic);
        assert_eq!(keep.model, "gpt-existing");

        let clear = SettingsUpdate {
            provider: Provider::Anthropic,
            endpoint_url: "https://api.anthropic.com".into(),
            model: Some("   ".into()),
            api_key: None,
        }
        .validate(Transport::Proxied)
        .expect("valid")
        .resolve_settings(Some(&existing));
        assert_eq!(clear.model, "");
    }

    #[test]
    fn settings_view_never_contains_credential_material() {
        let key = MasterKey::from_base64("key-a", "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8=")
            .unwrap();
        let sealed =
            secret_crypto::seal(&key, AI_PROVIDER_KEY_CONTEXT, b"sk-plaintext-secret").unwrap();
        let record = ProviderSettingsRecord {
            settings: ProviderSettings {
                provider: Provider::OpenAi,
                endpoint_url: "https://api.openai.com/v1".into(),
                model: "gpt-5".into(),
            },
            credential: Some(sealed.clone()),
            credential_updated_at: Some(Utc::now().fixed_offset()),
            updated_at: Utc::now().fixed_offset(),
            updated_by: "admin".into(),
        };
        let view = record.view(true);
        assert!(view.has_credential);
        assert_eq!(view.credential_key_id.as_deref(), Some("key-a"));
        let json = serde_json::to_string(&view).unwrap();
        assert!(!json.contains("sk-plaintext-secret"));
        assert!(!json.contains(&sealed.ciphertext_base64));
        assert!(json.contains("\"hasCredential\":true"));
        assert!(json.contains("\"keyStorageAvailable\":true"));
    }

    #[test]
    fn debug_redacts_api_keys() {
        let parsed = update(serde_json::json!({
            "provider": "openai",
            "endpointUrl": "https://api.openai.com/v1",
            "apiKey": "sk-super-secret"
        }))
        .expect("parse");
        let debug = format!("{parsed:?}");
        assert!(debug.contains("<redacted>"));
        assert!(!debug.contains("sk-super-secret"));
        let validated = parsed.validate(Transport::Proxied).expect("valid");
        let debug = format!("{validated:?}");
        assert!(debug.contains("<redacted>"));
        assert!(!debug.contains("sk-super-secret"));
    }
}
