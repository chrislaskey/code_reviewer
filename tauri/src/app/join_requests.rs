//! Join requests from the app: each asked of the server, which alone
//! holds them, see `app_core::app::join_requests::on_device`. Approving
//! one makes a membership on the server, which a sync brings here.

use tauri::{AppHandle, State};
use uuid::Uuid;

use app_core::app::join_requests::{JoinRequestWithUser, on_device};
use app_core::data::app_join_requests::JoinRequest;
use app_core::data::app_users_communities::Membership;

use crate::command_error::CommandError;
use crate::device_accounts::DeviceAccounts;
use crate::sync;

/// Asks to join the community.
#[tauri::command]
pub async fn join_requests_create(
    device: State<'_, DeviceAccounts>,
    community_id: Uuid,
) -> Result<JoinRequest, CommandError> {
    let (deployment, transport) = device.active_with_transport().await?;
    Ok(on_device::create(&deployment, &transport, community_id).await?)
}

/// The signed-in person's requests waiting.
#[tauri::command]
pub async fn join_requests_list(
    device: State<'_, DeviceAccounts>,
) -> Result<Vec<JoinRequest>, CommandError> {
    let (deployment, transport) = device.active_with_transport().await?;
    Ok(on_device::list(&deployment, &transport).await?)
}

/// Cancels one of the person's requests.
#[tauri::command]
pub async fn join_requests_cancel(
    device: State<'_, DeviceAccounts>,
    id: Uuid,
) -> Result<(), CommandError> {
    let (deployment, transport) = device.active_with_transport().await?;
    Ok(on_device::cancel(&deployment, &transport, id).await?)
}

/// The community's requests waiting, for an admin.
#[tauri::command]
pub async fn join_requests_list_of_community(
    device: State<'_, DeviceAccounts>,
    community_id: Uuid,
) -> Result<Vec<JoinRequestWithUser>, CommandError> {
    let (deployment, transport) = device.active_with_transport().await?;
    Ok(on_device::list_of_community(&deployment, &transport, community_id).await?)
}

/// Approves a request, then syncs the new member.
#[tauri::command]
pub async fn join_requests_approve(
    app: AppHandle,
    device: State<'_, DeviceAccounts>,
    id: Uuid,
) -> Result<Membership, CommandError> {
    let (deployment, transport) = device.active_with_transport().await?;
    let membership = on_device::approve(&deployment, &transport, id).await?;
    sync::spawn(app);
    Ok(membership)
}

/// Declines a request.
#[tauri::command]
pub async fn join_requests_decline(
    device: State<'_, DeviceAccounts>,
    id: Uuid,
) -> Result<(), CommandError> {
    let (deployment, transport) = device.active_with_transport().await?;
    Ok(on_device::decline(&deployment, &transport, id).await?)
}
