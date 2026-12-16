use std::future::Future;
use std::sync::{Mutex, Once};

use domain_posts::migrations::{Migrator, MigratorTrait};
use sea_orm::{Database, DatabaseConnection};
use testcontainers::{
    core::{IntoContainerPort, WaitFor},
    runners::AsyncRunner,
    ContainerAsync, GenericImage, ImageExt,
};
use testcontainers_modules::postgres::Postgres;

pub use supabase_testcontainers_modules::Auth;

pub struct TestSpace {
    pub postgres: ContainerAsync<Postgres>,
}

pub async fn setup_test_space() -> TestSpace {
    TestSpace {
        postgres: Postgres::default().start().await.unwrap(),
    }
}

impl TestSpace {
    /// Keep the container running after this value goes out of scope (for helpers
    /// that return only a connection), and remove it when the test process exits.
    /// Use this instead of `std::mem::forget`, which leaks the container for good.
    pub fn keep_until_exit(self) {
        keep_until_exit(self.postgres);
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
    pub postgres: ContainerAsync<GenericImage>,
}

pub async fn setup_test_space_with_pgvector() -> TestSpaceWithPgVector {
    TestSpaceWithPgVector {
        postgres: GenericImage::new("pgvector/pgvector", "pg15")
            .with_exposed_port(5432.tcp())
            .with_wait_for(WaitFor::message_on_stdout(
                "database system is ready to accept connections",
            ))
            .with_env_var("POSTGRES_DB", "postgres")
            .with_env_var("POSTGRES_USER", "postgres")
            .with_env_var("POSTGRES_PASSWORD", "postgres")
            .start()
            .await
            .unwrap(),
    }
}

pub trait ContainerAsyncPostgresEx {
    fn get_database_connection(&self) -> impl Future<Output = DatabaseConnection>;
}

impl ContainerAsyncPostgresEx for ContainerAsync<Postgres> {
    async fn get_database_connection(&self) -> DatabaseConnection {
        get_db_connection(self).await
    }
}

impl ContainerAsyncPostgresEx for ContainerAsync<GenericImage> {
    async fn get_database_connection(&self) -> DatabaseConnection {
        get_db_connection(self).await
    }
}

async fn get_db_connection<C: testcontainers::Image>(
    container: &ContainerAsync<C>,
) -> DatabaseConnection {
    let connection_string = format!(
        "postgres://postgres:postgres@127.0.0.1:{}/postgres",
        container.get_host_port_ipv4(5432).await.unwrap()
    );
    let conn = Database::connect(&connection_string).await.unwrap();
    Migrator::refresh(&conn.clone()).await.unwrap();
    conn
}
