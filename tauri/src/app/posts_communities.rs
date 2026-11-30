//! A post in a community: `app_core::app::posts_communities` as the pages
//! call it, for the user signed in on this device. Taking another's post
//! out of a community is an admin's, decided by the server, so online.

use tauri::{AppHandle, State};
use uuid::Uuid;

use app_core::app::posts_communities;

use crate::command_error::CommandError;
use crate::device_accounts::DeviceAccounts;
use crate::sync;
use crate::user_auth::signed_in;

#[tauri::command]
pub async fn posts_communities_delete(
    app: AppHandle,
    device: State<'_, DeviceAccounts>,
    post_id: Uuid,
    community_id: Uuid,
) -> Result<(), CommandError> {
    let (deployment, user) = signed_in(&device).await?;
    posts_communities::remove(&deployment, &user, post_id, community_id).await?;
    sync::spawn(app);
    Ok(())
}
