//! The comments API: `app_core::app::comments` as JSON, for the
//! request's user. A device reads and writes comments here too, see
//! `app_core::sync::online_reads`.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use serde::Deserialize;
use uuid::Uuid;

use app_core::app::comments::{self, CommentWithOwner};
use app_core::data::app_comments::Comment;
use app_core::deployment::Deployment;

use crate::api_error::ApiError;
use crate::user_auth::CurrentUser;

/// What a request writes: the fields of a comment the user fills in.
#[derive(Deserialize)]
pub struct CommentFields {
    pub body: String,
}

pub async fn list(
    State(deployment): State<Deployment>,
    CurrentUser(user): CurrentUser,
    Path(post_id): Path<Uuid>,
) -> Result<Json<Vec<CommentWithOwner>>, ApiError> {
    Ok(Json(comments::list(&deployment, &user, post_id).await?))
}

pub async fn get(
    State(deployment): State<Deployment>,
    CurrentUser(user): CurrentUser,
    Path(id): Path<Uuid>,
) -> Result<Json<CommentWithOwner>, ApiError> {
    Ok(Json(comments::get(&deployment, &user, id).await?))
}

pub async fn create(
    State(deployment): State<Deployment>,
    CurrentUser(user): CurrentUser,
    Path(post_id): Path<Uuid>,
    Json(fields): Json<CommentFields>,
) -> Result<(StatusCode, Json<Comment>), ApiError> {
    let comment = comments::create(&deployment, &user, post_id, &fields.body).await?;
    Ok((StatusCode::CREATED, Json(comment)))
}

pub async fn update(
    State(deployment): State<Deployment>,
    CurrentUser(user): CurrentUser,
    Path(id): Path<Uuid>,
    Json(fields): Json<CommentFields>,
) -> Result<Json<Comment>, ApiError> {
    Ok(Json(
        comments::update(&deployment, &user, id, &fields.body).await?,
    ))
}

pub async fn delete(
    State(deployment): State<Deployment>,
    CurrentUser(user): CurrentUser,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, ApiError> {
    comments::delete(&deployment, &user, id).await?;
    Ok(StatusCode::NO_CONTENT)
}
