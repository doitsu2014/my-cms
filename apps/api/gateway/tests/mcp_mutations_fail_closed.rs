use std::process::Command;

use test_helpers::{setup_test_space, ContainerAsyncPostgresEx};

#[tokio::test]
async fn gateway_process_exits_nonzero_when_mcp_mutations_enabled() {
    let space = setup_test_space().await;
    let port = space.postgres.get_host_port_ipv4(5432).await.unwrap();
    let database_url = format!("postgres://postgres:postgres@127.0.0.1:{port}/postgres");
    let _ = space.postgres.get_database_connection().await;

    let bin = env!("CARGO_BIN_EXE_my-cms-api");
    let output = Command::new(bin)
        .env("MCP_MUTATIONS_ENABLED", "true")
        .env("DATABASE_URL", &database_url)
        .env("SUPABASE_URL", "http://127.0.0.1:9")
        .env("SUPABASE_SERVICE_ROLE_KEY", "service-role-key-not-used")
        .env("SUPABASE_JWT_SECRET", "gotrue-jwt-secret-not-oauth-key!!")
        .env("AUTHORIZATION_AUDIENCE", "authenticated")
        .env("OPENAI_API_KEY", "sk-test-not-used")
        .env("MEDIA_BUCKET", "media")
        .env("MEDIA_BASE_URL", "http://127.0.0.1:9/media")
        .env("MCP_CREDENTIAL_HMAC_KEY", "mcp-credential-hmac-key-32b-min!!")
        .env("OAUTH_SECRET_KEY", "oauth-secret-key-32-bytes-minimum!")
        .env("OAUTH_ISSUER", "http://127.0.0.1:8989")
        .env("MCP_RESOURCE_URL", "http://127.0.0.1:8989/mcp")
        .env("HOST", "127.0.0.1")
        .output()
        .expect("spawn gateway");
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let combined = format!("{stderr}\n{stdout}");
    assert!(
        !output.status.success(),
        "expected non-zero exit, got {:?}; output: {combined}",
        output.status.code()
    );
    assert!(
        combined.contains("MCP mutations cannot be enabled before security review")
            || combined.contains("config validation failed"),
        "expected mutations fail-closed message, got: {combined}"
    );
}
