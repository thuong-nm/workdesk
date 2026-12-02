//! `workdesk-server` — reads its configuration from the environment (see the library docs) and serves the
//! sign-in & sync API until SIGTERM / Ctrl-C.

use std::time::Duration;

use anyhow::Context;
use tracing_subscriber::EnvFilter;
use workdesk_server::{
    build_app, connect_and_migrate, serve, spawn_maintenance, AppState, Config, PROTOCOL_VERSION,
};

async fn shutdown_signal() {
    let ctrl_c = async {
        if let Err(err) = tokio::signal::ctrl_c().await {
            tracing::warn!(error = %err, "cannot listen for Ctrl-C");
            std::future::pending::<()>().await;
        }
    };
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut sig) => {
                sig.recv().await;
            }
            Err(err) => {
                tracing::warn!(error = %err, "cannot listen for SIGTERM");
                std::future::pending::<()>().await;
            }
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
    tracing::info!("shutting down");
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info,sqlx=warn"));
    // Colours only on a terminal (not in journald / log files).
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_ansi(std::io::IsTerminal::is_terminal(&std::io::stdout()))
        .init();

    let config = Config::from_env().context("invalid configuration")?;
    tracing::info!(
        bind_addr = %config.bind_addr,
        public_url = %config.public_url,
        google = config.google.is_some(),
        trust_proxy = config.trust_proxy,
        protocol = PROTOCOL_VERSION,
        "starting workdesk-server {}",
        env!("CARGO_PKG_VERSION")
    );

    // PostgreSQL may still be starting (boot, docker compose): retry for about a minute. A migration problem that
    // waiting cannot fix (a changed or failing migration) stops at once, with its own message. A database that a
    // newer release migrated further is fine (see `db::MIGRATOR`): that is how a rolled-back binary starts.
    let mut attempt = 0;
    let pool = loop {
        attempt += 1;
        match connect_and_migrate(&config.database_url, config.database_max_connections).await {
            Ok(pool) => break pool,
            Err(err) if attempt < 30 && err.is_transient() => {
                tracing::warn!(error = %err, attempt, "database not ready; retrying");
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
            Err(err) => return Err(err).context("cannot start on this database"),
        }
    };
    tracing::info!("database migrated");

    let state = AppState::new(config.clone(), pool.clone());
    spawn_maintenance(state.clone());
    let listener = tokio::net::TcpListener::bind(config.bind_addr)
        .await
        .with_context(|| format!("cannot bind {}", config.bind_addr))?;
    tracing::info!(addr = %config.bind_addr, "listening");
    serve(listener, build_app(state), shutdown_signal()).await?;
    pool.close().await;
    Ok(())
}
