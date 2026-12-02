//! The invites API: `app_core::app::invites` as JSON, for the request's
//! user. An admin invites an email to their community; the person it
//! went to lists, accepts or declines theirs, and anyone signed in
//! follows a link's code.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use uuid::Uuid;

use app_core::app::invites::{self, InviteNew, InviteShown};
use app_core::data::app_invites::Invite;
use app_core::data::app_users_communities::Membership;
use app_core::deployment::Deployment;
use app_core::services::mailer::Mailer;

use crate::api_error::ApiError;
use crate::config::ServerUrl;
use crate::request_locale::RequestLocale;
use crate::user_auth::CurrentUser;

/// `POST /api/communities/{community_id}/invites`: invites the email,
/// and mails it the link.
pub async fn create(
    State(deployment): State<Deployment>,
    State(mailer): State<Mailer>,
    State(server_url): State<ServerUrl>,
    CurrentUser(user): CurrentUser,
    RequestLocale(requested): RequestLocale,
    Path(community_id): Path<Uuid>,
    Json(new): Json<InviteNew>,
) -> Result<(StatusCode, Json<Invite>), ApiError> {
    let invite = invites::create(
        &deployment,
        &mailer,
        &server_url.0,
        &user,
        community_id,
        &new,
        requested,
    )
    .await?;
    Ok((StatusCode::CREATED, Json(invite)))
}

/// `GET /api/invites`: the invites to the user's email.
pub async fn list(
    State(deployment): State<Deployment>,
    CurrentUser(user): CurrentUser,
) -> Result<Json<Vec<InviteShown>>, ApiError> {
    Ok(Json(invites::list(&deployment, &user).await?))
}

/// `POST /api/invites/{id}/accept`: joins the invite's community.
pub async fn accept(
    State(deployment): State<Deployment>,
    CurrentUser(user): CurrentUser,
    Path(id): Path<Uuid>,
) -> Result<Json<Membership>, ApiError> {
    Ok(Json(invites::accept(&deployment, &user, id).await?))
}

/// `DELETE /api/invites/{id}`: declines the invite.
pub async fn decline(
    State(deployment): State<Deployment>,
    CurrentUser(user): CurrentUser,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, ApiError> {
    invites::decline(&deployment, &user, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /api/invites/codes/{code}`: the invite a link's code is for.
pub async fn get_by_code(
    State(deployment): State<Deployment>,
    CurrentUser(user): CurrentUser,
    Path(code): Path<String>,
) -> Result<Json<InviteShown>, ApiError> {
    Ok(Json(invites::get_by_code(&deployment, &user, &code).await?))
}

/// `POST /api/invites/codes/{code}/accept`: joins the community of the
/// invite a link's code is for.
pub async fn accept_by_code(
    State(deployment): State<Deployment>,
    CurrentUser(user): CurrentUser,
    Path(code): Path<String>,
) -> Result<Json<Membership>, ApiError> {
    Ok(Json(
        invites::accept_by_code(&deployment, &user, &code).await?,
    ))
}
