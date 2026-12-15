use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use test_helpers::{setup_test_space, ContainerAsyncPostgresEx, TestSpace};

/// The complete gateway environment for these process tests (loopback bind).
fn gateway_env(database_url: &str, port: u16) -> Vec<(&'static str, String)> {
    vec![
        ("DATABASE_URL", database_url.to_string()),
        ("SUPABASE_URL", "http://127.0.0.1:9".into()),
        ("SUPABASE_SERVICE_ROLE_KEY", "service-role-key-not-used".into()),
        ("SUPABASE_JWT_SECRET", "gotrue-jwt-secret-not-oauth-key!!".into()),
        ("AUTHORIZATION_AUDIENCE", "authenticated".into()),
        ("OPENAI_API_KEY", "sk-test-not-used".into()),
        ("MEDIA_BUCKET", "media".into()),
        ("MEDIA_BASE_URL", "http://127.0.0.1:9/media".into()),
        ("MCP_CREDENTIAL_HMAC_KEY", "mcp-credential-hmac-key-32b-min!!".into()),
        ("OAUTH_SECRET_KEY", "oauth-secret-key-32-bytes-minimum!".into()),
        ("OAUTH_ISSUER", "http://127.0.0.1:8989".into()),
        ("MCP_RESOURCE_URL", "http://127.0.0.1:8989/mcp".into()),
        ("HOST", "127.0.0.1".into()),
        ("PORT", port.to_string()),
    ]
}

/// The gateway binary with `env`, run outside the repo so no `.env` file is loaded.
fn gateway(env: &[(&'static str, String)]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_my-cms-api"));
    command.current_dir(std::env::temp_dir());
    for (name, _) in gateway_env("", 0) {
        command.env_remove(name);
    }
    command.env_remove("MCP_MUTATIONS_ENABLED");
    for (name, value) in env {
        command.env(name, value);
    }
    command
}

async fn database_url() -> (TestSpace, String) {
    let space = setup_test_space().await;
    let port = space.postgres.get_host_port_ipv4(5432).await.unwrap();
    let database_url = format!("postgres://postgres:postgres@127.0.0.1:{port}/postgres");
    let _ = space.postgres.get_database_connection().await;
    (space, database_url)
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn combined(output: &Output) -> String {
    format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stderr),
        String::from_utf8_lossy(&output.stdout)
    )
}

fn healthz_ok(port: u16) -> bool {
    let Ok(mut stream) = TcpStream::connect(("127.0.0.1", port)) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let request = format!("GET /healthz HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
    if stream.write_all(request.as_bytes()).is_err() {
        return false;
    }
    let mut response = String::new();
    let _ = stream.read_to_string(&mut response);
    response.starts_with("HTTP/1.1 200")
}

async fn assert_gateway_healthz(env: Vec<(&'static str, String)>, port: u16) {
    let mut child = gateway(&env)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn gateway");
    let deadline = Instant::now() + Duration::from_secs(60);
    let mut ready = false;
    while Instant::now() < deadline {
        if healthz_ok(port) {
            ready = true;
            break;
        }
        if let Ok(Some(status)) = child.try_wait() {
            let mut stderr = String::new();
            let _ = child.stderr.take().map(|mut e| e.read_to_string(&mut stderr));
            panic!("gateway exited early with {status}: {stderr}");
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    let _ = child.kill();
    let _ = child.wait();
    assert!(ready, "gateway did not answer GET /healthz 200 within 60 s");
}

#[tokio::test]
async fn gateway_process_starts_when_mcp_mutations_enabled() {
    let (_space, database_url) = database_url().await;
    let port = free_port();
    let mut env = gateway_env(&database_url, port);
    env.push(("MCP_MUTATIONS_ENABLED", "true".into()));
    assert_gateway_healthz(env, port).await;
}

/// Control run: the same environment without the flag starts.
#[tokio::test]
async fn gateway_process_starts_without_mutations_flag() {
    let (_space, database_url) = database_url().await;
    let port = free_port();
    assert_gateway_healthz(gateway_env(&database_url, port), port).await;
}

#[tokio::test]
async fn gateway_process_starts_when_mcp_mutations_false() {
    let (_space, database_url) = database_url().await;
    let port = free_port();
    let mut env = gateway_env(&database_url, port);
    env.push(("MCP_MUTATIONS_ENABLED", "false".into()));
    assert_gateway_healthz(env, port).await;
}

#[tokio::test]
async fn gateway_process_exits_nonzero_when_mcp_mutations_malformed() {
    let (_space, database_url) = database_url().await;
    for value in ["", "yes", "TRUE"] {
        let mut env = gateway_env(&database_url, free_port());
        env.push(("MCP_MUTATIONS_ENABLED", value.into()));
        let output = gateway(&env).output().expect("spawn gateway");
        let combined = combined(&output);
        assert!(
            !output.status.success(),
            "expected non-zero exit for {value:?}, got {:?}; output: {combined}",
            output.status.code()
        );
        assert!(
            combined.contains("MCP_MUTATIONS_ENABLED must be false or true"),
            "expected malformed mutations message for {value:?}, got: {combined}"
        );
    }
}

#[tokio::test]
async fn gateway_process_exits_nonzero_without_mcp_resource_url() {
    let (_space, database_url) = database_url().await;
    let env: Vec<_> = gateway_env(&database_url, free_port())
        .into_iter()
        .filter(|(name, _)| *name != "MCP_RESOURCE_URL")
        .collect();
    let output = gateway(&env).output().expect("spawn gateway");
    let combined = combined(&output);
    assert!(
        !output.status.success(),
        "expected non-zero exit, got {:?}; output: {combined}",
        output.status.code()
    );
    assert!(
        combined.contains("MCP_RESOURCE_URL"),
        "expected MCP_RESOURCE_URL in the startup error, got: {combined}"
    );
}
