//! A post in a community: `app_core::app::posts_communities` as JSON, for
//! the request's user. Taking a post out of a community is its owner's, or
//! an admin's of the community for another's post.

use axum::extract::{Path, State};
use axum::http::StatusCode;
use uuid::Uuid;

use app_core::app::posts_communities;
use app_core::deployment::Deployment;

use crate::api_error::ApiError;
use crate::user_auth::CurrentUser;

pub async fn delete(
    State(deployment): State<Deployment>,
    CurrentUser(user): CurrentUser,
    Path((post_id, community_id)): Path<(Uuid, Uuid)>,
) -> Result<StatusCode, ApiError> {
    posts_communities::remove(&deployment, &user, post_id, community_id).await?;
    Ok(StatusCode::NO_CONTENT)
}
