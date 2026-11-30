//! The communities API: `app_core::app::communities` as JSON, for the
//! request's user. A list or a get answers which communities the user
//! may act on beside them, see `app_core::permissions`.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use serde::Deserialize;
use uuid::Uuid;

use app_core::app::communities::{self, CommunityAndMembership, CommunityNew};
use app_core::data::app_communities::Community;
use app_core::deployment::Deployment;
use app_core::permissions::{Listed, Shown};

use crate::api_error::ApiError;
use crate::user_auth::CurrentUser;

/// What a request writes: the fields of a community the user fills in.
#[derive(Deserialize)]
pub struct CommunityFields {
    pub name: String,
}

pub async fn list(
    State(deployment): State<Deployment>,
    CurrentUser(user): CurrentUser,
) -> Result<Json<Listed<CommunityAndMembership>>, ApiError> {
    let rows = communities::list(&deployment, &user).await?;
    let permitted_ids = communities::permitted_ids(&rows);
    Ok(Json(Listed {
        rows,
        permitted_ids,
    }))
}

pub async fn get(
    State(deployment): State<Deployment>,
    CurrentUser(user): CurrentUser,
    Path(id): Path<Uuid>,
) -> Result<Json<Shown<CommunityAndMembership>>, ApiError> {
    let row = communities::get(&deployment, &user, id).await?;
    let permitted_ids = communities::permitted_ids(std::slice::from_ref(&row));
    Ok(Json(Shown { row, permitted_ids }))
}

pub async fn create(
    State(deployment): State<Deployment>,
    CurrentUser(user): CurrentUser,
    Json(new): Json<CommunityNew>,
) -> Result<(StatusCode, Json<Community>), ApiError> {
    let community = communities::create(&deployment, &user, &new).await?;
    Ok((StatusCode::CREATED, Json(community)))
}

pub async fn update(
    State(deployment): State<Deployment>,
    CurrentUser(user): CurrentUser,
    Path(id): Path<Uuid>,
    Json(fields): Json<CommunityFields>,
) -> Result<Json<Community>, ApiError> {
    Ok(Json(
        communities::update(&deployment, &user, id, &fields.name).await?,
    ))
}

/// `PUT /api/communities/{id}/settings`: the community's settings, whole.
pub async fn settings_update(
    State(deployment): State<Deployment>,
    CurrentUser(user): CurrentUser,
    Path(id): Path<Uuid>,
    Json(settings): Json<serde_json::Value>,
) -> Result<Json<Community>, ApiError> {
    Ok(Json(
        communities::update_settings(&deployment, &user, id, &settings).await?,
    ))
}

pub async fn delete(
    State(deployment): State<Deployment>,
    CurrentUser(user): CurrentUser,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, ApiError> {
    communities::delete(&deployment, &user, id).await?;
    Ok(StatusCode::NO_CONTENT)
}
