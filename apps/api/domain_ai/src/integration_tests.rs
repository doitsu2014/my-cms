//! Live PostgreSQL coverage is opt-in because it requires Docker.

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use domain_interface::AuthenticatedActor;
    use sea_orm::{ConnectionTrait, Database, DatabaseConnection, DbBackend, Statement};
    use testcontainers::runners::AsyncRunner;
    use testcontainers_modules::postgres::Postgres;

    use crate::{
        domain::{
            error::AiError,
            provider::Provider,
            settings::{ProviderSettings, ProviderSettingsRecord},
        },
        handlers::{self, test_support, AiApiState},
        infra::{
            db_settings_store::DbSettingsStore, pg_rate_limiter::PgRateLimiter,
            secret_cipher::SecretCryptoCipher,
        },
        migrations::AI_MIGRATION_IDS,
        migrations_cli,
        ports::{CredentialCipher, RateLimitDecision, RateLimiter, SettingsStore},
    };

    const KEY_A: &str = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8=";

    struct TestDb {
        _container: Option<testcontainers::ContainerAsync<Postgres>>,
        conn: DatabaseConnection,
        url: String,
    }

    /// Creates a uniquely named database on the server in `MY_CMS_TEST_PG_URL` (for machines
    /// without Docker); `None` when the variable is not set, so a container is started instead.
    async fn new_external_database() -> Option<String> {
        let server = std::env::var("MY_CMS_TEST_PG_URL").ok()?;
        let server = server.trim_end_matches('/');
        let name = format!("test_ai_{}", uuid::Uuid::new_v4().simple());
        let admin = Database::connect(format!("{server}/postgres"))
            .await
            .expect("external test PostgreSQL");
        admin
            .execute_unprepared(&format!("CREATE DATABASE {name}"))
            .await
            .expect("create test database");
        admin.close().await.expect("close admin connection");
        Some(format!("{server}/{name}"))
    }

    /// The database to use and, when Docker provides it, its container.
    async fn start_postgres() -> (Option<testcontainers::ContainerAsync<Postgres>>, String) {
        if let Some(url) = new_external_database().await {
            return (None, url);
        }
        let postgres = Postgres::default()
            .start()
            .await
            .expect("postgres container");
        let port = postgres
            .get_host_port_ipv4(5432)
            .await
            .expect("postgres port");
        let url = format!("postgres://postgres:postgres@127.0.0.1:{port}/postgres");
        (Some(postgres), url)
    }

    async fn setup() -> TestDb {
        let (postgres, url) = start_postgres().await;
        let conn = Database::connect(&url).await.expect("postgres connection");
        migrations_cli::run(&conn).await.expect("ai migrations");
        TestDb {
            _container: postgres,
            conn,
            url,
        }
    }

    fn actor(user_id: &str) -> AuthenticatedActor {
        AuthenticatedActor {
            user_id: user_id.to_owned(),
            email: None,
            primary_role: "authenticated".to_owned(),
            app_roles: vec![],
        }
    }

    fn cipher() -> SecretCryptoCipher {
        let key = secret_crypto::MasterKey::from_base64("ai-key-1", KEY_A).expect("key");
        SecretCryptoCipher::new(secret_crypto::KeyRing::new(key, None).expect("ring"))
    }

    async fn table_exists(conn: &DatabaseConnection, table: &str) -> bool {
        let row = conn
            .query_one(Statement::from_string(
                DbBackend::Postgres,
                format!("SELECT to_regclass('public.{table}') IS NOT NULL AS present"),
            ))
            .await
            .expect("query")
            .expect("row");
        row.try_get::<bool>("", "present").expect("present")
    }

    async fn recorded_versions(conn: &DatabaseConnection) -> Vec<String> {
        conn.query_all(Statement::from_string(
            DbBackend::Postgres,
            "SELECT version FROM seaql_migrations_ai ORDER BY version".to_owned(),
        ))
        .await
        .expect("query versions")
        .iter()
        .map(|row| row.try_get::<String>("", "version").expect("version"))
        .collect()
    }

    #[tokio::test]
    #[ignore = "requires Docker for PostgreSQL testcontainer"]
    async fn migrations_create_tables_seed_and_are_idempotent() {
        let db = setup().await;
        assert!(table_exists(&db.conn, "ai_provider_settings").await);
        assert!(table_exists(&db.conn, "ai_rate_limit_events").await);

        let seed = db
            .conn
            .query_one(Statement::from_string(
                DbBackend::Postgres,
                "SELECT provider, endpoint_url, model, api_key_ciphertext,
                        api_key_key_id, api_key_alg_version, updated_by
                 FROM ai_provider_settings WHERE id = 1"
                    .to_owned(),
            ))
            .await
            .expect("query")
            .expect("seed row");
        assert_eq!(seed.try_get::<String>("", "provider").unwrap(), "openai");
        assert_eq!(
            seed.try_get::<String>("", "endpoint_url").unwrap(),
            "https://api.openai.com/v1"
        );
        assert_eq!(seed.try_get::<String>("", "model").unwrap(), "");
        assert_eq!(seed.try_get::<String>("", "updated_by").unwrap(), "system");
        assert!(seed
            .try_get::<Option<String>>("", "api_key_ciphertext")
            .unwrap()
            .is_none());
        assert!(seed
            .try_get::<Option<String>>("", "api_key_key_id")
            .unwrap()
            .is_none());
        assert!(seed
            .try_get::<Option<i16>>("", "api_key_alg_version")
            .unwrap()
            .is_none());

        let mut expected: Vec<String> = AI_MIGRATION_IDS.iter().map(|id| id.to_string()).collect();
        expected.sort();
        assert_eq!(recorded_versions(&db.conn).await, expected);

        // Re-running is idempotent and keeps the seeded row.
        migrations_cli::run(&db.conn).await.expect("second run");
        assert_eq!(recorded_versions(&db.conn).await, expected);
    }

    #[tokio::test]
    #[ignore = "requires Docker for PostgreSQL testcontainer"]
    async fn settings_store_keeps_credential_on_profile_save_and_never_stores_plaintext() {
        let db = setup().await;
        let store = DbSettingsStore::new(Arc::new(db.conn.clone()));
        let cipher = cipher();
        let plaintext = "sk-integration-secret-value";
        let sealed = cipher.seal(plaintext.as_bytes()).expect("seal");
        let settings = ProviderSettings {
            provider: Provider::OpenAi,
            endpoint_url: "https://api.openai.com/v1".to_owned(),
            model: "gpt-5".to_owned(),
        };

        let saved = store
            .save(&actor("admin-1"), &settings, Some(&sealed))
            .await
            .expect("save with credential");
        assert_eq!(saved.settings, settings);
        assert_eq!(
            saved.credential.as_ref().map(|c| c.key_id.as_str()),
            Some("ai-key-1")
        );
        assert!(saved.credential_updated_at.is_some());

        let row = db
            .conn
            .query_one(Statement::from_string(
                DbBackend::Postgres,
                "SELECT row_to_json(t)::text AS row_json FROM (
                    SELECT provider, endpoint_url, model, api_key_ciphertext,
                           api_key_key_id, api_key_alg_version, updated_by
                    FROM ai_provider_settings WHERE id = 1
                 ) t"
                .to_owned(),
            ))
            .await
            .expect("query")
            .expect("row");
        let row_json = row.try_get::<String>("", "row_json").expect("json");
        assert!(
            !row_json.contains(plaintext),
            "plaintext leaked: {row_json}"
        );
        assert!(row_json.contains(&sealed.ciphertext_base64));
        let columns = db
            .conn
            .query_one(Statement::from_string(
                DbBackend::Postgres,
                "SELECT api_key_ciphertext, api_key_key_id, api_key_alg_version, api_key_updated_at
                 FROM ai_provider_settings WHERE id = 1"
                    .to_owned(),
            ))
            .await
            .expect("query")
            .expect("row");
        let stored_ciphertext: String = columns
            .try_get("", "api_key_ciphertext")
            .expect("ciphertext");
        let stored_key_id: String = columns.try_get("", "api_key_key_id").expect("key id");
        let stored_alg: i16 = columns.try_get("", "api_key_alg_version").expect("alg");
        assert_eq!(stored_ciphertext, sealed.ciphertext_base64);
        assert_eq!(stored_key_id, "ai-key-1");
        assert_eq!(stored_alg as u16, sealed.alg_version);
        assert!(columns
            .try_get::<Option<chrono::DateTime<chrono::FixedOffset>>>("", "api_key_updated_at")
            .expect("updated at")
            .is_some());

        // Profile-only save keeps the existing credential columns.
        let profile_only = ProviderSettings {
            provider: Provider::Anthropic,
            endpoint_url: "https://api.anthropic.com".to_owned(),
            model: "claude-test".to_owned(),
        };
        let saved_profile = store
            .save(&actor("admin-2"), &profile_only, None)
            .await
            .expect("profile save");
        assert_eq!(saved_profile.settings, profile_only);
        assert_eq!(saved_profile.updated_by, "admin-2");
        let after = db
            .conn
            .query_one(Statement::from_string(
                DbBackend::Postgres,
                "SELECT api_key_ciphertext, api_key_key_id, api_key_alg_version, api_key_updated_at
                 FROM ai_provider_settings WHERE id = 1"
                    .to_owned(),
            ))
            .await
            .expect("query")
            .expect("row");
        assert_eq!(
            after
                .try_get::<Option<String>>("", "api_key_ciphertext")
                .unwrap(),
            Some(stored_ciphertext.clone())
        );
        assert_eq!(
            after
                .try_get::<Option<String>>("", "api_key_key_id")
                .unwrap(),
            Some(stored_key_id)
        );
        assert_eq!(
            after
                .try_get::<Option<i16>>("", "api_key_alg_version")
                .unwrap(),
            Some(stored_alg)
        );

        // The record round-trips and decrypts.
        let record: ProviderSettingsRecord = store.get().await.expect("get").expect("row");
        let opened = cipher
            .open(record.credential.as_ref().expect("credential"))
            .expect("open");
        assert_eq!(opened, plaintext.as_bytes());
        let view = record.view(true);
        let view_json = serde_json::to_string(&view).unwrap();
        assert!(!view_json.contains(plaintext));
        assert!(!view_json.contains(&stored_ciphertext));
    }

    #[tokio::test]
    #[ignore = "requires Docker for PostgreSQL testcontainer"]
    async fn rate_limiter_allows_ten_rejects_eleventh_and_isolates_users() {
        let db = setup().await;
        let limiter = PgRateLimiter::new(Arc::new(db.conn.clone()));

        for _ in 0..10 {
            assert_eq!(
                limiter.try_acquire("user-a").await.expect("acquire"),
                RateLimitDecision::Allowed
            );
        }
        let rejected = limiter.try_acquire("user-a").await.expect("acquire");
        match rejected {
            RateLimitDecision::Rejected {
                retry_after_seconds,
            } => assert!(
                (1..=60).contains(&retry_after_seconds),
                "{retry_after_seconds}"
            ),
            RateLimitDecision::Allowed => panic!("11th request must be rejected"),
        }
        let count_for_a = db
            .conn
            .query_one(Statement::from_string(
                DbBackend::Postgres,
                "SELECT COUNT(*)::bigint AS count FROM ai_rate_limit_events WHERE user_id = 'user-a'"
                    .to_owned(),
            ))
            .await
            .expect("query")
            .expect("row")
            .try_get::<i64>("", "count")
            .expect("count");
        assert_eq!(count_for_a, 10, "rejected request inserts nothing");

        for _ in 0..10 {
            assert_eq!(
                limiter.try_acquire("user-b").await.expect("acquire"),
                RateLimitDecision::Allowed
            );
        }
        assert!(matches!(
            limiter.try_acquire("user-b").await.expect("acquire"),
            RateLimitDecision::Rejected { .. }
        ));

        // Shift the oldest event for user-a outside the window.
        db.conn
            .execute(Statement::from_string(
                DbBackend::Postgres,
                "UPDATE ai_rate_limit_events SET requested_at = now() - interval '61 seconds'
                 WHERE id = (SELECT MIN(id) FROM ai_rate_limit_events WHERE user_id = 'user-a')"
                    .to_owned(),
            ))
            .await
            .expect("shift oldest");
        assert_eq!(
            limiter.try_acquire("user-a").await.expect("acquire"),
            RateLimitDecision::Allowed
        );

        // Cleanup removes events older than one hour only.
        db.conn
            .execute(Statement::from_string(
                DbBackend::Postgres,
                "INSERT INTO ai_rate_limit_events (user_id, requested_at)
                 VALUES ('old-user', now() - interval '2 hours')"
                    .to_owned(),
            ))
            .await
            .expect("insert old");
        let deleted = limiter.cleanup_expired().await.expect("cleanup");
        assert_eq!(deleted, 1);
        let remaining_old = db
            .conn
            .query_one(Statement::from_string(
                DbBackend::Postgres,
                "SELECT COUNT(*)::bigint AS count FROM ai_rate_limit_events WHERE user_id = 'old-user'"
                    .to_owned(),
            ))
            .await
            .expect("query")
            .expect("row")
            .try_get::<i64>("", "count")
            .expect("count");
        assert_eq!(remaining_old, 0);
    }

    #[tokio::test]
    #[ignore = "requires Docker for PostgreSQL testcontainer"]
    async fn concurrent_rate_limit_requests_allow_at_most_ten_across_connections() {
        let db = setup().await;
        let url = db.url.clone();
        let handles: Vec<_> = (0..12)
            .map(|_| {
                let url = url.clone();
                tokio::spawn(async move {
                    let conn = Database::connect(&url).await.expect("connection");
                    let limiter = PgRateLimiter::new(Arc::new(conn));
                    limiter
                        .try_acquire("user-concurrent")
                        .await
                        .expect("acquire")
                })
            })
            .collect();
        let mut allowed = 0;
        let mut rejected = 0;
        for handle in handles {
            match handle.await.expect("task") {
                RateLimitDecision::Allowed => allowed += 1,
                RateLimitDecision::Rejected {
                    retry_after_seconds,
                } => {
                    assert!((1..=60).contains(&retry_after_seconds));
                    rejected += 1;
                }
            }
        }
        assert_eq!(allowed, 10);
        assert_eq!(rejected, 2);
        let persisted = db
            .conn
            .query_one(Statement::from_string(
                DbBackend::Postgres,
                "SELECT COUNT(*)::bigint AS count FROM ai_rate_limit_events WHERE user_id = 'user-concurrent'"
                    .to_owned(),
            ))
            .await
            .expect("query")
            .expect("row")
            .try_get::<i64>("", "count")
            .expect("count");
        assert_eq!(persisted, 10);
    }

    #[tokio::test]
    #[ignore = "requires Docker for PostgreSQL testcontainer"]
    async fn handlers_work_with_db_store_limiter_and_share_quota_across_instances() {
        let db = setup().await;
        let provider = Arc::new(test_support::FakeProvider::new(
            Ok(vec!["gpt-5".into(), "gpt-4o".into(), "gpt-5".into()]),
            Ok("One normalized sentence.".into()),
        ));
        let make_state = |conn: Arc<DatabaseConnection>,
                          provider: Arc<test_support::FakeProvider>| {
            let config = Arc::new(test_support::test_config(true));
            AiApiState {
                conn: conn.clone(),
                config,
                provider: Some(provider),
                limiter: Arc::new(PgRateLimiter::new(conn.clone())),
                store: Arc::new(DbSettingsStore::new(conn)),
                cipher: Some(test_support::test_cipher()),
            }
        };
        let state = make_state(Arc::new(db.conn.clone()), provider.clone());
        let admin = test_support::test_actor("admin-integration");
        let writer = test_support::test_actor("writer-integration");
        let other_writer = test_support::test_actor("writer-integration-2");

        let put = serde_json::json!({
            "provider": "openai",
            "endpointUrl": "https://api.openai.com/v1",
            "model": "gpt-5",
            "apiKey": "sk-integration-handler-key"
        });
        let view = handlers::settings::update_settings(&state, &admin, put.to_string().as_bytes())
            .await
            .expect("settings save");
        assert!(view.has_credential);
        assert!(view.key_storage_available);
        let row = db
            .conn
            .query_one(Statement::from_string(
                DbBackend::Postgres,
                "SELECT row_to_json(t)::text AS row_json FROM (
                    SELECT provider, endpoint_url, model, api_key_ciphertext,
                           api_key_key_id, api_key_alg_version
                    FROM ai_provider_settings WHERE id = 1
                 ) t"
                .to_owned(),
            ))
            .await
            .expect("query row")
            .expect("row");
        let row_json = row.try_get::<String>("", "row_json").expect("json");
        assert!(!row_json.contains("sk-integration-handler-key"));

        let models = handlers::models::fetch_models(&state)
            .await
            .expect("models");
        assert_eq!(
            models.models,
            vec!["gpt-4o".to_string(), "gpt-5".to_string()]
        );

        let payload = serde_json::json!({
            "field": "article_body",
            "contextBefore": "Draft context before",
            "contextAfter": "Draft context after",
            "draftConsent": true
        })
        .to_string()
        .into_bytes();
        for _ in 0..10 {
            let response = handlers::suggestions::suggest(&state, &writer, &payload)
                .await
                .expect("suggestion");
            assert_eq!(response.suggestion, "One normalized sentence.");
        }
        assert_eq!(
            provider
                .suggest_calls
                .load(std::sync::atomic::Ordering::SeqCst),
            10
        );

        // A second limiter instance on a separate connection shares the quota in PostgreSQL.
        let second_conn = Database::connect(&db.url).await.expect("second connection");
        let second_state = make_state(Arc::new(second_conn), provider.clone());
        match handlers::suggestions::suggest(&second_state, &writer, &payload).await {
            Err(AiError::RateLimited {
                retry_after_seconds,
            }) => assert!((1..=60).contains(&retry_after_seconds)),
            other => panic!("expected rate limit across instances, got {other:?}"),
        }
        assert_eq!(
            provider
                .suggest_calls
                .load(std::sync::atomic::Ordering::SeqCst),
            10
        );
        // Another authenticated user still has an independent quota.
        handlers::suggestions::suggest(&second_state, &other_writer, &payload)
            .await
            .expect("other user allowed");
        assert_eq!(
            provider
                .suggest_calls
                .load(std::sync::atomic::Ordering::SeqCst),
            11
        );
    }

    /// Keys of one CMS start, as files in a temporary directory.
    #[cfg(unix)]
    struct KeyFiles {
        dir: tempfile::TempDir,
        env: std::collections::HashMap<&'static str, String>,
    }

    #[cfg(unix)]
    impl KeyFiles {
        fn new() -> Self {
            Self {
                dir: tempfile::tempdir().expect("tempdir"),
                env: std::collections::HashMap::new(),
            }
        }

        fn file(mut self, setting: &'static str, content: &str, mode: u32) -> Self {
            use std::os::unix::fs::PermissionsExt;
            let path = self.dir.path().join(setting);
            std::fs::write(&path, content).expect("write key");
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).expect("chmod");
            self.env
                .insert(setting, path.to_string_lossy().into_owned());
            self
        }

        fn with(mut self, setting: &'static str, value: &str) -> Self {
            self.env.insert(setting, value.to_owned());
            self
        }

        fn old_ai_key(self, content: &str) -> Self {
            self.with("AI_ENCRYPTION_KEY_ID", OLD_KEY_ID).file(
                "AI_ENCRYPTION_KEY_FILE",
                content,
                0o600,
            )
        }

        /// The state the CMS would run with: the cipher exists only when a key is usable.
        fn state(&self, conn: &DatabaseConnection) -> AiApiState {
            let config = crate::AiConfig::load(|name| self.env.get(name).cloned(), "127.0.0.1");
            let conn = Arc::new(conn.clone());
            AiApiState {
                conn: conn.clone(),
                provider: Some(Arc::new(test_support::FakeProvider::new(
                    Ok(vec!["gpt-5".into()]),
                    Ok("Text.".into()),
                ))),
                limiter: Arc::new(PgRateLimiter::new(conn.clone())),
                store: Arc::new(DbSettingsStore::new(conn)),
                cipher: config.key_ring().map(|ring| {
                    Arc::new(SecretCryptoCipher::new(ring.clone())) as Arc<dyn CredentialCipher>
                }),
                config: Arc::new(config),
            }
        }
    }

    const NEW_KEY_FILE: &str = "CMS_ENCRYPTION_KEY_FILE";
    const OLD_KEY_ID: &str = "ai-key-1";
    const OLD_KEY: &str = "Hx4dHBsaGRgXFhUUExIREA8ODQwLCgkIBwYFBAMCAQA=";
    const OTHER_KEY: &str = "AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE=";

    /// A row as the previous version stored it, under the old AI key.
    async fn save_old_row(conn: &DatabaseConnection) {
        let key = secret_crypto::MasterKey::from_base64(OLD_KEY_ID, OLD_KEY).expect("key");
        let ring = secret_crypto::KeyRing::new(key, None).expect("ring");
        let sealed = SecretCryptoCipher::new(ring).seal(b"sk-old").expect("seal");
        let settings = ProviderSettings {
            provider: Provider::OpenAi,
            endpoint_url: "https://api.openai.com/v1".to_owned(),
            model: "gpt-5".to_owned(),
        };
        DbSettingsStore::new(Arc::new(conn.clone()))
            .save(&actor("admin-1"), &settings, Some(&sealed))
            .await
            .expect("save old row");
    }

    async fn stored_row(conn: &DatabaseConnection) -> String {
        conn.query_one(Statement::from_string(
            DbBackend::Postgres,
            "SELECT row_to_json(t)::text AS row_json FROM ai_provider_settings t".to_owned(),
        ))
        .await
        .expect("query")
        .expect("row")
        .try_get("", "row_json")
        .expect("json")
    }

    async fn save_key(state: &AiApiState) -> Result<String, AiError> {
        let body =
            br#"{"provider":"openai","endpointUrl":"https://api.openai.com/v1","apiKey":"sk-new"}"#;
        handlers::settings::update_settings(state, &actor("admin-1"), body)
            .await
            .map(|view| view.credential_key_id.expect("key id"))
    }

    async fn assert_unavailable(state: &AiApiState, conn: &DatabaseConnection, case: &str) {
        let before = stored_row(conn).await;
        let view = handlers::settings::get_settings(state).await.expect("view");
        assert!(!view.key_storage_available, "{case}");
        let error = save_key(state).await.expect_err(case);
        assert_eq!(error, AiError::KeyUnavailable, "{case}");
        let response = crate::domain::response::ErrorResponse::from_ai_error(&error);
        assert_eq!(
            (response.status, response.body.error_code.as_str()),
            (503, "AI_KEY_UNAVAILABLE")
        );
        assert_eq!(stored_row(conn).await, before, "{case}: row unchanged");
    }

    #[cfg(unix)]
    #[tokio::test]
    #[ignore = "requires PostgreSQL (Docker or MY_CMS_TEST_PG_URL)"]
    async fn each_bad_key_file_makes_storage_unavailable() {
        let db = setup().await;
        let link = KeyFiles::new().file("target", KEY_A, 0o600);
        let link_path = link.dir.path().join("link");
        std::os::unix::fs::symlink(link.dir.path().join("target"), &link_path).expect("symlink");
        let link = link.with(NEW_KEY_FILE, &link_path.to_string_lossy());
        let thirty_one = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHg==";
        for (case, keys) in [
            (
                "missing",
                KeyFiles::new().with(NEW_KEY_FILE, "/no/such/file"),
            ),
            ("empty", KeyFiles::new().file(NEW_KEY_FILE, "", 0o600)),
            (
                "text",
                KeyFiles::new().file(NEW_KEY_FILE, "not base64!", 0o600),
            ),
            (
                "31 bytes",
                KeyFiles::new().file(NEW_KEY_FILE, thirty_one, 0o600),
            ),
            ("symlink", link),
            (
                "mode 0644",
                KeyFiles::new().file(NEW_KEY_FILE, KEY_A, 0o644),
            ),
        ] {
            assert_unavailable(&keys.state(&db.conn), &db.conn, case).await;
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    #[ignore = "requires PostgreSQL (Docker or MY_CMS_TEST_PG_URL)"]
    async fn only_old_ai_key_keeps_the_row_and_is_unavailable() {
        let db = setup().await;
        save_old_row(&db.conn).await;
        let keys = KeyFiles::new().old_ai_key(OLD_KEY);
        assert_unavailable(&keys.state(&db.conn), &db.conn, "old key only").await;
    }

    #[cfg(unix)]
    #[tokio::test]
    #[ignore = "requires PostgreSQL (Docker or MY_CMS_TEST_PG_URL)"]
    async fn old_row_opens_and_new_row_has_the_new_id() {
        let db = setup().await;
        save_old_row(&db.conn).await;
        let keys = KeyFiles::new()
            .file(NEW_KEY_FILE, KEY_A, 0o600)
            .old_ai_key(OLD_KEY);
        let state = keys.state(&db.conn);
        handlers::models::fetch_models(&state)
            .await
            .expect("the old row opens");
        assert_eq!(
            save_key(&state).await.expect("save"),
            "cms-5403074f696d681c"
        );

        let new_only = KeyFiles::new().file(NEW_KEY_FILE, KEY_A, 0o600);
        handlers::models::fetch_models(&new_only.state(&db.conn))
            .await
            .expect("the new row needs only the new key");
    }

    #[cfg(unix)]
    #[tokio::test]
    #[ignore = "requires PostgreSQL (Docker or MY_CMS_TEST_PG_URL)"]
    async fn same_id_other_bytes_keeps_the_row() {
        let db = setup().await;
        save_old_row(&db.conn).await;
        let before = stored_row(&db.conn).await;
        for (case, old_key) in [("wrong bytes", Some(OTHER_KEY)), ("id not loaded", None)] {
            let mut keys = KeyFiles::new().file(NEW_KEY_FILE, KEY_A, 0o600);
            if let Some(key) = old_key {
                keys = keys.old_ai_key(key);
            }
            let error = handlers::models::fetch_models(&keys.state(&db.conn))
                .await
                .expect_err(case);
            assert_eq!(error, AiError::CredentialUnreadable, "{case}");
            let response = crate::domain::response::ErrorResponse::from_ai_error(&error);
            assert_eq!(
                (response.status, response.body.error_code.as_str()),
                (409, "AI_CREDENTIAL_UNREADABLE")
            );
        }
        assert_eq!(stored_row(&db.conn).await, before);
    }

    #[test]
    fn store_errors_map_to_safe_internal_error() {
        assert_eq!(
            crate::domain::error::AiError::Internal.to_string(),
            "internal AI service error"
        );
    }
}
