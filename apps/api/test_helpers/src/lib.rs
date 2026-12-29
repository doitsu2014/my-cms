use std::future::Future;
use std::sync::{Mutex, Once};

use domain_posts::migrations::{Migrator, MigratorTrait};
use sea_orm::{ConnectionTrait, Database, DatabaseConnection};
use testcontainers::{
    core::{IntoContainerPort, WaitFor},
    runners::AsyncRunner,
    ContainerAsync, GenericImage, ImageExt,
};
use testcontainers_modules::postgres::Postgres;

pub use supabase_testcontainers_modules::Auth;

/// Optional PostgreSQL server for machines without Docker, for example
/// `postgres://postgres:postgres@127.0.0.1:5432`. Tests only: when it is set, every test gets
/// its own new database on that server instead of a container.
const TEST_PG_URL: &str = "MY_CMS_TEST_PG_URL";

/// One test's PostgreSQL: its own container, or its own database on [`TEST_PG_URL`].
pub enum TestPostgres<I: testcontainers::Image> {
    Container(Box<ContainerAsync<I>>),
    External { database_url: String },
}

impl<I: testcontainers::Image> TestPostgres<I> {
    pub async fn database_url(&self) -> String {
        match self {
            Self::Container(container) => format!(
                "postgres://postgres:postgres@127.0.0.1:{}/postgres",
                container.get_host_port_ipv4(5432).await.unwrap()
            ),
            Self::External { database_url } => database_url.clone(),
        }
    }
}

/// Creates a uniquely named database on the external server; `None` when none is configured.
async fn new_external_database() -> Option<String> {
    let server = std::env::var(TEST_PG_URL).ok()?;
    let server = server.trim_end_matches('/');
    let name = format!("test_{}", uuid::Uuid::new_v4().simple());
    let admin = Database::connect(format!("{server}/postgres"))
        .await
        .expect("external test PostgreSQL");
    admin
        .execute_unprepared(&format!("CREATE DATABASE {name}"))
        .await
        .expect("create test database");
    admin.close().await.expect("close admin connection");
    Some(format!("{server}/{name}"))
}

pub struct TestSpace {
    pub postgres: TestPostgres<Postgres>,
}

pub async fn setup_test_space() -> TestSpace {
    let postgres = match new_external_database().await {
        Some(database_url) => TestPostgres::External { database_url },
        None => TestPostgres::Container(Box::new(Postgres::default().start().await.unwrap())),
    };
    TestSpace { postgres }
}

impl TestSpace {
    /// Keep the container running after this value goes out of scope (for helpers
    /// that return only a connection), and remove it when the test process exits.
    /// Use this instead of `std::mem::forget`, which leaks the container for good.
    pub fn keep_until_exit(self) {
        if let TestPostgres::Container(container) = self.postgres {
            keep_until_exit(*container);
        }
    }
}

static KEPT: Mutex<Vec<String>> = Mutex::new(Vec::new());
static REGISTER_CLEANUP: Once = Once::new();

fn keep_until_exit<I: testcontainers::Image>(container: ContainerAsync<I>) {
    REGISTER_CLEANUP.call_once(|| {
        // SAFETY: registers a plain `extern "C"` function with no captured state.
        unsafe { libc::atexit(remove_kept) };
    });
    KEPT.lock()
        .unwrap_or_else(|e| e.into_inner())
        .push(container.id().to_string());
    std::mem::forget(container);
}

// ponytail: runs on normal exit (pass or fail); a killed process (SIGKILL, Ctrl-C)
// still leaks. Enable testcontainers' `watchdog` feature if that matters.
extern "C" fn remove_kept() {
    let ids = std::mem::take(&mut *KEPT.lock().unwrap_or_else(|e| e.into_inner()));
    if !ids.is_empty() {
        let _ = std::process::Command::new("docker")
            .args(["rm", "-f", "-v"])
            .args(&ids)
            .output();
    }
}

pub struct TestSpaceWithPgVector {
    pub postgres: TestPostgres<GenericImage>,
}

pub async fn setup_test_space_with_pgvector() -> TestSpaceWithPgVector {
    if let Some(database_url) = new_external_database().await {
        return TestSpaceWithPgVector {
            postgres: TestPostgres::External { database_url },
        };
    }
    let container = GenericImage::new("pgvector/pgvector", "pg15")
        .with_exposed_port(5432.tcp())
        .with_wait_for(WaitFor::message_on_stdout(
            "database system is ready to accept connections",
        ))
        .with_env_var("POSTGRES_DB", "postgres")
        .with_env_var("POSTGRES_USER", "postgres")
        .with_env_var("POSTGRES_PASSWORD", "postgres")
        .start()
        .await
        .unwrap();
    TestSpaceWithPgVector {
        postgres: TestPostgres::Container(Box::new(container)),
    }
}

pub trait ContainerAsyncPostgresEx {
    fn get_database_connection(&self) -> impl Future<Output = DatabaseConnection>;
}

impl<I: testcontainers::Image> ContainerAsyncPostgresEx for TestPostgres<I> {
    async fn get_database_connection(&self) -> DatabaseConnection {
        let conn = Database::connect(self.database_url().await).await.unwrap();
        Migrator::refresh(&conn.clone()).await.unwrap();
        conn
    }
}
