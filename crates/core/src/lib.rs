//! Workdesk core: models, business rules and the SQLite store.
//!
//! The desktop app (Tauri commands) and the MCP server both call into this crate; no other crate writes SQL.
//! Each app module lives in its own Rust module (`board`, `notes`, `drawings`) and shares the [`Store`], the
//! [`search`] entry point and the common column conventions described in `migrations/`.

pub mod account;
pub mod board;
pub mod drawings;
mod error;
pub mod notes;
pub mod notifications;
pub mod packaged;
pub mod profile;
pub mod projects;
pub mod report;
pub mod search;
pub mod settings;
pub mod sortkey;
mod store;
pub mod sync;
pub mod text;

pub use error::{Error, Result};
pub use store::{
    default_db_path, latest_schema_version, now_ms, Store, APP_ID, DB_ENV, DB_FILE_NAME,
    MIGRATION_SOURCES,
};

/// A palette role for status dots and highlighter marks. Stored as a name, never as a raw colour, so a
/// theme (paper today, chalkboard later) decides what each role looks like.
pub const COLORS: &[&str] = &["pencil", "blue", "yellow", "green", "pink", "orange", "red"];

/// Checks that `color` is one of [`COLORS`].
pub fn validate_color(color: &str) -> Result<String> {
    let c = color.trim().to_lowercase();
    if COLORS.contains(&c.as_str()) {
        Ok(c)
    } else {
        Err(Error::Invalid(format!(
            "\"{color}\" is not a colour Workdesk knows. Use one of: {}.",
            COLORS.join(", ")
        )))
    }
}

/// A new uuid v7 (time-ordered) as a string.
pub(crate) fn new_id() -> String {
    uuid::Uuid::now_v7().to_string()
}
