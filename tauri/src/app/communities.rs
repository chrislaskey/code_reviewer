//! The communities commands: `app_core::app::communities` as the pages call
//! it, for the user signed in on this device. A write starts a sync; a
//! rename or a delete is online, so syncs first what waits. A form's
//! error is `{error, errors}`, as the web's 422 body is. A list or a get
//! answers which communities the user may act on beside them, see
//! `app_core::permissions`.

use tauri::{AppHandle, State};
use uuid::Uuid;

use app_core::app::communities::{
    self, CommunityAndMembership, CommunityFilter, CommunityNew, CommunityUpdate,
};
use app_core::data::app_communities::Community;
use app_core::permissions::{ListedFound, Shown};

use crate::command_error::CommandError;
use crate::device_accounts::DeviceAccounts;
use crate::sync;
use crate::user_auth::signed_in;

#[tauri::command]
pub async fn communities_list(
    device: State<'_, DeviceAccounts>,
    filter: CommunityFilter,
) -> Result<ListedFound<CommunityAndMembership>, CommandError> {
    let (deployment, user) = signed_in(&device).await?;
    let found = communities::list(&deployment, &user, &filter).await?;
    let permitted_ids = communities::permitted_ids(&found.rows);
    Ok(ListedFound {
        total: found.total,
        rows: found.rows,
        permitted_ids,
    })
}

#[tauri::command]
pub async fn communities_get(
    device: State<'_, DeviceAccounts>,
    id: Uuid,
) -> Result<Shown<CommunityAndMembership>, CommandError> {
    let (deployment, user) = signed_in(&device).await?;
    let row = communities::get(&deployment, &user, id).await?;
    let permitted_ids = communities::permitted_ids(std::slice::from_ref(&row));
    Ok(Shown { row, permitted_ids })
}

#[tauri::command]
pub async fn communities_create(
    app: AppHandle,
    device: State<'_, DeviceAccounts>,
    new: CommunityNew,
) -> Result<Community, CommandError> {
    let (deployment, user) = signed_in(&device).await?;
    let community = communities::create(&deployment, &user, &new).await?;
    sync::spawn(app);
    Ok(community)
}

#[tauri::command]
pub async fn communities_update(
    app: AppHandle,
    device: State<'_, DeviceAccounts>,
    id: Uuid,
    fields: CommunityUpdate,
) -> Result<Community, CommandError> {
    let (deployment, user) = signed_in(&device).await?;
    sync::run_when_pending(&app, &deployment).await;
    let community = communities::update(&deployment, &user, id, &fields).await?;
    sync::spawn(app);
    Ok(community)
}

#[tauri::command]
pub async fn communities_settings_update(
    app: AppHandle,
    device: State<'_, DeviceAccounts>,
    id: Uuid,
    settings: serde_json::Value,
) -> Result<Community, CommandError> {
    let (deployment, user) = signed_in(&device).await?;
    sync::run_when_pending(&app, &deployment).await;
    let community = communities::update_settings(&deployment, &user, id, &settings).await?;
    sync::spawn(app);
    Ok(community)
}

#[tauri::command]
pub async fn communities_delete(
    app: AppHandle,
    device: State<'_, DeviceAccounts>,
    id: Uuid,
) -> Result<(), CommandError> {
    let (deployment, user) = signed_in(&device).await?;
    sync::run_when_pending(&app, &deployment).await;
    communities::delete(&deployment, &user, id).await?;
    sync::spawn(app);
    Ok(())
}
