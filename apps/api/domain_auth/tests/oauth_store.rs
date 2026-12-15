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

fn grant(sub: &str) -> store::TokenGrant<'_> {
    store::TokenGrant {
        client_id: "client-1",
        sub,
        resource: "http://127.0.0.1:8989/mcp",
        scope: "mcp:read",
    }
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
    store::insert_access(&db, &key, &token, &grant("user-1"))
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

async fn count(db: &DatabaseConnection, table: &str) -> i64 {
    let row = db
        .query_one(Statement::from_string(
            DatabaseBackend::Postgres,
            format!("SELECT COUNT(*) AS n FROM {table}"),
        ))
        .await
        .unwrap()
        .unwrap();
    row.try_get("", "n").unwrap()
}

#[tokio::test]
async fn purge_expired_deletes_only_old_rows() {
    let db = conn().await;
    let key = key();
    for (sub, age) in [("old", "2 days"), ("recent", "1 hour"), ("fresh", "")] {
        let access = generate_secret().unwrap();
        let hash = store::insert_access(&db, &key, &access, &grant(sub)).await.unwrap();
        store::insert_refresh(&db, &key, &generate_secret().unwrap(), hash, &grant(sub))
            .await
            .unwrap();
        store::insert_code(
            &db,
            &key,
            &store::NewCode {
                code: &generate_secret().unwrap(),
                client_id: "client-1",
                redirect_uri: "http://127.0.0.1/cb",
                resource: "http://127.0.0.1:8989/mcp",
                scope: "mcp:read",
                sub,
                code_challenge: "challenge",
            },
        )
        .await
        .unwrap();
        if !age.is_empty() {
            for table in ["oauth_access_tokens", "oauth_refresh_tokens", "oauth_authorization_codes"] {
                db.execute(Statement::from_sql_and_values(
                    DatabaseBackend::Postgres,
                    format!("UPDATE {table} SET expires_at = NOW() - $1::interval WHERE sub = $2"),
                    [age.into(), sub.into()],
                ))
                .await
                .unwrap();
            }
        }
    }
    let removed = store::purge_expired(&db, chrono::Duration::hours(24)).await.unwrap();
    assert_eq!(removed, 3, "one old row per table is purged");
    for table in ["oauth_access_tokens", "oauth_refresh_tokens", "oauth_authorization_codes"] {
        assert_eq!(count(&db, table).await, 2, "{table} keeps fresh and recently expired rows");
        let old = db
            .query_one(Statement::from_string(
                DatabaseBackend::Postgres,
                format!("SELECT 1 AS x FROM {table} WHERE sub = 'old'"),
            ))
            .await
            .unwrap();
        assert!(old.is_none(), "{table} old row deleted");
    }
}
