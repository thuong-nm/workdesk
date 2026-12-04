//! `report_*` tools: what happened on the user's tasks in a day, a week, a month or any range of days (DECISIONS D125).
//! A thin call into `workdesk_core::report`; this file only shapes parameters and results for the AI app.

use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::CallToolResult;
use rmcp::{tool, tool_router};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{json, Value};
use workdesk_core::report::{self, Activity, ActivityEvent, ActivityQuery};

use crate::WorkdeskServer;

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct ActivityParams {
    /// The first day, "YYYY-MM-DD" in the user's time zone (default: today on the user's computer).
    pub from: Option<String>,
    /// The last day, included, "YYYY-MM-DD" (default: `from`). At most 366 days in all. E.g. a week: its Monday
    /// and its Sunday; a month: its first and last day.
    pub to: Option<String>,
    /// Only this project (board): its code (e.g. "WEB"), id or name (case-insensitive; "Personal" is the user's own
    /// board; see board_list_projects). Omit for every board.
    pub project: Option<String>,
    /// Only what this person did: a name as `authors` in the result gives it (case-insensitive; "" = the events
    /// without an author). Edits and trash moves, whose author is unknown, are then left out. Omit for everyone.
    pub author: Option<String>,
}

/// An event for the AI app: its kind, the local time, and what it carries (snake_case keys).
fn event_out(e: &ActivityEvent) -> Value {
    let at = report::local_time(e.at());
    match e {
        ActivityEvent::Created { author, .. } => {
            json!({ "kind": "created", "at": at, "author": author })
        }
        ActivityEvent::Moved {
            author,
            from,
            to,
            done,
            ..
        } => {
            json!({ "kind": "moved", "at": at, "author": author, "from": from, "to": to, "done": done })
        }
        ActivityEvent::Update {
            author, id, text, ..
        } => json!({ "kind": "update", "at": at, "author": author, "id": id, "text": text }),
        ActivityEvent::Edited {
            fields,
            custom_fields,
            ..
        } => {
            json!({ "kind": "edited", "at": at, "fields": fields, "custom_fields": custom_fields })
        }
        ActivityEvent::Trashed { .. } => json!({ "kind": "trashed", "at": at }),
        ActivityEvent::Restored { .. } => json!({ "kind": "restored", "at": at }),
    }
}

fn activity_out(a: &Activity, from_day: &str, to_day: &str) -> Value {
    json!({
        "from": from_day,
        "to": to_day,
        "me": a.me,
        "authors": a.authors,
        "unattributed_hidden": a.unattributed_hidden,
        "summary": {
            "tasks": a.summary.tasks,
            "done": a.summary.done,
            "created": a.summary.created,
            "updates": a.summary.updates,
            "moves": a.summary.moves,
        },
        "boards": a.boards.iter().map(|b| json!({
            "project": { "id": b.project_id, "name": b.name, "code": b.code },
            "tasks": b.tasks.iter().map(|t| json!({
                "id": t.id,
                "code": t.code,
                "title": t.title,
                "column": t.column_name,
                "column_done": t.column_done,
                "type": t.type_name,
                "in_trash": t.deleted,
                "events": t.events.iter().map(event_out).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
    })
}

#[tool_router(router = report_router, vis = "pub(crate)")]
impl WorkdeskServer {
    #[tool(
        description = "What happened on the user's tasks between two days (default: today), on every board or \
                       one `project`: for \"what did I do today / this week / this month\", stand-ups and work \
                       reports. Lists, board by board, each task something happened to (most recently active \
                       first) with its events, oldest first: `created`, `moved` (from and to a column; `done` = \
                       moved to a column of finished tasks), `update` (an update written on its timeline), \
                       `edited` (the fields last edited then; `fields` among title, description, type, priority, \
                       startDate, dueDate, assignees, source, sourceDetail, and `custom_fields` by name), \
                       `trashed`, `restored`. Times are in the user's time zone. `author` says who did it \
                       (`me` is the user's own name, \"\" on a profile without sign-in; AI apps write as \
                       themselves, e.g. \"Claude\"); edits and trash moves have no known author. `summary` counts \
                       tasks, done, created, updates and moves. Built from what Workdesk keeps: an edited field \
                       shows its last edit only, without the old value.",
        annotations(read_only_hint = true)
    )]
    async fn report_activity(&self, Parameters(p): Parameters<ActivityParams>) -> CallToolResult {
        self.run(move |s| {
            let from_day = p
                .from
                .filter(|d| !d.trim().is_empty())
                .unwrap_or_else(report::local_today);
            let to_day =
                p.to.filter(|d| !d.trim().is_empty())
                    .unwrap_or_else(|| from_day.clone());
            let (from, to) = report::local_days(&from_day, &to_day)?;
            let query = ActivityQuery {
                from,
                to,
                projects: p.project.into_iter().collect(),
                author: p.author,
            };
            let activity = report::activity(s, &query)?;
            Ok(activity_out(&activity, from_day.trim(), to_day.trim()))
        })
        .await
    }
}
