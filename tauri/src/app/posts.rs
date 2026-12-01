//! The posts commands: `app_core::app::posts` as the pages call it with `invoke`,
//! for the user signed in on this device. A command is named resource
//! first, `posts_list`, like the page's `postsList`, since the commands
//! are one namespace across resources, and that is its name on the wire.
//! A command's error is a `CommandError`, its message the one the page
//! shows, see `command_error`. A write starts a
//! sync in the background once it is on the device, see `sync`. A list
//! or a get answers which posts the user may act on beside them, see
//! `app_core::permissions`.

use tauri::{AppHandle, State};
use uuid::Uuid;

use app_core::app::posts::{self, PostError, PostWithOwnerAndCommunities};
use app_core::app::posts_communities;
use app_core::data::app_posts::Post;
use app_core::permissions::{self, Listed, Shown};

use crate::command_error::CommandError;
use crate::device_accounts::DeviceAccounts;
use crate::sync;
use crate::user_auth::signed_in;

#[tauri::command]
pub async fn posts_list(
    device: State<'_, DeviceAccounts>,
    community_id: Uuid,
) -> Result<Listed<PostWithOwnerAndCommunities>, CommandError> {
    let (deployment, user) = signed_in(&device).await?;
    let rows = posts::list(&deployment, &user, community_id).await?;
    let access = permissions::of_user(&deployment, &user)
        .await
        .map_err(PostError::from)?;
    let permitted_ids = posts::permitted_ids(&access, &user, &rows);
    Ok(Listed {
        rows,
        permitted_ids,
    })
}

#[tauri::command]
pub async fn posts_get(
    device: State<'_, DeviceAccounts>,
    id: Uuid,
) -> Result<Shown<PostWithOwnerAndCommunities>, CommandError> {
    let (deployment, user) = signed_in(&device).await?;
    let row = posts::get(&deployment, &user, id).await?;
    let access = permissions::of_user(&deployment, &user)
        .await
        .map_err(PostError::from)?;
    let mut permitted_ids = posts::permitted_ids(&access, &user, std::slice::from_ref(&row));
    permitted_ids.extend(posts_communities::permitted_ids(&access, &user, &row));
    Ok(Shown { row, permitted_ids })
}

#[tauri::command]
pub async fn posts_create(
    app: AppHandle,
    device: State<'_, DeviceAccounts>,
    body: String,
    community_ids: Vec<Uuid>,
) -> Result<Post, CommandError> {
    let (deployment, user) = signed_in(&device).await?;
    let post = posts::create(&deployment, &user, &body, &community_ids).await?;
    sync::spawn(app);
    Ok(post)
}

#[tauri::command]
pub async fn posts_update(
    app: AppHandle,
    device: State<'_, DeviceAccounts>,
    id: Uuid,
    body: String,
    community_ids: Vec<Uuid>,
) -> Result<Post, CommandError> {
    let (deployment, user) = signed_in(&device).await?;
    let post = posts::update(&deployment, &user, id, &body, &community_ids).await?;
    sync::spawn(app);
    Ok(post)
}

#[tauri::command]
pub async fn posts_delete(
    app: AppHandle,
    device: State<'_, DeviceAccounts>,
    id: Uuid,
) -> Result<(), CommandError> {
    let (deployment, user) = signed_in(&device).await?;
    posts::delete(&deployment, &user, id).await?;
    sync::spawn(app);
    Ok(())
}
