use domain_interface::AuthenticatedActor;

use crate::{
    domain::{
        error::AiError,
        settings::{parse_settings_update, SettingsView},
    },
    handlers::{log_ai_outcome, log_result, AiApiState},
};

pub async fn get_settings(state: &AiApiState) -> Result<SettingsView, AiError> {
    let result = match state.store.get().await {
        Ok(Some(record)) => Ok(record.view(state.config.key_storage_available())),
        Ok(None) => Ok(SettingsView::default_view(
            state.config.key_storage_available(),
        )),
        Err(error) => Err(error),
    };
    match &result {
        Ok(view) => log_ai_outcome(view.provider.as_str(), None, "ok", None),
        Err(error) => {
            let code = crate::domain::response::ErrorResponse::from_ai_error(error)
                .body
                .error_code;
            log_ai_outcome("unknown", None, "error", Some(&code));
        }
    }
    result
}

pub async fn update_settings(
    state: &AiApiState,
    actor: &AuthenticatedActor,
    body: &[u8],
) -> Result<SettingsView, AiError> {
    let update = match parse_settings_update(body) {
        Ok(update) => update,
        Err(error) => return log_result("unknown", None, Err(error)),
    };
    let validated = match update.validate(state.config.transport()) {
        Ok(validated) => validated,
        Err(error) => return log_result("unknown", None, Err(error)),
    };
    let provider = validated.provider.as_str();

    let existing = match state.store.get().await {
        Ok(existing) => existing,
        Err(error) => return log_result(provider, None, Err(error)),
    };
    let resolved = validated.resolve_settings(existing.as_ref().map(|record| &record.settings));

    let sealed = match validated.new_api_key.as_deref() {
        None => None,
        Some(api_key) => {
            let Some(cipher) = state.cipher.as_ref() else {
                return log_result(provider, None, Err(AiError::KeyUnavailable));
            };
            match cipher.seal(api_key.as_bytes()) {
                Ok(sealed) => Some(sealed),
                Err(error) => return log_result(provider, None, Err(error)),
            }
        }
    };

    let saved = match state.store.save(actor, &resolved, sealed.as_ref()).await {
        Ok(saved) => saved,
        Err(error) => return log_result(provider, None, Err(error)),
    };
    log_result(
        provider,
        None,
        Ok(saved.view(state.config.key_storage_available())),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        domain::settings::AI_PROVIDER_KEY_CONTEXT,
        handlers::test_support::{
            self, sealed_api_key, settings_record, test_actor, test_state, FakeLimiter, FakeStore,
        },
        ports::CredentialCipher,
    };
    use std::sync::Arc;

    fn state_with(
        store: FakeStore,
        cipher: bool,
        config_available: bool,
    ) -> (AiApiState, Arc<FakeStore>) {
        let store = Arc::new(store);
        let state = test_state(
            store.clone(),
            Arc::new(FakeLimiter::new(10, 30)),
            None,
            test_support::test_config(config_available),
            cipher,
        );
        (state, store)
    }

    #[tokio::test]
    async fn settings_get_hides_credential_material() {
        let store = FakeStore::with_record(settings_record(Some("sk-hidden-secret"), "gpt-5"));
        let (state, _) = state_with(store, true, true);
        let view = get_settings(&state).await.expect("view");
        assert!(view.has_credential);
        assert_eq!(view.credential_key_id.as_deref(), Some("ai-key-1"));
        assert!(view.key_storage_available);
        let json = serde_json::to_string(&view).expect("json");
        let record = state.store.get().await.expect("get").expect("record");
        let ciphertext = record.credential.expect("sealed").ciphertext_base64;
        assert!(!json.contains("sk-hidden-secret"));
        assert!(!json.contains(&ciphertext));
    }

    #[tokio::test]
    async fn settings_get_defaults_metadata_when_row_absent() {
        let (state, _) = state_with(FakeStore::empty(), false, false);
        let view = get_settings(&state).await.expect("view");
        assert_eq!(view.provider.as_str(), "openai");
        assert_eq!(view.endpoint_url, "https://api.openai.com/v1");
        assert!(!view.has_credential);
        assert!(!view.key_storage_available);
    }

    #[tokio::test]
    async fn settings_put_seals_new_key_and_blank_key_keeps_existing() {
        let (state, store) = state_with(FakeStore::empty(), true, true);
        let actor = test_actor("admin-1");
        let body = serde_json::json!({
            "provider": "openai",
            "endpointUrl": "https://api.openai.com/",
            "model": " gpt-5 ",
            "apiKey": "sk-first-secret"
        });
        let view = update_settings(&state, &actor, body.to_string().as_bytes())
            .await
            .expect("update");
        assert!(view.has_credential);
        assert_eq!(view.model, "gpt-5");
        let saved = store.record().expect("saved");
        let sealed = saved.credential.clone().expect("credential");
        let opened = crate::infra::secret_cipher::SecretCryptoCipher::new(
            test_support::test_key_ring().clone(),
        )
        .open(&sealed)
        .expect("open");
        assert_eq!(opened, b"sk-first-secret");
        let ciphertext_before = sealed.ciphertext_base64;

        // Blank key keeps existing credential metadata and ciphertext.
        let body = serde_json::json!({
            "provider": "anthropic",
            "endpointUrl": "https://api.anthropic.com",
            "apiKey": "   "
        });
        let view = update_settings(&state, &actor, body.to_string().as_bytes())
            .await
            .expect("update profile");
        assert_eq!(view.provider.as_str(), "anthropic");
        assert_eq!(view.model, "gpt-5", "absent model keeps existing");
        assert!(view.has_credential);
        let saved = store.record().expect("saved");
        assert_eq!(
            saved.credential.expect("kept").ciphertext_base64,
            ciphertext_before
        );

        // Present empty model clears it.
        let body = serde_json::json!({
            "provider": "anthropic",
            "endpointUrl": "https://api.anthropic.com",
            "model": ""
        });
        let view = update_settings(&state, &actor, body.to_string().as_bytes())
            .await
            .expect("clear model");
        assert_eq!(view.model, "");
    }

    #[tokio::test]
    async fn settings_put_with_unavailable_key_fails_closed_without_write() {
        let (state, store) = state_with(FakeStore::empty(), false, false);
        let actor = test_actor("admin-1");
        let body = serde_json::json!({
            "provider": "openai",
            "endpointUrl": "https://api.openai.com/v1",
            "apiKey": "sk-cannot-seal"
        });
        assert_eq!(
            update_settings(&state, &actor, body.to_string().as_bytes()).await,
            Err(AiError::KeyUnavailable)
        );
        assert_eq!(store.saves.load(std::sync::atomic::Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn settings_put_rejects_malformed_unknown_and_invalid_values() {
        let (state, store) = state_with(FakeStore::empty(), true, true);
        let actor = test_actor("admin-1");
        for body in [
            b"not json".as_slice(),
            br#"{"provider":"openai","endpointUrl":"https://api.openai.com/v1","extra":1}"#,
            br#"{"provider":"openai","endpointUrl":"http://169.254.169.254/latest"}"#,
            br#"{"provider":"openai","endpointUrl":"https://api.openai.com/v1","model":"bad model"}"#,
        ] {
            assert!(matches!(
                update_settings(&state, &actor, body).await,
                Err(AiError::Validation(_))
            ));
        }
        assert_eq!(store.saves.load(std::sync::atomic::Ordering::SeqCst), 0);
    }

    #[test]
    fn sealed_helper_context_matches_settings_constant() {
        let sealed = sealed_api_key("value");
        assert_eq!(sealed.key_id, test_support::TEST_KEY_ID);
        assert!(test_support::test_key_ring()
            .open(AI_PROVIDER_KEY_CONTEXT, &sealed)
            .is_ok());
    }
}
