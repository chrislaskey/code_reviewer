//! The comments API: `app_core::app::comments` as JSON, for the
//! request's user. A device reads and writes comments here too, see
//! `app_core::sync::online_reads`. A list or a get answers which comments
//! the user may act on beside them, see `app_core::permissions`.

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use serde::Deserialize;
use uuid::Uuid;

use app_core::app::comments::{self, CommentError, CommentWithOwner};
use app_core::data::app_comments::Comment;
use app_core::data::app_users::User;
use app_core::deployment::Deployment;
use app_core::permissions::{self, Access, Listed, Shown};

use crate::api_error::ApiError;
use crate::user_auth::CurrentUser;

/// What a request writes: the fields of a comment the user fills in.
#[derive(Deserialize)]
pub struct CommentFields {
    pub body: String,
}

/// What a new comment's request writes: its body, and the community of
/// the post's it is written in.
#[derive(Deserialize)]
pub struct CommentNewFields {
    pub community_id: Uuid,
    pub body: String,
}

/// What a list asks: the community whose comments it shows.
#[derive(Deserialize)]
pub struct CommentListQuery {
    pub community_id: Uuid,
}

pub async fn list(
    State(deployment): State<Deployment>,
    CurrentUser(user): CurrentUser,
    Path(post_id): Path<Uuid>,
    Query(query): Query<CommentListQuery>,
) -> Result<Json<Listed<CommentWithOwner>>, ApiError> {
    let rows = comments::list(&deployment, &user, post_id, query.community_id).await?;
    let access = access_of(&deployment, &user).await?;
    let permitted_ids = comments::permitted_ids(&access, &user, &rows);
    Ok(Json(Listed {
        rows,
        permitted_ids,
    }))
}

pub async fn get(
    State(deployment): State<Deployment>,
    CurrentUser(user): CurrentUser,
    Path(id): Path<Uuid>,
) -> Result<Json<Shown<CommentWithOwner>>, ApiError> {
    let row = comments::get(&deployment, &user, id).await?;
    let access = access_of(&deployment, &user).await?;
    let permitted_ids = comments::permitted_ids(&access, &user, std::slice::from_ref(&row));
    Ok(Json(Shown { row, permitted_ids }))
}

/// What `comments::permitted_ids` needs: the user's access in each
/// comment's community.
async fn access_of(deployment: &Deployment, user: &User) -> Result<Access, ApiError> {
    Ok(permissions::of_user(deployment, user)
        .await
        .map_err(CommentError::from)?)
}

pub async fn create(
    State(deployment): State<Deployment>,
    CurrentUser(user): CurrentUser,
    Path(post_id): Path<Uuid>,
    Json(fields): Json<CommentNewFields>,
) -> Result<(StatusCode, Json<Comment>), ApiError> {
    let comment = comments::create(
        &deployment,
        &user,
        post_id,
        fields.community_id,
        &fields.body,
    )
    .await?;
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
