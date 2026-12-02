//! The join requests API: `app_core::app::join_requests` as JSON, for
//! the request's user. A person asks to join, lists and cancels theirs;
//! an admin lists their community's, and approves or declines each.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use uuid::Uuid;

use app_core::app::join_requests::{self, JoinRequestWithUser};
use app_core::data::app_join_requests::JoinRequest;
use app_core::data::app_users_communities::Membership;
use app_core::deployment::Deployment;

use crate::api_error::ApiError;
use crate::user_auth::CurrentUser;

/// `POST /api/communities/{community_id}/join-requests`: asks to join.
pub async fn create(
    State(deployment): State<Deployment>,
    CurrentUser(user): CurrentUser,
    Path(community_id): Path<Uuid>,
) -> Result<(StatusCode, Json<JoinRequest>), ApiError> {
    let request = join_requests::create(&deployment, &user, community_id).await?;
    Ok((StatusCode::CREATED, Json(request)))
}

/// `GET /api/join-requests`: the user's requests waiting.
pub async fn list(
    State(deployment): State<Deployment>,
    CurrentUser(user): CurrentUser,
) -> Result<Json<Vec<JoinRequest>>, ApiError> {
    Ok(Json(join_requests::list(&deployment, &user).await?))
}

/// `DELETE /api/join-requests/{id}`: cancels the user's request.
pub async fn cancel(
    State(deployment): State<Deployment>,
    CurrentUser(user): CurrentUser,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, ApiError> {
    join_requests::cancel(&deployment, &user, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /api/communities/{community_id}/join-requests`: the community's
/// requests waiting, for an admin.
pub async fn list_of_community(
    State(deployment): State<Deployment>,
    CurrentUser(user): CurrentUser,
    Path(community_id): Path<Uuid>,
) -> Result<Json<Vec<JoinRequestWithUser>>, ApiError> {
    Ok(Json(
        join_requests::list_of_community(&deployment, &user, community_id).await?,
    ))
}

/// `POST /api/join-requests/{id}/approve`: its person joins.
pub async fn approve(
    State(deployment): State<Deployment>,
    CurrentUser(user): CurrentUser,
    Path(id): Path<Uuid>,
) -> Result<Json<Membership>, ApiError> {
    Ok(Json(join_requests::approve(&deployment, &user, id).await?))
}

/// `POST /api/join-requests/{id}/decline`.
pub async fn decline(
    State(deployment): State<Deployment>,
    CurrentUser(user): CurrentUser,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, ApiError> {
    join_requests::decline(&deployment, &user, id).await?;
    Ok(StatusCode::NO_CONTENT)
}
