use crate::{
    domain::{error::AiError, response::ModelsResponse},
    handlers::{log_result, AiApiState},
    ports::ProviderTarget,
};

pub async fn fetch_models(state: &AiApiState) -> Result<ModelsResponse, AiError> {
    let record = match state.store.get().await {
        Ok(record) => record,
        Err(error) => return log_result("unknown", None, Err(error)),
    };
    let Some(record) = record else {
        return log_result("unknown", None, Err(AiError::NotConfigured));
    };
    let provider = record.settings.provider.as_str();

    let result = async {
        if record.credential.is_none() {
            return Err(AiError::NotConfigured);
        }
        let Some(cipher) = state.cipher.as_ref() else {
            return Err(AiError::KeyUnavailable);
        };
        let sealed = record.credential.as_ref().ok_or(AiError::NotConfigured)?;
        let key_bytes = cipher.open(sealed)?;
        let api_key = String::from_utf8(key_bytes).map_err(|_| AiError::CredentialUnreadable)?;
        let Some(client) = state.provider.as_ref() else {
            return Err(AiError::ProviderError);
        };
        let target = ProviderTarget {
            provider: record.settings.provider,
            endpoint_url: record.settings.endpoint_url.clone(),
            api_key,
        };
        let mut models = client.list_models(&target).await?;
        models.sort();
        models.dedup();
        Ok(ModelsResponse { models })
    }
    .await;
    log_result(provider, None, result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        handlers::test_support::{
            self, settings_record, test_cipher, test_state, FakeLimiter, FakeProvider, FakeStore,
        },
        ports::SettingsStore,
    };
    use std::sync::Arc;

    #[tokio::test]
    async fn models_require_configured_credential_key_and_decryptable_value() {
        // No credential -> AI_NOT_CONFIGURED, provider never called.
        let provider = Arc::new(FakeProvider::new(Ok(vec![]), Ok("x".into())));
        let state = test_state(
            Arc::new(FakeStore::with_record(settings_record(None, "gpt-5"))),
            Arc::new(FakeLimiter::new(10, 30)),
            Some(provider.clone()),
            test_support::test_config(true),
            true,
        );
        assert_eq!(fetch_models(&state).await, Err(AiError::NotConfigured));
        assert_eq!(
            provider
                .list_calls
                .load(std::sync::atomic::Ordering::SeqCst),
            0
        );

        // Key ring unavailable -> AI_KEY_UNAVAILABLE even with ciphertext present.
        let provider = Arc::new(FakeProvider::new(Ok(vec![]), Ok("x".into())));
        let state = test_state(
            Arc::new(FakeStore::with_record(settings_record(
                Some("sk-key"),
                "gpt-5",
            ))),
            Arc::new(FakeLimiter::new(10, 30)),
            Some(provider.clone()),
            test_support::test_config(true),
            false,
        );
        assert_eq!(fetch_models(&state).await, Err(AiError::KeyUnavailable));
        assert_eq!(
            provider
                .list_calls
                .load(std::sync::atomic::Ordering::SeqCst),
            0
        );

        // Unreadable credential -> AI_CREDENTIAL_UNREADABLE.
        let provider = Arc::new(FakeProvider::new(Ok(vec![]), Ok("x".into())));
        let mut record = settings_record(Some("sk-key"), "gpt-5");
        record.credential.as_mut().expect("cred").key_id = "other-key".into();
        let store = Arc::new(FakeStore::with_record(record));
        let state = test_state(
            store,
            Arc::new(FakeLimiter::new(10, 30)),
            Some(provider.clone()),
            test_support::test_config(true),
            true,
        );
        assert_eq!(
            fetch_models(&state).await,
            Err(AiError::CredentialUnreadable)
        );
        assert_eq!(
            provider
                .list_calls
                .load(std::sync::atomic::Ordering::SeqCst),
            0
        );
    }

    #[tokio::test]
    async fn models_decrypt_key_for_provider_and_return_sorted_deduplicated_list() {
        let provider = Arc::new(FakeProvider::new(
            Ok(vec!["gpt-5".into(), "gpt-4o".into(), "gpt-5".into()]),
            Ok("x".into()),
        ));
        let state = test_state(
            Arc::new(FakeStore::with_record(settings_record(
                Some("sk-key"),
                "gpt-5",
            ))),
            Arc::new(FakeLimiter::new(10, 30)),
            Some(provider.clone()),
            test_support::test_config(true),
            true,
        );
        let response = fetch_models(&state).await.expect("models");
        assert_eq!(
            response.models,
            vec!["gpt-4o".to_string(), "gpt-5".to_string()]
        );
        let target = provider.target().expect("target");
        assert_eq!(target.api_key, "sk-key");
        assert_eq!(target.endpoint_url, "https://api.openai.com/v1");
        assert_eq!(
            provider
                .list_calls
                .load(std::sync::atomic::Ordering::SeqCst),
            1
        );
    }

    #[tokio::test]
    async fn models_provider_failure_is_sanitized() {
        let provider = Arc::new(FakeProvider::new(
            Err(AiError::ProviderError),
            Ok("x".into()),
        ));
        let state = test_state(
            Arc::new(FakeStore::with_record(settings_record(
                Some("sk-key"),
                "gpt-5",
            ))),
            Arc::new(FakeLimiter::new(10, 30)),
            Some(provider),
            test_support::test_config(true),
            true,
        );
        assert_eq!(fetch_models(&state).await, Err(AiError::ProviderError));
    }

    #[tokio::test]
    async fn models_handle_missing_store_row_as_not_configured() {
        let state = test_state(
            Arc::new(FakeStore::empty()),
            Arc::new(FakeLimiter::new(10, 30)),
            None,
            test_support::test_config(true),
            true,
        );
        assert_eq!(fetch_models(&state).await, Err(AiError::NotConfigured));
        let _ = test_cipher();
        let store = FakeStore::empty();
        assert!(store.get().await.expect("get").is_none());
    }
}
