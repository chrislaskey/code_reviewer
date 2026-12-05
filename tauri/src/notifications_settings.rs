//! The system's notification settings for this app, opened for the
//! person to allow notifications after turning them off, which the app
//! itself can no longer ask, see `docs/design/notifications.md`: on an
//! iPhone, this app's page in Settings; on a Mac, the Notifications
//! pane of System Settings.

use tauri::AppHandle;
use tauri_plugin_opener::OpenerExt;

use crate::command_error::CommandError;

/// iOS's `UIApplication.openSettingsURLString`.
#[cfg(target_os = "ios")]
const SETTINGS_URL: Option<&str> = Some("app-settings:");
#[cfg(target_os = "macos")]
const SETTINGS_URL: Option<&str> =
    Some("x-apple.systempreferences:com.apple.Notifications-Settings.extension");
#[cfg(not(any(target_os = "ios", target_os = "macos")))]
const SETTINGS_URL: Option<&str> = None;

/// Opens the system's notification settings for this app.
#[tauri::command]
pub fn notifications_settings_open(app: AppHandle) -> Result<(), CommandError> {
    let url = SETTINGS_URL.ok_or("This device has no notification settings to open")?;
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|error| format!("could not open the settings: {error}"))?;
    Ok(())
}
