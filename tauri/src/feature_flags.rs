//! The feature flags on for the user signed in on this device, in the
//! community they work in here, from the copy of the server's settings
//! the device keeps, so the answer is the server's, offline too. See
//! `app_core::feature_flags`.

use tauri::State;

use app_core::app::current_community;
use app_core::feature_flags;

use crate::command_error::CommandError;
use crate::device_accounts::DeviceAccounts;
use crate::user_auth::signed_in;

#[tauri::command]
pub async fn feature_flags_current_list(
    device: State<'_, DeviceAccounts>,
) -> Result<Vec<String>, CommandError> {
    let (deployment, user) = signed_in(&device).await?;
    let settings = device.current_server().await?.settings;
    let community = current_community::get_on_device(&deployment, &user).await?;
    Ok(feature_flags::list_enabled(
        &settings.feature_flags,
        user.id,
        community.map(|community| community.id),
    ))
}
