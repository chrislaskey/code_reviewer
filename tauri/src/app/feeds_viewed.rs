//! How far the user signed in on this device has seen a feed:
//! `app_core::app::feeds_viewed` as the pages call it. A marker is the
//! person's own, so it moves offline, and the next sync carries it.

use chrono::{DateTime, Utc};
use tauri::{AppHandle, State};
use uuid::Uuid;

use app_core::app::feeds_viewed;
use app_core::data::app_feeds_viewed::{Feed, FeedViewed};

use crate::command_error::CommandError;
use crate::device_accounts::DeviceAccounts;
use crate::sync;
use crate::user_auth::signed_in;

#[tauri::command]
pub async fn feeds_viewed_update(
    app: AppHandle,
    device: State<'_, DeviceAccounts>,
    feed: Feed,
    community_id: Option<Uuid>,
    viewed_until: DateTime<Utc>,
) -> Result<FeedViewed, CommandError> {
    let (deployment, user) = signed_in(&device).await?;
    let viewed = feeds_viewed::update(&deployment, &user, feed, community_id, viewed_until).await?;
    sync::spawn(app);
    Ok(viewed)
}
