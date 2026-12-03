//! Tasks that are due — overdue, due today, due by a given day — across every board of the database (the personal
//! board and every project): the app's notification bell. Read-only; nothing is stored about having been seen.

use std::collections::HashMap;

use serde::Serialize;

use super::dates;
use crate::projects;
use crate::sync::Role;
use crate::{Error, Result, Store};

/// Where a due date stands relative to the day the caller calls today.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum DueWhen {
    /// Before today.
    Overdue,
    Today,
    /// After today, up to the `until` day.
    Upcoming,
}

/// A task with a due date, with what the bell shows of it and of its board.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DueTask {
    pub id: String,
    pub title: String,
    /// `YYYY-MM-DD`.
    pub due_date: String,
    pub start_date: Option<String>,
    pub when: DueWhen,
    pub column_id: String,
    pub column_name: String,
    /// Palette role of the column's status dot.
    pub column_color: String,
    /// The board: the personal workspace's id or a project's.
    pub project_id: String,
    pub project_name: String,
    pub personal: bool,
    /// This account's role on the board (`owner` on the personal board).
    pub role: Role,
}

fn day(field: &str, value: &str) -> Result<String> {
    dates::parse(field, value)?.ok_or_else(|| {
        Error::Invalid(format!(
            "{field} is required: a calendar day in the format YYYY-MM-DD."
        ))
    })
}

/// The tasks due on or before `until` (both days `YYYY-MM-DD`, in the person's own time zone: the caller decides what
/// today is), on every board of the database: not in the trash, in a live column that is not a done column
/// ([`super::Column::done`]). Ordered by due date, then as the boards show them (the personal board first, then the
/// projects as [`projects::list_projects`] lists them; on a board, by column, then by place in the column). Each
/// says whether it is overdue, due today or upcoming relative to `today`.
pub fn list_due_tasks(store: &Store, today: &str, until: &str) -> Result<Vec<DueTask>> {
    let today = day("Today", today)?;
    let until = day("Until", until)?;
    let conn = store.conn();
    let boards = projects::list_projects(store)?;
    let order: HashMap<&str, usize> = boards
        .iter()
        .enumerate()
        .map(|(i, p)| (p.id.as_str(), i))
        .collect();
    let mut stmt = conn.prepare_cached(
        "SELECT t.id, t.title, t.due_date, t.start_date, c.id, c.name, c.color, t.workspace_id
         FROM board_tasks t JOIN board_columns c ON c.id = t.column_id AND c.workspace_id = t.workspace_id
         WHERE t.deleted = 0 AND c.deleted = 0 AND c.done = 0
           AND t.due_date IS NOT NULL AND t.due_date <> '' AND t.due_date <= ?1
         ORDER BY t.due_date, c.sort_key, c.id, t.sort_key, t.id",
    )?;
    let rows = stmt.query_map([&until], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, Option<String>>(3)?,
            r.get::<_, String>(4)?,
            r.get::<_, String>(5)?,
            r.get::<_, String>(6)?,
            r.get::<_, String>(7)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (id, title, due_date, start_date, column_id, column_name, column_color, ws) = row?;
        // Only boards this database shows (a workspace row of nothing it lists is ignored).
        let Some(&board) = order.get(ws.as_str()) else {
            continue;
        };
        let p = &boards[board];
        let when = match due_date.as_str().cmp(today.as_str()) {
            std::cmp::Ordering::Less => DueWhen::Overdue,
            std::cmp::Ordering::Equal => DueWhen::Today,
            std::cmp::Ordering::Greater => DueWhen::Upcoming,
        };
        out.push((
            board,
            DueTask {
                id,
                title,
                due_date,
                start_date,
                when,
                column_id,
                column_name,
                column_color,
                project_id: p.id.clone(),
                project_name: p.name.clone(),
                personal: p.personal,
                role: p.role,
            },
        ));
    }
    // Stable: within a day and a board, the query's board order stays.
    out.sort_by(|(a_board, a), (b_board, b)| {
        a.due_date
            .cmp(&b.due_date)
            .then_with(|| a_board.cmp(b_board))
    });
    Ok(out.into_iter().map(|(_, t)| t).collect())
}
