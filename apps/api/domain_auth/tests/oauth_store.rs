use domain_auth::oauth::migrations;
use domain_auth::oauth::store;
use domain_auth::oauth_secrets::{generate_secret, OAuthSecretKey, OAuthSecretPurpose};
use sea_orm::{ConnectionTrait, DatabaseBackend, DatabaseConnection, Statement};
use test_helpers::{setup_test_space, ContainerAsyncPostgresEx};

async fn conn() -> DatabaseConnection {
    let space = setup_test_space().await;
    let db = space.postgres.get_database_connection().await;
    migrations::run(&db).await.expect("oauth migration");
    std::mem::forget(space);
    db
}

fn key() -> OAuthSecretKey {
    OAuthSecretKey::new(
        b"oauth-secret-key-32-bytes-minimum!",
        b"mcp-credential-hmac-key-32b-min!!",
        b"gotrue-jwt-secret-not-oauth-key!!",
    )
    .unwrap()
}

#[tokio::test]
async fn hashed_tokens_lookup_by_access_purpose_only() {
    let db = conn().await;
    let key = key();
    let token = generate_secret().unwrap();
    store::insert_access(&db, &key, &token, "user-1", "http://127.0.0.1:8989/mcp", "mcp:read")
        .await
        .unwrap();
    let found = store::lookup_access(&db, &key, &token, "http://127.0.0.1:8989/mcp")
        .await
        .unwrap()
        .expect("row");
    assert_eq!(found.sub, "user-1");
    let wrong_purpose = key.hash(OAuthSecretPurpose::RefreshToken, &token);
    let row = db
        .query_one(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            "SELECT 1 FROM oauth_access_tokens WHERE token_hash = $1",
            [sea_orm::Value::from(wrong_purpose.to_vec())],
        ))
        .await
        .unwrap();
    assert!(row.is_none());
    let plaintext_hit = db
        .query_one(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            "SELECT 1 FROM oauth_access_tokens WHERE convert_from(token_hash, 'UTF8') LIKE $1",
            [format!("%{token}%").into()],
        ))
        .await;
    assert!(plaintext_hit.is_err() || plaintext_hit.unwrap().is_none());
}
