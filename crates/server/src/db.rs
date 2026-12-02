//! PostgreSQL pool + migrations (`crates/server/migrations`, embedded with `sqlx::migrate!`, applied at start).
//!
//! Migrations are **additive only**: new tables, new columns that are nullable or have a default, new indexes —
//! never a drop, rename or type change. The migrator ignores applied migrations it does not know
//! ([`MIGRATOR`]), so the previous binary still starts on a database a newer release has migrated, and rolling back
//! a release is a binary swap (DEPLOY.md → Updating).

use std::sync::LazyLock;
use std::time::Duration;

use sqlx::migrate::{MigrateError, Migrator};
use sqlx::postgres::{PgPool, PgPoolOptions};

/// The embedded migrations (standard sqlx layout, so `sqlx migrate run` works on the directory too).
static EMBEDDED: Migrator = sqlx::migrate!("./migrations");

/// The migrator the server runs: the embedded migrations, with `ignore_missing` on. sqlx otherwise refuses to run
/// (`VersionMissing`) when the database has a migration the binary does not know, which is exactly the state after
/// rolling back to the previous binary following a release that migrated. A migration the binary *does* know is
/// still checked against its checksum.
pub static MIGRATOR: LazyLock<Migrator> = LazyLock::new(|| {
    let mut migrator = Migrator::with_migrations(EMBEDDED.iter().cloned().collect());
    migrator.set_ignore_missing(true);
    migrator
});

#[derive(Debug, thiserror::Error)]
pub enum DbError {
    #[error("database connection failed: {0}")]
    Connect(#[source] sqlx::Error),
    #[error("database migration failed: {0}")]
    Migrate(#[source] MigrateError),
}

impl DbError {
    /// Whether waiting may help: the database is unreachable or failed while migrating (e.g. still starting). A
    /// migration that was changed after it was applied, or whose SQL fails, will not fix itself.
    pub fn is_transient(&self) -> bool {
        matches!(
            self,
            DbError::Connect(_) | DbError::Migrate(MigrateError::Execute(_))
        )
    }
}

/// Applies the pending migrations (idempotent; the migrator holds an advisory lock meanwhile). Migrations in the
/// database that this binary does not know (a newer release applied them) are left alone and logged.
pub async fn migrate(pool: &PgPool) -> Result<(), DbError> {
    MIGRATOR.run(pool).await.map_err(DbError::Migrate)?;
    let applied: Vec<i64> =
        sqlx::query_scalar("SELECT version FROM _sqlx_migrations ORDER BY version")
            .fetch_all(pool)
            .await
            .map_err(|err| DbError::Migrate(MigrateError::Execute(err)))?;
    let unknown: Vec<i64> = applied
        .into_iter()
        .filter(|v| !MIGRATOR.version_exists(*v))
        .collect();
    if !unknown.is_empty() {
        tracing::warn!(
            versions = ?unknown,
            "the database has migrations this binary does not know (a newer release applied them); \
             running on that schema"
        );
    }
    Ok(())
}

/// Connects a pool of `max_connections` and runs the migrations.
pub async fn connect_and_migrate(
    database_url: &str,
    max_connections: u32,
) -> Result<PgPool, DbError> {
    let pool = PgPoolOptions::new()
        .max_connections(max_connections)
        .acquire_timeout(Duration::from_secs(10))
        .connect(database_url)
        .await
        .map_err(DbError::Connect)?;
    migrate(&pool).await?;
    Ok(pool)
}
