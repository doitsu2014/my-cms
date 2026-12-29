//! One `CMS_ENCRYPTION_KEY_FILE` for backup packages and the AI provider key, proved on the
//! real gateway process. Backups are made by the production capture (`pg_dump` 15 must be on
//! `PATH`); role lookup, Supabase Storage and the AI provider are one local stub.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use domain_ai::domain::settings::AI_PROVIDER_KEY_CONTEXT;
use domain_backup::package::{Manifest, ManifestMeta, PackageWriter};
use reqwest::{Method, StatusCode};
use sea_orm::{ConnectionTrait, DatabaseBackend, DatabaseConnection, Statement};
use secret_crypto::{KeyRing, MasterKey};
use serde_json::{json, Value};
use sha2::Digest;
use test_helpers::{setup_test_space, ContainerAsyncPostgresEx, TestSpace};
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const ADMIN_SUB: &str = "0d6f6a7c-0000-4000-8000-0000000000aa";
const ADMIN_ROLE: &str = "my-headless-cms-administrator";
const OAUTH_KEY: &str = "oauth-secret-key-32-bytes-minimum!";
const MCP_HMAC_KEY: &str = "mcp-credential-hmac-key-32b-min!!";
const JWT_SECRET: &str = "gotrue-jwt-secret-not-oauth-key!!";
const ISSUER: &str = "http://127.0.0.1:8989";
const PROVIDER_KEY: &str = "sk-marked-provider-key-7f3a91";

/// Marked throwaway keys: 32 printable bytes, so a leak is visible in any encoding.
const NEW_KEY: &[u8; 32] = b"MARKED-NEW-CMS-KEY-0123456789abc";
const OLD_BACKUP_KEY: &[u8; 32] = b"MARKED-OLD-BACKUP-KEY-0123456789";
const OLD_AI_KEY: &[u8; 32] = b"MARKED-OLD-AI-KEY-0123456789abcd";

/// Settings a developer's shell could carry into the child process.
const KEY_SETTINGS: [&str; 8] = [
    "CMS_ENCRYPTION_KEY_FILE",
    "CMS_PREVIOUS_ENCRYPTION_KEY_FILE",
    "BACKUP_ENCRYPTION_KEY_FILE",
    "BACKUP_ENCRYPTION_KEY_ID",
    "AI_ENCRYPTION_KEY_FILE",
    "AI_ENCRYPTION_KEY_ID",
    "AI_PREVIOUS_ENCRYPTION_KEY_FILE",
    "AI_PREVIOUS_ENCRYPTION_KEY_ID",
];

fn base64(bytes: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

fn legacy_key(id: &str, bytes: &[u8]) -> MasterKey {
    MasterKey::from_base64(id, &base64(bytes)).unwrap()
}

fn new_key_id() -> String {
    MasterKey::from_key_material(&base64(NEW_KEY))
        .unwrap()
        .key_id()
        .to_owned()
}

type Env = Vec<(&'static str, String)>;

/// A database, a stub for every outside service, a login and a private folder.
struct World {
    _space: TestSpace,
    conn: DatabaseConnection,
    database_url: String,
    stub: MockServer,
    token: String,
    dir: tempfile::TempDir,
}

impl World {
    async fn new() -> Self {
        let space = setup_test_space().await;
        let database_url = space.postgres.database_url().await;
        let conn = space.postgres.get_database_connection().await;
        create_supabase_tables(&conn).await;
        Self {
            token: admin_token(&conn).await,
            stub: stub().await,
            _space: space,
            conn,
            database_url,
            dir: tempfile::tempdir().unwrap(),
        }
    }

    fn private_file(&self, name: &str, content: &str) -> String {
        let path = self.dir.path().join(name);
        std::fs::write(&path, content).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        }
        path.to_string_lossy().into_owned()
    }

    fn key_file(&self, name: &str, key: &[u8]) -> String {
        self.private_file(name, &base64(key))
    }

    fn new_key(&self) -> Env {
        vec![("CMS_ENCRYPTION_KEY_FILE", self.key_file("new.key", NEW_KEY))]
    }

    fn old_keys(&self, backup_id: &str, ai_id: &str) -> Env {
        vec![
            (
                "BACKUP_ENCRYPTION_KEY_FILE",
                self.key_file("old-backup.key", OLD_BACKUP_KEY),
            ),
            ("BACKUP_ENCRYPTION_KEY_ID", backup_id.to_owned()),
            (
                "AI_ENCRYPTION_KEY_FILE",
                self.key_file("old-ai.key", OLD_AI_KEY),
            ),
            ("AI_ENCRYPTION_KEY_ID", ai_id.to_owned()),
        ]
    }

    fn storage_root(&self) -> PathBuf {
        self.dir.path().join("storage")
    }

    fn command(&self, port: u16, keys: &Env) -> Command {
        let instances = json!([{
            "id": "local-1", "label": "Local instance", "environment": "local",
            "db_url": self.database_url, "storage_url": format!("{}/storage/v1", self.stub.uri()),
            "service_role_key": "storage-key", "app_schemas": ["public"],
        }]);
        let instances = self.private_file("instances.json", &instances.to_string());
        let mut command = Command::new(env!("CARGO_BIN_EXE_my-cms-api"));
        // Outside the repository, so that no `.env` file is loaded.
        command.current_dir(self.dir.path());
        for name in KEY_SETTINGS.iter().chain(&["MCP_MUTATIONS_ENABLED"]) {
            command.env_remove(name);
        }
        command
            .env("DATABASE_URL", &self.database_url)
            .env("SUPABASE_URL", self.stub.uri())
            .env("SUPABASE_INTERNAL_URL", self.stub.uri())
            .env("SUPABASE_SERVICE_ROLE_KEY", "service-role-key")
            .env("SUPABASE_JWT_SECRET", JWT_SECRET)
            .env("AUTHORIZATION_AUDIENCE", "authenticated")
            .env("MEDIA_BUCKET", "media")
            .env("MEDIA_BASE_URL", "http://127.0.0.1:9/media")
            .env("MCP_CREDENTIAL_HMAC_KEY", MCP_HMAC_KEY)
            .env("OAUTH_SECRET_KEY", OAUTH_KEY)
            .env("OAUTH_ISSUER", ISSUER)
            .env("MCP_RESOURCE_URL", format!("{ISSUER}/mcp"))
            .env("HOST", "127.0.0.1")
            .env("PORT", port.to_string())
            .env("RUST_LOG", "trace")
            .env("BACKUP_ENABLED", "true")
            .env("BACKUP_INSTANCES_FILE", instances)
            .env("BACKUP_STORAGE_ROOT", self.storage_root())
            .env("BACKUP_ALLOWED_ORIGINS", "http://localhost:3002")
            .env("BACKUP_REQUEST_TIMEOUT_SECS", "30")
            .env("BACKUP_MAX_HEADER_BYTES", "16384")
            .envs(keys.iter().map(|(name, value)| (*name, value)));
        command
    }

    async fn start(&self, keys: &Env) -> Gateway {
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .and_then(|listener| listener.local_addr())
            .unwrap()
            .port();
        // One file for both streams: a pipe nobody reads would block the process.
        let log = self
            .dir
            .path()
            .join(format!("gateway-{}.log", uuid::Uuid::new_v4()));
        let out = std::fs::File::create(&log).unwrap();
        let child = self
            .command(port, keys)
            .stdout(Stdio::from(out.try_clone().unwrap()))
            .stderr(Stdio::from(out))
            .spawn()
            .expect("start the gateway");
        let mut gateway = Gateway {
            child,
            log,
            base: format!("http://127.0.0.1:{port}"),
            token: self.token.clone(),
            bodies: String::new(),
        };
        gateway.wait_until_healthy().await;
        gateway
    }

    /// Run one offline command and return its exit state and whole output.
    fn cli(&self, keys: &Env, args: &[&str]) -> (bool, String) {
        let output = self.command(0, keys).args(args).output().unwrap();
        let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
        text.push_str(&String::from_utf8_lossy(&output.stderr));
        (output.status.success(), text)
    }

    async fn text(&self, sql: &str) -> String {
        self.conn
            .query_one(Statement::from_string(DatabaseBackend::Postgres, sql))
            .await
            .unwrap()
            .expect("one row")
            .try_get_by_index::<String>(0)
            .unwrap()
    }

    async fn package_manifest(&self, package_id: &str) -> Value {
        let id = uuid::Uuid::parse_str(package_id).unwrap();
        let sql = format!("SELECT manifest::text FROM backup_packages WHERE id = '{id}'");
        serde_json::from_str(&self.text(&sql).await).unwrap()
    }

    async fn ai_key_id(&self) -> String {
        self.text("SELECT coalesce(api_key_key_id, '') FROM ai_provider_settings WHERE id = 1")
            .await
    }

    /// The AI row as the CMS wrote it before the change, sealed under the old AI key.
    async fn seed_old_ai_row(&self, key_id: &str) {
        let sealed = secret_crypto::seal(
            &legacy_key(key_id, OLD_AI_KEY),
            AI_PROVIDER_KEY_CONTEXT,
            PROVIDER_KEY.as_bytes(),
        )
        .unwrap();
        self.conn
            .execute(Statement::from_sql_and_values(
                DatabaseBackend::Postgres,
                "UPDATE ai_provider_settings SET provider = 'openai', endpoint_url = $1, \
                 model = 'gpt-test', api_key_ciphertext = $2, api_key_key_id = $3, \
                 api_key_alg_version = $4, api_key_updated_at = now(), updated_at = now(), \
                 updated_by = 'test' WHERE id = 1",
                [
                    format!("{}/v1", self.stub.uri()).into(),
                    sealed.ciphertext_base64.into(),
                    sealed.key_id.into(),
                    (sealed.alg_version as i16).into(),
                ],
            ))
            .await
            .unwrap();
    }

    /// Everything a start without a usable key must leave alone.
    async fn stored_data(&self) -> (Vec<String>, Vec<(PathBuf, Vec<u8>)>) {
        let mut rows = Vec::new();
        for table in [
            "backup_jobs",
            "backup_packages",
            "backup_allocations",
            "ai_provider_settings",
        ] {
            let sql =
                format!("SELECT coalesce(json_agg(t ORDER BY id), '[]')::text FROM {table} t");
            rows.push(self.text(&sql).await);
        }
        let mut files = Vec::new();
        read_files(&self.storage_root(), &mut files);
        files.sort();
        (rows, files)
    }
}

fn read_files(dir: &Path, files: &mut Vec<(PathBuf, Vec<u8>)>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            read_files(&path, files);
        } else {
            let bytes = std::fs::read(&path).unwrap();
            files.push((path, bytes));
        }
    }
}

/// The empty `auth` and `storage` tables that a backup reads.
async fn create_supabase_tables(conn: &DatabaseConnection) {
    let auth = [
        "users",
        "identities",
        "sessions",
        "refresh_tokens",
        "mfa_factors",
        "mfa_challenges",
        "mfa_amr_claims",
        "one_time_tokens",
        "flow_state",
        "saml_relay_states",
    ]
    .map(|table| format!("CREATE TABLE auth.{table} (id text);"))
    .concat();
    conn.execute_unprepared(&format!(
        "CREATE SCHEMA auth; CREATE SCHEMA storage; {auth}
         CREATE TABLE auth.schema_migrations (version text);
         CREATE TABLE storage.migrations (id int);
         CREATE TABLE storage.buckets (id text, name text, public bool, file_size_limit bigint,
             allowed_mime_types text[]);
         CREATE TABLE storage.objects (bucket_id text, name text, metadata jsonb);"
    ))
    .await
    .unwrap();
}

async fn stub() -> MockServer {
    let server = MockServer::start().await;
    let user = json!({
        "id": ADMIN_SUB, "email": "admin@example.com", "app_metadata": { "roles": [ADMIN_ROLE] },
    });
    Mock::given(method("GET"))
        .and(path(format!("/auth/v1/admin/users/{ADMIN_SUB}")))
        .respond_with(ResponseTemplate::new(200).set_body_json(user))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/storage/v1/bucket"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .mount(&server)
        .await;
    // Only the decrypted provider key gets a model list.
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .and(header("authorization", format!("Bearer {PROVIDER_KEY}")))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({ "data": [{ "id": "gpt-test" }] })),
        )
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .and(header("authorization", format!("Bearer {PROVIDER_KEY}")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "choices": [{ "message": { "content": "A suggested sentence." } }],
        })))
        .mount(&server)
        .await;
    server
}

async fn admin_token(conn: &DatabaseConnection) -> String {
    domain_auth::oauth::migrations::run(conn).await.unwrap();
    let key = domain_auth::OAuthSecretKey::new(
        OAUTH_KEY.as_bytes(),
        MCP_HMAC_KEY.as_bytes(),
        JWT_SECRET.as_bytes(),
    )
    .unwrap();
    let token = domain_auth::generate_secret().unwrap();
    let grant = domain_auth::testing::TokenGrant {
        client_id: "cms-admin",
        sub: ADMIN_SUB,
        resource: ISSUER,
        scope: "cms:api",
    };
    domain_auth::testing::insert_access(conn, &key, &token, &grant)
        .await
        .unwrap();
    token
}

/// A running gateway process; killed when dropped.
struct Gateway {
    child: Child,
    log: PathBuf,
    base: String,
    token: String,
    /// Every answer so far, for the leak check.
    bodies: String,
}

impl Drop for Gateway {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Gateway {
    fn log(&self) -> String {
        String::from_utf8_lossy(&std::fs::read(&self.log).unwrap()).into_owned()
    }

    async fn wait_until_healthy(&mut self) {
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            if let Ok(response) = reqwest::get(format!("{}/healthz", self.base)).await {
                if response.status().is_success() {
                    return;
                }
            }
            if let Ok(Some(status)) = self.child.try_wait() {
                panic!("the gateway exited with {status}: {}", self.log());
            }
            assert!(Instant::now() < deadline, "not healthy: {}", self.log());
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    async fn send(&mut self, request: reqwest::RequestBuilder) -> (StatusCode, Vec<u8>) {
        let response = request.bearer_auth(&self.token).send().await.unwrap();
        let status = response.status();
        let headers = format!("{:?}", response.headers());
        let body = response.bytes().await.unwrap().to_vec();
        self.bodies.push_str(&headers);
        self.bodies.push_str(&String::from_utf8_lossy(&body));
        (status, body)
    }

    async fn call(
        &mut self,
        method: Method,
        uri: &str,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let mut request = reqwest::Client::new()
            .request(method, format!("{}{uri}", self.base))
            .header("Idempotency-Key", uuid::Uuid::new_v4().to_string());
        if let Some(body) = body {
            request = request.json(&body);
        }
        let (status, body) = self.send(request).await;
        (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
    }

    async fn get(&mut self, uri: &str) -> Value {
        let (status, body) = self.call(Method::GET, uri, None).await;
        assert_eq!(status, StatusCode::OK, "{uri}: {body}");
        body
    }

    /// Create a backup, wait for it and return `(job id, package id)`.
    async fn back_up(&mut self) -> (String, String) {
        let request = json!({ "instance_id": "local-1" });
        let (status, body) = self.call(Method::POST, "/backup/jobs", Some(request)).await;
        assert_eq!(status, StatusCode::ACCEPTED, "{body}");
        let id = body["job"]["id"].as_str().unwrap().to_owned();
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            let job = self.get(&format!("/backup/jobs/{id}")).await["job"].clone();
            match job["status"].as_str() {
                Some("queued" | "running") if Instant::now() < deadline => {
                    tokio::time::sleep(Duration::from_millis(250)).await;
                }
                Some("succeeded") => {
                    let package = job["package_id"].as_str().expect("a package").to_owned();
                    return (id, package);
                }
                _ => panic!("backup did not succeed (is pg_dump on PATH?): {job}"),
            }
        }
    }

    async fn upload(&mut self, package: Vec<u8>) -> String {
        let request = reqwest::Client::new()
            .post(format!("{}/backup/packages?target=local-1", self.base))
            .header("content-type", "application/zip")
            .body(package);
        let (status, body) = self.send(request).await;
        let body: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(status, StatusCode::CREATED, "{body}");
        body["package"]["id"].as_str().unwrap().to_owned()
    }

    /// The same package through the routes for parts, with every answer collected.
    async fn upload_in_parts(&mut self, package: &[u8]) -> String {
        let begin = json!({ "target_instance_id": "local-1", "bytes": package.len() });
        let (status, body) = self
            .call(Method::POST, "/backup/uploads", Some(begin.clone()))
            .await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        let cancelled = body["upload"]["id"].as_str().unwrap();
        let uri = format!("/backup/uploads/{cancelled}");
        let (status, body) = self.call(Method::DELETE, &uri, None).await;
        assert_eq!(status, StatusCode::NO_CONTENT, "{body}");

        let (_, body) = self
            .call(Method::POST, "/backup/uploads", Some(begin))
            .await;
        let uri = format!("/backup/uploads/{}", body["upload"]["id"].as_str().unwrap());
        let part_size = body["upload"]["part_size"].as_u64().unwrap() as usize;
        for (n, part) in package.chunks(part_size).enumerate() {
            let digest = sha2::Sha256::digest(part);
            let digest: String = digest.iter().map(|b| format!("{b:02x}")).collect();
            let request = reqwest::Client::new()
                .put(format!("{}{uri}/parts/{n}?sha256={digest}", self.base))
                .header("content-type", "application/octet-stream")
                .body(part.to_vec());
            let (status, body) = self.send(request).await;
            let body = String::from_utf8_lossy(&body);
            assert_eq!(status, StatusCode::OK, "{body}");
        }
        let state = self.get(&uri).await;
        assert_eq!(state["upload"]["received_bytes"], package.len());
        let uri = format!("{uri}/complete");
        let (status, body) = self.call(Method::POST, &uri, None).await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        body["package"]["id"].as_str().unwrap().to_owned()
    }

    async fn assert_preflight_passes(&mut self, package_id: &str) {
        let request = json!({ "package_id": package_id, "target_instance_id": "local-1" });
        let (status, body) = self
            .call(Method::POST, "/backup/preflight", Some(request))
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert!(body.to_string().contains("\"passed\""), "{body}");
    }

    async fn save_provider_key(&mut self, stub: &MockServer) -> (StatusCode, Value) {
        let request = json!({
            "provider": "openai", "endpointUrl": format!("{}/v1", stub.uri()),
            "model": "gpt-test", "apiKey": PROVIDER_KEY,
        });
        self.call(Method::PUT, "/ai/settings", Some(request)).await
    }

    /// The stub lists models only for the right provider key, so this proves that the stored
    /// key was opened.
    async fn assert_provider_key_opens(&mut self) {
        let models = self.get("/ai/models").await;
        assert_eq!(models["models"], json!(["gpt-test"]));
    }
}

/// A package as the CMS made it before the change, that fits the same target.
fn old_package(key_id: &str, manifest: Value, dump: &[u8]) -> Vec<u8> {
    let like: Manifest = serde_json::from_value(manifest).unwrap();
    let ring = KeyRing::new(legacy_key(key_id, OLD_BACKUP_KEY), None).unwrap();
    let mut writer = PackageWriter::new(
        std::io::Cursor::new(Vec::new()),
        uuid::Uuid::new_v4(),
        &ring,
    )
    .unwrap();
    writer
        .add_component("database", "database.dump.enc", dump)
        .unwrap();
    let meta = ManifestMeta {
        created_at: like.created_at,
        source: like.source,
        versions: like.versions,
        consistency: like.consistency,
        counts: like.counts,
        flagged_objects: like.flagged_objects,
    };
    writer.finish(meta).unwrap().into_inner()
}

fn key_id_of(manifest: &Value) -> &str {
    manifest["encryption"]["key_id"].as_str().expect("key id")
}

/// AC1: only the new setting; backup, preflight, saving and reading the AI key all work.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires PostgreSQL and pg_dump 15"]
async fn one_key_serves_backup_and_ai() {
    let world = World::new().await;
    let mut gateway = world.start(&world.new_key()).await;

    let (_, package) = gateway.back_up().await;
    gateway.assert_preflight_passes(&package).await;
    let (status, body) = gateway.save_provider_key(&world.stub).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    gateway.assert_provider_key_opens().await;

    let id = new_key_id();
    assert!(id.starts_with("cms-"));
    assert_eq!(key_id_of(&world.package_manifest(&package).await), id);
    assert_eq!(world.ai_key_id().await, id);
}

/// AC2: old data opens beside the new key; new data carries only the new id.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires PostgreSQL and pg_dump 15"]
async fn two_old_keys_beside_the_new_one() {
    for (backup_id, ai_id) in [("backup-key-1", "ai-key-1"), ("key-1", "key-1")] {
        let world = World::new().await;
        // The AI table must exist before the old row can be written.
        domain_ai::migrations_cli::run(&world.conn).await.unwrap();
        world.seed_old_ai_row(ai_id).await;
        let mut keys = world.new_key();
        keys.extend(world.old_keys(backup_id, ai_id));
        let mut gateway = world.start(&keys).await;

        gateway.assert_provider_key_opens().await;
        assert_eq!(world.ai_key_id().await, ai_id, "reading changes nothing");

        let (_, new_package) = gateway.back_up().await;
        let manifest = world.package_manifest(&new_package).await;
        assert_eq!(key_id_of(&manifest), new_key_id());
        gateway.assert_preflight_passes(&new_package).await;

        let old = old_package(backup_id, manifest, b"old dump");
        let old = gateway.upload(old).await;
        assert_eq!(key_id_of(&world.package_manifest(&old).await), backup_id);
        gateway.assert_preflight_passes(&old).await;

        let (status, body) = gateway.save_provider_key(&world.stub).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(world.ai_key_id().await, new_key_id());
        gateway.assert_provider_key_opens().await;
    }
}

/// AC3 and AC4: without a usable new key both features are off, and stored data is untouched.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires PostgreSQL and pg_dump 15"]
async fn both_features_start_unavailable_without_a_key() {
    let world = World::new().await;
    {
        let mut gateway = world.start(&world.new_key()).await;
        gateway.back_up().await;
        let (status, body) = gateway.save_provider_key(&world.stub).await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    let before = world.stored_data().await;
    assert!(!before.1.is_empty(), "a stored package file");

    let missing = world.dir.path().join("missing.key");
    let missing = vec![(
        "CMS_ENCRYPTION_KEY_FILE",
        missing.to_string_lossy().into_owned(),
    )];
    let old_only = world.old_keys("backup-key-1", "ai-key-1");
    for (case, keys) in [("missing file", missing), ("old keys only", old_only)] {
        let mut gateway = world.start(&keys).await;
        let status = gateway.get("/backup/status").await;
        assert_eq!(status["state"], "disabled", "{case}");
        assert_eq!(status["disabled_reason"], "KEY_UNAVAILABLE", "{case}");
        let settings = gateway.get("/ai/settings").await;
        assert_eq!(settings["keyStorageAvailable"], false, "{case}");

        let request = json!({ "instance_id": "local-1" });
        let (status, _) = gateway
            .call(Method::POST, "/backup/jobs", Some(request))
            .await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{case}");
        let (status, body) = gateway.save_provider_key(&world.stub).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{case}");
        assert!(body.to_string().contains("AI_KEY_UNAVAILABLE"), "{body}");
        drop(gateway);
        assert_eq!(world.stored_data().await, before, "{case}");
    }
}

/// Every form in which a key could appear in text.
fn forms_of(secret: &[u8]) -> Vec<String> {
    use base64::engine::general_purpose::{STANDARD_NO_PAD, URL_SAFE_NO_PAD};
    use base64::Engine;
    let hex: String = secret.iter().map(|b| format!("{b:02x}")).collect();
    vec![
        String::from_utf8(secret.to_vec()).unwrap(),
        STANDARD_NO_PAD.encode(secret),
        URL_SAFE_NO_PAD.encode(secret),
        format!("{secret:?}"),
        hex.to_uppercase(),
        hex,
    ]
}

/// AC25: no key bytes and no provider key in the log, any answer or any command output.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires PostgreSQL and pg_dump 15"]
async fn marked_keys_never_leave_the_process() {
    let world = World::new().await;
    domain_ai::migrations_cli::run(&world.conn).await.unwrap();
    world.seed_old_ai_row("ai-key-1").await;
    let mut keys = world.new_key();
    keys.extend(world.old_keys("backup-key-1", "ai-key-1"));

    let (rotated, mut output) = world.cli(&keys, &["ai", "rotate-credentials"]);
    assert!(rotated && output.contains("rotated=1"), "{output}");

    let mut gateway = world.start(&keys).await;
    let (job, package) = gateway.back_up().await;
    gateway.assert_preflight_passes(&package).await;
    let manifest = world.package_manifest(&package).await;
    // More than one part, so that a full 8 MiB part passes the whole gateway.
    let old = old_package("backup-key-1", manifest, &vec![7; 9 << 20]);
    let in_parts = gateway.upload_in_parts(&old).await;
    gateway.assert_preflight_passes(&in_parts).await;
    let whole = gateway.upload(old).await;
    gateway.assert_preflight_passes(&whole).await;
    let (status, _) = gateway.save_provider_key(&world.stub).await;
    assert_eq!(status, StatusCode::OK);
    gateway.assert_provider_key_opens().await;
    let suggestion = json!({
        "field": "article_body", "contextBefore": "Some text.", "draftConsent": true,
    });
    let (status, body) = gateway
        .call(Method::POST, "/ai/suggestions", Some(suggestion))
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    // Refused: a real restore would replace the tables of the CMS under test.
    let restore = json!({
        "package_id": package, "target_instance_id": "local-1", "confirm_target": "other",
    });
    let (status, body) = gateway
        .call(Method::POST, "/backup/restore", Some(restore))
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    for uri in [
        "/backup/status",
        "/backup/instances",
        "/backup/jobs",
        "/ai/settings",
    ] {
        gateway.get(uri).await;
    }
    let download = format!("{}/backup/jobs/{job}/download", gateway.base);
    let (status, zip) = gateway.send(reqwest::Client::new().get(download)).await;
    assert_eq!(status, StatusCode::OK);

    let zip_path = world.dir.path().join("package.zip");
    std::fs::write(&zip_path, zip).unwrap();
    let out = world.dir.path().join("plain");
    let args = ["backup", "decrypt", zip_path.to_str().unwrap()];
    let (decrypted, text) = world.cli(&keys, &[&args[..], &[out.to_str().unwrap()]].concat());
    assert!(decrypted, "{text}");
    output.push_str(&text);

    let log = gateway.log();
    assert!(log.contains(&new_key_id()), "the active key id is logged");
    assert!(
        log.contains("TRACE"),
        "the check reads the most verbose log"
    );
    for (place, text) in [
        ("log", &log),
        ("answers", &gateway.bodies),
        ("command output", &output),
    ] {
        let secrets = [
            &NEW_KEY[..],
            &OLD_BACKUP_KEY[..],
            &OLD_AI_KEY[..],
            PROVIDER_KEY.as_bytes(),
        ];
        for (index, secret) in secrets.into_iter().enumerate() {
            for (form, value) in forms_of(secret).into_iter().enumerate() {
                assert!(
                    !text.contains(&value),
                    "secret {index} in form {form} is in the {place}"
                );
            }
        }
    }
}
