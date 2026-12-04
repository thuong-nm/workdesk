//! `workdesk://` links (DECISIONS D101, docs/ipc.md → Links). The invitation email links to the website's `/invite`
//! page, which opens `workdesk://project/<project id>`; the operating system hands that to Workdesk: at start (the
//! deep-link plugin's current URL), to the running app (macOS: an "opened" event; Windows and Linux: a second process
//! whose arguments the single-instance plugin passes on). The project id waits here until the UI takes it
//! (`app_take_open_request`), and `workdesk://open-project` tells a running UI to take it now; the UI then opens the
//! project, joining it first when the account is invited.

use std::sync::Mutex;

use tauri::{AppHandle, Emitter, Manager, Url};

/// Tells the UI that a link waits ([`app_take_open_request`]).
pub const OPEN_PROJECT_EVENT: &str = "workdesk://open-project";

/// The project of the last link, until the UI takes it.
#[derive(Default)]
pub struct PendingLink(Mutex<Option<String>>);

/// The project id a link names: `workdesk://project/<id>` (a trailing slash allowed), the id a UUID, written in lower
/// case. Anything else is not a link Workdesk follows.
pub fn project_of(url: &Url) -> Option<String> {
    if url.scheme() != "workdesk" || url.host_str() != Some("project") {
        return None;
    }
    let id = url.path().trim_matches('/').to_ascii_lowercase();
    is_uuid(&id).then_some(id)
}

fn is_uuid(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 36
        && b.iter().enumerate().all(|(i, c)| match i {
            8 | 13 | 18 | 23 => *c == b'-',
            _ => c.is_ascii_hexdigit(),
        })
}

/// Links the operating system handed over: the last one Workdesk follows waits for the UI, which hears of it, and the
/// window comes to the front.
pub fn received(app: &AppHandle, urls: &[Url]) {
    let Some(project) = urls.iter().rev().find_map(project_of) else {
        if !urls.is_empty() {
            tracing::info!(
                count = urls.len(),
                "ignored a link Workdesk does not follow"
            );
        }
        return;
    };
    tracing::info!(%project, "a link opens a project");
    if let Some(pending) = app.try_state::<PendingLink>() {
        *pending.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(project);
    }
    if let Err(e) = app.emit(OPEN_PROJECT_EVENT, ()) {
        tracing::warn!("can't send {OPEN_PROJECT_EVENT}: {e}");
    }
    focus(app);
}

/// Brings the main window to the front (a second launch, a link).
pub fn focus(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

/// `app_take_open_request`: the project a link asked to open, once (`None` when none waits).
#[tauri::command]
pub fn app_take_open_request(pending: tauri::State<'_, PendingLink>) -> Option<String> {
    pending.0.lock().unwrap_or_else(|e| e.into_inner()).take()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(s: &str) -> Option<String> {
        project_of(&Url::parse(s).unwrap())
    }

    #[test]
    fn only_project_links_with_a_uuid_are_followed() {
        let id = "0190a5d0-0000-7000-8000-0000000000aa";
        assert_eq!(of(&format!("workdesk://project/{id}")).as_deref(), Some(id));
        assert_eq!(
            of(&format!("workdesk://project/{id}/")).as_deref(),
            Some(id)
        );
        assert_eq!(
            of(&format!("workdesk://project/{}", id.to_uppercase())).as_deref(),
            Some(id)
        );
        for bad in [
            format!("https://project/{id}"),
            format!("workdesk://board/{id}"),
            format!("workdesk://project/{id}/tasks"),
            "workdesk://project/not-a-uuid".to_string(),
            "workdesk://project/".to_string(),
            format!("workdesk://project/{}", &id[1..]),
        ] {
            assert_eq!(of(&bad), None, "{bad}");
        }
    }
}
