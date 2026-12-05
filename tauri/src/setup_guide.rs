//! The setup guide commands, see `app_core::setup_guide`: the guide at a
//! moment, with the device's native answers, `app::setup_guide_facts`,
//! and its stored progress, `device_accounts::setup_guide_steps`; and
//! what the person did with a step.

use tauri::{AppHandle, State};

use app_core::app::current_community;
use app_core::app::users::{self, Kind, UserError};
use app_core::data::app_users::User;
use app_core::setup_guide::{
    self, Context, CurrentUser, Moment, Platform, Scope, SetupGuide, StoredStatus,
};

use crate::app::setup_guide_facts;
use crate::command_error::CommandError;
use crate::device_accounts::{DeviceAccounts, DeviceAccountsError};

/// The guide at a moment, for this device and its active account.
#[tauri::command]
pub async fn setup_guide_get(
    app: AppHandle,
    device: State<'_, DeviceAccounts>,
    moment: Moment,
) -> Result<SetupGuide, CommandError> {
    let deployment = match device.active().await {
        Ok(deployment) => Some(deployment),
        Err(DeviceAccountsError::NobodyActive) => None,
        Err(error) => return Err(error.into()),
    };
    let user = match &deployment {
        Some(deployment) => match users::signed_in(deployment).await {
            Ok(user) => Some(user),
            Err(UserError::NotSignedIn) => None,
            Err(error) => return Err(error.into()),
        },
        None => None,
    };
    let community_id = match (&deployment, &user) {
        (Some(deployment), Some(user)) => current_community::get_on_device(deployment, user)
            .await?
            .map(|community| community.id),
        _ => None,
    };
    let user = match user {
        Some(user) => Some(CurrentUser {
            kind: kind_of(&device, &user).await?,
            user,
        }),
        None => None,
    };
    let context = Context {
        moment,
        platform: platform(),
        deployment,
        user,
        community_id,
        progress: device.setup_guide_progress().await?,
        device: setup_guide_facts::get(&app).await,
    };
    Ok(setup_guide::get(&context).await?)
}

/// Stores a step as done or skipped: of the device, or of the active
/// account.
#[tauri::command]
pub async fn setup_guide_steps_update(
    device: State<'_, DeviceAccounts>,
    key: String,
    scope: Scope,
    status: StoredStatus,
) -> Result<(), CommandError> {
    if key.is_empty() {
        return Err("A step needs a key".into());
    }
    Ok(device.setup_guide_step_update(&key, scope, status).await?)
}

/// A local user, made on this device, or one with an account.
async fn kind_of(device: &DeviceAccounts, user: &User) -> Result<Kind, CommandError> {
    let local = device
        .list()
        .await?
        .into_iter()
        .any(|account| account.user_id == user.id && account.local);
    Ok(match local {
        true => Kind::Local,
        false => Kind::Full,
    })
}

fn platform() -> Platform {
    if cfg!(mobile) {
        Platform::Phone
    } else {
        Platform::Desktop
    }
}
