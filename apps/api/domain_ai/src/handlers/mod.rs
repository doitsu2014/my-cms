pub mod models;
pub mod rotate_credentials;
pub mod settings;
pub mod suggestions;

use std::sync::Arc;

use sea_orm::DatabaseConnection;

use crate::{
    domain::{config::AiConfigState, error::AiError, response::ErrorResponse},
    ports::{CredentialCipher, ProviderClient, RateLimiter, SettingsStore},
};

/// Shared state for the AI HTTP use cases. Adapters are injected so tests use fakes.
#[derive(Clone)]
pub struct AiApiState {
    pub conn: Arc<DatabaseConnection>,
    pub config: Arc<AiConfigState>,
    pub provider: Option<Arc<dyn ProviderClient>>,
    pub limiter: Arc<dyn RateLimiter>,
    pub store: Arc<dyn SettingsStore>,
    pub cipher: Option<Arc<dyn CredentialCipher>>,
}

impl std::fmt::Debug for AiApiState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AiApiState")
            .field("config", &self.config)
            .field("has_provider", &self.provider.is_some())
            .field("has_cipher", &self.cipher.is_some())
            .finish()
    }
}

/// Emits only safe fields: provider, field name, outcome and stable error code.
pub(crate) fn log_ai_outcome(
    provider: &str,
    field: Option<&str>,
    outcome: &str,
    error_code: Option<&str>,
) {
    tracing::info!(
        provider,
        field = field.unwrap_or(""),
        outcome,
        error_code = error_code.unwrap_or(""),
        "ai handler outcome"
    );
}

/// Logs a use-case result without any secret, draft text or raw provider body.
pub(crate) fn log_result<T>(
    provider: &str,
    field: Option<&str>,
    result: Result<T, AiError>,
) -> Result<T, AiError> {
    match &result {
        Ok(_) => log_ai_outcome(provider, field, "ok", None),
        Err(error) => {
            let code = ErrorResponse::from_ai_error(error).body.error_code;
            log_ai_outcome(provider, field, "error", Some(&code));
        }
    }
    result
}

#[cfg(test)]
pub(crate) mod test_support {
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    use async_trait::async_trait;
    use domain_interface::{AuthenticatedActor, DomainContext};
    use sea_orm::DatabaseConnection;
    use secret_crypto::{KeyRing, SealedSecret};

    use crate::{
        domain::{
            config::AiConfigState,
            error::AiError,
            provider::Provider,
            settings::{ProviderSettings, ProviderSettingsRecord},
        },
        handlers::AiApiState,
        infra::secret_cipher::SecretCryptoCipher,
        ports::{
            CredentialCipher, ProviderClient, ProviderTarget, RateLimitDecision, RateLimiter,
            SettingsStore, SuggestionPrompt,
        },
    };

    pub const TEST_KEY_ID: &str = "ai-key-1";
    pub const TEST_KEY_B64: &str = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8=";

    pub fn test_key_ring() -> KeyRing {
        let key = secret_crypto::MasterKey::from_base64(TEST_KEY_ID, TEST_KEY_B64).expect("key");
        KeyRing::new(key, None).expect("ring")
    }

    pub fn test_cipher() -> Arc<dyn CredentialCipher> {
        Arc::new(SecretCryptoCipher::new(test_key_ring()))
    }

    pub fn sealed_api_key(api_key: &str) -> SealedSecret {
        test_key_ring()
            .seal(
                crate::domain::settings::AI_PROVIDER_KEY_CONTEXT,
                api_key.as_bytes(),
            )
            .expect("seal")
    }

    pub fn test_actor(user_id: &str) -> AuthenticatedActor {
        AuthenticatedActor {
            user_id: user_id.to_owned(),
            email: None,
            primary_role: "authenticated".to_owned(),
            app_roles: vec!["my-headless-cms-administrator".to_owned()],
        }
    }

    pub fn settings_record(api_key: Option<&str>, model: &str) -> ProviderSettingsRecord {
        let now = chrono::Utc::now().fixed_offset();
        ProviderSettingsRecord {
            settings: ProviderSettings {
                provider: Provider::OpenAi,
                endpoint_url: "https://api.openai.com/v1".to_owned(),
                model: model.to_owned(),
            },
            credential: api_key.map(sealed_api_key),
            credential_updated_at: api_key.map(|_| now),
            updated_at: now,
            updated_by: "admin".to_owned(),
        }
    }

    /// Builds config with a real temporary key file (available) or no key (unavailable).
    pub fn test_config(available: bool) -> AiConfigState {
        if !available {
            return AiConfigState::load(|_| None, "127.0.0.1");
        }
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("key");
        std::fs::write(&path, TEST_KEY_B64).expect("write key");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).expect("chmod");
        }
        let path = path.to_string_lossy().into_owned();
        let map = HashMap::from([
            ("AI_ENCRYPTION_KEY_ID".to_owned(), TEST_KEY_ID.to_owned()),
            ("AI_ENCRYPTION_KEY_FILE".to_owned(), path),
        ]);
        AiConfigState::load(move |key| map.get(key).cloned(), "127.0.0.1")
    }

    pub struct FakeStore {
        record: Mutex<Option<ProviderSettingsRecord>>,
        pub gets: AtomicUsize,
        pub saves: AtomicUsize,
    }

    impl FakeStore {
        pub fn empty() -> Self {
            Self {
                record: Mutex::new(None),
                gets: AtomicUsize::new(0),
                saves: AtomicUsize::new(0),
            }
        }

        pub fn with_record(record: ProviderSettingsRecord) -> Self {
            Self {
                record: Mutex::new(Some(record)),
                gets: AtomicUsize::new(0),
                saves: AtomicUsize::new(0),
            }
        }

        pub fn record(&self) -> Option<ProviderSettingsRecord> {
            self.record.lock().expect("store").clone()
        }
    }

    #[async_trait]
    impl SettingsStore for FakeStore {
        async fn get(&self) -> Result<Option<ProviderSettingsRecord>, AiError> {
            self.gets.fetch_add(1, Ordering::SeqCst);
            Ok(self.record.lock().expect("store").clone())
        }

        async fn save(
            &self,
            actor: &AuthenticatedActor,
            settings: &ProviderSettings,
            sealed_credential: Option<&SealedSecret>,
        ) -> Result<ProviderSettingsRecord, AiError> {
            self.saves.fetch_add(1, Ordering::SeqCst);
            let mut guard = self.record.lock().expect("store");
            let existing = guard.clone();
            let now = chrono::Utc::now().fixed_offset();
            let (credential, credential_updated_at) = match sealed_credential {
                Some(sealed) => (Some(sealed.clone()), Some(now)),
                None => (
                    existing.as_ref().and_then(|r| r.credential.clone()),
                    existing.as_ref().and_then(|r| r.credential_updated_at),
                ),
            };
            let record = ProviderSettingsRecord {
                settings: settings.clone(),
                credential,
                credential_updated_at,
                updated_at: now,
                updated_by: actor.user_id.clone(),
            };
            *guard = Some(record.clone());
            Ok(record)
        }
    }

    pub struct FakeLimiter {
        max: u64,
        retry_after_seconds: u64,
        counts: Mutex<HashMap<String, u64>>,
        pub calls: AtomicUsize,
    }

    impl FakeLimiter {
        pub fn new(max: u64, retry_after_seconds: u64) -> Self {
            Self {
                max,
                retry_after_seconds,
                counts: Mutex::new(HashMap::new()),
                calls: AtomicUsize::new(0),
            }
        }
    }

    #[async_trait]
    impl RateLimiter for FakeLimiter {
        async fn try_acquire(&self, user_id: &str) -> Result<RateLimitDecision, AiError> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            let mut counts = self.counts.lock().expect("limiter");
            let count = counts.entry(user_id.to_owned()).or_insert(0);
            if *count >= self.max {
                Ok(RateLimitDecision::Rejected {
                    retry_after_seconds: self.retry_after_seconds,
                })
            } else {
                *count += 1;
                Ok(RateLimitDecision::Allowed)
            }
        }
    }

    pub struct FakeProvider {
        models: Mutex<Result<Vec<String>, AiError>>,
        suggestion: Mutex<Result<String, AiError>>,
        pub list_calls: AtomicUsize,
        pub suggest_calls: AtomicUsize,
        pub last_target: Mutex<Option<ProviderTarget>>,
        pub last_prompt: Mutex<Option<SuggestionPrompt>>,
    }

    impl FakeProvider {
        pub fn new(
            models: Result<Vec<String>, AiError>,
            suggestion: Result<String, AiError>,
        ) -> Self {
            Self {
                models: Mutex::new(models),
                suggestion: Mutex::new(suggestion),
                list_calls: AtomicUsize::new(0),
                suggest_calls: AtomicUsize::new(0),
                last_target: Mutex::new(None),
                last_prompt: Mutex::new(None),
            }
        }

        pub fn target(&self) -> Option<ProviderTarget> {
            self.last_target.lock().expect("provider").clone()
        }

        pub fn prompt(&self) -> Option<SuggestionPrompt> {
            self.last_prompt.lock().expect("provider").clone()
        }
    }

    #[async_trait]
    impl ProviderClient for FakeProvider {
        async fn list_models(&self, target: &ProviderTarget) -> Result<Vec<String>, AiError> {
            self.list_calls.fetch_add(1, Ordering::SeqCst);
            *self.last_target.lock().expect("provider") = Some(target.clone());
            self.models.lock().expect("provider").clone()
        }

        async fn suggest(
            &self,
            target: &ProviderTarget,
            prompt: &SuggestionPrompt,
        ) -> Result<String, AiError> {
            self.suggest_calls.fetch_add(1, Ordering::SeqCst);
            *self.last_target.lock().expect("provider") = Some(target.clone());
            *self.last_prompt.lock().expect("provider") = Some(prompt.clone());
            self.suggestion.lock().expect("provider").clone()
        }
    }

    pub fn test_state(
        store: Arc<dyn SettingsStore>,
        limiter: Arc<dyn RateLimiter>,
        provider: Option<Arc<dyn ProviderClient>>,
        config: AiConfigState,
        with_cipher: bool,
    ) -> AiApiState {
        let cipher = if with_cipher && config.key_storage_available() {
            Some(test_cipher())
        } else {
            None
        };
        AiApiState {
            conn: Arc::new(DatabaseConnection::Disconnected),
            config: Arc::new(config),
            provider,
            limiter,
            store,
            cipher,
        }
    }

    pub fn stub_domain_context() -> DomainContext {
        use async_graphql::dynamic::{Field, FieldFuture, Object, Schema, TypeRef};
        use async_graphql::Value;

        let schema = || {
            Arc::new(
                Schema::build("Query", None, None)
                    .register(Object::new("Query").field(Field::new(
                        "placeholder",
                        TypeRef::named_nn("Boolean"),
                        |_| FieldFuture::new(async { Ok(Some(Value::from(true))) }),
                    )))
                    .finish()
                    .expect("schema"),
            )
        };
        DomainContext {
            conn: Arc::new(DatabaseConnection::Disconnected),
            graphql_immutable: schema(),
            graphql_mutable: schema(),
        }
    }

    pub struct SharedWriter(pub Arc<Mutex<Vec<u8>>>);

    impl std::io::Write for SharedWriter {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.lock().expect("buffer").extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    static LOG_CAPTURE_LOCK: Mutex<()> = Mutex::new(());
    static GLOBAL_LOG_BUFFER: std::sync::OnceLock<Arc<Mutex<Vec<u8>>>> = std::sync::OnceLock::new();

    fn global_log_buffer() -> &'static Arc<Mutex<Vec<u8>>> {
        GLOBAL_LOG_BUFFER.get_or_init(|| Arc::new(Mutex::new(Vec::new())))
    }

    fn install_global_subscriber() {
        static INSTALL: std::sync::Once = std::sync::Once::new();
        INSTALL.call_once(|| {
            let buffer = global_log_buffer().clone();
            let subscriber = tracing_subscriber::fmt()
                .with_max_level(tracing::Level::INFO)
                .with_writer(move || SharedWriter(buffer.clone()))
                .with_ansi(false)
                .without_time()
                .finish();
            let _ = tracing::subscriber::set_global_default(subscriber);
        });
    }

    pub struct LogCaptureGuard {
        _capture_lock: std::sync::MutexGuard<'static, ()>,
    }

    impl LogCaptureGuard {
        pub fn text(&self) -> String {
            String::from_utf8(global_log_buffer().lock().expect("buffer").clone()).expect("utf8")
        }
    }

    /// Captures tracing output for one test at a time from a process-wide subscriber.
    pub fn capture_logs() -> LogCaptureGuard {
        let capture_lock = LOG_CAPTURE_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        install_global_subscriber();
        global_log_buffer().lock().expect("buffer").clear();
        LogCaptureGuard {
            _capture_lock: capture_lock,
        }
    }
}
