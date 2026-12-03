//! Profiles and files (`docs/sync-protocol.md` → Client rules → Profiles and files).
//!
//! Everything lives in the **data folder**: the parent folder of `$WORKDESK_DB` when that is set, else
//! `<OS data dir>/io.github.thuongnm.workdesk/` (in the Microsoft Store build, the package's `LocalState` folder:
//! [`crate::msix`]).
//!
//! - `workdesk.db` (or `$WORKDESK_DB`): the **local** profile, used when nobody is signed in. Never synced.
//! - `accounts/<user id>/workdesk.db`: one database per account that signed in on this device.
//! - `profile.json`: the active account, the server URL and the account's email. No secrets.
//!
//! The app and the MCP server both open [`active_db_path`] (through [`crate::default_db_path`]), so a sign-in or
//! sign-out in the app is followed by the MCP server on its next tool call.
//!
//! Every function has an explicit variant on [`DataDir`] (tests never touch the real user folder).

use std::io::Write as _;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::store::{os_data_dir, DB_ENV, DB_FILE_NAME};
use crate::{Error, Result};

/// The profile file in the data folder.
pub const PROFILE_FILE: &str = "profile.json";
/// The folder (in the data folder) holding one sub-folder per account.
pub const ACCOUNTS_DIR: &str = "accounts";
/// The hosted Workdesk sync server.
pub const DEFAULT_SERVER_URL: &str = "https://workdesk.thuongnm.info.vn";

/// `profile.json`: which database the app and the MCP server use. Holds no secret (tokens live in the OS keychain
/// and in memory).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    /// The signed-in account whose database is active; `None` = the local profile.
    pub active_user_id: Option<String>,
    /// The sync server of the active account (or the last one used).
    pub server_url: String,
    /// The active account's email, for display while offline.
    pub email: Option<String>,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            active_user_id: None,
            server_url: DEFAULT_SERVER_URL.to_string(),
            email: None,
        }
    }
}

impl Profile {
    /// Reads `profile.json` from `data_dir`. A missing, unreadable or garbled file gives the default profile (the
    /// local database): this never blocks the app. An `active_user_id` that is not a UUID is dropped.
    pub fn load(data_dir: &Path) -> Profile {
        let path = data_dir.join(PROFILE_FILE);
        let bytes = match std::fs::read(&path) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Profile::default(),
            Err(e) => {
                tracing::warn!(path = %path.display(), "can't read the profile file, using the local profile: {e}");
                return Profile::default();
            }
        };
        let mut profile: Profile = match serde_json::from_slice(&bytes) {
            Ok(p) => p,
            Err(e) => {
                tracing::warn!(path = %path.display(), "the profile file is not valid, using the local profile: {e}");
                return Profile::default();
            }
        };
        if let Some(id) = profile.active_user_id.take() {
            match canonical_user_id(&id) {
                Some(id) => profile.active_user_id = Some(id),
                None => tracing::warn!(
                    "the profile names an invalid account id; using the local profile"
                ),
            }
        }
        if profile.server_url.trim().is_empty() {
            profile.server_url = DEFAULT_SERVER_URL.to_string();
        }
        profile
    }

    /// Writes `profile.json` into `data_dir` atomically (temporary file + rename), creating the folder if needed.
    /// Readers (the MCP server) see the old file or the new one, never a partial write.
    pub fn save(&self, data_dir: &Path) -> Result<()> {
        if let Some(id) = &self.active_user_id {
            if canonical_user_id(id).is_none() {
                return Err(invalid_user_id(id));
            }
        }
        std::fs::create_dir_all(data_dir)?;
        let mut json = serde_json::to_vec_pretty(self)
            .map_err(|e| Error::Invalid(format!("Can't write the profile: {e}")))?;
        json.push(b'\n');
        let target = data_dir.join(PROFILE_FILE);
        let tmp = data_dir.join(format!(
            ".{PROFILE_FILE}.{}.{}.tmp",
            std::process::id(),
            crate::new_id()
        ));
        let written = (|| -> std::io::Result<()> {
            let mut f = std::fs::File::create(&tmp)?;
            f.write_all(&json)?;
            f.sync_all()?;
            drop(f);
            std::fs::rename(&tmp, &target)
        })();
        if let Err(e) = written {
            let _ = std::fs::remove_file(&tmp);
            return Err(e.into());
        }
        Ok(())
    }

    /// The active account id when it is a valid UUID (lower-case, hyphenated), else `None` (= local profile).
    pub fn active_account(&self) -> Option<String> {
        self.active_user_id.as_deref().and_then(canonical_user_id)
    }
}

/// The data folder and the local database path, resolved once. [`DataDir::resolve`] reads the environment; tests
/// build one on a temporary folder with [`DataDir::new`] or [`DataDir::for_local_db`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataDir {
    dir: PathBuf,
    local_db: PathBuf,
}

impl DataDir {
    /// `$WORKDESK_DB` set → its parent folder (local database = `$WORKDESK_DB`); otherwise
    /// `<OS data dir>/io.github.thuongnm.workdesk`, or the package's `LocalState` folder in the Microsoft Store build
    /// (local database = `workdesk.db` in it).
    pub fn resolve() -> Result<DataDir> {
        if let Some(p) = std::env::var_os(DB_ENV).filter(|p| !p.is_empty()) {
            return Ok(DataDir::for_local_db(p));
        }
        Ok(DataDir::new(os_data_dir()?))
    }

    /// The data folder `dir`, with the local database `dir/workdesk.db`.
    pub fn new(dir: impl Into<PathBuf>) -> DataDir {
        let dir = dir.into();
        DataDir {
            local_db: dir.join(DB_FILE_NAME),
            dir,
        }
    }

    /// The data folder of a local database file (its parent folder; `.` for a bare file name).
    pub fn for_local_db(local_db: impl Into<PathBuf>) -> DataDir {
        let local_db = local_db.into();
        let dir = match local_db.parent() {
            Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
            _ => PathBuf::from("."),
        };
        DataDir { dir, local_db }
    }

    /// The data folder.
    pub fn path(&self) -> &Path {
        &self.dir
    }

    /// The local profile's database.
    pub fn local_db_path(&self) -> &Path {
        &self.local_db
    }

    /// `accounts/<user id>/workdesk.db`. `user_id` must be a UUID (anything else, e.g. `../evil`, is rejected).
    pub fn account_db_path(&self, user_id: &str) -> Result<PathBuf> {
        let id = canonical_user_id(user_id).ok_or_else(|| invalid_user_id(user_id))?;
        Ok(self.dir.join(ACCOUNTS_DIR).join(id).join(DB_FILE_NAME))
    }

    /// `profile.json` in the data folder.
    pub fn profile_path(&self) -> PathBuf {
        self.dir.join(PROFILE_FILE)
    }

    /// [`Profile::load`] from this folder.
    pub fn load_profile(&self) -> Profile {
        Profile::load(&self.dir)
    }

    /// [`Profile::save`] into this folder.
    pub fn save_profile(&self, profile: &Profile) -> Result<()> {
        profile.save(&self.dir)
    }

    /// The database `profile` selects: its account's database when it names a valid account id, else the local one.
    pub fn db_path_for(&self, profile: &Profile) -> PathBuf {
        match profile.active_account() {
            Some(id) => self.dir.join(ACCOUNTS_DIR).join(id).join(DB_FILE_NAME),
            None => self.local_db.clone(),
        }
    }

    /// The active database: reads `profile.json` (cheap) and applies [`DataDir::db_path_for`].
    pub fn active_db_path(&self) -> PathBuf {
        self.db_path_for(&self.load_profile())
    }
}

/// The data folder (see [`DataDir::resolve`]).
pub fn data_dir() -> Result<PathBuf> {
    Ok(DataDir::resolve()?.dir)
}

/// The local profile's database: `$WORKDESK_DB`, else `workdesk.db` in the data folder.
pub fn local_db_path() -> Result<PathBuf> {
    Ok(DataDir::resolve()?.local_db)
}

/// `<data folder>/accounts/<user id>/workdesk.db`; `user_id` must be a UUID.
pub fn account_db_path(user_id: &str) -> Result<PathBuf> {
    DataDir::resolve()?.account_db_path(user_id)
}

/// `<data folder>/profile.json`.
pub fn profile_path() -> Result<PathBuf> {
    Ok(DataDir::resolve()?.profile_path())
}

/// The current profile; the default (local) profile when the data folder can't be found or the file is missing or
/// garbled.
pub fn load_profile() -> Profile {
    match DataDir::resolve() {
        Ok(d) => d.load_profile(),
        Err(_) => Profile::default(),
    }
}

/// Saves `profile` atomically into the data folder.
pub fn save_profile(profile: &Profile) -> Result<()> {
    DataDir::resolve()?.save_profile(profile)
}

/// The active database (`docs/sync-protocol.md` → Profiles and files): `accounts/<active_user_id>/workdesk.db` when
/// `profile.json` names a valid user id, else the local database. The app and the MCP server both use it.
pub fn active_db_path() -> Result<PathBuf> {
    Ok(DataDir::resolve()?.active_db_path())
}

/// `true` when `user_id` is a UUID in its hyphenated form (the only ids used in file paths).
pub fn is_valid_user_id(user_id: &str) -> bool {
    canonical_user_id(user_id).is_some()
}

/// The lower-case hyphenated form of a UUID given in hyphenated form (36 characters), else `None`. Braced, URN and
/// simple forms are refused so an id can never carry `:`, `{` or a path separator into a file name.
fn canonical_user_id(user_id: &str) -> Option<String> {
    if user_id.len() != 36 {
        return None;
    }
    uuid::Uuid::try_parse(user_id)
        .ok()
        .map(|u| u.hyphenated().to_string())
}

fn invalid_user_id(user_id: &str) -> Error {
    let shown: String = user_id.chars().take(64).collect();
    Error::Invalid(format!(
        "\"{shown}\" is not a valid account id (expected a UUID)."
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    const UID: &str = "0190a2b4-5c6d-7e8f-9a0b-1c2d3e4f5a6b";

    #[test]
    fn paths_live_in_the_data_folder() {
        let dir = tempfile::tempdir().unwrap();
        let d = DataDir::new(dir.path());
        assert_eq!(d.path(), dir.path());
        assert_eq!(d.local_db_path(), dir.path().join("workdesk.db"));
        assert_eq!(d.profile_path(), dir.path().join("profile.json"));
        assert_eq!(
            d.account_db_path(UID).unwrap(),
            dir.path().join("accounts").join(UID).join("workdesk.db")
        );
        // Upper case is accepted and normalised.
        assert_eq!(
            d.account_db_path(&UID.to_uppercase()).unwrap(),
            d.account_db_path(UID).unwrap()
        );
    }

    #[test]
    fn account_ids_must_be_uuids() {
        let d = DataDir::new("/data");
        for bad in [
            "../evil",
            "",
            "..",
            "a/b",
            "0190a2b4-5c6d-7e8f-9a0b-1c2d3e4f5a6",
            "0190a2b45c6d7e8f9a0b1c2d3e4f5a6b",
            "{0190a2b4-5c6d-7e8f-9a0b-1c2d3e4f5a6b}",
            "urn:uuid:0190a2b4-5c6d-7e8f-9a0b-1c2d3e4f5a6b",
            "0190a2b4-5c6d-7e8f-9a0b-1c2d3e4f5a6b/..",
            "0190a2b4-5c6d-7e8f-9a0b-1c2d3e4f5a6g",
        ] {
            let e = d.account_db_path(bad).unwrap_err();
            assert_eq!(e.code(), "invalid", "{bad}");
            assert!(!is_valid_user_id(bad), "{bad}");
        }
        assert!(is_valid_user_id(UID));
        // An invalid id is never saved.
        let p = Profile {
            active_user_id: Some("../evil".into()),
            ..Profile::default()
        };
        let dir = tempfile::tempdir().unwrap();
        assert!(p.save(dir.path()).is_err());
        assert!(!dir.path().join(PROFILE_FILE).exists());
    }

    #[test]
    fn save_and_load_round_trip_atomically() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("nested");
        assert_eq!(Profile::load(&data), Profile::default(), "missing file");
        let p = Profile {
            active_user_id: Some(UID.into()),
            server_url: "http://127.0.0.1:8790".into(),
            email: Some("a@gmail.com".into()),
        };
        p.save(&data).unwrap();
        assert_eq!(Profile::load(&data), p);
        let json: serde_json::Value =
            serde_json::from_slice(&std::fs::read(data.join(PROFILE_FILE)).unwrap()).unwrap();
        assert_eq!(
            json,
            serde_json::json!({ "active_user_id": UID, "server_url": "http://127.0.0.1:8790", "email": "a@gmail.com" })
        );
        // Overwrite; no temporary file is left behind.
        let signed_out = Profile {
            active_user_id: None,
            email: None,
            ..p.clone()
        };
        signed_out.save(&data).unwrap();
        assert_eq!(Profile::load(&data), signed_out);
        let names: Vec<String> = std::fs::read_dir(&data)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, vec![PROFILE_FILE.to_string()]);
    }

    #[test]
    fn garbled_or_partial_files_give_the_default() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(PROFILE_FILE);
        for garbage in [
            &b"{not json"[..],
            b"",
            b"\xff\xfe",
            b"[1,2]",
            br#"{"active_user_id": 5}"#,
        ] {
            std::fs::write(&path, garbage).unwrap();
            assert_eq!(Profile::load(dir.path()), Profile::default());
        }
        // Missing fields take their defaults; an invalid id is dropped.
        std::fs::write(&path, br#"{"active_user_id": "../evil"}"#).unwrap();
        assert_eq!(Profile::load(dir.path()), Profile::default());
        std::fs::write(&path, br#"{"email": "a@gmail.com", "server_url": ""}"#).unwrap();
        let p = Profile::load(dir.path());
        assert_eq!(p.server_url, DEFAULT_SERVER_URL);
        assert_eq!(p.email.as_deref(), Some("a@gmail.com"));
        // A directory where the file should be: still the default.
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();
        assert_eq!(Profile::load(dir.path()), Profile::default());
    }

    #[test]
    fn active_database_follows_the_profile() {
        let dir = tempfile::tempdir().unwrap();
        let d = DataDir::new(dir.path());
        assert_eq!(d.active_db_path(), d.local_db_path());
        d.save_profile(&Profile {
            active_user_id: Some(UID.into()),
            ..Profile::default()
        })
        .unwrap();
        assert_eq!(d.active_db_path(), d.account_db_path(UID).unwrap());
        d.save_profile(&Profile::default()).unwrap();
        assert_eq!(d.active_db_path(), d.local_db_path());
        // A hand-edited, invalid id falls back to the local database.
        let hacked = Profile {
            active_user_id: Some("../../etc".into()),
            ..Profile::default()
        };
        assert_eq!(d.db_path_for(&hacked), d.local_db_path());
    }

    #[test]
    fn a_custom_local_database_keeps_its_name() {
        let dir = tempfile::tempdir().unwrap();
        let custom = dir.path().join("custom.db");
        let d = DataDir::for_local_db(&custom);
        assert_eq!(d.path(), dir.path());
        assert_eq!(d.local_db_path(), custom);
        assert_eq!(d.active_db_path(), custom);
        d.save_profile(&Profile {
            active_user_id: Some(UID.into()),
            ..Profile::default()
        })
        .unwrap();
        assert_eq!(
            d.active_db_path(),
            dir.path().join("accounts").join(UID).join("workdesk.db")
        );
        let bare = DataDir::for_local_db("w.db");
        assert_eq!(bare.path(), Path::new("."));
        assert_eq!(bare.local_db_path(), Path::new("w.db"));
    }
}
