//! Running in the background and system notifications (DECISIONS D112, contract: docs/ipc.md → Background). The
//! preferences belong to this computer, whatever profile is active ([`crate::background`]).

use serde::Deserialize;
use tauri::AppHandle;

use crate::background::{self, Settings};
use crate::error::{CmdError, CmdResult};

/// What `background_set` changes; a field left out stays as it is.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsPatch {
    pub run_in_background: Option<bool>,
    pub autostart: Option<bool>,
    pub notify_general: Option<bool>,
    pub notify_invitations: Option<bool>,
    pub notify_due: Option<bool>,
}

#[tauri::command]
pub async fn background_get(app: AppHandle) -> CmdResult<Settings> {
    Ok(current(&app))
}

#[tauri::command]
pub async fn background_set(app: AppHandle, settings: SettingsPatch) -> CmdResult<Settings> {
    if let Some(on) = settings.autostart {
        background::set_autostart(&app, on).map_err(|e| {
            CmdError::new(
                "storage",
                format!("Workdesk couldn't change whether it starts with the computer: {e}"),
            )
        })?;
    }
    let [run, general, invitations, due] = background::preference_keys();
    for (key, value) in [
        (run, settings.run_in_background),
        (general, settings.notify_general),
        (invitations, settings.notify_invitations),
        (due, settings.notify_due),
    ] {
        if let Some(value) = value {
            background::set_preference(&app, key, value).await?;
        }
    }
    Ok(current(&app))
}

/// The UI's language (`en`, `vi`, `zh-CN`): system notifications and the tray menu use it.
#[tauri::command]
pub async fn app_set_locale(app: AppHandle, locale: String) -> CmdResult<()> {
    background::set_locale(&app, &locale).await
}

fn current(app: &AppHandle) -> Settings {
    use tauri::Manager;
    app.state::<background::Background>().settings(app)
}
