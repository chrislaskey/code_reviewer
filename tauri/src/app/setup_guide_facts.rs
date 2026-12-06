//! The app's native questions for its setup guide, see
//! `app_core::setup_guide::DeviceFacts`: each answered here, by its name,
//! before core decides the steps. A step's check reads the answer by the
//! same name. With no questions, every name reads as not applicable.
//! The template's example asks one, on an iPhone: whether notifications
//! are allowed, for `app_core::app::setup_guide::notifications_step`.
//! Arc's desktop with its own server asks three more: whether the server
//! has an account, for `first_account_step`, whether it lists any
//! repository directory, for `repository_directories_step`, and whether it
//! runs, for `phone_sign_in_step`.

use tauri::AppHandle;

use app_core::setup_guide::DeviceFacts;

/// The answer to each of the app's native questions.
pub async fn get(app: &AppHandle) -> DeviceFacts {
    #[cfg_attr(
        not(any(target_os = "ios", all(feature = "server", desktop))),
        allow(unused_mut)
    )]
    let mut facts = DeviceFacts::default();
    #[cfg(target_os = "ios")]
    facts.0.insert(
        app_core::app::setup_guide::notifications_step::KEY.to_string(),
        phone::notifications(app).await,
    );
    #[cfg(all(feature = "server", desktop))]
    facts.0.insert(
        app_core::app::setup_guide::first_account_step::KEY.to_string(),
        server::first_account(app).await,
    );
    #[cfg(all(feature = "server", desktop))]
    facts.0.insert(
        app_core::app::setup_guide::repository_directories_step::KEY.to_string(),
        server::repository_directories(app),
    );
    #[cfg(all(feature = "server", desktop))]
    facts.0.insert(
        app_core::app::setup_guide::phone_sign_in_step::KEY.to_string(),
        server::phone_sign_in(app),
    );
    let _ = app;
    facts
}

#[cfg(all(feature = "server", desktop))]
mod server {
    use tauri::AppHandle;

    use app_core::app::first_account;
    use app_core::app::sessions::directories;
    use app_core::setup_guide::DeviceFact;

    /// `Granted` when the app's server has an account, `NotAsked` when it
    /// has none, and not applicable when it is not running.
    pub async fn first_account(app: &AppHandle) -> DeviceFact {
        let Some(deployment) = crate::web_server::deployment(app) else {
            return DeviceFact::NotApplicable;
        };
        match first_account::exists(&deployment).await {
            Ok(true) => DeviceFact::Granted,
            Ok(false) => DeviceFact::NotAsked,
            Err(error) => {
                log::warn!("could not ask whether the server has an account: {error}");
                DeviceFact::NotApplicable
            }
        }
    }

    /// `Granted` when the app's server lists a repository directory,
    /// `NotAsked` when it lists none, and not applicable when it is not
    /// running.
    pub fn repository_directories(app: &AppHandle) -> DeviceFact {
        let Some(deployment) = crate::web_server::deployment(app) else {
            return DeviceFact::NotApplicable;
        };
        match directories::is_any_listed(&deployment) {
            Ok(true) => DeviceFact::Granted,
            Ok(false) => DeviceFact::NotAsked,
            Err(error) => {
                log::warn!("could not read the server's repository directories: {error}");
                DeviceFact::NotApplicable
            }
        }
    }

    /// `NotAsked` while the app's server runs, for a phone to sign in to,
    /// else not applicable.
    pub fn phone_sign_in(app: &AppHandle) -> DeviceFact {
        match crate::web_server::deployment(app) {
            Some(_) => DeviceFact::NotAsked,
            None => DeviceFact::NotApplicable,
        }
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
