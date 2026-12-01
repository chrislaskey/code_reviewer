//! The posts API: `app_core::app::posts` as JSON, for the request's user.
//! A list or a get answers which posts the user may act on beside them,
//! see `app_core::permissions`.

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use serde::Deserialize;
use uuid::Uuid;

use app_core::app::posts::{self, PostError, PostWithOwnerAndCommunities};
use app_core::app::posts_communities;
use app_core::data::app_posts::Post;
use app_core::deployment::Deployment;
use app_core::permissions::{self, Listed, Shown};

use crate::api_error::ApiError;
use crate::user_auth::CurrentUser;

/// What a request writes: the fields of a post the user fills in, and
/// the communities they put it in.
#[derive(Deserialize)]
pub struct PostFields {
    pub body: String,
    #[serde(default)]
    pub community_ids: Vec<Uuid>,
}

/// What a list asks: the community whose posts it shows.
#[derive(Deserialize)]
pub struct PostListQuery {
    pub community_id: Uuid,
}

pub async fn list(
    State(deployment): State<Deployment>,
    CurrentUser(user): CurrentUser,
    Query(query): Query<PostListQuery>,
) -> Result<Json<Listed<PostWithOwnerAndCommunities>>, ApiError> {
    let rows = posts::list(&deployment, &user, query.community_id).await?;
    let access = permissions::of_user(&deployment, &user)
        .await
        .map_err(PostError::from)?;
    let permitted_ids = posts::permitted_ids(&access, &user, &rows);
    Ok(Json(Listed {
        rows,
        permitted_ids,
    }))
}

pub async fn get(
    State(deployment): State<Deployment>,
    CurrentUser(user): CurrentUser,
    Path(id): Path<Uuid>,
) -> Result<Json<Shown<PostWithOwnerAndCommunities>>, ApiError> {
    let row = posts::get(&deployment, &user, id).await?;
    let access = permissions::of_user(&deployment, &user)
        .await
        .map_err(PostError::from)?;
    let mut permitted_ids = posts::permitted_ids(&access, &user, std::slice::from_ref(&row));
    permitted_ids.extend(posts_communities::permitted_ids(&access, &user, &row));
    Ok(Json(Shown { row, permitted_ids }))
}

pub async fn create(
    State(deployment): State<Deployment>,
    CurrentUser(user): CurrentUser,
    Json(fields): Json<PostFields>,
) -> Result<(StatusCode, Json<Post>), ApiError> {
    let post = posts::create(&deployment, &user, &fields.body, &fields.community_ids).await?;
    Ok((StatusCode::CREATED, Json(post)))
}

pub async fn update(
    State(deployment): State<Deployment>,
    CurrentUser(user): CurrentUser,
    Path(id): Path<Uuid>,
    Json(fields): Json<PostFields>,
) -> Result<Json<Post>, ApiError> {
    Ok(Json(
        posts::update(&deployment, &user, id, &fields.body, &fields.community_ids).await?,
    ))
}

pub async fn delete(
    State(deployment): State<Deployment>,
    CurrentUser(user): CurrentUser,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, ApiError> {
    posts::delete(&deployment, &user, id).await?;
    Ok(StatusCode::NO_CONTENT)
}
