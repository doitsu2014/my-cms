use domain_interface::AuthenticatedActor;

use crate::{
    domain::{
        error::AiError,
        response::SuggestionResponse,
        suggestion::{normalize_suggestion, parse_suggestion_request},
    },
    handlers::{log_result, AiApiState},
    ports::{ProviderTarget, RateLimitDecision, SuggestionPrompt},
};

pub async fn suggest(
    state: &AiApiState,
    actor: &AuthenticatedActor,
    body: &[u8],
) -> Result<SuggestionResponse, AiError> {
    let request = match parse_suggestion_request(body) {
        Ok(request) => request,
        Err(error) => return log_result("unknown", None, Err(error)),
    };
    let validated = match request.validate() {
        Ok(validated) => validated,
        Err(error) => return log_result("unknown", None, Err(error)),
    };
    let field = validated.field.as_str();

    let record = match state.store.get().await {
        Ok(record) => record,
        Err(error) => return log_result("unknown", Some(field), Err(error)),
    };
    let Some(record) = record else {
        return log_result("unknown", Some(field), Err(AiError::NotConfigured));
    };
    let provider = record.settings.provider.as_str();

    let result = async {
        if record.settings.model.trim().is_empty() || record.credential.is_none() {
            return Err(AiError::NotConfigured);
        }
        let Some(cipher) = state.cipher.as_ref() else {
            return Err(AiError::KeyUnavailable);
        };
        let sealed = record.credential.as_ref().ok_or(AiError::NotConfigured)?;
        let key_bytes = cipher.open(sealed)?;
        let api_key = String::from_utf8(key_bytes).map_err(|_| AiError::CredentialUnreadable)?;

        // Quota is consumed only after configuration and credential checks, before the provider.
        match state.limiter.try_acquire(&actor.user_id).await? {
            RateLimitDecision::Allowed => {}
            RateLimitDecision::Rejected {
                retry_after_seconds,
            } => {
                return Err(AiError::RateLimited {
                    retry_after_seconds,
                });
            }
        }

        let Some(client) = state.provider.as_ref() else {
            return Err(AiError::ProviderError);
        };
        let target = ProviderTarget {
            provider: record.settings.provider,
            endpoint_url: record.settings.endpoint_url.clone(),
            api_key,
        };
        let prompt = SuggestionPrompt {
            model: record.settings.model.clone(),
            context_before: validated.context_before.clone(),
            context_after: validated.context_after.clone(),
        };
        let raw = client.suggest(&target, &prompt).await?;
        let suggestion = normalize_suggestion(&raw)?;
        Ok(SuggestionResponse { suggestion })
    }
    .await;
    log_result(provider, Some(field), result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::handlers::test_support::{
        self, capture_logs, settings_record, test_actor, test_state, FakeLimiter, FakeProvider,
        FakeStore,
    };
    use std::sync::atomic::Ordering;
    use std::sync::Arc;

    fn body(field: &str, before: &str, after: &str, consent: Option<bool>) -> Vec<u8> {
        let mut value = serde_json::json!({
            "field": field,
            "contextBefore": before,
            "contextAfter": after
        });
        if let Some(consent) = consent {
            value["draftConsent"] = serde_json::json!(consent);
        }
        value.to_string().into_bytes()
    }

    fn configured_state(
        provider: Arc<FakeProvider>,
        limiter: Arc<FakeLimiter>,
        model: &str,
        api_key: Option<&str>,
    ) -> AiApiState {
        test_state(
            Arc::new(FakeStore::with_record(settings_record(api_key, model))),
            limiter,
            Some(provider),
            test_support::test_config(true),
            true,
        )
    }

    #[tokio::test]
    async fn missing_or_false_consent_returns_403_before_store_limiter_or_provider() {
        let provider = Arc::new(FakeProvider::new(Ok(vec![]), Ok("Should not run.".into())));
        let limiter = Arc::new(FakeLimiter::new(10, 30));
        let store = Arc::new(FakeStore::with_record(settings_record(
            Some("sk-key"),
            "gpt-5",
        )));
        let state = test_state(
            store.clone(),
            limiter.clone(),
            Some(provider.clone()),
            test_support::test_config(true),
            true,
        );
        let actor = test_actor("writer-1");
        for consent in [None, Some(false)] {
            assert_eq!(
                suggest(&state, &actor, &body("article_body", "before", "", consent)).await,
                Err(AiError::DraftConsentRequired)
            );
        }
        assert_eq!(store.gets.load(Ordering::SeqCst), 0);
        assert_eq!(limiter.calls.load(Ordering::SeqCst), 0);
        assert_eq!(provider.suggest_calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn invalid_payload_field_bounds_and_blank_context_return_validation_error() {
        let provider = Arc::new(FakeProvider::new(Ok(vec![]), Ok("Should not run.".into())));
        let limiter = Arc::new(FakeLimiter::new(10, 30));
        let state = configured_state(provider.clone(), limiter.clone(), "gpt-5", Some("sk-key"));
        let actor = test_actor("writer-1");

        assert!(matches!(
            suggest(&state, &actor, b"not json").await,
            Err(AiError::Validation(_))
        ));
        assert!(matches!(
            suggest(
                &state,
                &actor,
                br#"{"field":"article_body","contextBefore":"a","draftConsent":true,"extra":1}"#
            )
            .await,
            Err(AiError::Validation(_))
        ));
        assert!(matches!(
            suggest(&state, &actor, &body("other", "a", "", Some(true))).await,
            Err(AiError::Validation(_))
        ));
        assert!(matches!(
            suggest(
                &state,
                &actor,
                &body("article_body", &"a".repeat(2001), "", Some(true))
            )
            .await,
            Err(AiError::Validation(_))
        ));
        assert!(matches!(
            suggest(
                &state,
                &actor,
                &body("article_body", "a", &"b".repeat(501), Some(true))
            )
            .await,
            Err(AiError::Validation(_))
        ));
        assert!(matches!(
            suggest(
                &state,
                &actor,
                &body("article_body", "  ", "\n", Some(true))
            )
            .await,
            Err(AiError::Validation(_))
        ));
        assert_eq!(limiter.calls.load(Ordering::SeqCst), 0);
        assert_eq!(provider.suggest_calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn configuration_and_credential_errors_fail_before_limiter_and_provider() {
        let actor = test_actor("writer-1");
        let payload = body("article_body", "before", "", Some(true));

        // Not configured: model empty.
        let provider = Arc::new(FakeProvider::new(Ok(vec![]), Ok("x".into())));
        let limiter = Arc::new(FakeLimiter::new(10, 30));
        let state = configured_state(provider.clone(), limiter.clone(), "", Some("sk-key"));
        assert_eq!(
            suggest(&state, &actor, &payload).await,
            Err(AiError::NotConfigured)
        );

        // Not configured: missing credential.
        let state = configured_state(provider.clone(), limiter.clone(), "gpt-5", None);
        assert_eq!(
            suggest(&state, &actor, &payload).await,
            Err(AiError::NotConfigured)
        );

        // Key unavailable.
        let state = test_state(
            Arc::new(FakeStore::with_record(settings_record(
                Some("sk-key"),
                "gpt-5",
            ))),
            limiter.clone(),
            Some(provider.clone()),
            test_support::test_config(true),
            false,
        );
        assert_eq!(
            suggest(&state, &actor, &payload).await,
            Err(AiError::KeyUnavailable)
        );

        // Unreadable credential.
        let mut record = settings_record(Some("sk-key"), "gpt-5");
        record.credential.as_mut().expect("cred").key_id = "other".into();
        let state = test_state(
            Arc::new(FakeStore::with_record(record)),
            limiter.clone(),
            Some(provider.clone()),
            test_support::test_config(true),
            true,
        );
        assert_eq!(
            suggest(&state, &actor, &payload).await,
            Err(AiError::CredentialUnreadable)
        );

        assert_eq!(limiter.calls.load(Ordering::SeqCst), 0);
        assert_eq!(provider.suggest_calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn rate_limit_allows_ten_and_eleventh_is_rejected_before_provider() {
        let provider = Arc::new(FakeProvider::new(Ok(vec![]), Ok("One sentence.".into())));
        let limiter = Arc::new(FakeLimiter::new(10, 42));
        let state = configured_state(provider.clone(), limiter.clone(), "gpt-5", Some("sk-key"));
        let actor = test_actor("writer-1");
        let payload = body("article_body", "before", "", Some(true));
        for _ in 0..10 {
            assert!(suggest(&state, &actor, &payload).await.is_ok());
        }
        assert_eq!(provider.suggest_calls.load(Ordering::SeqCst), 10);
        assert_eq!(
            suggest(&state, &actor, &payload).await,
            Err(AiError::RateLimited {
                retry_after_seconds: 42
            })
        );
        assert_eq!(provider.suggest_calls.load(Ordering::SeqCst), 10);
        assert_eq!(limiter.calls.load(Ordering::SeqCst), 11);
    }

    #[tokio::test]
    async fn suggestion_is_normalized_and_provider_receives_only_capped_context() {
        let provider = Arc::new(FakeProvider::new(
            Ok(vec![]),
            Ok("  \"First sentence. Second sentence.\"  ".into()),
        ));
        let limiter = Arc::new(FakeLimiter::new(10, 30));
        let state = configured_state(provider.clone(), limiter, "gpt-5", Some("sk-secret-key"));
        let actor = test_actor("writer-1");
        let before = "a".repeat(2000);
        let after = "b".repeat(500);
        let response = suggest(
            &state,
            &actor,
            &body("translation_body", &before, &after, Some(true)),
        )
        .await
        .expect("suggestion");
        assert_eq!(response.suggestion, "First sentence.");
        let prompt = provider.prompt().expect("prompt");
        assert_eq!(prompt.model, "gpt-5");
        assert_eq!(prompt.context_before.chars().count(), 2000);
        assert_eq!(prompt.context_after.chars().count(), 500);
        let target = provider.target().expect("target");
        assert_eq!(target.api_key, "sk-secret-key");
        assert_eq!(target.endpoint_url, "https://api.openai.com/v1");
    }

    #[tokio::test]
    async fn provider_failure_and_empty_normalization_return_safe_provider_error() {
        let limiter = Arc::new(FakeLimiter::new(10, 30));
        let provider = Arc::new(FakeProvider::new(Ok(vec![]), Err(AiError::ProviderError)));
        let state = configured_state(provider, limiter.clone(), "gpt-5", Some("sk-key"));
        let actor = test_actor("writer-1");
        let payload = body("article_body", "before", "", Some(true));
        assert_eq!(
            suggest(&state, &actor, &payload).await,
            Err(AiError::ProviderError)
        );

        let provider = Arc::new(FakeProvider::new(Ok(vec![]), Ok("   \n  ".into())));
        let state = configured_state(provider, limiter, "gpt-5", Some("sk-key"));
        assert_eq!(
            suggest(&state, &actor, &payload).await,
            Err(AiError::ProviderError)
        );
    }

    #[tokio::test(flavor = "current_thread")]
    async fn logs_never_contain_key_ciphertext_or_draft_text() {
        let _capture = capture_logs();
        let provider = Arc::new(FakeProvider::new(
            Ok(vec![]),
            Ok("Safe continuation.".into()),
        ));
        let limiter = Arc::new(FakeLimiter::new(10, 30));
        let record = settings_record(Some("sk-secret-provider-key"), "gpt-5");
        let ciphertext = record
            .credential
            .as_ref()
            .expect("credential")
            .ciphertext_base64
            .clone();
        let store = Arc::new(FakeStore::with_record(record));
        let state = test_state(
            store,
            limiter,
            Some(provider),
            test_support::test_config(true),
            true,
        );
        let actor = test_actor("writer-1");
        let draft_before = "private unpublished draft sentence before";
        let draft_after = "private unpublished draft sentence after";
        suggest(
            &state,
            &actor,
            &body("article_body", draft_before, draft_after, Some(true)),
        )
        .await
        .expect("suggestion");
        assert!(suggest(
            &state,
            &actor,
            &body("article_body", draft_before, draft_after, Some(false))
        )
        .await
        .is_err());

        let logs = _capture.text();
        assert!(logs.contains("ai handler outcome"), "{logs}");
        for secret in [
            "sk-secret-provider-key",
            ciphertext.as_str(),
            draft_before,
            draft_after,
        ] {
            assert!(!logs.contains(secret), "log leaked {secret:?}: {logs}");
        }
    }
}
