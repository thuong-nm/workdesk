//! Avatars (docs/sync-protocol.md → Avatars): an account's avatar is the picture of its Google account, taken at each
//! sign-in, or a picture its owner uploads instead (`PUT` / `DELETE /v1/me/avatar`). Both are kept as `data:` URLs
//! (`users.google_avatar`, `users.custom_avatar`); the avatar shown is the uploaded one, else Google's. Every answer
//! holding the signed-in user carries it ([`crate::auth::UserJson`]), and the account's member person in every project
//! it is a member of holds it in its `avatar` key ([`propagate`]).
//!
//! The Google picture is fetched in the background after the sign-in ([`after_google_sign_in`]), so it never slows
//! or fails a sign-in: only an `https` URL on Google's picture host ([`google_picture_url`]: `*.googleusercontent.com`,
//! no other host, so the server can't be sent elsewhere), asking for a 96 px square, without following redirects,
//! within [`PICTURE_TIMEOUT`], at most [`MAX_GOOGLE_PICTURE_BYTES`], and only a PNG, JPEG or WebP picture. Logs name
//! the account by id only: never an address, a token, a picture URL or image data.

use std::time::Duration;

use axum::extract::State;
use axum::Json;
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use serde::Deserialize;
use serde_json::Value;
use sqlx::{PgConnection, PgPool};
use url::{Host, Url};
use uuid::Uuid;

use crate::auth::{fetch_user, UserEnvelope};
use crate::error::ApiError;
use crate::extract::{ApiJson, AuthUser};
use crate::projects::{ensure_member_person, lock_project, member_person_id, role_of};
use crate::state::AppState;
use crate::sync::{load_one, store_version, Stream, PEOPLE};

/// The `data` key of a member person's avatar.
pub const AVATAR: &str = "avatar";
/// The picture types an avatar may have.
pub const IMAGE_TYPES: [&str; 3] = ["image/png", "image/jpeg", "image/webp"];
/// Largest uploaded picture (the decoded bytes).
pub const MAX_UPLOAD_BYTES: usize = 32 * 1024;
/// Largest Google picture the server keeps.
pub const MAX_GOOGLE_PICTURE_BYTES: usize = 64 * 1024;
/// Google's picture host: its subdomains only.
pub const GOOGLE_PICTURE_DOMAIN: &str = "googleusercontent.com";
/// The size option of a Google picture URL: a 96 px square.
pub const PICTURE_SIZE: &str = "s96-c";
/// How long fetching a Google picture may take, the body included.
pub const PICTURE_TIMEOUT: Duration = Duration::from_secs(5);

/// The avatar the account `$1` shows: the uploaded one, else Google's.
const SHOWN_OF_USER: &str =
    "SELECT CASE WHEN custom_avatar <> '' THEN custom_avatar ELSE google_avatar END \
     FROM users WHERE id = $1";
/// Every membership with the avatar its account shows.
const MEMBERS_AND_AVATARS: &str = "SELECT m.project_id, m.user_id, \
     CASE WHEN u.custom_avatar <> '' THEN u.custom_avatar ELSE u.google_avatar END \
     FROM project_members m JOIN users u ON u.id = m.user_id ORDER BY m.project_id, m.user_id";

const NOT_A_DATA_URL: &str = "avatar must be a picture as a data URL: data:image/png;base64,…, \
     data:image/jpeg;base64,… or data:image/webp;base64,….";
const TOO_LARGE: &str = "avatar is too large: the picture may be at most 32 KB.";
const NOT_BASE64: &str = "avatar is not valid base64 after \"base64,\".";
const WRONG_TYPE: &str = "avatar must hold a PNG, JPEG or WebP picture of the type it names.";

// ---------------------------------------------------------------------------------------------------------------
// Pictures
// ---------------------------------------------------------------------------------------------------------------

/// The type of the picture `bytes` hold, by their first bytes: PNG, JPEG or WebP, else `None`.
pub fn image_type(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else if bytes.len() >= 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

/// `data:<image type>;base64,<bytes>`.
pub fn data_url(image_type: &str, bytes: &[u8]) -> String {
    format!("data:{image_type};base64,{}", STANDARD.encode(bytes))
}

/// The length of `n` bytes in base64 (with padding).
const fn base64_len(n: usize) -> usize {
    n.div_ceil(3) * 4
}

/// An uploaded avatar: `data:image/(png|jpeg|webp);base64,<standard base64>` (the prefix in any case) of a picture of
/// at most [`MAX_UPLOAD_BYTES`] whose first bytes are of the type it names. Returns it as the server keeps it (the
/// prefix in lowercase), or a sentence about what is wrong.
pub fn parse_upload(raw: &str) -> Result<String, &'static str> {
    let (head, payload) = raw.split_once(',').ok_or(NOT_A_DATA_URL)?;
    let head = head.to_ascii_lowercase();
    let named = head
        .strip_prefix("data:")
        .and_then(|h| h.strip_suffix(";base64"))
        .ok_or(NOT_A_DATA_URL)?;
    let named = IMAGE_TYPES
        .into_iter()
        .find(|t| *t == named)
        .ok_or(NOT_A_DATA_URL)?;
    if payload.len() > base64_len(MAX_UPLOAD_BYTES) {
        return Err(TOO_LARGE);
    }
    let bytes = STANDARD.decode(payload).map_err(|_| NOT_BASE64)?;
    if bytes.len() > MAX_UPLOAD_BYTES {
        return Err(TOO_LARGE);
    }
    if image_type(&bytes) != Some(named) {
        return Err(WRONG_TYPE);
    }
    Ok(data_url(named, &bytes))
}

/// The URL to fetch for the ID token's `picture` claim: an `https` URL (default port, no user info) on a subdomain of
/// [`GOOGLE_PICTURE_DOMAIN`], else `None`. Its size option (the last path segment's `=…` suffix) asks for a 96 px
/// square ([`PICTURE_SIZE`]); a last segment that is a file name (an older form) is left as it is.
pub fn google_picture_url(claim: &str) -> Option<Url> {
    let mut url = Url::parse(claim.trim()).ok()?;
    if url.scheme() != "https"
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    let Some(Host::Domain(host)) = url.host() else {
        return None;
    };
    let sub = host
        .strip_suffix(GOOGLE_PICTURE_DOMAIN)?
        .strip_suffix('.')?;
    if sub.is_empty() {
        return None;
    }
    url.set_fragment(None);
    let path = url.path().to_string();
    let (dir, last) = path.rsplit_once('/').unwrap_or(("", path.as_str()));
    let last = match last.rsplit_once('=') {
        Some((base, _)) => format!("{base}={PICTURE_SIZE}"),
        None if !last.is_empty() && !last.contains('.') => format!("{last}={PICTURE_SIZE}"),
        None => last.to_string(),
    };
    url.set_path(&format!("{dir}/{last}"));
    Some(url)
}

/// Fetches a Google picture ([`google_picture_url`]) as a `data:` URL. The error is a reason for the log, without the
/// URL.
async fn fetch_google_picture(state: &AppState, url: &Url) -> Result<String, String> {
    let base = state
        .config
        .google
        .as_ref()
        .and_then(|g| g.picture_fetch_base.as_deref());
    let target = match base {
        Some(base) => format!(
            "{}{}{}",
            base.trim_end_matches('/'),
            url.path(),
            url.query().map(|q| format!("?{q}")).unwrap_or_default()
        ),
        None => url.to_string(),
    };
    // The shared client never follows redirects: a picture elsewhere is not fetched.
    let mut response = state
        .http
        .get(&target)
        .timeout(PICTURE_TIMEOUT)
        .send()
        .await
        .map_err(|e| format!("request failed: {}", e.without_url()))?;
    let status = response.status();
    if !status.is_success() {
        return Err(format!("HTTP {status}"));
    }
    let declared = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(';').next())
        .map(|v| v.trim().to_ascii_lowercase())
        .unwrap_or_default();
    if !IMAGE_TYPES.contains(&declared.as_str()) {
        return Err("not a PNG, JPEG or WebP picture".to_string());
    }
    if response
        .content_length()
        .is_some_and(|n| n > MAX_GOOGLE_PICTURE_BYTES as u64)
    {
        return Err("picture too large".to_string());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|e| format!("reading failed: {}", e.without_url()))?
    {
        if bytes.len() + chunk.len() > MAX_GOOGLE_PICTURE_BYTES {
            return Err("picture too large".to_string());
        }
        bytes.extend_from_slice(&chunk);
    }
    let kind = image_type(&bytes).ok_or("not a PNG, JPEG or WebP picture")?;
    Ok(data_url(kind, &bytes))
}

/// After a Google sign-in, in the background (the sign-in never waits for it, and nothing here can fail it): keeps
/// the picture of the ID token's `picture` claim as the account's Google avatar (none when the claim is absent). A
/// picture that can't be fetched leaves the stored one as it is.
pub async fn after_google_sign_in(state: AppState, user_id: Uuid, picture: Option<String>) {
    let avatar = match picture.as_deref() {
        None => String::new(),
        Some(claim) => {
            let Some(url) = google_picture_url(claim) else {
                tracing::warn!(%user_id, "google picture not on Google's picture host; ignored");
                return;
            };
            match fetch_google_picture(&state, &url).await {
                Ok(avatar) => avatar,
                Err(reason) => {
                    tracing::warn!(%user_id, %reason, "google picture not fetched");
                    return;
                }
            }
        }
    };
    if let Err(err) = set_google_avatar(&state.pool, user_id, &avatar).await {
        tracing::warn!(%user_id, error = %err, "google picture not stored");
    }
}

/// Stores the account's Google picture; when that changes the avatar shown (no uploaded one), its member people
/// follow.
async fn set_google_avatar(pool: &PgPool, user_id: Uuid, avatar: &str) -> Result<(), sqlx::Error> {
    let custom: Option<String> = sqlx::query_scalar(
        "UPDATE users SET google_avatar = $2, updated_at = now() WHERE id = $1 AND google_avatar <> $2 \
         RETURNING custom_avatar",
    )
    .bind(user_id)
    .bind(avatar)
    .fetch_optional(pool)
    .await?;
    if custom.is_some_and(|c| c.is_empty()) {
        let written = propagate(pool, user_id).await?;
        tracing::info!(%user_id, member_people = written, "google picture changed");
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------------
// Member people
// ---------------------------------------------------------------------------------------------------------------

/// Gives the account's member person in the project the avatar the account shows, as a change of the server's own
/// (a server stamp that wins, a new `server_seq`); stores the person when the project has none. Whether it wrote
/// anything. The project must be locked.
async fn sync_member_avatar(
    conn: &mut PgConnection,
    project_id: Uuid,
    user_id: Uuid,
) -> Result<bool, sqlx::Error> {
    let shown: Option<String> = sqlx::query_scalar(SHOWN_OF_USER)
        .bind(user_id)
        .fetch_optional(&mut *conn)
        .await?;
    let Some(shown) = shown else {
        return Ok(false);
    };
    let stream = Stream::Project(project_id);
    let id = member_person_id(project_id, user_id).to_string();
    let Some(person) = load_one(conn, stream, PEOPLE, &id).await? else {
        ensure_member_person(conn, project_id, user_id).await?;
        return Ok(true);
    };
    let Some(data) = person.version.data.as_ref() else {
        return Ok(false);
    };
    if data.get(AVATAR).and_then(Value::as_str).unwrap_or("") == shown {
        return Ok(false);
    }
    let mut version = person.version.clone();
    version.server_set(AVATAR, Value::String(shown));
    store_version(
        conn,
        stream,
        (&person.entity, &person.id, &person.workspace_id),
        &version,
        chrono::Utc::now().timestamp_millis(),
    )
    .await?;
    Ok(true)
}

/// Brings the account's member person in every project it is a member of in line with the avatar it shows, one
/// project at a time (each locked like a push). Returns how many it changed.
pub async fn propagate(pool: &PgPool, user_id: Uuid) -> Result<u64, sqlx::Error> {
    let projects: Vec<Uuid> = sqlx::query_scalar(
        "SELECT project_id FROM project_members WHERE user_id = $1 ORDER BY project_id",
    )
    .bind(user_id)
    .fetch_all(pool)
    .await?;
    let mut written = 0;
    for project_id in projects {
        let mut tx = pool.begin().await?;
        if lock_project(&mut tx, project_id).await?
            && role_of(&mut *tx, project_id, user_id).await?.is_some()
            && sync_member_avatar(&mut tx, project_id, user_id).await?
        {
            written += 1;
        }
        tx.commit().await?;
    }
    Ok(written)
}

/// Brings every member person in line with its account's avatar (run at start; idempotent). A member person without
/// the key counts as having none. Returns how many it changed.
pub async fn sync_member_avatars(pool: &PgPool) -> Result<u64, sqlx::Error> {
    let members: Vec<(Uuid, Uuid, String)> =
        sqlx::query_as(MEMBERS_AND_AVATARS).fetch_all(pool).await?;
    let mut written = 0;
    for (project_id, user_id, shown) in members {
        let id = member_person_id(project_id, user_id).to_string();
        // A look without the lock first: most are in line already. A missing person is the member people's backfill.
        let held: Option<Option<Value>> = sqlx::query_scalar(
            "SELECT data->'avatar' FROM project_records \
             WHERE project_id = $1 AND entity = 'people' AND id = $2 AND data IS NOT NULL",
        )
        .bind(project_id)
        .bind(&id)
        .fetch_optional(pool)
        .await?;
        let Some(held) = held else { continue };
        if held.as_ref().and_then(Value::as_str).unwrap_or("") == shown {
            continue;
        }
        let mut tx = pool.begin().await?;
        if lock_project(&mut tx, project_id).await?
            && sync_member_avatar(&mut tx, project_id, user_id).await?
        {
            written += 1;
        }
        tx.commit().await?;
    }
    Ok(written)
}

// ---------------------------------------------------------------------------------------------------------------
// Handlers
// ---------------------------------------------------------------------------------------------------------------

/// `{"avatar": "data:image/…;base64,…"}`.
#[derive(Debug, Deserialize)]
pub struct AvatarBody {
    pub avatar: String,
}

/// Stores the uploaded avatar (`""` = none), then brings the account's member people in line (also when it did not
/// change: a retry after a failure finishes the job).
async fn set_custom_avatar(
    state: &AppState,
    user_id: Uuid,
    avatar: &str,
) -> Result<Json<UserEnvelope>, ApiError> {
    sqlx::query(
        "UPDATE users SET custom_avatar = $2, updated_at = now() WHERE id = $1 AND custom_avatar <> $2",
    )
    .bind(user_id)
    .bind(avatar)
    .execute(&state.pool)
    .await?;
    let written = propagate(&state.pool, user_id).await?;
    let user = fetch_user(&state.pool, user_id)
        .await?
        .ok_or(ApiError::Unauthorized)?;
    tracing::info!(%user_id, custom = !avatar.is_empty(), member_people = written, "avatar set");
    Ok(Json(UserEnvelope {
        user: user.to_json(),
    }))
}

/// `PUT /v1/me/avatar {"avatar": "data:image/(png|jpeg|webp);base64,…"}` (Bearer) → `200 {"user": User}`: the
/// account's avatar is now this picture (at most 32 KB, see [`parse_upload`]) instead of its Google picture. `400
/// validation` naming `avatar` otherwise.
pub async fn put(
    State(state): State<AppState>,
    auth: AuthUser,
    ApiJson(body): ApiJson<AvatarBody>,
) -> Result<Json<UserEnvelope>, ApiError> {
    let avatar =
        parse_upload(&body.avatar).map_err(|problem| ApiError::field("avatar", problem))?;
    set_custom_avatar(&state, auth.user_id, &avatar).await
}

/// `DELETE /v1/me/avatar` (Bearer) → `200 {"user": User}`: the uploaded avatar is removed; the account shows its
/// Google picture again (or none).
pub async fn delete(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<UserEnvelope>, ApiError> {
    set_custom_avatar(&state, auth.user_id, "").await
}

#[cfg(test)]
mod tests {
    use super::*;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";
    const JPEG: &[u8] = b"\xFF\xD8\xFF\xE0\0\x10JFIF";
    const WEBP: &[u8] = b"RIFF\x24\0\0\0WEBPVP8 ";

    #[test]
    fn picture_types_by_their_first_bytes() {
        assert_eq!(image_type(PNG), Some("image/png"));
        assert_eq!(image_type(JPEG), Some("image/jpeg"));
        assert_eq!(image_type(WEBP), Some("image/webp"));
        for other in [
            &b""[..],
            b"GIF89a....",
            b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>",
            b"RIFF\x24\0\0\0WAVEfmt ",
            b"\x89PNG",
        ] {
            assert_eq!(image_type(other), None, "{other:?}");
        }
    }

    #[test]
    fn uploads_are_data_urls_of_small_pictures() {
        let url = |t: &str, bytes: &[u8]| format!("data:{t};base64,{}", STANDARD.encode(bytes));
        for (t, bytes) in [
            ("image/png", PNG),
            ("image/jpeg", JPEG),
            ("image/webp", WEBP),
        ] {
            assert_eq!(parse_upload(&url(t, bytes)), Ok(url(t, bytes)));
        }
        // The prefix in any case; kept in lowercase.
        assert_eq!(
            parse_upload(&url("IMAGE/PNG", PNG).replacen("data:", "DATA:", 1)),
            Ok(url("image/png", PNG))
        );
        // Exactly 32 KB is fine, one byte more is not.
        let mut big = PNG.to_vec();
        big.resize(MAX_UPLOAD_BYTES, 0);
        assert!(parse_upload(&url("image/png", &big)).is_ok());
        big.push(0);
        assert_eq!(parse_upload(&url("image/png", &big)), Err(TOO_LARGE));
        let huge = format!("data:image/png;base64,{}", "A".repeat(1_000_000));
        assert_eq!(parse_upload(&huge), Err(TOO_LARGE));

        for bad in [
            String::new(),
            "data:image/png;base64".to_string(),
            url("image/gif", PNG),
            url("image/svg+xml", PNG),
            url("text/html", PNG),
            format!("data:image/png,{}", STANDARD.encode(PNG)),
            format!("https://example.com/a.png,{}", STANDARD.encode(PNG)),
            format!(" data:image/png;base64,{}", STANDARD.encode(PNG)),
        ] {
            assert_eq!(parse_upload(&bad), Err(NOT_A_DATA_URL), "{bad}");
        }
        for bad in [
            "data:image/png;base64,not base64!".to_string(),
            "data:image/png;base64,iVBORw0KGgo".to_string(),
            format!("data:image/png;base64,{}\n", STANDARD.encode(PNG)),
        ] {
            assert_eq!(parse_upload(&bad), Err(NOT_BASE64), "{bad}");
        }
        // The bytes must be the type named.
        assert_eq!(parse_upload(&url("image/jpeg", PNG)), Err(WRONG_TYPE));
        assert_eq!(parse_upload(&url("image/png", b"hello")), Err(WRONG_TYPE));
        assert_eq!(parse_upload("data:image/png;base64,"), Err(WRONG_TYPE));
    }

    #[test]
    fn only_google_picture_urls_are_fetched_at_96_px() {
        let ok = |claim: &str| google_picture_url(claim).map(|u| u.to_string());
        assert_eq!(
            ok("https://lh3.googleusercontent.com/a/ACg8ocK_x-y=s96-c").as_deref(),
            Some("https://lh3.googleusercontent.com/a/ACg8ocK_x-y=s96-c")
        );
        assert_eq!(
            ok(" https://lh3.googleusercontent.com/a/ACg8ocK=s50 ").as_deref(),
            Some("https://lh3.googleusercontent.com/a/ACg8ocK=s96-c")
        );
        assert_eq!(
            ok("https://LH5.GoogleUserContent.com/a-/AOh14Gh#x").as_deref(),
            Some("https://lh5.googleusercontent.com/a-/AOh14Gh=s96-c")
        );
        assert_eq!(
            ok("https://lh3.googleusercontent.com:443/a/X=s1-c-k-no").as_deref(),
            Some("https://lh3.googleusercontent.com/a/X=s96-c")
        );
        // An older form (a file name): left as it is.
        assert_eq!(
            ok("https://lh3.googleusercontent.com/-Xd/AAAA/AAAA/42/photo.jpg").as_deref(),
            Some("https://lh3.googleusercontent.com/-Xd/AAAA/AAAA/42/photo.jpg")
        );
        for bad in [
            "http://lh3.googleusercontent.com/a/X=s96-c",
            "https://googleusercontent.com/a/X",
            "https://lh3.googleusercontent.com.evil.example/a/X",
            "https://evilgoogleusercontent.com/a/X",
            "https://lh3.googleusercontent.com:8443/a/X",
            "https://user@lh3.googleusercontent.com/a/X",
            "https://user:pw@lh3.googleusercontent.com/a/X",
            "https://127.0.0.1/a/X",
            "https://[::1]/a/X",
            "https://169.254.169.254/latest/meta-data",
            "https://accounts.google.com/a/X",
            "file:///etc/passwd",
            "data:image/png;base64,AAAA",
            "lh3.googleusercontent.com/a/X",
            "",
        ] {
            assert_eq!(ok(bad), None, "{bad}");
        }
    }

    #[test]
    fn base64_lengths() {
        assert_eq!(base64_len(0), 0);
        assert_eq!(base64_len(1), 4);
        assert_eq!(base64_len(3), 4);
        assert_eq!(base64_len(4), 8);
        assert_eq!(base64_len(MAX_UPLOAD_BYTES), 43_692);
        assert_eq!(STANDARD.encode(vec![0u8; MAX_UPLOAD_BYTES]).len(), 43_692);
    }
}
