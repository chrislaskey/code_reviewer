//! The comments commands: `app_core::app::comments` as the pages call it
//! with `invoke`, for the user signed in on this device. Comments are
//! online: each command asks the server at once, and nothing is queued,
//! see `docs/design/sync-modes.md`.

use tauri::{AppHandle, State};
use uuid::Uuid;

use app_core::app::comments::{self, CommentWithOwner};
use app_core::data::app_comments::Comment;

use crate::command_error::CommandError;
use crate::device_accounts::DeviceAccounts;
use crate::sync;
use crate::user_auth::signed_in;

#[tauri::command]
pub async fn comments_list(
    device: State<'_, DeviceAccounts>,
    post_id: Uuid,
) -> Result<Vec<CommentWithOwner>, CommandError> {
    let (deployment, user) = signed_in(&device).await?;
    Ok(comments::list(&deployment, &user, post_id).await?)
}

/// Syncs first what waits, so the server has the post, made offline
/// perhaps, the comment is on.
#[tauri::command]
pub async fn comments_create(
    app: AppHandle,
    device: State<'_, DeviceAccounts>,
    post_id: Uuid,
    body: String,
) -> Result<Comment, CommandError> {
    let (deployment, user) = signed_in(&device).await?;
    sync::run_when_pending(&app, &deployment).await;
    Ok(comments::create(&deployment, &user, post_id, &body).await?)
}

#[tauri::command]
pub async fn comments_update(
    device: State<'_, DeviceAccounts>,
    id: Uuid,
    body: String,
) -> Result<Comment, CommandError> {
    let (deployment, user) = signed_in(&device).await?;
    Ok(comments::update(&deployment, &user, id, &body).await?)
}

#[tauri::command]
pub async fn comments_delete(
    device: State<'_, DeviceAccounts>,
    id: Uuid,
) -> Result<(), CommandError> {
    let (deployment, user) = signed_in(&device).await?;
    Ok(comments::delete(&deployment, &user, id).await?)
}
