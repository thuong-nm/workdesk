//! Per-installation preferences (key → string), e.g. whether to update automatically.

use rusqlite::OptionalExtension;

use crate::{Result, Store};

pub fn get(store: &Store, key: &str) -> Result<Option<String>> {
    Ok(store
        .conn()
        .query_row(
            "SELECT value FROM app_settings WHERE key = ?1",
            [key],
            |r| r.get(0),
        )
        .optional()?)
}

pub fn set(store: &mut Store, key: &str, value: &str) -> Result<()> {
    store.write(|tx| {
        tx.execute(
            "INSERT INTO app_settings (key, value) VALUES (?1, ?2)
             ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            [key, value],
        )?;
        Ok(())
    })
}

/// A boolean setting stored as "true"/"false"; `default` when unset or unreadable.
pub fn get_bool(store: &Store, key: &str, default: bool) -> Result<bool> {
    Ok(match get(store, key)?.as_deref() {
        Some("true") => true,
        Some("false") => false,
        _ => default,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        let mut s = Store::open_in_memory().unwrap();
        assert_eq!(get(&s, "autoUpdate").unwrap(), None);
        assert!(get_bool(&s, "autoUpdate", true).unwrap());
        set(&mut s, "autoUpdate", "false").unwrap();
        assert!(!get_bool(&s, "autoUpdate", true).unwrap());
        set(&mut s, "autoUpdate", "true").unwrap();
        assert_eq!(get(&s, "autoUpdate").unwrap().as_deref(), Some("true"));
    }
}
