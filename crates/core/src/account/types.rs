//! Account wire types (`docs/sync-protocol.md` → Objects; `snake_case` JSON).

use serde::{Deserialize, Deserializer, Serialize};

/// An account. `workspace_id` is issued by the server when the account is created (one workspace per account).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct User {
    pub id: String,
    pub email: String,
    #[serde(default, deserialize_with = "null_as_empty")]
    pub name: String,
    pub workspace_id: String,
    /// ms since the Unix epoch.
    #[serde(default)]
    pub created_at: i64,
    /// The account's picture (D105): a `data:image/(png|jpeg|webp);base64,…` URL, the one it uploaded or else its
    /// Google picture; `""` = none. Servers before 1.4 don't send it.
    #[serde(default, deserialize_with = "null_as_empty")]
    pub avatar: String,
    /// The picture is one the account uploaded, not its Google picture.
    #[serde(default)]
    pub avatar_custom: bool,
}

/// The answer of `google/exchange` and `refresh`. Stays inside [`super::ApiClient`]; its `Debug` redacts the tokens.
#[derive(Clone, Serialize, Deserialize)]
pub struct Tokens {
    pub user: User,
    pub access_token: String,
    pub refresh_token: String,
    /// Access token lifetime in seconds.
    pub expires_in: i64,
    pub session_id: String,
}

impl std::fmt::Debug for Tokens {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Tokens")
            .field("user", &self.user)
            .field("access_token", &"<redacted>")
            .field("refresh_token", &"<redacted>")
            .field("expires_in", &self.expires_in)
            .field("session_id", &self.session_id)
            .finish()
    }
}

/// What a sign-in returns (the tokens stay inside the client).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthSession {
    pub user: User,
    /// The server session (= this sign-in on this device).
    pub session_id: String,
}

impl From<&Tokens> for AuthSession {
    fn from(t: &Tokens) -> Self {
        Self {
            user: t.user.clone(),
            session_id: t.session_id.clone(),
        }
    }
}

/// Authentication state of an [`super::ApiClient`], published on [`super::ApiClient::subscribe_auth`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AuthState {
    /// No refresh token (never signed in on this server, or signed out).
    SignedOut,
    /// A refresh token is stored; the access token is refreshed when needed.
    SignedIn,
    /// The server rejected the refresh token (`invalid_token` / `token_reused` / `unauthorized`): the credentials
    /// were deleted and the user must sign in again.
    Expired,
}

#[derive(Debug, Deserialize)]
pub(crate) struct UserEnvelope {
    pub user: User,
}

#[derive(Debug, Deserialize)]
pub(crate) struct ProvidersEnvelope {
    #[serde(default)]
    pub providers: Vec<String>,
}

fn null_as_empty<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(Option::<String>::deserialize(d)?.unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_reads_the_wire_names() {
        let u: User = serde_json::from_str(
            r#"{"id":"u","email":"a@gmail.com","name":null,"workspace_id":"w","created_at":1731340800000}"#,
        )
        .unwrap();
        assert_eq!(u.name, "");
        assert_eq!(u.workspace_id, "w");
        assert_eq!(u.created_at, 1731340800000);
    }

    #[test]
    fn tokens_debug_is_redacted() {
        let t = Tokens {
            user: User {
                id: "u".into(),
                email: "a@gmail.com".into(),
                name: "Ada".into(),
                workspace_id: "w".into(),
                created_at: 0,
                ..Default::default()
            },
            access_token: "access-SECRET".into(),
            refresh_token: "refresh-SECRET".into(),
            expires_in: 900,
            session_id: "s".into(),
        };
        let dbg = format!("{t:?} {:#?}", t);
        assert!(!dbg.contains("SECRET"), "{dbg}");
        assert!(dbg.contains("<redacted>"));
    }
}
