//! Running in the background (DECISIONS D116). Closing the window keeps Workdesk in the system tray, where it goes on
//! syncing; it can start with the computer, hidden (`--background`); and it announces as system notifications what
//! concerns the user: the bell's General events (an assigned task, a changed role, a removal; D115), new project
//! invitations, and once a day the tasks that are overdue or due today.
//!
//! The preferences belong to the computer, not to a profile: they are kept in the local database (`app_settings`,
//! keys `background.*`, [`crate::profiles::Profiles::device_setting`]) and cached here, so the close button never
//! waits on a database. A system notification is shown only while the window is not in use (hidden, minimised or in
//! the background): the app shows its own toasts otherwise. The daily due reminder is the exception, as nothing in
//! the app announces it.

use std::collections::{HashMap, HashSet};
use std::panic::AssertUnwindSafe;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use chrono::Timelike;
use serde::Serialize;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, Runtime, Window, WindowEvent, Wry};
use tauri_plugin_notification::NotificationExt;
use workdesk_core::board::{self, DueTask};
use workdesk_core::notifications::{self, GeneralNotification, NotificationKind};
use workdesk_core::projects::{self, Invitation};

use crate::links;
use crate::state::AppState;

/// The argument the autostart entry passes: start in the tray, without showing the window.
pub const START_HIDDEN_ARG: &str = "--background";
/// Sent to the UI when a system notification is clicked ([`OpenTarget`]).
pub const NOTIFICATION_OPEN: &str = "workdesk://notification-open";

const RUN_IN_BACKGROUND: &str = "background.runInBackground";
const NOTIFY_GENERAL: &str = "background.notifyGeneral";
const NOTIFY_INVITATIONS: &str = "background.notifyInvitations";
const NOTIFY_DUE: &str = "background.notifyDue";
/// The UI's language (`en`, `vi`, `zh-CN`), for notifications shown before the UI has loaded.
const LOCALE: &str = "background.locale";
/// The "still running in the tray" hint was shown (once per computer).
const HINT_SHOWN: &str = "background.hintShown";
/// The local day (`YYYY-MM-DD`) of the last due reminder.
const DUE_REMINDED_ON: &str = "background.dueRemindedOn";
/// Set just before a restart the person asked for (into an update), cleared by the next start, which then shows its
/// window even when given `--background`: the restart passes the old arguments on (on Windows, through the installer).
const SHOW_AT_NEXT_START: &str = "background.showAtNextStart";

/// The due reminder comes at this local hour (or at the first check after it, when Workdesk starts later).
const DUE_REMINDER_HOUR: u32 = 9;
const DUE_CHECK: Duration = Duration::from_secs(60);
/// More new General events than this at once become one "N new notifications".
const MAX_SEPARATE: usize = 3;
/// Clicked-notification targets kept (older notifications open the bell's tab instead of their item).
const KEEP_TARGETS: usize = 50;

/// What a click on a system notification opens: the payload of [`NOTIFICATION_OPEN`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenTarget {
    /// The bell tab to show: `general`, `invitations` or `due`.
    pub tab: &'static str,
    /// With `task_id`: the task to open instead, on its board.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
}

impl OpenTarget {
    fn tab(tab: &'static str) -> Self {
        OpenTarget {
            tab,
            project_id: None,
            task_id: None,
        }
    }

    fn task(tab: &'static str, project_id: &str, task_id: &str) -> Self {
        OpenTarget {
            tab,
            project_id: Some(project_id.to_string()),
            task_id: Some(task_id.to_string()),
        }
    }
}

/// `BackgroundSettings` of `docs/ipc.md`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub run_in_background: bool,
    pub autostart: bool,
    pub autostart_available: bool,
    pub notify_general: bool,
    pub notify_invitations: bool,
    pub notify_due: bool,
}

/// The languages notifications are written in (the UI's).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Locale {
    #[default]
    En,
    Vi,
    Zh,
}

impl Locale {
    /// The UI's BCP 47 tag (`en`, `vi`, `zh-CN`); anything else is English.
    pub fn parse(tag: &str) -> Locale {
        match tag.trim().to_ascii_lowercase().split(['-', '_']).next() {
            Some("vi") => Locale::Vi,
            Some("zh") => Locale::Zh,
            _ => Locale::En,
        }
    }
}

/// The background state, managed by Tauri.
pub struct Background {
    run_in_background: AtomicBool,
    notify_general: AtomicBool,
    notify_invitations: AtomicBool,
    notify_due: AtomicBool,
    hint_shown: AtomicBool,
    /// This start shows the window whatever its arguments ([`SHOW_AT_NEXT_START`]).
    show_once: AtomicBool,
    /// The tray icon exists (without one, closing the window minimises it instead of hiding it).
    has_tray: AtomicBool,
    locale: Mutex<Locale>,
    due_reminded_on: Mutex<Option<String>>,
    /// The tray menu's items ("Open", "Quit"), relabelled when the language changes.
    tray_items: Mutex<Vec<MenuItem<Wry>>>,
    /// Invitations already known (`project id|invited at`); `None` until the active profile's first list.
    invitations: Mutex<Option<HashSet<String>>>,
    /// What each shown notification opens, by notification id.
    targets: Mutex<HashMap<i32, OpenTarget>>,
    next_id: AtomicI32,
}

impl Default for Background {
    fn default() -> Self {
        Background {
            run_in_background: AtomicBool::new(true),
            notify_general: AtomicBool::new(true),
            notify_invitations: AtomicBool::new(true),
            notify_due: AtomicBool::new(true),
            hint_shown: AtomicBool::new(false),
            show_once: AtomicBool::new(false),
            has_tray: AtomicBool::new(false),
            locale: Mutex::new(Locale::En),
            due_reminded_on: Mutex::new(None),
            tray_items: Mutex::new(Vec::new()),
            invitations: Mutex::new(None),
            targets: Mutex::new(HashMap::new()),
            next_id: AtomicI32::new(1),
        }
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Background {
    fn locale(&self) -> Locale {
        *lock(&self.locale)
    }

    /// The preferences as they are now; `autostart` is asked of the system.
    pub fn settings(&self, app: &AppHandle) -> Settings {
        Settings {
            run_in_background: self.run_in_background.load(Ordering::Relaxed),
            autostart: autostart_available() && autostart_enabled(app),
            autostart_available: autostart_available(),
            notify_general: self.notify_general.load(Ordering::Relaxed),
            notify_invitations: self.notify_invitations.load(Ordering::Relaxed),
            notify_due: self.notify_due.load(Ordering::Relaxed),
        }
    }

    /// The flag behind a boolean preference key.
    fn flag(&self, key: &str) -> Option<&AtomicBool> {
        match key {
            RUN_IN_BACKGROUND => Some(&self.run_in_background),
            NOTIFY_GENERAL => Some(&self.notify_general),
            NOTIFY_INVITATIONS => Some(&self.notify_invitations),
            NOTIFY_DUE => Some(&self.notify_due),
            HINT_SHOWN => Some(&self.hint_shown),
            _ => None,
        }
    }
}

/// The boolean preferences `background_set` changes, with their keys.
pub fn preference_keys() -> [&'static str; 4] {
    [
        RUN_IN_BACKGROUND,
        NOTIFY_GENERAL,
        NOTIFY_INVITATIONS,
        NOTIFY_DUE,
    ]
}

/// Changes a boolean preference ([`preference_keys`]) here and in the local database.
pub async fn set_preference(
    app: &AppHandle,
    key: &'static str,
    value: bool,
) -> crate::error::CmdResult<()> {
    let profiles = app.state::<AppState>().profiles.clone();
    profiles
        .set_device_setting(key, if value { "true" } else { "false" })
        .await?;
    // Only once it is kept: a failed save leaves Workdesk behaving as the switch the UI puts back says.
    if let Some(flag) = app.state::<Background>().flag(key) {
        flag.store(value, Ordering::Relaxed);
    }
    Ok(())
}

/// The language notifications and the tray menu use (`app_set_locale`).
pub async fn set_locale(app: &AppHandle, tag: &str) -> crate::error::CmdResult<()> {
    let locale = Locale::parse(tag);
    let bg = app.state::<Background>();
    let changed = {
        let mut current = lock(&bg.locale);
        std::mem::replace(&mut *current, locale) != locale
    };
    if changed {
        relabel_tray(&bg, locale);
    }
    let profiles = app.state::<AppState>().profiles.clone();
    profiles.set_device_setting(LOCALE, tag.trim()).await
}

// ------------------------------------------------------------------------------------------------- start-up

/// Whether this process was started by the autostart entry (it then stays in the tray).
fn started_hidden() -> bool {
    std::env::args().any(|a| a == START_HIDDEN_ARG)
}

/// Before installing an update (`show = true`), and again if installing failed (`false`): the restarted Workdesk
/// shows its window, also when this copy was started by the autostart entry ([`SHOW_AT_NEXT_START`]).
pub fn show_window_after_restart<R: Runtime>(app: &AppHandle<R>, show: bool) {
    let value = if show { "true" } else { "false" };
    let saved = app
        .state::<AppState>()
        .profiles
        .set_device_setting_now(SHOW_AT_NEXT_START, value);
    if let Err(e) = saved {
        tracing::warn!(
            "can't note that the window should show after the restart: {}",
            e.message
        );
    }
}

/// Shows the main window at start, unless the autostart entry started Workdesk: then it stays in the tray, or, where
/// there is no tray to bring it back from, starts minimised.
pub fn show_at_start(app: &AppHandle, window: &tauri::WebviewWindow) {
    let bg = app.state::<Background>();
    if !started_hidden() || bg.show_once.load(Ordering::Relaxed) {
        let _ = window.show();
    } else if !bg.has_tray.load(Ordering::Relaxed) {
        let _ = window.show();
        let _ = window.minimize();
    }
}

/// After the app's state exists: reads the preferences, builds the tray, seeds the known invitations, listens to
/// clicks on notifications and starts the daily due reminder.
pub fn setup(app: &AppHandle) {
    load_preferences(app);
    build_tray(app);
    let invitations = app
        .state::<AppState>()
        .with(|s| projects::invitations(s))
        .unwrap_or_default();
    *lock(&app.state::<Background>().invitations) = Some(invitation_keys(&invitations));

    let handle = app.clone();
    let _ = app.notification().on_action(move |action| {
        if action.action_id() != "tap" {
            return;
        }
        let target = action.notification().and_then(|n| {
            lock(&handle.state::<Background>().targets)
                .get(&n.id())
                .cloned()
        });
        links::focus(&handle);
        if let Some(target) = target {
            if let Err(e) = handle.emit(NOTIFICATION_OPEN, target) {
                tracing::warn!("can't send {NOTIFICATION_OPEN}: {e}");
            }
        }
    });

    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(DUE_CHECK).await;
            remind_due(&handle).await;
        }
    });
}

fn load_preferences(app: &AppHandle) {
    let bg = app.state::<Background>();
    let flags = preference_keys().into_iter().chain([HINT_SHOWN]);
    let keys: Vec<&str> = flags
        .clone()
        .chain([LOCALE, DUE_REMINDED_ON, SHOW_AT_NEXT_START])
        .collect();
    let values = app
        .state::<AppState>()
        .profiles
        .device_settings_now(&keys)
        .unwrap_or_else(|e| {
            tracing::warn!("can't read the background settings: {}", e.message);
            vec![None; keys.len()]
        });
    let value = |key: &str| {
        keys.iter()
            .position(|k| *k == key)
            .and_then(|i| values[i].clone())
    };
    for key in flags {
        if let (Some(flag), Some(v)) = (bg.flag(key), value(key)) {
            match v.as_str() {
                "true" => flag.store(true, Ordering::Relaxed),
                "false" => flag.store(false, Ordering::Relaxed),
                _ => {}
            }
        }
    }
    if let Some(tag) = value(LOCALE) {
        *lock(&bg.locale) = Locale::parse(&tag);
    }
    *lock(&bg.due_reminded_on) = value(DUE_REMINDED_ON);
    if value(SHOW_AT_NEXT_START).as_deref() == Some("true") {
        bg.show_once.store(true, Ordering::Relaxed);
        show_window_after_restart(app, false);
    }
}

/// The tray icon: a click shows the window, its menu opens or quits Workdesk. On Linux the icon needs the
/// AppIndicator library, which panics when it is missing: Workdesk then runs without a tray.
fn build_tray(app: &AppHandle) {
    let bg = app.state::<Background>();
    let text = text::tray(bg.locale());
    let built =
        std::panic::catch_unwind(AssertUnwindSafe(|| -> tauri::Result<Vec<MenuItem<Wry>>> {
            let open = MenuItem::with_id(app, "open", text.0, true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", text.1, true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&open, &quit])?;
            let mut tray = TrayIconBuilder::with_id("main")
                .tooltip("Workdesk")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id().as_ref() {
                    "open" => links::focus(app),
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        links::focus(tray.app_handle());
                    }
                });
            if let Some(icon) = app.default_window_icon() {
                tray = tray.icon(icon.clone());
            }
            tray.build(app)?;
            Ok(vec![open, quit])
        }));
    match built {
        Ok(Ok(items)) => {
            *lock(&bg.tray_items) = items;
            bg.has_tray.store(true, Ordering::Relaxed);
        }
        Ok(Err(e)) => tracing::warn!("no tray icon: {e}"),
        Err(_) => tracing::warn!("no tray icon: the system has no AppIndicator library"),
    }
}

fn relabel_tray(bg: &Background, locale: Locale) {
    let (open, quit) = text::tray(locale);
    for (item, label) in lock(&bg.tray_items).iter().zip([open, quit]) {
        if let Err(e) = item.set_text(label) {
            tracing::warn!("can't relabel the tray menu: {e}");
        }
    }
}

// ------------------------------------------------------------------------------------------------- the window

/// The main window's close button: with "run in the background" on, the window hides into the tray (or, without a
/// tray, minimises) and Workdesk keeps running; the first time, a notification says where it went.
pub fn on_window_event(window: &Window, event: &WindowEvent) {
    let WindowEvent::CloseRequested { api, .. } = event else {
        return;
    };
    let app = window.app_handle();
    let bg = app.state::<Background>();
    if window.label() != "main" || !bg.run_in_background.load(Ordering::Relaxed) {
        return;
    }
    api.prevent_close();
    let hidden = if bg.has_tray.load(Ordering::Relaxed) {
        window.hide()
    } else {
        window.minimize()
    };
    if let Err(e) = hidden {
        tracing::warn!("can't hide the window: {e}");
    }
    if !bg.hint_shown.swap(true, Ordering::Relaxed) {
        let (title, body) = text::hint(bg.locale(), bg.has_tray.load(Ordering::Relaxed));
        show(app, &title, &body, None);
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            let _ = set_preference(&app, HINT_SHOWN, true).await;
        });
    }
}

/// Whether the person is looking at the window (shown, not minimised, focused).
fn window_in_use(app: &AppHandle) -> bool {
    app.get_webview_window("main").is_some_and(|w| {
        w.is_visible().unwrap_or(false)
            && !w.is_minimized().unwrap_or(false)
            && w.is_focused().unwrap_or(false)
    })
}

// ------------------------------------------------------------------------------------------------- notifications

/// Shows a system notification; a click on it focuses the window and opens `target` (the bell otherwise).
fn show(app: &AppHandle, title: &str, body: &str, target: Option<OpenTarget>) {
    let bg = app.state::<Background>();
    let id = bg.next_id.fetch_add(1, Ordering::Relaxed);
    if let Some(target) = target {
        let mut targets = lock(&bg.targets);
        targets.insert(id, target);
        if targets.len() > KEEP_TARGETS {
            targets.retain(|k, _| *k > id - KEEP_TARGETS as i32);
        }
    }
    if let Err(e) = app
        .notification()
        .builder()
        .id(id)
        .title(title)
        .body(body)
        .show()
    {
        tracing::warn!("can't show a system notification: {e}");
    }
}

/// After another connection wrote to the database (the sync engine stored new events): announces the General
/// events nobody announced yet, unless the window is in use or the person turned them off. Either way they count as
/// announced, so none pops up later.
pub fn after_outside_change(app: &AppHandle) {
    let fresh = match app
        .state::<AppState>()
        .with(notifications::claim_unannounced)
    {
        Ok(fresh) => fresh,
        Err(e) => {
            tracing::warn!("can't read the new notifications: {}", e.message);
            return;
        }
    };
    let bg = app.state::<Background>();
    if fresh.is_empty() || !bg.notify_general.load(Ordering::Relaxed) || window_in_use(app) {
        return;
    }
    let locale = bg.locale();
    if fresh.len() > MAX_SEPARATE {
        let (title, body) = text::several(locale, fresh.len());
        show(app, &title, &body, Some(OpenTarget::tab("general")));
        return;
    }
    for n in &fresh {
        let (title, body) = text::general(locale, n);
        let target = if n.kind == NotificationKind::TaskAssigned && n.task_available {
            OpenTarget::task("general", &n.project_id, &n.task_id)
        } else {
            OpenTarget::tab("general")
        };
        show(app, &title, &body, Some(target));
    }
}

fn invitation_keys(invitations: &[Invitation]) -> HashSet<String> {
    invitations
        .iter()
        .map(|i| format!("{}|{}", i.project_id, i.invited_at))
        .collect()
}

/// The projects or invitations changed: announces the invitations not seen before (the first list of a profile is
/// not news).
pub fn on_projects_changed(app: &AppHandle, invitations: &[Invitation]) {
    let bg = app.state::<Background>();
    let fresh: Vec<&Invitation> = {
        let mut known = lock(&bg.invitations);
        let keys = invitation_keys(invitations);
        let Some(seen) = known.as_mut() else {
            *known = Some(keys);
            return;
        };
        let fresh = invitations
            .iter()
            .filter(|i| !seen.contains(&format!("{}|{}", i.project_id, i.invited_at)))
            .collect();
        seen.extend(keys);
        fresh
    };
    if fresh.is_empty() || !bg.notify_invitations.load(Ordering::Relaxed) || window_in_use(app) {
        return;
    }
    let (title, body) = match fresh.as_slice() {
        [one] => text::invitation(bg.locale(), one),
        many => text::invitations(bg.locale(), many.len()),
    };
    show(app, &title, &body, Some(OpenTarget::tab("invitations")));
}

/// Another profile became active: its first list of invitations is not news.
pub fn on_profile_changed(app: &AppHandle) {
    *lock(&app.state::<Background>().invitations) = None;
}

/// Once a day from [`DUE_REMINDER_HOUR`]: the tasks overdue or due today, on every board of the active profile.
async fn remind_due(app: &AppHandle) {
    let bg = app.state::<Background>();
    if !bg.notify_due.load(Ordering::Relaxed) {
        return;
    }
    let now = chrono::Local::now();
    if now.hour() < DUE_REMINDER_HOUR {
        return;
    }
    let today = now.format("%Y-%m-%d").to_string();
    if lock(&bg.due_reminded_on).as_deref() == Some(today.as_str()) {
        return;
    }
    *lock(&bg.due_reminded_on) = Some(today.clone());
    let profiles = app.state::<AppState>().profiles.clone();
    if let Err(e) = profiles.set_device_setting(DUE_REMINDED_ON, &today).await {
        tracing::warn!("can't record the due reminder: {}", e.message);
    }
    let due = match app
        .state::<AppState>()
        .with(|s| board::list_due_tasks(s, &today, &today))
    {
        Ok(due) => due,
        Err(e) => {
            tracing::warn!("can't read the due tasks: {}", e.message);
            return;
        }
    };
    let (title, body, target) = match due.as_slice() {
        [] => return,
        [one] => {
            let (title, body) = text::due_one(bg.locale(), one);
            (
                title,
                body,
                OpenTarget::task("due", &one.project_id, &one.id),
            )
        }
        many => {
            let (title, body) = text::due_many(bg.locale(), many.len());
            (title, body, OpenTarget::tab("due"))
        }
    };
    show(app, &title, &body, Some(target));
}

// ------------------------------------------------------------------------------------------------- autostart

/// The Microsoft Store copy can't register itself in the registry's Run key (an MSIX package needs a `StartupTask`
/// in its manifest instead), so it does not offer starting with the computer yet.
pub fn autostart_available() -> bool {
    !workdesk_core::packaged::is_packaged()
}

fn autostart_enabled(app: &AppHandle) -> bool {
    use tauri_plugin_autostart::ManagerExt;
    app.autolaunch().is_enabled().unwrap_or_else(|e| {
        tracing::warn!("can't tell whether Workdesk starts with the computer: {e}");
        false
    })
}

/// Turns starting with the computer (hidden, in the tray) on or off.
pub fn set_autostart(app: &AppHandle, on: bool) -> Result<(), String> {
    use tauri_plugin_autostart::ManagerExt;
    if !autostart_available() {
        return Err("This copy of Workdesk can't start with the computer.".into());
    }
    let launcher = app.autolaunch();
    let done = if on {
        launcher.enable()
    } else {
        launcher.disable()
    };
    done.map_err(|e| e.to_string())
}

// ------------------------------------------------------------------------------------------------- text

/// What the notifications and the tray menu say, in the UI's languages (the UI's own strings live in TypeScript;
/// these few are needed while it may not have loaded).
mod text {
    use super::{DueTask, GeneralNotification, Invitation, Locale, NotificationKind};

    pub fn tray(l: Locale) -> (&'static str, &'static str) {
        match l {
            Locale::En => ("Open Workdesk", "Quit Workdesk"),
            Locale::Vi => ("Mở Workdesk", "Thoát Workdesk"),
            Locale::Zh => ("打开 Workdesk", "退出 Workdesk"),
        }
    }

    pub fn hint(l: Locale, tray: bool) -> (String, String) {
        let (title, body) = match (l, tray) {
            (Locale::En, true) => (
                "Workdesk is still running",
                "It keeps syncing in the background. Open it again from its icon in the system tray.",
            ),
            (Locale::En, false) => (
                "Workdesk is still running",
                "It keeps syncing in the background. Turn this off in Settings → Background & notifications.",
            ),
            (Locale::Vi, true) => (
                "Workdesk vẫn đang chạy",
                "Workdesk vẫn đồng bộ ở chế độ ngầm. Mở lại từ biểu tượng ở khay hệ thống.",
            ),
            (Locale::Vi, false) => (
                "Workdesk vẫn đang chạy",
                "Workdesk vẫn đồng bộ ở chế độ ngầm. Tắt trong Cài đặt → Chạy ngầm & thông báo.",
            ),
            (Locale::Zh, true) => ("Workdesk 仍在运行", "它会在后台继续同步。可从系统托盘图标重新打开。"),
            (Locale::Zh, false) => ("Workdesk 仍在运行", "它会在后台继续同步。可在“设置 → 后台运行与通知”中关闭。"),
        };
        (title.to_string(), body.to_string())
    }

    fn role(l: Locale, role: &str) -> String {
        let name = match (l, role) {
            (Locale::En, "owner") => "Owner",
            (Locale::Vi, "owner") => "Chủ dự án",
            (Locale::Zh, "owner") => "所有者",
            (Locale::Zh, "manager") => "管理者",
            (Locale::Zh, "developer") => "开发者",
            (_, "manager") => "Manager",
            (_, "developer") => "Developer",
            (_, other) => other,
        };
        name.to_string()
    }

    fn who(l: Locale, actor: &str) -> String {
        if !actor.trim().is_empty() {
            return actor.trim().to_string();
        }
        match l {
            Locale::En => "Someone",
            Locale::Vi => "Một người",
            Locale::Zh => "有人",
        }
        .to_string()
    }

    pub fn general(l: Locale, n: &GeneralNotification) -> (String, String) {
        let actor = who(l, &n.actor_name);
        let project = &n.project_name;
        match (n.kind, l) {
            (NotificationKind::TaskAssigned, Locale::En) => (
                format!("{actor} assigned you a task"),
                format!("{} · {project}", n.task_title),
            ),
            (NotificationKind::TaskAssigned, Locale::Vi) => (
                format!("{actor} đã giao cho bạn một task"),
                format!("{} · {project}", n.task_title),
            ),
            (NotificationKind::TaskAssigned, Locale::Zh) => (
                format!("{actor} 给你分配了一个任务"),
                format!("{} · {project}", n.task_title),
            ),
            (NotificationKind::RoleChanged, Locale::En) => (
                "Your role changed".into(),
                format!("{actor} made you {} on {project}", role(l, &n.role)),
            ),
            (NotificationKind::RoleChanged, Locale::Vi) => (
                "Vai trò của bạn đã đổi".into(),
                format!("{actor} đã đặt bạn làm {} ở {project}", role(l, &n.role)),
            ),
            (NotificationKind::RoleChanged, Locale::Zh) => (
                "你的角色已变更".into(),
                format!("{actor} 将你在 {project} 的角色设为{}", role(l, &n.role)),
            ),
            (NotificationKind::RemovedFromProject, Locale::En) => (
                "Removed from a project".into(),
                format!("{actor} removed you from {project}"),
            ),
            (NotificationKind::RemovedFromProject, Locale::Vi) => (
                "Bạn đã bị gỡ khỏi một dự án".into(),
                format!("{actor} đã gỡ bạn khỏi {project}"),
            ),
            (NotificationKind::RemovedFromProject, Locale::Zh) => (
                "你已被移出项目".into(),
                format!("{actor} 已将你移出 {project}"),
            ),
        }
    }

    pub fn several(l: Locale, n: usize) -> (String, String) {
        let body = match l {
            Locale::En => format!("{n} new notifications"),
            Locale::Vi => format!("{n} thông báo mới"),
            Locale::Zh => format!("{n} 条新通知"),
        };
        ("Workdesk".into(), body)
    }

    pub fn invitation(l: Locale, i: &Invitation) -> (String, String) {
        let inviter = if i.invited_by_name.trim().is_empty() {
            i.invited_by_email.trim()
        } else {
            i.invited_by_name.trim()
        };
        let inviter = who(l, inviter);
        match l {
            Locale::En => (
                "Project invitation".into(),
                format!("{inviter} invited you to {}", i.project_name),
            ),
            Locale::Vi => (
                "Lời mời vào dự án".into(),
                format!("{inviter} mời bạn vào {}", i.project_name),
            ),
            Locale::Zh => (
                "项目邀请".into(),
                format!("{inviter} 邀请你加入 {}", i.project_name),
            ),
        }
    }

    pub fn invitations(l: Locale, n: usize) -> (String, String) {
        match l {
            Locale::En => ("Project invitations".into(), format!("{n} new invitations")),
            Locale::Vi => ("Lời mời vào dự án".into(), format!("{n} lời mời mới")),
            Locale::Zh => ("项目邀请".into(), format!("{n} 个新邀请")),
        }
    }

    pub fn due_one(l: Locale, t: &DueTask) -> (String, String) {
        let title = match l {
            Locale::En => "A task is due",
            Locale::Vi => "Có task đến hạn",
            Locale::Zh => "有任务到期",
        };
        (title.into(), format!("{} · {}", t.title, t.project_name))
    }

    pub fn due_many(l: Locale, n: usize) -> (String, String) {
        match l {
            Locale::En => (
                "Tasks due".into(),
                format!("{n} tasks are overdue or due today"),
            ),
            Locale::Vi => (
                "Task đến hạn".into(),
                format!("{n} task quá hạn hoặc đến hạn hôm nay"),
            ),
            Locale::Zh => ("任务到期".into(), format!("{n} 个任务已逾期或今天到期")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locales_follow_the_ui_tags() {
        assert_eq!(Locale::parse("vi"), Locale::Vi);
        assert_eq!(Locale::parse("zh-CN"), Locale::Zh);
        assert_eq!(Locale::parse("en"), Locale::En);
        assert_eq!(Locale::parse(""), Locale::En);
        assert_eq!(Locale::parse("fr"), Locale::En);
    }

    #[test]
    fn notification_text_names_who_and_what() {
        let n = GeneralNotification {
            id: "1".into(),
            kind: NotificationKind::TaskAssigned,
            project_id: "p".into(),
            project_name: "Web".into(),
            task_id: "t".into(),
            task_title: "Fix login".into(),
            task_available: true,
            role: String::new(),
            actor_name: "An".into(),
            created_at: 0,
            read: false,
        };
        assert_eq!(
            text::general(Locale::En, &n),
            (
                "An assigned you a task".to_string(),
                "Fix login · Web".to_string()
            )
        );
        let role = GeneralNotification {
            kind: NotificationKind::RoleChanged,
            role: "developer".into(),
            actor_name: " ".into(),
            ..n
        };
        assert_eq!(
            text::general(Locale::Vi, &role).1,
            "Một người đã đặt bạn làm Developer ở Web"
        );
    }

    #[test]
    fn open_targets_use_the_ipc_names() {
        let t = OpenTarget::task("general", "p", "t");
        assert_eq!(
            serde_json::to_value(&t).unwrap(),
            serde_json::json!({ "tab": "general", "projectId": "p", "taskId": "t" })
        );
        assert_eq!(
            serde_json::to_value(OpenTarget::tab("due")).unwrap(),
            serde_json::json!({ "tab": "due" })
        );
    }
}
