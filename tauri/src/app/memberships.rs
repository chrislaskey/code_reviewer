//! The memberships commands: joining and leaving a community, and an
//! admin giving a membership another role, for the user signed in on
//! this device. Joining and leaving start a sync, which backfills a
//! community just joined and prunes one just left.

use tauri::{AppHandle, State};
use uuid::Uuid;

use app_core::app::memberships::{self, MembershipWithUser};
use app_core::data::app_users_communities::Membership;
use app_core::permissions::Listed;

use crate::command_error::CommandError;
use crate::device_accounts::DeviceAccounts;
use crate::sync;
use crate::user_auth::signed_in;

/// The community's members, and whose role the user may change.
#[tauri::command]
pub async fn memberships_list(
    device: State<'_, DeviceAccounts>,
    community_id: Uuid,
) -> Result<Listed<MembershipWithUser>, CommandError> {
    let (deployment, user) = signed_in(&device).await?;
    let rows = memberships::list_of_community(&deployment, &user, community_id).await?;
    let permitted_ids = memberships::permitted_ids(&user, &rows);
    Ok(Listed {
        rows,
        permitted_ids,
    })
}

#[tauri::command]
pub async fn memberships_create(
    app: AppHandle,
    device: State<'_, DeviceAccounts>,
    community_id: Uuid,
) -> Result<Membership, CommandError> {
    let (deployment, user) = signed_in(&device).await?;
    let membership = memberships::create(&deployment, &user, community_id).await?;
    sync::spawn(app);
    Ok(membership)
}

#[tauri::command]
pub async fn memberships_update(
    device: State<'_, DeviceAccounts>,
    id: Uuid,
    role: String,
) -> Result<Membership, CommandError> {
    let (deployment, user) = signed_in(&device).await?;
    Ok(memberships::update(&deployment, &user, id, &role).await?)
}

#[tauri::command]
pub async fn memberships_delete(
    app: AppHandle,
    device: State<'_, DeviceAccounts>,
    community_id: Uuid,
) -> Result<(), CommandError> {
    let (deployment, user) = signed_in(&device).await?;
    memberships::delete(&deployment, &user, community_id).await?;
    sync::spawn(app);
    Ok(())
}
