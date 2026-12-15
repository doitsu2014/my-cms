use domain_auth::oauth::migrations;
use domain_auth::testing as store;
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

#[tokio::test]
async fn facade_verify_checks_audience_scope_and_revocation() {
    let db = conn().await;
    let key = key();
    let aud = "http://127.0.0.1:8989/mcp";
    let token = generate_secret().unwrap();
    store::insert_access(&db, &key, &token, &grant("user-9"))
        .await
        .unwrap();
    let hit = domain_auth::verify_access_token(&db, &key, &token, aud, "mcp:read")
        .await
        .expect("valid token");
    assert_eq!(hit.sub, "user-9");
    assert_eq!(hit.client_id.as_deref(), Some("client-1"));
    assert_eq!(hit.scope, "mcp:read");
    assert!(
        domain_auth::verify_access_token(&db, &key, &token, "https://other/aud", "mcp:read")
            .await
            .is_none()
    );
    assert!(domain_auth::verify_access_token(&db, &key, &token, aud, "cms:api")
        .await
        .is_none());
    store::revoke_presented(&db, &key, &token).await.unwrap();
    assert!(domain_auth::verify_access_token(&db, &key, &token, aud, "mcp:read")
        .await
        .is_none());
}

#[tokio::test]
async fn grants_migration_is_idempotent_and_adds_columns() {
    let db = conn().await;
    migrations::run(&db).await.expect("second run is a no-op");
    for (table, column) in [
        ("oauth_access_tokens", "last_used_at"),
        ("oauth_refresh_tokens", "granted_at"),
        ("oauth_clients", "first_party"),
    ] {
        let row = db
            .query_one(Statement::from_sql_and_values(
                DatabaseBackend::Postgres,
                "SELECT 1 FROM information_schema.columns WHERE table_name = $1 AND column_name = $2",
                [table.into(), column.into()],
            ))
            .await
            .unwrap();
        assert!(row.is_some(), "{table}.{column}");
    }
}

async fn exec(db: &DatabaseConnection, sql: &str) {
    db.execute_unprepared(sql).await.unwrap();
}

async fn grant_pair(db: &DatabaseConnection, key: &OAuthSecretKey, client: &str, sub: &str) -> String {
    let (access, refresh) = (generate_secret().unwrap(), generate_secret().unwrap());
    let g = store::TokenGrant {
        client_id: client,
        sub,
        resource: "http://127.0.0.1:8989/mcp",
        scope: "mcp:read",
    };
    let hash = store::insert_access(db, key, &access, &g).await.unwrap();
    store::insert_refresh(db, key, &refresh, hash, &g).await.unwrap();
    refresh
}

#[tokio::test]
async fn list_grants_excludes_first_party_dedupes_rotation_and_marks_expired() {
    let db = conn().await;
    let key = key();
    let uris = ["http://127.0.0.1/cb".to_string()];
    for (id, name) in [("app-x", "X"), ("app-y", "Y"), ("cms-admin", "Admin")] {
        store::insert_client(&db, id, name, &uris).await.unwrap();
    }
    exec(&db, "UPDATE oauth_clients SET first_party = TRUE WHERE client_id = 'cms-admin'").await;
    let old = grant_pair(&db, &key, "app-x", "user-a").await;
    // Rotation: the consumed row is revoked and a new one inserted for the same chain.
    store::consume_refresh(&db, &key, &old).await.unwrap().unwrap();
    grant_pair(&db, &key, "app-x", "user-a").await;
    grant_pair(&db, &key, "cms-admin", "user-a").await;
    grant_pair(&db, &key, "app-y", "user-a").await;
    exec(
        &db,
        "UPDATE oauth_refresh_tokens SET expires_at = NOW() - INTERVAL '1 hour' WHERE client_id = 'app-y'",
    )
    .await;
    let grants = store::list_grants(&db, "user-a").await.unwrap();
    let ids: Vec<&str> = grants.iter().map(|g| g.client_id.as_str()).collect();
    assert_eq!(ids.len(), 2, "{ids:?}");
    assert!(ids.contains(&"app-x") && ids.contains(&"app-y"));
    let x = grants.iter().find(|g| g.client_id == "app-x").unwrap();
    assert!(x.active && x.granted_at.is_some() && x.last_used_at.is_none());
    assert!(!grants.iter().find(|g| g.client_id == "app-y").unwrap().active);
    assert!(store::list_grants(&db, "user-b").await.unwrap().is_empty());

    assert_eq!(store::revoke_grant(&db, "user-a", "cms-admin").await.unwrap(), 0);
    assert_eq!(store::revoke_grant(&db, "user-b", "app-x").await.unwrap(), 0);
    assert!(store::revoke_grant(&db, "user-a", "app-y").await.unwrap() > 0);
    let left = store::list_grants(&db, "user-a").await.unwrap();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].client_id, "app-x");
}
