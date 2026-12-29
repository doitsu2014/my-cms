use std::path::Path;
use std::process::{Command, Output};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use domain_ai::domain::provider::Provider;
use domain_ai::domain::settings::AI_PROVIDER_KEY_CONTEXT;
use domain_ai::handlers;
use domain_ai::infra::{
    db_settings_store::DbSettingsStore, pg_rate_limiter::PgRateLimiter,
    secret_cipher::SecretCryptoCipher,
};
use domain_ai::ports::{ProviderClient, ProviderTarget, SuggestionPrompt};
use domain_ai::{AiApiState, AiConfigState, AiError};
use domain_interface::AuthenticatedActor;
use sea_orm::{ConnectionTrait, Database, DatabaseBackend, DatabaseConnection, Statement};
use secret_crypto::{KeyRing, MasterKey, SealedSecret};
use test_helpers::setup_test_space;

const OLD_KEY_ID: &str = "ai-old";
const OLD_KEY_B64: &str = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8=";
const NEW_KEY_B64: &str = "AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE=";
const LOST_KEY_B64: &str = "AgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgI=";
const WRONG_KEY_B64: &str = "AwMDAwMDAwMDAwMDAwMDAwMDAwMDAwMDAwMDAwMDAwM=";
const PROVIDER_PLAINTEXT: &str = "sk-rotate-provider-key-secret";
const REENTERED_PLAINTEXT: &str = "sk-reentered-provider-key-secret";

async fn database_url() -> (test_helpers::TestSpace, String) {
    let space = setup_test_space().await;
    let database_url = space.postgres.database_url().await;
    (space, database_url)
}

fn write_key(dir: &Path, name: &str, content: &str) -> String {
    let path = dir.join(name);
    std::fs::write(&path, content).expect("write key");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).expect("chmod");
    }
    path.to_string_lossy().into_owned()
}

fn one_key(b64: &str) -> MasterKey {
    MasterKey::from_key_material(b64).expect("key")
}

fn sealed(ciphertext_base64: String, key_id: String, alg_version: i16) -> SealedSecret {
    SealedSecret {
        ciphertext_base64,
        key_id,
        alg_version: alg_version as u16,
    }
}

fn rotate_command(dir: &Path, env: &[(&str, &str)]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_my-cms-api"));
    command.current_dir(dir).arg("ai").arg("rotate-credentials");
    for name in [
        "DATABASE_URL",
        "CMS_ENCRYPTION_KEY_FILE",
        "CMS_PREVIOUS_ENCRYPTION_KEY_FILE",
        "AI_ENCRYPTION_KEY_FILE",
        "AI_ENCRYPTION_KEY_ID",
        "AI_PREVIOUS_ENCRYPTION_KEY_FILE",
        "AI_PREVIOUS_ENCRYPTION_KEY_ID",
        "HOST",
        "RUST_LOG",
    ] {
        command.env_remove(name);
    }
    for (name, value) in env {
        command.env(name, value);
    }
    command
}

fn combined(output: &Output) -> String {
    format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

async fn seed_encrypted_row(conn: &DatabaseConnection, plaintext: &str) -> (String, String) {
    domain_ai::migrations_cli::run(conn)
        .await
        .expect("ai migrations");
    let old_master = MasterKey::from_base64(OLD_KEY_ID, OLD_KEY_B64).expect("old key");
    let sealed = secret_crypto::seal(&old_master, AI_PROVIDER_KEY_CONTEXT, plaintext.as_bytes())
        .expect("seal");
    conn.execute(Statement::from_sql_and_values(
        DatabaseBackend::Postgres,
        "UPDATE ai_provider_settings
         SET provider = $1, endpoint_url = $2, model = $3,
             api_key_ciphertext = $4, api_key_key_id = $5, api_key_alg_version = $6,
             api_key_updated_at = now(), updated_at = now(), updated_by = 'test'
         WHERE id = 1",
        [
            "openai".into(),
            "https://api.openai.com/v1".into(),
            "gpt-test".into(),
            sealed.ciphertext_base64.clone().into(),
            sealed.key_id.clone().into(),
            (sealed.alg_version as i16).into(),
        ],
    ))
    .await
    .expect("seed row");
    (sealed.ciphertext_base64, sealed.key_id)
}

async fn read_row(conn: &DatabaseConnection) -> (String, String, i16) {
    let row = conn
        .query_one(Statement::from_string(
            DatabaseBackend::Postgres,
            "SELECT api_key_ciphertext, api_key_key_id, api_key_alg_version
             FROM ai_provider_settings WHERE id = 1"
                .to_owned(),
        ))
        .await
        .expect("query")
        .expect("row");
    (
        row.try_get::<String>("", "api_key_ciphertext")
            .expect("ciphertext"),
        row.try_get::<String>("", "api_key_key_id").expect("key id"),
        row.try_get::<i16>("", "api_key_alg_version").expect("alg"),
    )
}

async fn row_json(conn: &DatabaseConnection) -> String {
    conn.query_one(Statement::from_string(
        DatabaseBackend::Postgres,
        "SELECT row_to_json(t)::text AS row_json FROM (
            SELECT provider, endpoint_url, model, api_key_ciphertext,
                   api_key_key_id, api_key_alg_version, updated_by
            FROM ai_provider_settings WHERE id = 1
         ) t"
        .to_owned(),
    ))
    .await
    .expect("query")
    .expect("row")
    .try_get::<String>("", "row_json")
    .expect("json")
}

struct RecordingProvider {
    target: Mutex<Option<ProviderTarget>>,
    prompt: Mutex<Option<SuggestionPrompt>>,
}

impl RecordingProvider {
    fn new() -> Self {
        Self {
            target: Mutex::new(None),
            prompt: Mutex::new(None),
        }
    }
}

#[async_trait]
impl ProviderClient for RecordingProvider {
    async fn list_models(&self, target: &ProviderTarget) -> Result<Vec<String>, AiError> {
        *self.target.lock().expect("target") = Some(target.clone());
        Ok(vec!["gpt-test".to_owned()])
    }

    async fn suggest(
        &self,
        target: &ProviderTarget,
        prompt: &SuggestionPrompt,
    ) -> Result<String, AiError> {
        *self.target.lock().expect("target") = Some(target.clone());
        *self.prompt.lock().expect("prompt") = Some(prompt.clone());
        Ok("Recovered sentence. Extra sentence.".to_owned())
    }
}

#[tokio::test]
#[ignore = "requires Docker for PostgreSQL testcontainer"]
async fn rotate_reencrypts_idempotently_recovers_lost_key_and_never_prints_secrets() {
    let (_space, database_url) = database_url().await;
    let conn = Database::connect(&database_url)
        .await
        .expect("database connection");
    let (old_ciphertext, old_key_id) = seed_encrypted_row(&conn, PROVIDER_PLAINTEXT).await;
    assert_eq!(old_key_id, OLD_KEY_ID);

    let dir = tempfile::tempdir().expect("tempdir");
    let old_key_file = write_key(dir.path(), "old.key", OLD_KEY_B64);
    let new_key_file = write_key(dir.path(), "new.key", NEW_KEY_B64);
    let lost_key_file = write_key(dir.path(), "lost.key", LOST_KEY_B64);
    let wrong_key_file = write_key(dir.path(), "wrong.key", WRONG_KEY_B64);
    let (new_key, lost_key) = (one_key(NEW_KEY_B64), one_key(LOST_KEY_B64));
    let (new_key_id, lost_key_id) = (new_key.key_id(), lost_key.key_id());

    // The old id with other key bytes: the command fails and the row stays as it was.
    let output = rotate_command(
        dir.path(),
        &[
            ("DATABASE_URL", &database_url),
            ("CMS_ENCRYPTION_KEY_FILE", &new_key_file),
            ("AI_ENCRYPTION_KEY_FILE", &wrong_key_file),
            ("AI_ENCRYPTION_KEY_ID", OLD_KEY_ID),
            ("HOST", "127.0.0.1"),
        ],
    )
    .output()
    .expect("run with a wrong old key");
    let text = combined(&output);
    assert!(!output.status.success(), "{text}");
    assert!(text.contains("CREDENTIAL_UNREADABLE"), "{text}");
    let (ciphertext, key_id, _) = read_row(&conn).await;
    assert_eq!(
        (ciphertext, key_id),
        (old_ciphertext.clone(), OLD_KEY_ID.to_owned())
    );

    // First run rotates the old credential to the new active key.
    let output = rotate_command(
        dir.path(),
        &[
            ("DATABASE_URL", &database_url),
            ("CMS_ENCRYPTION_KEY_FILE", &new_key_file),
            ("AI_ENCRYPTION_KEY_FILE", &old_key_file),
            ("AI_ENCRYPTION_KEY_ID", OLD_KEY_ID),
            ("HOST", "127.0.0.1"),
        ],
    )
    .output()
    .expect("run rotate-credentials");
    let text = combined(&output);
    assert!(output.status.success(), "{text}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        "rotated=1 skipped=0 failed=0"
    );
    for secret in [
        PROVIDER_PLAINTEXT,
        OLD_KEY_B64,
        NEW_KEY_B64,
        old_ciphertext.as_str(),
    ] {
        assert!(
            !text.contains(secret),
            "CLI output leaked {secret:?}: {text}"
        );
    }

    let (new_ciphertext, key_id, alg_version) = read_row(&conn).await;
    assert_eq!(key_id, new_key_id);
    assert_ne!(new_ciphertext, old_ciphertext);
    let new_ring = KeyRing::new(one_key(NEW_KEY_B64), None).expect("without the old key");
    assert_eq!(
        new_ring
            .open(
                AI_PROVIDER_KEY_CONTEXT,
                &sealed(new_ciphertext.clone(), key_id.clone(), alg_version)
            )
            .expect("decrypt under new key"),
        PROVIDER_PLAINTEXT.as_bytes()
    );
    let old_master = MasterKey::from_base64(OLD_KEY_ID, OLD_KEY_B64).expect("old");
    assert!(secret_crypto::open(
        &old_master,
        AI_PROVIDER_KEY_CONTEXT,
        &sealed(new_ciphertext.clone(), key_id.clone(), alg_version)
    )
    .is_err());
    assert!(!row_json(&conn).await.contains(PROVIDER_PLAINTEXT));

    // Second run is idempotent: skipped, ciphertext unchanged.
    let output = rotate_command(
        dir.path(),
        &[
            ("DATABASE_URL", &database_url),
            ("CMS_ENCRYPTION_KEY_FILE", &new_key_file),
            ("AI_ENCRYPTION_KEY_FILE", &old_key_file),
            ("AI_ENCRYPTION_KEY_ID", OLD_KEY_ID),
            ("HOST", "127.0.0.1"),
        ],
    )
    .output()
    .expect("second run");
    let text = combined(&output);
    assert!(output.status.success(), "{text}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        "rotated=0 skipped=1 failed=0"
    );
    let (again_ciphertext, again_key_id, _) = read_row(&conn).await;
    assert_eq!(again_ciphertext, new_ciphertext);
    assert_eq!(again_key_id, new_key_id);

    // Missing or invalid key files fail closed, non-zero, with no DB change or plaintext.
    let invalid_key_file = write_key(dir.path(), "invalid.key", "not-a-key");
    let loose_key_file = write_key(dir.path(), "loose.key", NEW_KEY_B64);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&loose_key_file, std::fs::Permissions::from_mode(0o644))
            .expect("chmod loose");
    }
    for key_file in [
        dir.path()
            .join("missing.key")
            .to_string_lossy()
            .into_owned(),
        invalid_key_file,
        loose_key_file,
    ] {
        let output = rotate_command(
            dir.path(),
            &[
                ("DATABASE_URL", &database_url),
                ("CMS_ENCRYPTION_KEY_FILE", &key_file),
                ("HOST", "127.0.0.1"),
            ],
        )
        .output()
        .expect("run invalid key");
        let text = combined(&output);
        assert!(!output.status.success(), "{key_file}: {text}");
        assert!(text.contains("AI_KEY_UNAVAILABLE"), "{key_file}: {text}");
        assert!(!text.contains(PROVIDER_PLAINTEXT), "{key_file}: {text}");
    }
    let (unchanged_ciphertext, unchanged_key_id, _) = read_row(&conn).await;
    assert_eq!(unchanged_ciphertext, new_ciphertext);
    assert_eq!(unchanged_key_id, new_key_id);

    let output = rotate_command(
        dir.path(),
        &[
            ("CMS_ENCRYPTION_KEY_FILE", &new_key_file),
            ("HOST", "127.0.0.1"),
        ],
    )
    .output()
    .expect("run without database");
    let text = combined(&output);
    assert!(!output.status.success(), "{text}");
    assert!(text.contains("DATABASE_URL_MISSING"), "{text}");

    // Simulated lost key: rotate fails closed and leaves the row unchanged.
    let output = rotate_command(
        dir.path(),
        &[
            ("DATABASE_URL", &database_url),
            ("CMS_ENCRYPTION_KEY_FILE", &lost_key_file),
            ("HOST", "127.0.0.1"),
        ],
    )
    .output()
    .expect("lost key run");
    let text = combined(&output);
    assert!(!output.status.success(), "{text}");
    assert!(text.contains("CREDENTIAL_UNREADABLE"), "{text}");
    let (after_lost_ciphertext, after_lost_key_id, _) = read_row(&conn).await;
    assert_eq!(after_lost_ciphertext, new_ciphertext);
    assert_eq!(after_lost_key_id, new_key_id);

    // Administrator re-entry through PUT /ai/settings overwrites the unreadable ciphertext
    // under the new key and restores model fetch and suggestions.
    let env = std::collections::HashMap::from([(
        "CMS_ENCRYPTION_KEY_FILE".to_owned(),
        lost_key_file.clone(),
    )]);
    let config = AiConfigState::load(move |key| env.get(key).cloned(), "127.0.0.1");
    assert!(config.key_storage_available());
    let cipher = Arc::new(SecretCryptoCipher::new(
        config.key_ring().expect("ring").clone(),
    ));
    let provider = Arc::new(RecordingProvider::new());
    let conn_arc = Arc::new(conn.clone());
    let state = AiApiState {
        conn: conn_arc.clone(),
        config: Arc::new(config),
        provider: Some(provider.clone()),
        limiter: Arc::new(PgRateLimiter::new(conn_arc.clone())),
        store: Arc::new(DbSettingsStore::new(conn_arc)),
        cipher: Some(cipher),
    };
    let admin = AuthenticatedActor {
        user_id: "admin".to_owned(),
        email: None,
        primary_role: "authenticated".to_owned(),
        app_roles: vec!["my-headless-cms-administrator".to_owned()],
    };
    let writer = AuthenticatedActor {
        user_id: "writer".to_owned(),
        email: None,
        primary_role: "authenticated".to_owned(),
        app_roles: vec!["my-headless-cms-writer".to_owned()],
    };
    let put = serde_json::json!({
        "provider": "openai",
        "endpointUrl": "https://api.openai.com/v1",
        "model": "gpt-test",
        "apiKey": REENTERED_PLAINTEXT
    });
    let view = handlers::settings::update_settings(&state, &admin, put.to_string().as_bytes())
        .await
        .expect("re-entered settings");
    assert!(view.has_credential);
    assert_eq!(view.credential_key_id.as_deref(), Some(lost_key_id));

    let (reentered_ciphertext, reentered_key_id, reentered_alg) = read_row(&conn).await;
    assert_ne!(reentered_ciphertext, new_ciphertext);
    assert_eq!(reentered_key_id, lost_key_id);
    let lost_master = one_key(LOST_KEY_B64);
    assert_eq!(
        secret_crypto::open(
            &lost_master,
            AI_PROVIDER_KEY_CONTEXT,
            &sealed(
                reentered_ciphertext.clone(),
                reentered_key_id,
                reentered_alg
            )
        )
        .expect("decrypt re-entered key"),
        REENTERED_PLAINTEXT.as_bytes()
    );
    assert!(!row_json(&conn).await.contains(REENTERED_PLAINTEXT));

    let models = handlers::models::fetch_models(&state)
        .await
        .expect("models after re-entry");
    assert_eq!(models.models, vec!["gpt-test".to_string()]);
    assert_eq!(
        provider
            .target
            .lock()
            .expect("target")
            .as_ref()
            .expect("captured target")
            .api_key,
        REENTERED_PLAINTEXT
    );

    let suggestion_payload = serde_json::json!({
        "field": "article_body",
        "contextBefore": "Draft before",
        "contextAfter": "Draft after",
        "draftConsent": true
    });
    let response =
        handlers::suggestions::suggest(&state, &writer, suggestion_payload.to_string().as_bytes())
            .await
            .expect("suggestion after re-entry");
    assert_eq!(response.suggestion, "Recovered sentence.");
    let prompt = provider
        .prompt
        .lock()
        .expect("prompt")
        .clone()
        .expect("prompt");
    assert_eq!(prompt.model, "gpt-test");
    assert_eq!(
        provider
            .target
            .lock()
            .expect("target")
            .as_ref()
            .expect("captured target")
            .provider,
        Provider::OpenAi
    );
}
