//! The profile functions that read `WORKDESK_DB` (`docs/sync-protocol.md` → Profiles and files). One test in its
//! own binary, because it changes the process environment; it never touches the real user folder.

use std::path::PathBuf;

use workdesk_core::profile::{self, Profile, DEFAULT_SERVER_URL};
use workdesk_core::{default_db_path, APP_ID, DB_ENV};

const UID: &str = "0190a2b4-5c6d-7e8f-9a0b-1c2d3e4f5a6b";

#[test]
fn workdesk_db_sets_the_data_folder_and_the_local_database() {
    let dir = tempfile::tempdir().unwrap();
    let local = dir.path().join("custom.db");
    std::env::set_var(DB_ENV, &local);

    // The data folder is the parent of $WORKDESK_DB; the local database keeps its own name.
    assert_eq!(profile::data_dir().unwrap(), dir.path());
    assert_eq!(profile::local_db_path().unwrap(), local);
    assert_eq!(
        profile::profile_path().unwrap(),
        dir.path().join("profile.json")
    );
    assert_eq!(
        profile::account_db_path(UID).unwrap(),
        dir.path().join("accounts").join(UID).join("workdesk.db")
    );
    assert!(profile::account_db_path("../evil").is_err());

    // No profile.json: the local database is active.
    assert_eq!(profile::load_profile(), Profile::default());
    assert_eq!(profile::active_db_path().unwrap(), local);
    assert_eq!(default_db_path().unwrap(), local);

    // Signed in: the account's database.
    let signed_in = Profile {
        active_user_id: Some(UID.into()),
        server_url: DEFAULT_SERVER_URL.into(),
        email: Some("ada@gmail.com".into()),
    };
    profile::save_profile(&signed_in).unwrap();
    assert_eq!(profile::load_profile(), signed_in);
    let account_db = dir.path().join("accounts").join(UID).join("workdesk.db");
    assert_eq!(profile::active_db_path().unwrap(), account_db);
    assert_eq!(default_db_path().unwrap(), account_db);

    // A garbled file never blocks the app: back to the local database.
    std::fs::write(dir.path().join("profile.json"), b"{\"active_user_id\":").unwrap();
    assert_eq!(default_db_path().unwrap(), local);

    // A relative bare file name: the current folder is the data folder.
    std::env::set_var(DB_ENV, "w.db");
    assert_eq!(profile::data_dir().unwrap(), PathBuf::from("."));
    assert_eq!(profile::local_db_path().unwrap(), PathBuf::from("w.db"));

    // Unset (or empty): the OS data folder. Only the path is computed; nothing there is read or written.
    for unset in [None, Some("")] {
        match unset {
            None => std::env::remove_var(DB_ENV),
            Some(v) => std::env::set_var(DB_ENV, v),
        }
        if let Ok(data) = profile::data_dir() {
            assert!(data.ends_with(APP_ID), "{}", data.display());
            assert_eq!(profile::local_db_path().unwrap(), data.join("workdesk.db"));
        }
    }
    std::env::remove_var(DB_ENV);
}
