//! Read-only catalog queries over one instance's PostgreSQL, shared by capture, preflight and
//! restore verification. Every connection holds one transaction that never writes.

use std::collections::BTreeMap;
use std::time::Duration;

use sea_orm::{
    ConnectOptions, ConnectionTrait, Database, DatabaseConnection, DbBackend, Statement,
};

use super::{StoredObject, BACKUP_OWN_TABLES};
use crate::package::manifest::{Counts, Versions};

/// Failure label for logs; never carries data or credentials.
pub(crate) type Stage = &'static str;

/// One pooled connection that stays in the transaction `begin` opens. The snapshot a capture
/// exports lives in that transaction.
pub(crate) async fn connect(url: &str, begin: &str) -> Result<DatabaseConnection, Stage> {
    let mut options = ConnectOptions::new(url.to_owned());
    options
        .max_connections(1)
        .min_connections(1)
        .connect_timeout(Duration::from_secs(10))
        .idle_timeout(Duration::from_secs(24 * 3600))
        .max_lifetime(Duration::from_secs(24 * 3600))
        .sqlx_logging(false);
    let db = Database::connect(options).await.map_err(|_| "connect")?;
    db.execute_unprepared(begin).await.map_err(|_| "begin")?;
    Ok(db)
}

pub(crate) const BEGIN_READ_ONLY: &str = "BEGIN READ ONLY";
pub(crate) const BEGIN_SNAPSHOT: &str = "BEGIN ISOLATION LEVEL SERIALIZABLE, READ ONLY, DEFERRABLE";

pub(crate) async fn rows(db: &DatabaseConnection, sql: &str) -> Result<Vec<String>, Stage> {
    db.query_all(Statement::from_string(DbBackend::Postgres, sql.to_owned()))
        .await
        .map_err(|_| "query")?
        .iter()
        .map(|row| row.try_get_by_index::<String>(0).map_err(|_| "query"))
        .collect()
}

/// First column of the first row, selected as text.
pub(crate) async fn scalar(db: &DatabaseConnection, sql: &str) -> Result<String, Stage> {
    rows(db, &format!("SELECT ({sql})::text"))
        .await?
        .into_iter()
        .next()
        .ok_or("query")
}

async fn number(db: &DatabaseConnection, sql: &str) -> Result<u64, Stage> {
    scalar(db, sql).await?.parse().map_err(|_| "number")
}

/// Versions and row counts of the app schemas, auth and Storage. The backup domain's own tables
/// are left out: a restore never touches them.
pub(crate) async fn versions_and_counts(
    db: &DatabaseConnection,
    app_schemas: &[String],
) -> Result<(Versions, Counts), Stage> {
    let schemas = app_schemas
        .iter()
        .map(|s| format!("'{s}'")) // slugs, validated by the config
        .collect::<Vec<_>>()
        .join(",");
    let own = BACKUP_OWN_TABLES.map(|t| format!("'{t}'")).join(",");
    let tables = rows(
        db,
        &format!(
            "SELECT format('%I.%I', table_schema, table_name) FROM information_schema.tables \
             WHERE table_type = 'BASE TABLE' AND table_schema IN ({schemas}) \
             AND table_name NOT IN ({own}) ORDER BY 1"
        ),
    )
    .await?;
    let mut table_counts = BTreeMap::new();
    let mut app_migrations = BTreeMap::new();
    for table in &tables {
        table_counts.insert(
            table.clone(),
            number(db, &format!("SELECT count(*) FROM {table}")).await?,
        );
        if table
            .rsplit('.')
            .next()
            .is_some_and(|t| t.starts_with("seaql_migrations"))
        {
            let head = scalar(
                db,
                &format!("SELECT coalesce(max(version), '') FROM {table}"),
            )
            .await?;
            app_migrations.insert(table.clone(), head);
        }
    }
    let server = scalar(db, "SELECT current_setting('server_version')").await?;
    let versions = Versions {
        pg_major: u32::try_from(
            number(db, "SELECT current_setting('server_version_num')").await? / 10_000,
        )
        .map_err(|_| "number")?,
        pg_server_version: server
            .split_whitespace()
            .next()
            .unwrap_or_default()
            .to_owned(),
        app_migrations,
        auth_schema_version: scalar(
            db,
            "SELECT coalesce(max(version), '') FROM auth.schema_migrations",
        )
        .await?,
        storage_migration: scalar(db, "SELECT coalesce(max(id), 0) FROM storage.migrations")
            .await?
            .parse()
            .map_err(|_| "number")?,
    };
    let counts = Counts {
        tables: table_counts,
        auth_users: number(db, "SELECT count(*) FROM auth.users").await?,
        storage_buckets: number(db, "SELECT count(*) FROM storage.buckets").await?,
        storage_objects: number(db, "SELECT count(*) FROM storage.objects").await?,
    };
    Ok((versions, counts))
}

/// Buckets as the Storage API creates them: `{id, name, public, file_size_limit, allowed_mime_types}`.
pub(crate) async fn buckets(db: &DatabaseConnection) -> Result<serde_json::Value, Stage> {
    let json = scalar(
        db,
        "SELECT coalesce(json_agg(t ORDER BY id), '[]'::json) FROM (SELECT id, name, public, \
         file_size_limit, allowed_mime_types FROM storage.buckets) t",
    )
    .await?;
    serde_json::from_str(&json).map_err(|_| "buckets")
}

/// Every Storage object, `blob` unset.
pub(crate) async fn objects(db: &DatabaseConnection) -> Result<Vec<StoredObject>, Stage> {
    let json = scalar(
        db,
        "SELECT coalesce(json_agg(t ORDER BY bucket, name), '[]'::json) FROM (SELECT \
         bucket_id AS bucket, name, \
         CASE WHEN metadata->>'size' ~ '^[0-9]+$' THEN (metadata->>'size')::bigint END AS size, \
         metadata->>'mimetype' AS mimetype, metadata->>'eTag' AS etag, NULL::text AS blob \
         FROM storage.objects) t",
    )
    .await?;
    serde_json::from_str(&json).map_err(|_| "objects")
}
