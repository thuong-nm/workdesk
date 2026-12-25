//! Finished tasks leave the board on their own: a task in a done column that nobody touched for some days moves to
//! the trash (DECISIONS D137). The app calls [`auto_trash_done`] from time to time; nothing here runs by itself.

use rusqlite::params;

use crate::sync::Role;
use crate::{projects, settings, Result, Store};

/// `app_settings` key: after how many days without a change ([`DEFAULT_AUTO_TRASH_DAYS`] when unset); `"0"` = never.
pub const AUTO_TRASH_DAYS_SETTING: &str = "board.autoTrashDays";
pub const DEFAULT_AUTO_TRASH_DAYS: i64 = 3;

/// `app_settings` key: when the clean-up was first on in this database (ms). No task counts as untouched since
/// before that, so an update of the app, or turning it on, never empties a Done column at once.
const SINCE_SETTING: &str = "board.autoTrashSince";

const DAY_MS: i64 = 24 * 60 * 60 * 1000;
/// An account's database is cleaned only this soon after a sync: another device may hold a newer change.
const SYNC_FRESH_MS: i64 = 5 * 60 * 1000;

/// Days from the stored setting; `None` = never. A value nobody can read turns it off: better a full column than
/// tasks trashed by a typo.
fn days(value: Option<&str>) -> Option<i64> {
    match value {
        None => Some(DEFAULT_AUTO_TRASH_DAYS),
        Some(v) => v.trim().parse().ok().filter(|d| *d > 0),
    }
}

/// Moves to the trash every task in a done column that has not changed for the set number of days at `now` (ms):
/// neither the task, nor its updates or field values, nor the column (just marked as done, it holds old tasks). On
/// the personal board and the projects this account owns; a project's trash is shared, so others' are left alone.
/// Returns how many moved, or `None` when an account's database has not synced recently: try again later.
/// `last_sync_at` is the running scheduler's ([`crate::sync::SyncStatus`]): the stored one skips idle cycles.
pub fn auto_trash_done(
    store: &mut Store,
    now: i64,
    last_sync_at: Option<i64>,
) -> Result<Option<usize>> {
    let Some(days) = days(settings::get(store, AUTO_TRASH_DAYS_SETTING)?.as_deref()) else {
        // Turned on again later, the days count from then.
        if settings::get(store, SINCE_SETTING)?.is_some() {
            store.write(|tx| {
                tx.execute("DELETE FROM app_settings WHERE key = ?1", [SINCE_SETTING])?;
                Ok(())
            })?;
        }
        return Ok(Some(0));
    };
    if store.account_workspace_id()?.is_some()
        && last_sync_at.is_none_or(|at| at < now.saturating_sub(SYNC_FRESH_MS))
    {
        return Ok(None);
    }
    let since = settings::get(store, SINCE_SETTING)?.and_then(|v| v.parse::<i64>().ok());
    let Some(since) = since else {
        settings::set(store, SINCE_SETTING, &now.to_string())?;
        return Ok(Some(0));
    };
    let before = now.saturating_sub(days.saturating_mul(DAY_MS));
    if since > before {
        return Ok(Some(0));
    }
    let boards: Vec<String> = projects::list_projects(store)?
        .into_iter()
        .filter(|p| p.role == Role::Owner)
        .map(|p| p.id)
        .collect();
    store.write(|tx| {
        let mut stmt = tx.prepare_cached(
            "UPDATE board_tasks SET deleted = 1, updated_at = ?3
             WHERE workspace_id = ?1 AND deleted = 0 AND updated_at <= ?2
               AND EXISTS (SELECT 1 FROM board_columns c
                           WHERE c.id = board_tasks.column_id AND c.workspace_id = ?1
                             AND c.deleted = 0 AND c.done = 1 AND c.updated_at <= ?2)
               AND NOT EXISTS (SELECT 1 FROM board_task_updates u
                               WHERE u.task_id = board_tasks.id AND u.updated_at > ?2)
               AND NOT EXISTS (SELECT 1 FROM board_field_values v
                               WHERE v.task_id = board_tasks.id AND v.updated_at > ?2)",
        )?;
        let mut moved = 0;
        for ws in &boards {
            moved += stmt.execute(params![ws, before, now])?;
        }
        Ok(Some(moved))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::{
        add_task_update, create_task, get_task, list_trash, restore_task, set_column_done, NewTask,
        NewTaskUpdate,
    };
    use crate::store::now_ms;

    fn task(store: &mut Store, title: &str, column: &str) -> String {
        let input = NewTask {
            title: title.into(),
            column: Some(column.into()),
            ..Default::default()
        };
        create_task(store, None, input).unwrap().id
    }

    fn trashed(store: &Store) -> Vec<String> {
        let tasks = list_trash(store, None).unwrap();
        tasks.into_iter().map(|t| t.title).collect()
    }

    /// Makes everything on the board `days` older.
    fn age(store: &Store, days: i64) {
        for table in ["board_tasks", "board_columns", "board_task_updates"] {
            store
                .conn()
                .execute(
                    &format!("UPDATE {table} SET updated_at = updated_at - ?1"),
                    [days * DAY_MS],
                )
                .unwrap();
        }
    }

    /// A store whose clean-up has been on for a year.
    fn store() -> Store {
        let mut s = Store::open_in_memory().unwrap();
        let since = now_ms() - 365 * DAY_MS;
        settings::set(&mut s, SINCE_SETTING, &since.to_string()).unwrap();
        s
    }

    #[test]
    fn only_untouched_tasks_of_done_columns_go() {
        let mut s = store();
        task(&mut s, "Old", "Done");
        task(&mut s, "Open", "Pending");
        let noted = task(&mut s, "Noted", "Done");
        age(&s, 4);
        task(&mut s, "Fresh", "Done");
        let note = NewTaskUpdate {
            text: "still talking".into(),
            ..Default::default()
        };
        add_task_update(&mut s, None, &noted, note).unwrap();
        assert_eq!(auto_trash_done(&mut s, now_ms(), None).unwrap(), Some(1));
        assert_eq!(trashed(&s), ["Old"]);
    }

    #[test]
    fn a_restored_task_gets_the_days_again() {
        let mut s = store();
        let id = task(&mut s, "Old", "Done");
        age(&s, 4);
        assert_eq!(auto_trash_done(&mut s, now_ms(), None).unwrap(), Some(1));
        restore_task(&mut s, None, &id).unwrap();
        assert_eq!(auto_trash_done(&mut s, now_ms(), None).unwrap(), Some(0));
        assert!(!get_task(&s, None, &id).unwrap().deleted);
    }

    #[test]
    fn a_column_just_marked_done_keeps_its_old_tasks() {
        let mut s = store();
        task(&mut s, "Old", "Blocking");
        age(&s, 30);
        set_column_done(&mut s, None, "Blocking", true).unwrap();
        assert_eq!(auto_trash_done(&mut s, now_ms(), None).unwrap(), Some(0));
    }

    #[test]
    fn the_days_count_from_when_it_was_turned_on() {
        let mut s = Store::open_in_memory().unwrap();
        task(&mut s, "Old", "Done");
        age(&s, 30);
        let now = now_ms();
        assert_eq!(auto_trash_done(&mut s, now, None).unwrap(), Some(0));
        assert_eq!(
            auto_trash_done(&mut s, now + 2 * DAY_MS, None).unwrap(),
            Some(0)
        );
        settings::set(&mut s, AUTO_TRASH_DAYS_SETTING, "0").unwrap();
        assert_eq!(
            auto_trash_done(&mut s, now + 9 * DAY_MS, None).unwrap(),
            Some(0)
        );
        settings::set(&mut s, AUTO_TRASH_DAYS_SETTING, "1").unwrap();
        assert_eq!(
            auto_trash_done(&mut s, now + 9 * DAY_MS, None).unwrap(),
            Some(0)
        );
        assert_eq!(
            auto_trash_done(&mut s, now + 10 * DAY_MS, None).unwrap(),
            Some(1)
        );
    }

    #[test]
    fn an_account_waits_for_a_recent_sync() {
        let dir = tempfile::tempdir().unwrap();
        let ws = "0190a5d0-0000-7000-8000-000000000001";
        let mut s = Store::open_account(&dir.path().join("a.db"), ws).unwrap();
        let now = now_ms();
        assert_eq!(auto_trash_done(&mut s, now, None).unwrap(), None);
        assert_eq!(
            auto_trash_done(&mut s, now, Some(now - DAY_MS)).unwrap(),
            None
        );
        assert_eq!(auto_trash_done(&mut s, now, Some(now)).unwrap(), Some(0));
    }

    #[test]
    fn an_unreadable_setting_turns_it_off() {
        assert_eq!(days(None), Some(DEFAULT_AUTO_TRASH_DAYS));
        assert_eq!(days(Some("14")), Some(14));
        for off in ["0", "-1", "", "soon"] {
            assert_eq!(days(Some(off)), None, "{off:?}");
        }
    }
}
