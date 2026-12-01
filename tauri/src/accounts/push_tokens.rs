//! This phone's push token, see `app_core::accounts::push_tokens` and
//! `docs/design/notifications.md`: asked of iOS, which asks the person's
//! permission the first time, and given to the server as the active
//! account. Sent again at each launch and sign-in once allowed, since
//! the token changes when the app is reinstalled. Only an iPhone has one
//! for now; elsewhere the commands say so.

use tauri::AppHandle;

use crate::command_error::CommandError;

/// Whether this device can be pushed to.
#[tauri::command]
pub fn accounts_push_tokens_available() -> bool {
    cfg!(target_os = "ios")
}

/// Asks the person's permission, the first time, then gives the server
/// this phone's token, as the active account.
#[tauri::command]
pub async fn accounts_push_tokens_update(app: AppHandle) -> Result<(), CommandError> {
    #[cfg(target_os = "ios")]
    return Ok(phone::register(&app).await?);
    #[cfg(not(target_os = "ios"))]
    {
        let _ = app;
        Err("Only a phone can be notified".into())
    }
}

/// Gives the server this phone's token in the background, if the person
/// already allowed notifications and someone is signed in, asking
/// nothing.
pub fn spawn_send_if_allowed(app: AppHandle) {
    #[cfg(target_os = "ios")]
    tauri::async_runtime::spawn(async move { phone::send_if_allowed(&app).await });
    #[cfg(not(target_os = "ios"))]
    let _ = app;
}

#[cfg(target_os = "ios")]
mod phone {
    use tauri::plugin::PermissionState;
    use tauri::{AppHandle, Manager};
    use tauri_plugin_notifications::NotificationsExt;

    use app_core::accounts::push_tokens::PushTokenNew;
    use app_core::app::users;
    use app_core::data::accounts_push_tokens::{
        ENVIRONMENT_PRODUCTION, ENVIRONMENT_SANDBOX, PLATFORM_APPLE,
    };

    use crate::device_accounts::DeviceAccounts;

    /// The push service this build's tokens are for: a debug build's is
    /// the sandbox. The server tries the other if this guess is wrong.
    const ENVIRONMENT: &str = if cfg!(debug_assertions) {
        ENVIRONMENT_SANDBOX
    } else {
        ENVIRONMENT_PRODUCTION
    };

    pub async fn register(app: &AppHandle) -> Result<(), String> {
        let device = app.state::<DeviceAccounts>();
        let (deployment, transport) = device
            .active_with_transport()
            .await
            .map_err(|error| error.to_string())?;
        let (_, sign_in) = users::signed_in_with_token(&deployment)
            .await
            .map_err(|error| error.to_string())?;
        let token = app
            .notifications()
            .register_for_push_notifications()
            .await
            .map_err(|error| format!("Turning on notifications failed: {error}"))?;
        let new = PushTokenNew {
            platform: PLATFORM_APPLE.to_string(),
            environment: ENVIRONMENT.to_string(),
            token,
        };
        transport
            .accounts_push_token_update(&sign_in, &new)
            .await
            .map_err(|error| error.to_string())
    }

    pub async fn send_if_allowed(app: &AppHandle) {
        let allowed = matches!(
            app.notifications().permission_state().await,
            Ok(PermissionState::Granted)
        );
        if !allowed {
            return;
        }
        if let Err(error) = register(app).await {
            log::warn!("could not give the server this phone's push token: {error}");
        }
    }
}
