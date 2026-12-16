use chrono::Utc;
use domain_mcp::domain::config::hmac_key_from_env;
use domain_mcp::domain::credential::{parse_plaintext, VerifyError};
use domain_mcp::infra::credential_store::{issue, revoke, verify};
use domain_mcp::migrations;
use domain_mcp::CREDENTIAL_TTL_HOURS;
use sea_orm::{ConnectionTrait, DatabaseBackend, DatabaseConnection, Statement};
use test_helpers::{setup_test_space, ContainerAsyncPostgresEx};

fn hmac_key() -> Vec<u8> {
    b"test-hmac-key-not-gotrue".to_vec()
}

async fn conn() -> DatabaseConnection {
    let space = setup_test_space().await;
    let db = space.postgres.get_database_connection().await;
    migrations::run(&db).await.expect("mcp migration");
    space.keep_until_exit();
    db
}

#[test]
fn gotrue_jwt_fails_verify_helper() {
    let jwt =
        "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiJ1c2VyIiwiYXVkIjoiYXV0aGVudGljYXRlZCJ9.sig";
    assert_eq!(parse_plaintext(jwt), Err(VerifyError::GoTrueJwt));
}

#[tokio::test]
async fn issue_stores_hash_not_plaintext_and_revoke_blocks() {
    std::env::set_var("MCP_CREDENTIAL_HMAC_KEY", "test-hmac-key-not-gotrue");
    let db = conn().await;
    let key = hmac_key();
    let issued = issue(&db, &key, "user-1", "http://127.0.0.1:8989/mcp")
        .await
        .unwrap();
    assert!(issued.plaintext.starts_with("mcp_"));
    let hours = issued
        .expires_at
        .signed_duration_since(Utc::now())
        .num_hours();
    assert!((CREDENTIAL_TTL_HOURS - 1..=CREDENTIAL_TTL_HOURS).contains(&hours));
    let sub = verify(&db, &key, &issued.plaintext, "http://127.0.0.1:8989/mcp")
        .await
        .unwrap();
    assert_eq!(sub, "user-1");
    assert!(!revoke(&db, "other-user", issued.id).await.unwrap());
    assert_eq!(
        domain_mcp::infra::credential_store::list_for_user(&db, "other-user")
            .await
            .unwrap()
            .len(),
        0
    );
    assert_eq!(
        domain_mcp::infra::credential_store::list_for_user(&db, "user-1")
            .await
            .unwrap()
            .len(),
        1
    );
    assert!(revoke(&db, "user-1", issued.id).await.unwrap());
    assert_eq!(
        verify(&db, &key, &issued.plaintext, "http://127.0.0.1:8989/mcp").await,
        Err(VerifyError::Revoked)
    );
}

#[tokio::test]
async fn wrong_audience_and_expired_fail() {
    let db = conn().await;
    let key = hmac_key();
    let issued = issue(&db, &key, "user-1", "http://127.0.0.1:8989/mcp")
        .await
        .unwrap();
    assert_eq!(
        verify(&db, &key, &issued.plaintext, "https://other.example/mcp").await,
        Err(VerifyError::WrongAudience)
    );
    db.execute(Statement::from_sql_and_values(
        DatabaseBackend::Postgres,
        "UPDATE mcp_credentials SET expires_at = NOW() - INTERVAL '1 second' WHERE id = $1",
        [issued.id.into()],
    ))
    .await
    .unwrap();
    assert_eq!(
        verify(&db, &key, &issued.plaintext, "http://127.0.0.1:8989/mcp").await,
        Err(VerifyError::Expired)
    );
}

#[test]
fn hmac_env_required() {
    std::env::remove_var("MCP_CREDENTIAL_HMAC_KEY");
    assert!(hmac_key_from_env().is_err());
}
