//! A community's feed: `app_core::app::communities_feed` as the pages
//! call it, for the user signed in on this device. Its kinds this device
//! holds are read here, offline too; the online ones, comments, are asked
//! of the server when there is a connection.

use tauri::State;
use uuid::Uuid;

use app_core::app::communities_feed;
use app_core::app::feeds::{FeedFilter, FeedPage, FeedUnseen};

use crate::command_error::CommandError;
use crate::device_accounts::DeviceAccounts;
use crate::user_auth::signed_in;

#[tauri::command]
pub async fn communities_feed_get(
    device: State<'_, DeviceAccounts>,
    community_id: Uuid,
    filter: FeedFilter,
) -> Result<FeedPage, CommandError> {
    let (deployment, user) = signed_in(&device).await?;
    Ok(communities_feed::get(&deployment, &user, community_id, &filter).await?)
}

#[tauri::command]
pub async fn communities_feed_unseen_count(
    device: State<'_, DeviceAccounts>,
    community_id: Uuid,
) -> Result<FeedUnseen, CommandError> {
    let (deployment, user) = signed_in(&device).await?;
    Ok(communities_feed::unseen_count(&deployment, &user, community_id).await?)
}
