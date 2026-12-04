//! App-wide commands: search, settings, app info.

use serde::Serialize;
use tauri::{AppHandle, State};
use workdesk_core::search::{SearchHit, SearchQuery};

use crate::error::CmdResult;
use crate::state::AppState;

#[tauri::command]
pub async fn search(state: State<'_, AppState>, query: SearchQuery) -> CmdResult<Vec<SearchHit>> {
    state.with(|s| workdesk_core::search::search(s, &query))
}

#[tauri::command]
pub async fn settings_get(state: State<'_, AppState>, key: String) -> CmdResult<Option<String>> {
    state.with(|s| workdesk_core::settings::get(s, &key))
}

#[tauri::command]
pub async fn settings_set(state: State<'_, AppState>, key: String, value: String) -> CmdResult<()> {
    state.with(|s| workdesk_core::settings::set(s, &key, &value))
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct McpLaunch {
    /// Absolute path of the program an AI app should start.
    pub command: String,
    pub args: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub version: String,
    pub db_path: Option<String>,
    pub mcp: McpLaunch,
    pub platform: &'static str,
}

/// How an AI app starts the MCP server: this app's own executable with `--mcp`. Inside an AppImage the
/// executable lives in a temporary mount, so the stable path is the AppImage file itself (`$APPIMAGE`). The
/// Microsoft Store copy lives in a folder named after its version, so an AI app starts it through the package's
/// execution alias (`alias`, DECISIONS D86).
pub fn mcp_launch(
    alias: Option<std::path::PathBuf>,
    appimage: Option<std::ffi::OsString>,
    exe: Option<std::path::PathBuf>,
) -> McpLaunch {
    let command = alias
        .or_else(|| {
            appimage
                .filter(|p| !p.is_empty())
                .map(std::path::PathBuf::from)
        })
        .or(exe)
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "workdesk".into());
    McpLaunch {
        command,
        args: vec!["--mcp".into()],
    }
}

fn platform() -> &'static str {
    if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "linux"
    }
}

#[tauri::command]
pub fn app_info(app: AppHandle, state: State<'_, AppState>) -> AppInfo {
    let appimage = if cfg!(target_os = "linux") {
        std::env::var_os("APPIMAGE")
    } else {
        None
    };
    AppInfo {
        version: app.package_info().version.to_string(),
        db_path: state.db_path().map(|p| p.display().to_string()),
        mcp: mcp_launch(
            workdesk_core::packaged::execution_alias(),
            appimage,
            std::env::current_exe().ok(),
        ),
        platform: platform(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appimage_path_wins_over_the_temporary_mount() {
        let l = mcp_launch(
            None,
            Some("/home/me/Apps/Workdesk.AppImage".into()),
            Some("/tmp/.mount_WorkdXYZ/usr/bin/workdesk".into()),
        );
        assert_eq!(l.command, "/home/me/Apps/Workdesk.AppImage");
        assert_eq!(l.args, ["--mcp"]);
        let l = mcp_launch(
            None,
            None,
            Some("/Applications/Workdesk.app/Contents/MacOS/workdesk".into()),
        );
        assert_eq!(
            l.command,
            "/Applications/Workdesk.app/Contents/MacOS/workdesk"
        );
        let l = mcp_launch(
            None,
            Some("".into()),
            Some("C:\\Workdesk\\workdesk.exe".into()),
        );
        assert_eq!(l.command, "C:\\Workdesk\\workdesk.exe");
    }

    #[test]
    fn the_store_copy_is_started_through_its_execution_alias() {
        let l = mcp_launch(
            Some("C:\\Users\\me\\AppData\\Local\\Microsoft\\WindowsApps\\workdesk.exe".into()),
            None,
            Some("C:\\Program Files\\WindowsApps\\Workdesk_1.0.0.0_x64__abc\\workdesk.exe".into()),
        );
        assert_eq!(
            l.command,
            "C:\\Users\\me\\AppData\\Local\\Microsoft\\WindowsApps\\workdesk.exe"
        );
        assert_eq!(l.args, ["--mcp"]);
    }
}
