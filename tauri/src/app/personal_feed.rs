//! The personal feed: `app_core::app::personal_feed` as the pages call
//! it, for the user signed in on this device, read as a community's feed
//! is.

use tauri::State;

use app_core::app::feeds::{FeedFilter, FeedPage, FeedUnseen};
use app_core::app::personal_feed;

use crate::command_error::CommandError;
use crate::device_accounts::DeviceAccounts;
use crate::user_auth::signed_in;

#[tauri::command]
pub async fn personal_feed_get(
    device: State<'_, DeviceAccounts>,
    filter: FeedFilter,
) -> Result<FeedPage, CommandError> {
    let (deployment, user) = signed_in(&device).await?;
    Ok(personal_feed::get(&deployment, &user, &filter).await?)
}

#[tauri::command]
pub async fn personal_feed_unseen_count(
    device: State<'_, DeviceAccounts>,
) -> Result<FeedUnseen, CommandError> {
    let (deployment, user) = signed_in(&device).await?;
    Ok(personal_feed::unseen_count(&deployment, &user).await?)
}
