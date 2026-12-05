//! The app's native questions for its setup guide, see
//! `app_core::setup_guide::DeviceFacts`: each answered here, by its name,
//! before core decides the steps. A step's check reads the answer by the
//! same name. With no questions, every name reads as not applicable.
//! The template's example asks one, on an iPhone: whether notifications
//! are allowed, for `app_core::app::setup_guide::notifications_step`.

use tauri::AppHandle;

use app_core::setup_guide::DeviceFacts;

/// The answer to each of the app's native questions.
pub async fn get(app: &AppHandle) -> DeviceFacts {
    #[cfg(target_os = "ios")]
    return DeviceFacts(
        [(
            app_core::app::setup_guide::notifications_step::KEY.to_string(),
            phone::notifications(app).await,
        )]
        .into(),
    );
    #[cfg(not(target_os = "ios"))]
    {
        let _ = app;
        DeviceFacts::default()
    }
}

#[cfg(target_os = "ios")]
mod phone {
    use tauri::AppHandle;
    use tauri::plugin::PermissionState;
    use tauri_plugin_notifications::NotificationsExt;

    use app_core::setup_guide::DeviceFact;

    /// Whether the person allowed notifications.
    pub async fn notifications(app: &AppHandle) -> DeviceFact {
        match app.notifications().permission_state().await {
            Ok(PermissionState::Granted) => DeviceFact::Granted,
            Ok(PermissionState::Denied) => DeviceFact::Denied,
            Ok(_) => DeviceFact::NotAsked,
            Err(error) => {
                log::warn!("could not ask whether notifications are allowed: {error}");
                DeviceFact::NotAsked
            }
        }
    }
}
