//! Workdesk desktop app: a thin Tauri layer. Commands call `workdesk-core` (no SQL here); `profiles` owns the active
//! database, the account session and the sync scheduler; a watcher tells the UI when another connection (the MCP
//! server, or a sync that pulled changes) changed the database; the updater keeps installed copies current;
//! `background` keeps Workdesk in the tray and shows system notifications.

mod auto_trash;
mod background;
mod commands;
mod error;
mod keychain;
mod links;
mod profiles;
mod state;
mod updater;
mod watcher;

use std::sync::Arc;

use tauri::{Emitter, Manager};

use crate::profiles::{AppEvent, Options, Profiles};
use crate::state::AppState;
use crate::updater::UpdaterState;

/// The account / sync side of the app, wired to Tauri: events go to the webview, the browser is the system one.
fn open_profiles(app: &tauri::AppHandle) -> Profiles {
    let (creds, remember_sign_in) = keychain::detect();
    let handle = app.clone();
    let emit: profiles::Emit = Arc::new(move |event: AppEvent| {
        let name = event.name();
        let sent = match event {
            AppEvent::ProfileChanged => {
                background::on_profile_changed(&handle);
                handle.emit(name, ())
            }
            AppEvent::SyncStatus(status) => handle.emit(name, status),
            AppEvent::ProjectsChanged(state) => {
                background::on_projects_changed(&handle, &state.invitations);
                handle.emit(name, state)
            }
        };
        if let Err(e) = sent {
            tracing::warn!("can't send {name}: {e}");
        }
    });
    let open_browser: profiles::OpenBrowser = Arc::new(|url: &str| {
        tauri_plugin_opener::open_url(url, None::<&str>).map_err(|e| e.to_string())
    });
    let runtime = tauri::async_runtime::handle().inner().clone();
    Profiles::open(Options::new(
        creds,
        remember_sign_in,
        emit,
        open_browser,
        runtime,
    ))
}

/// `workdesk://` links (see [`links`]): the scheme registered where no installer does it, links that arrive while the
/// app runs, and the one it was started with.
fn setup_links(app: &tauri::AppHandle) {
    use tauri_plugin_deep_link::DeepLinkExt;
    // The AppImage has no installer to register the scheme (the plugin points it at the AppImage file). Development
    // builds leave the installed copy's registration alone.
    #[cfg(all(target_os = "linux", not(debug_assertions)))]
    if let Err(e) = app.deep_link().register_all() {
        tracing::warn!("can't register workdesk:// links: {e}");
    }
    let handle = app.clone();
    app.deep_link()
        .on_open_url(move |event| links::received(&handle, &event.urls()));
    match app.deep_link().get_current() {
        Ok(Some(urls)) => links::received(app, &urls),
        Ok(None) => {}
        Err(e) => tracing::warn!("can't read the link Workdesk was started with: {e}"),
    }
}

pub fn run() {
    let _ = tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,workdesk=info".into()),
        )
        .try_init();

    let builder = tauri::Builder::default();
    // A second launch (on Windows and Linux, how a workdesk:// link arrives) goes to the running app instead: first
    // plugin, as the plugin asks. Not in development builds, so one runs next to an installed copy.
    #[cfg(not(debug_assertions))]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
        links::focus(app)
    }));
    builder
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_opener::init())
        // Open / save dialogs: importing and exporting notes as .md files, exporting drawings as .svg / .png, saving
        // what a tool made (Tools).
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        // System notifications and starting with the computer, hidden in the tray (DECISIONS D116).
        .plugin(tauri_plugin_notification::init())
        .plugin(
            tauri_plugin_autostart::Builder::new()
                .arg(background::START_HIDDEN_ARG)
                .build(),
        )
        .manage(UpdaterState::default())
        .manage(links::PendingLink::default())
        // Before the profiles: their events reach it.
        .manage(background::Background::default())
        .on_window_event(background::on_window_event)
        .setup(|app| {
            // Local only: the keychain and the database. Sync (if signed in) starts in the background.
            app.manage(AppState::new(open_profiles(app.handle())));
            background::setup(app.handle());
            watcher::spawn(app.handle().clone());
            auto_trash::spawn(app.handle().clone());
            setup_links(app.handle());
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.set_title("Workdesk");
                // The window starts hidden (tauri.conf.json): started with the computer, it stays in the tray.
                background::show_at_start(app.handle(), &w);
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::board::board_list_columns,
            commands::board::board_list_tasks,
            commands::board::board_list_all_tasks,
            commands::board::board_get_task,
            commands::board::board_create_task,
            commands::board::board_update_task,
            commands::board::board_move_task,
            commands::board::board_delete_task,
            commands::board::board_restore_task,
            commands::board::board_purge_task,
            commands::board::board_list_trash,
            commands::board::board_list_trash_all,
            commands::board::board_empty_trash,
            commands::board::board_create_column,
            commands::board::board_rename_column,
            commands::board::board_set_column_color,
            commands::board::board_set_column_done,
            commands::board::board_move_column,
            commands::board::board_delete_column,
            commands::board::board_list_types,
            commands::board::board_create_type,
            commands::board::board_update_type,
            commands::board::board_delete_type,
            commands::board::board_list_people,
            commands::board::board_list_sources,
            commands::board::board_move_task_to_project,
            commands::board::board_list_task_updates,
            commands::board::board_add_task_update,
            commands::board::board_update_task_update,
            commands::board::board_delete_task_update,
            commands::board::board_restore_task_update,
            commands::board::board_list_fields,
            commands::board::board_create_field,
            commands::board::board_update_field,
            commands::board::board_move_field,
            commands::board::board_delete_field,
            commands::board::board_restore_field,
            commands::board::board_purge_field,
            commands::board::board_list_field_trash_all,
            commands::board::board_set_field_value,
            commands::projects::projects_list,
            commands::projects::projects_current,
            commands::projects::projects_set_current,
            commands::projects::projects_create,
            commands::projects::projects_rename,
            commands::projects::projects_update,
            commands::projects::projects_delete,
            commands::projects::projects_invite,
            commands::projects::projects_cancel_invite,
            commands::projects::projects_remove_member,
            commands::projects::projects_set_member_role,
            commands::projects::projects_leave,
            commands::projects::projects_invitations,
            commands::projects::projects_join,
            commands::projects::projects_decline,
            commands::notes::notes_list,
            commands::notes::notes_get,
            commands::notes::notes_create,
            commands::notes::notes_update,
            commands::notes::notes_delete,
            commands::notes::notes_restore,
            commands::notes::notes_purge,
            commands::notes::notes_list_trash,
            commands::notes::notes_empty_trash,
            commands::notes::notes_export,
            commands::notes::notes_import,
            commands::drawings::drawings_list,
            commands::drawings::drawings_get,
            commands::drawings::drawings_open,
            commands::drawings::drawings_create,
            commands::drawings::drawings_update,
            commands::drawings::drawings_delete,
            commands::drawings::drawings_restore,
            commands::drawings::drawings_purge,
            commands::drawings::drawings_list_trash,
            commands::drawings::drawings_empty_trash,
            commands::drawings::drawings_apply,
            commands::drawings::drawings_export,
            commands::files::files_save,
            commands::files::files_save_to_folder,
            commands::notifications::notifications_due,
            commands::notifications::notifications_general,
            commands::notifications::notifications_mark_read,
            commands::report::report_activity,
            commands::background::background_get,
            commands::background::background_set,
            commands::background::app_set_locale,
            commands::app::search,
            commands::app::settings_get,
            commands::app::settings_set,
            commands::app::app_info,
            links::app_take_open_request,
            commands::account::account_status,
            commands::account::account_providers,
            commands::account::account_sign_in_google,
            commands::account::account_cancel_sign_in,
            commands::account::account_finish_sign_in,
            commands::account::account_sign_out,
            commands::account::account_set_avatar,
            commands::account::account_remove_avatar,
            commands::account::sync_status,
            commands::account::sync_now,
            commands::updater::update_support,
            commands::updater::update_check,
            commands::updater::update_download,
            commands::updater::update_install,
        ])
        .build(tauri::generate_context!())
        .expect("error while building Workdesk")
        .run(|_app, _event| {
            // macOS: a click on the Dock icon brings back the window hidden in the background.
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen {
                has_visible_windows: false,
                ..
            } = _event
            {
                links::focus(_app);
            }
        });
}
