//! Workdesk desktop app: a thin Tauri layer. Commands call `workdesk-core` (no SQL here); a watcher tells the
//! UI when another process (the MCP server) changed the database; the updater keeps installed copies current.

mod commands;
mod error;
mod state;
mod updater;
mod watcher;

use tauri::Manager;

use crate::state::AppState;
use crate::updater::UpdaterState;

pub fn run() {
    let _ = tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,workdesk=info".into()),
        )
        .try_init();

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(AppState::open())
        .manage(UpdaterState::default())
        .setup(|app| {
            watcher::spawn(app.handle().clone());
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.set_title("Workdesk");
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::board::board_list_columns,
            commands::board::board_list_tasks,
            commands::board::board_get_task,
            commands::board::board_create_task,
            commands::board::board_update_task,
            commands::board::board_move_task,
            commands::board::board_delete_task,
            commands::board::board_restore_task,
            commands::board::board_purge_task,
            commands::board::board_list_trash,
            commands::board::board_empty_trash,
            commands::board::board_create_column,
            commands::board::board_rename_column,
            commands::board::board_set_column_color,
            commands::board::board_move_column,
            commands::board::board_delete_column,
            commands::board::board_list_types,
            commands::board::board_create_type,
            commands::board::board_update_type,
            commands::board::board_delete_type,
            commands::board::board_list_people,
            commands::board::board_list_sources,
            commands::app::search,
            commands::app::settings_get,
            commands::app::settings_set,
            commands::app::app_info,
            commands::updater::update_support,
            commands::updater::update_check,
            commands::updater::update_download,
            commands::updater::update_install,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Workdesk");
}
