//! The app's phone token, `PUT /api/accounts/current/push-token`, for the
//! server to push notifications to, see `app_core::accounts::push_tokens`.
//! By the app's bearer token alone: a browser has no phone to push to.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;

use app_core::accounts::push_tokens::{self, PushTokenNew};
use app_core::deployment::Deployment;

use crate::api_error::ApiError;
use crate::user_auth::{CurrentToken, CurrentUserFromBearerToken};

/// `PUT /api/accounts/current/push-token`: keeps the phone's token, 204.
pub async fn update(
    State(deployment): State<Deployment>,
    CurrentUserFromBearerToken(user): CurrentUserFromBearerToken,
    CurrentToken(sign_in_token): CurrentToken,
    Json(new): Json<PushTokenNew>,
) -> Result<StatusCode, ApiError> {
    push_tokens::update(&deployment, &sign_in_token, &user, &new).await?;
    Ok(StatusCode::NO_CONTENT)
}
