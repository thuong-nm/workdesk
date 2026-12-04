//! `workdesk-server` — reads its configuration from the environment (see the library docs) and serves the
//! sign-in & sync API until SIGTERM / Ctrl-C.
//!
//! `workdesk-server --send-test-email <address> [en|vi|zh]` instead sends one sample invitation email with the
//! `SMTP_*` settings and exits: 0 when the SMTP server accepted it.
//!
//! `workdesk-server --set-admin-password <username>` creates an account of the admin page, or sets a new password
//! for it (signing it out everywhere), with the password read from standard input, and exits. It needs only
//! `DATABASE_URL`.

use std::time::Duration;

use anyhow::Context;
use tracing_subscriber::EnvFilter;
use uuid::Uuid;
use workdesk_server::admin::{self, SetPassword};
use workdesk_server::mail::{Invitation, Locale, Mailer};
use workdesk_server::{
    build_app, connect_and_migrate, serve, spawn_maintenance, AppState, Config, MailConfig,
    PROTOCOL_VERSION,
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

/// `--send-test-email <address> [locale]`: one sample invitation through the configured SMTP server.
async fn send_test_email(to: &str, locale: Option<&str>) -> anyhow::Result<()> {
    let Some(mail) = MailConfig::from_env().context("invalid SMTP settings")? else {
        anyhow::bail!("SMTP_HOST is not set: the server sends no email");
    };
    // The link only needs to look right; PUBLIC_URL is used when set.
    let public_url = std::env::var("PUBLIC_URL")
        .ok()
        .map(|u| u.trim().trim_end_matches('/').to_string())
        .filter(|u| !u.is_empty())
        .unwrap_or_else(|| "https://workdesk.thuongnm.info.vn".to_string());
    let mailer = Mailer::smtp(&mail).context("cannot set up SMTP")?;
    let sender = mail.from.email.to_string();
    let invitation = Invitation {
        project_id: Uuid::nil(),
        project_name: "Test project",
        inviter_name: mail.from.name.as_deref().unwrap_or("Workdesk"),
        inviter_email: &sender,
        invitee: to,
        developer: false,
        locale: Locale::from_tag(locale),
    };
    let email = invitation.render(&public_url);
    mailer
        .send(&email)
        .await
        .with_context(|| format!("{}:{} did not take the email", mail.host, mail.port))?;
    println!(
        "{}:{} accepted a test invitation to {to} from {}",
        mail.host, mail.port, mail.from
    );
    Ok(())
}

/// `--set-admin-password <username>`: the password is the first line of standard input (never an argument, so it
/// stays out of the process list and shell history).
async fn set_admin_password(username: &str) -> anyhow::Result<()> {
    use std::io::{BufRead, IsTerminal};
    let stdin = std::io::stdin();
    if stdin.is_terminal() {
        eprintln!(
            "Type the new password and press Enter (it is shown as you type; scripts/create-admin.sh hides it):"
        );
    }
    let mut line = String::new();
    stdin
        .lock()
        .read_line(&mut line)
        .context("cannot read the password from standard input")?;
    let password = line.strip_suffix('\n').unwrap_or(&line);
    let password = password.strip_suffix('\r').unwrap_or(password);
    let database_url = std::env::var("DATABASE_URL")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .context("DATABASE_URL is required")?;
    let pool = connect_and_migrate(&database_url, 2)
        .await
        .context("cannot open the database")?;
    let result = admin::set_password(&pool, username, password).await;
    pool.close().await;
    match result {
        Ok(SetPassword::Created) => println!(
            "admin account {} created",
            username.trim().to_ascii_lowercase()
        ),
        Ok(SetPassword::Changed) => println!(
            "new password for admin account {}; its sessions were signed out",
            username.trim().to_ascii_lowercase()
        ),
        Err(err) => anyhow::bail!("{}", err.message()),
    }
    Ok(())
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

    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--send-test-email") {
        let (Some(to), None) = (args.get(1), args.get(3)) else {
            anyhow::bail!("usage: workdesk-server --send-test-email <address> [en|vi|zh]");
        };
        return send_test_email(to, args.get(2).map(String::as_str)).await;
    }
    if args.first().map(String::as_str) == Some("--set-admin-password") {
        let (Some(username), None) = (args.get(1), args.get(2)) else {
            anyhow::bail!(
                "usage: workdesk-server --set-admin-password <username>   (the password is read from standard input)"
            );
        };
        return set_admin_password(username).await;
    }

    let config = Config::from_env().context("invalid configuration")?;
    tracing::info!(
        bind_addr = %config.bind_addr,
        public_url = %config.public_url,
        google = config.google.is_some(),
        email = config.mail.is_some(),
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
    // Members who joined before version 4 get their person (once; later members get it when they join).
    match workdesk_server::projects::backfill_member_people(&pool).await {
        Ok(0) => {}
        Ok(stored) => tracing::info!(stored, "member people stored"),
        Err(err) => {
            tracing::warn!(error = %err, "cannot store member people; trying again at the next start")
        }
    }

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
