//! A post's reactions: `app_core::app::posts_reactions` as the pages call
//! it, for the user signed in on this device. A person's own reactions
//! are given and taken back offline; taking back another's is an
//! admin's, decided by the server, so online. A list answers which
//! reactions the user may take back, worked out from the device's own
//! memberships, see `app_core::permissions`.

use tauri::{AppHandle, State};
use uuid::Uuid;

use app_core::app::posts_reactions::{self, PostReactionError, PostReactionsListed};
use app_core::app::reactions::ReactionNew;
use app_core::data::app_posts_reactions::PostReaction;
use app_core::permissions;

use crate::command_error::CommandError;
use crate::device_accounts::DeviceAccounts;
use crate::sync;
use crate::user_auth::signed_in;

#[tauri::command]
pub async fn posts_reactions_list(
    device: State<'_, DeviceAccounts>,
    post_id: Uuid,
    community_id: Uuid,
) -> Result<PostReactionsListed, CommandError> {
    let (deployment, user) = signed_in(&device).await?;
    let reactions = posts_reactions::list(&deployment, &user, post_id, community_id).await?;
    let access = permissions::of_user(&deployment, &user)
        .await
        .map_err(PostReactionError::from)?;
    Ok(PostReactionsListed::new(&access, &user, reactions))
}

#[tauri::command]
pub async fn posts_reactions_create(
    app: AppHandle,
    device: State<'_, DeviceAccounts>,
    post_id: Uuid,
    community_id: Uuid,
    reaction: ReactionNew,
) -> Result<PostReaction, CommandError> {
    let (deployment, user) = signed_in(&device).await?;
    let created =
        posts_reactions::create(&deployment, &user, post_id, community_id, &reaction).await?;
    sync::spawn(app);
    Ok(created)
}

#[tauri::command]
pub async fn posts_reactions_delete(
    app: AppHandle,
    device: State<'_, DeviceAccounts>,
    id: Uuid,
) -> Result<(), CommandError> {
    let (deployment, user) = signed_in(&device).await?;
    posts_reactions::delete(&deployment, &user, id).await?;
    sync::spawn(app);
    Ok(())
}
