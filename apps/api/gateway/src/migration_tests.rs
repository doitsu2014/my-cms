//! RK-15: the posts and SEO domains must both apply their migrations through
//! the gateway orchestrator on one shared database, on every boot.
//!
//! Live PostgreSQL coverage is opt-in because it requires Docker.

use crate::run_orchestrator;
use domain_interface::DomainService;
use domain_posts::migrations::POST_MIGRATION_IDS;
use domain_posts::service::DomainPostService;
use domain_seo::migrations::SEO_MIGRATION_IDS;
use domain_seo::service::DomainSeoService;
use sea_orm::{ConnectionTrait, Database, DatabaseConnection, DbBackend, Statement};
use std::time::Duration;
use test_helpers::{setup_test_space_with_pgvector, TestSpaceWithPgVector};

/// Connect without applying any migrations. `ContainerAsyncPostgresEx` would
/// run the posts migrator as a side effect, and the shared helper's readiness
/// check can fire during PostgreSQL's init restart, so retry briefly.
pub(crate) async fn connect_untouched(space: &TestSpaceWithPgVector) -> DatabaseConnection {
    let port = space
        .postgres
        .get_host_port_ipv4(5432)
        .await
        .expect("postgres port");
    let url = format!("postgres://postgres:postgres@127.0.0.1:{port}/postgres");
    let mut last_error = String::new();
    for _ in 0..60 {
        match Database::connect(&url).await {
            Ok(conn) => match conn
                .execute(Statement::from_string(
                    DbBackend::Postgres,
                    "SELECT 1".to_owned(),
                ))
                .await
            {
                Ok(_) => return conn,
                Err(e) => last_error = e.to_string(),
            },
            Err(e) => last_error = e.to_string(),
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    panic!("postgres never became ready: {last_error}");
}

fn posts_and_seo() -> Vec<Box<dyn DomainService>> {
    vec![
        Box::new(DomainPostService::new()),
        Box::new(DomainSeoService::new()),
    ]
}

pub(crate) async fn recorded_versions(conn: &DatabaseConnection, table: &str) -> Vec<String> {
    let rows = conn
        .query_all(Statement::from_string(
            DbBackend::Postgres,
            format!("SELECT version FROM {table} ORDER BY version"),
        ))
        .await
        .unwrap_or_else(|e| panic!("read {table}: {e}"));
    rows.iter()
        .map(|row| {
            row.try_get::<String>("", "version")
                .expect("version column")
        })
        .collect()
}

fn sorted(ids: &[&str]) -> Vec<String> {
    let mut ids: Vec<String> = ids.iter().map(|id| id.to_string()).collect();
    ids.sort();
    ids
}

async fn assert_each_domain_owns_its_records(conn: &DatabaseConnection) {
    assert_eq!(
        recorded_versions(conn, "seaql_migrations").await,
        sorted(POST_MIGRATION_IDS),
        "shared default table must hold posts versions only"
    );
    assert_eq!(
        recorded_versions(conn, "seaql_migrations_seo").await,
        sorted(SEO_MIGRATION_IDS),
        "SEO versions must be recorded in the SEO table"
    );
    conn.execute(Statement::from_string(
        DbBackend::Postgres,
        "SELECT 1 FROM seo_head_assets LIMIT 1".to_owned(),
    ))
    .await
    .expect("seo_head_assets table exists");
}

#[tokio::test]
#[ignore = "requires Docker for PostgreSQL testcontainer"]
async fn posts_and_seo_migrations_apply_on_fresh_database_and_second_boot() {
    let space = setup_test_space_with_pgvector().await;
    let conn = connect_untouched(&space).await;
    let services = posts_and_seo();

    run_orchestrator(&services, &conn)
        .await
        .expect("first boot applies posts and SEO migrations");
    run_orchestrator(&services, &conn)
        .await
        .expect("second boot is a no-op");

    assert_each_domain_owns_its_records(&conn).await;
}

#[tokio::test]
#[ignore = "requires Docker for PostgreSQL testcontainer"]
async fn database_with_only_posts_applied_upgrades_cleanly() {
    // Every existing database is in this state today: posts applied, SEO
    // never applied because its runner always failed on the shared table.
    let space = setup_test_space_with_pgvector().await;
    let conn = connect_untouched(&space).await;
    domain_posts::migrations_cli::run(&conn)
        .await
        .expect("posts-only database");

    run_orchestrator(&posts_and_seo(), &conn)
        .await
        .expect("boot with posts and SEO on a posts-only database");

    assert_each_domain_owns_its_records(&conn).await;
}

const DROPPED_TABLES: &str =
    "SELECT to_regclass('public.translation_jobs')::text AS jobs, to_regclass('public.embeddings')::text AS embeddings";

/// `(translation_jobs, embeddings)` as `to_regclass` sees them (`None` = absent).
async fn ai_tables(conn: &DatabaseConnection) -> (Option<String>, Option<String>) {
    let row = conn
        .query_one(Statement::from_string(
            DbBackend::Postgres,
            DROPPED_TABLES.to_owned(),
        ))
        .await
        .unwrap()
        .expect("one row");
    (
        row.try_get("", "jobs").unwrap(),
        row.try_get("", "embeddings").unwrap(),
    )
}

async fn post_translations_snapshot(conn: &DatabaseConnection) -> Vec<String> {
    conn.query_all(Statement::from_string(
        DbBackend::Postgres,
        "SELECT (t.id, t.post_id, t.language_code, t.title, t.slug, t.preview_content, t.content)::text AS row
         FROM post_translations t ORDER BY id"
            .to_owned(),
    ))
    .await
    .unwrap()
    .iter()
    .map(|row| row.try_get::<String>("", "row").unwrap())
    .collect()
}

const SEED_AI_TRANSLATION_DATA: &str = r#"
INSERT INTO categories (id, display_name, slug, category_type, created_by, created_at, row_version)
VALUES ('00000000-0000-0000-0000-0000000000c1', 'Cat', 'cat', 'Blog', 'test', now(), 1);
INSERT INTO posts (id, title, preview_content, content, thumbnail_paths, slug, published,
                   created_by, created_at, category_id, row_version)
VALUES ('00000000-0000-0000-0000-0000000000a1', 'Hello', 'Short', '<p>Hello</p>', '{}', 'hello',
        false, 'test', now(), '00000000-0000-0000-0000-0000000000c1', 1);
INSERT INTO post_translations (id, post_id, language_code, title, slug, preview_content, content)
VALUES ('00000000-0000-0000-0000-0000000000d1', '00000000-0000-0000-0000-0000000000a1', 'de',
        'Hallo', 'hallo', 'Kurz', '<p>Hallo</p>'),
       ('00000000-0000-0000-0000-0000000000d2', '00000000-0000-0000-0000-0000000000a1', 'vi',
        'Xin chao', 'xin-chao', 'Ngan', '<p>Xin chao</p>');
INSERT INTO translation_jobs (id, post_id, target_language, status, progress, error_message,
                              ai_model, created_at, updated_at)
VALUES ('00000000-0000-0000-0000-0000000000e1', '00000000-0000-0000-0000-0000000000a1', 'fr',
        'completed', 100, NULL, 'model', now(), now());
INSERT INTO embeddings (id, post_id, language_code, translation_id, embedding, title, content_preview)
VALUES ('00000000-0000-0000-0000-0000000000f1', '00000000-0000-0000-0000-0000000000a1', 'de',
        '00000000-0000-0000-0000-0000000000d1', array_fill(0, ARRAY[1536])::vector, 'Hallo', 'Kurz');
"#;

const DROP_MIGRATION_ID: &str = "m20261217_000001_drop_ai_translation";

#[tokio::test]
#[ignore = "requires Docker for PostgreSQL testcontainer"]
async fn drop_ai_translation_keeps_post_translations() {
    use domain_posts::migrations::{Migrator, MigratorTrait};
    let space = setup_test_space_with_pgvector().await;
    let conn = connect_untouched(&space).await;
    // Stop at m20261210_000001_tags_normalized_unique, the head before the drop.
    Migrator::up(&conn, Some(5))
        .await
        .expect("migrate to the previous head");
    conn.execute_unprepared(SEED_AI_TRANSLATION_DATA)
        .await
        .expect("seed rows in every affected table");
    let before = post_translations_snapshot(&conn).await;
    assert_eq!(before.len(), 2);
    assert!(
        ai_tables(&conn).await.1.is_some(),
        "pgvector created embeddings"
    );

    run_orchestrator(&posts_and_seo(), &conn)
        .await
        .expect("the drop migration applies");
    assert_eq!(ai_tables(&conn).await, (None, None));
    assert_eq!(post_translations_snapshot(&conn).await, before);
    assert!(recorded_versions(&conn, "seaql_migrations")
        .await
        .contains(&DROP_MIGRATION_ID.to_string()));

    run_orchestrator(&posts_and_seo(), &conn)
        .await
        .expect("second run is a no-op");
    assert_eq!(post_translations_snapshot(&conn).await, before);

    // Two steps: m20261223_000001_content_format sits above the drop migration.
    Migrator::down(&conn, Some(2)).await.expect("down restores");
    let (jobs, embeddings) = ai_tables(&conn).await;
    assert!(jobs.is_some() && embeddings.is_some());
    Migrator::up(&conn, None).await.expect("up drops again");
    assert_eq!(ai_tables(&conn).await, (None, None));
}

#[tokio::test]
#[ignore = "requires Docker for PostgreSQL testcontainer"]
async fn drop_ai_translation_succeeds_without_pgvector() {
    use test_helpers::{setup_test_space, ContainerAsyncPostgresEx};
    let space = setup_test_space().await;
    // Runs the full posts migrator on a plain PostgreSQL image (no pgvector).
    let conn = space.postgres.get_database_connection().await;
    assert!(recorded_versions(&conn, "seaql_migrations")
        .await
        .contains(&DROP_MIGRATION_ID.to_string()));
    assert_eq!(ai_tables(&conn).await, (None, None));
}

const PREVIOUS_POST_COLUMNS: &str = "id, title, preview_content, content, thumbnail_paths, slug, published, created_by, created_at, last_modified_by, last_modified_at, category_id, row_version";

/// Every column `posts` had before the content format migration, per row.
async fn posts_snapshot(conn: &DatabaseConnection) -> Vec<String> {
    conn.query_all(Statement::from_string(
        DbBackend::Postgres,
        format!("SELECT ({PREVIOUS_POST_COLUMNS})::text AS row FROM posts ORDER BY id"),
    ))
    .await
    .unwrap()
    .iter()
    .map(|row| row.try_get::<String>("", "row").unwrap())
    .collect()
}

/// `(content_format, original_html)` of every row of both content tables.
async fn formats_and_backups(conn: &DatabaseConnection) -> Vec<(String, Option<String>)> {
    conn.query_all(Statement::from_string(
        DbBackend::Postgres,
        "SELECT content_format, original_html FROM posts
         UNION ALL SELECT content_format, original_html FROM post_translations"
            .to_owned(),
    ))
    .await
    .unwrap()
    .iter()
    .map(|row| {
        (
            row.try_get("", "content_format").unwrap(),
            row.try_get("", "original_html").unwrap(),
        )
    })
    .collect()
}

#[tokio::test]
#[ignore = "requires Docker for PostgreSQL testcontainer"]
async fn content_format_migration_keeps_existing_rows() {
    use domain_posts::migrations::{Migrator, MigratorTrait};
    let space = setup_test_space_with_pgvector().await;
    let conn = connect_untouched(&space).await;
    // Seed at m20261210 (the seed fills the AI tables too), then stop at the
    // migration right before content_format.
    Migrator::up(&conn, Some(5)).await.expect("seedable schema");
    conn.execute_unprepared(SEED_AI_TRANSLATION_DATA)
        .await
        .expect("seed a post and two translations");
    Migrator::up(&conn, Some(1)).await.expect("previous head");
    let posts = posts_snapshot(&conn).await;
    let translations = post_translations_snapshot(&conn).await;
    assert_eq!((posts.len(), translations.len()), (1, 2));

    for boot in ["first", "second"] {
        run_orchestrator(&posts_and_seo(), &conn)
            .await
            .unwrap_or_else(|e| panic!("{boot} migrate up: {e:?}"));
        assert_eq!(posts_snapshot(&conn).await, posts, "{boot}");
        assert_eq!(post_translations_snapshot(&conn).await, translations);
        assert_eq!(
            formats_and_backups(&conn).await,
            vec![("html".to_string(), None); 3],
            "{boot}"
        );
    }

    let refused = conn
        .execute_unprepared("UPDATE posts SET content_format = 'rtf'")
        .await;
    assert!(refused.is_err(), "only html and markdown are storable");
}
