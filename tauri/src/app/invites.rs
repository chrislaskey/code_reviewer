//! Invites from the app: each asked of the server, which alone holds
//! them, see `app_core::app::invites::on_device`. Accepting one makes a
//! membership on the server, which the sync that follows brings here.

use tauri::{AppHandle, State};
use uuid::Uuid;

use app_core::app::invites::{InviteNew, InviteShown, on_device};
use app_core::data::app_invites::Invite;
use app_core::data::app_users_communities::Membership;

use crate::command_error::CommandError;
use crate::device_accounts::DeviceAccounts;
use crate::sync;

/// Invites the email to the community, and the server mails it the link.
#[tauri::command]
pub async fn invites_create(
    device: State<'_, DeviceAccounts>,
    community_id: Uuid,
    new: InviteNew,
) -> Result<Invite, CommandError> {
    let (deployment, transport) = device.active_with_transport().await?;
    Ok(on_device::create(&deployment, &transport, community_id, &new).await?)
}

/// The invites to the signed-in person's email.
#[tauri::command]
pub async fn invites_list(
    device: State<'_, DeviceAccounts>,
) -> Result<Vec<InviteShown>, CommandError> {
    let (deployment, transport) = device.active_with_transport().await?;
    Ok(on_device::list(&deployment, &transport).await?)
}

/// The invite a link's code is for.
#[tauri::command]
pub async fn invites_get_by_code(
    device: State<'_, DeviceAccounts>,
    code: String,
) -> Result<InviteShown, CommandError> {
    let (deployment, transport) = device.active_with_transport().await?;
    Ok(on_device::get_by_code(&deployment, &transport, &code).await?)
}

/// Accepts the invite a link's code is for, then syncs the membership.
#[tauri::command]
pub async fn invites_accept_by_code(
    app: AppHandle,
    device: State<'_, DeviceAccounts>,
    code: String,
) -> Result<Membership, CommandError> {
    let (deployment, transport) = device.active_with_transport().await?;
    let membership = on_device::accept_by_code(&deployment, &transport, &code).await?;
    sync::spawn(app);
    Ok(membership)
}

/// Accepts an invite to the person's email, then syncs the membership.
#[tauri::command]
pub async fn invites_accept(
    app: AppHandle,
    device: State<'_, DeviceAccounts>,
    id: Uuid,
) -> Result<Membership, CommandError> {
    let (deployment, transport) = device.active_with_transport().await?;
    let membership = on_device::accept(&deployment, &transport, id).await?;
    sync::spawn(app);
    Ok(membership)
}

/// Declines an invite to the person's email.
#[tauri::command]
pub async fn invites_decline(
    device: State<'_, DeviceAccounts>,
    id: Uuid,
) -> Result<(), CommandError> {
    let (deployment, transport) = device.active_with_transport().await?;
    Ok(on_device::decline(&deployment, &transport, id).await?)
}
