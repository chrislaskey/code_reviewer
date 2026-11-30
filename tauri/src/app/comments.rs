//! The comments commands: `app_core::app::comments` as the pages call it
//! with `invoke`, for the user signed in on this device. Comments are
//! online: each command asks the server at once, and nothing is queued,
//! see `docs/design/sync-modes.md`. A list answers which comments the
//! user may act on beside them, worked out here from the device's own
//! memberships and the post, see `app_core::permissions`.

use tauri::{AppHandle, State};
use uuid::Uuid;

use app_core::app::comments::{self, CommentError, CommentWithOwner};
use app_core::app::posts;
use app_core::data::app_comments::Comment;
use app_core::permissions::{self, Listed};

use crate::command_error::CommandError;
use crate::device_accounts::DeviceAccounts;
use crate::sync;
use crate::user_auth::signed_in;

#[tauri::command]
pub async fn comments_list(
    device: State<'_, DeviceAccounts>,
    post_id: Uuid,
) -> Result<Listed<CommentWithOwner>, CommandError> {
    let (deployment, user) = signed_in(&device).await?;
    let rows = comments::list(&deployment, &user, post_id).await?;
    let access = permissions::of_user(&deployment, &user)
        .await
        .map_err(CommentError::from)?;
    let post = posts::get(&deployment, &user, post_id).await?;
    let permitted_ids = comments::permitted_ids(&access, &user, &post, &rows);
    Ok(Listed {
        rows,
        permitted_ids,
    })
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
