use std::fmt::Write as _;

/// Errors are phrased for people (UI) and for Claude (MCP): they say what went wrong and how to fix it,
/// e.g. by listing the valid column names when a name doesn't match.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{}", not_found_message(kind, query, available))]
    NotFound {
        /// "column", "task", "type", …
        kind: &'static str,
        query: String,
        /// The valid names (or ids) the caller can use instead.
        available: Vec<String>,
    },
    #[error("{}", ambiguous_message(kind, query, candidates))]
    Ambiguous {
        kind: &'static str,
        query: String,
        /// "title (id)" of every match.
        candidates: Vec<String>,
    },
    #[error(
        "Column \"{column}\" still has {count} task(s). Say which column they should move to{}.",
        others_hint(others)
    )]
    ColumnNotEmpty {
        column: String,
        count: usize,
        others: Vec<String>,
    },
    #[error("{0}")]
    Invalid(String),
    #[error("Database error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("Database upgrade failed: {0}")]
    Migration(#[from] rusqlite_migration::Error),
    #[error("Can't open the database: {0}")]
    Io(#[from] std::io::Error),
    /// A push or pull failed (`docs/sync-protocol.md` → Errors). The message never contains a token.
    #[error("{0}")]
    Sync(#[from] crate::sync::TransportError),
    /// The database belongs to another account (or is the local profile), so it must not be synced with the
    /// signed-in account's session.
    #[error(
        "This database belongs to a different account than the one signed in, so it can't be synced. Sign in \
         with that account again, or sign out."
    )]
    WrongAccount {
        /// The signed-in account's workspace id.
        expected: String,
        /// The database's workspace id ("" when it has none, e.g. the local profile).
        found: String,
    },
    /// Projects live on the server so they can be shared: the local profile has none.
    #[error(
        "Projects need a Workdesk account: a project lives on the sync server so it can be shared. Sign in, then \
         create the project."
    )]
    NeedsAccount,
    /// An owner-only action (rename or delete a project, manage its members) asked by an editor.
    #[error("Only the owner of \"{project}\", {owner}, can {action}. Ask them, or work on the board itself: every member can.")]
    NotOwner {
        project: String,
        /// The owner's name and email (or "its owner" while unknown).
        owner: String,
        /// What was refused, e.g. "rename it".
        action: String,
    },
}

impl Error {
    /// A stable machine-readable code for the UI.
    pub fn code(&self) -> &'static str {
        match self {
            Error::NotFound { .. } => "not_found",
            Error::Ambiguous { .. } => "ambiguous",
            Error::ColumnNotEmpty { .. } => "column_not_empty",
            Error::Invalid(_) => "invalid",
            Error::Sqlite(_) | Error::Migration(_) | Error::Io(_) => "storage",
            Error::Sync(e) => match e {
                crate::sync::TransportError::Offline(_) => "offline",
                crate::sync::TransportError::SignedOut => "signed_out",
                crate::sync::TransportError::UnsupportedProtocol => "unsupported_protocol",
                crate::sync::TransportError::Server { .. } => "server",
            },
            Error::WrongAccount { .. } => "wrong_account",
            Error::NeedsAccount => "needs_account",
            Error::NotOwner { .. } => "not_owner",
        }
    }

    pub(crate) fn not_found(kind: &'static str, query: &str, available: Vec<String>) -> Self {
        Error::NotFound {
            kind,
            query: query.to_string(),
            available,
        }
    }
}

pub type Result<T> = std::result::Result<T, Error>;

fn capitalized(kind: &str) -> String {
    let mut c = kind.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

fn not_found_message(kind: &str, query: &str, available: &[String]) -> String {
    let mut s = format!("{} \"{query}\" not found.", capitalized(kind));
    if available.is_empty() {
        if kind == "task" || kind == "note" || kind == "update" {
            let _ = write!(s, " Use the {kind}'s id from a list or search result.");
        }
    } else {
        let _ = write!(s, " Valid {kind}s: {}.", available.join(", "));
    }
    s
}

fn ambiguous_message(kind: &str, query: &str, candidates: &[String]) -> String {
    format!(
        "\"{query}\" matches {} {kind}s: {}. Use the id instead.",
        candidates.len(),
        candidates.join("; ")
    )
}

fn others_hint(others: &[String]) -> String {
    if others.is_empty() {
        String::new()
    } else {
        format!(" (one of: {})", others.join(", "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_explain_the_fix() {
        let e = Error::not_found("column", "Doing", vec!["Pending".into(), "Done".into()]);
        assert_eq!(
            e.to_string(),
            "Column \"Doing\" not found. Valid columns: Pending, Done."
        );
        let e = Error::ColumnNotEmpty {
            column: "Done".into(),
            count: 2,
            others: vec!["Pending".into()],
        };
        assert_eq!(
            e.to_string(),
            "Column \"Done\" still has 2 task(s). Say which column they should move to (one of: Pending)."
        );
    }
}
