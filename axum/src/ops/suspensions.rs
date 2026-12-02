//! The ops API of suspensions: `app_core::accounts::suspensions` as
//! JSON, for staff, see `docs/design/suspensions.md`.

use axum::Json;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use serde::Deserialize;

use app_core::accounts::suspensions::{self, SuspensionEnd, SuspensionNew};
use app_core::data::accounts_suspensions::Suspension;
use app_core::deployment::Deployment;
use app_core::updates::Updates;

use crate::api_error::ApiError;
use crate::user_auth::CurrentUser;

#[derive(Deserialize)]
pub struct SuspensionsFilter {
    pub email: Option<String>,
}

/// The email of a live suspension.
#[derive(Deserialize)]
pub struct SuspensionEmail {
    pub email: String,
}

/// `GET /api/ops/suspensions?email=`: the suspensions, newest first, of
/// the email or of everyone.
pub async fn list(
    State(deployment): State<Deployment>,
    CurrentUser(user): CurrentUser,
    Query(filter): Query<SuspensionsFilter>,
) -> Result<Json<Vec<Suspension>>, ApiError> {
    let email = filter
        .email
        .as_deref()
        .filter(|email| !email.trim().is_empty());
    Ok(Json(
        suspensions::list(&deployment, Some(&user), email).await?,
    ))
}

/// `POST /api/ops/suspensions`: suspends the account with the email.
pub async fn create(
    State(deployment): State<Deployment>,
    State(updates): State<Updates>,
    CurrentUser(user): CurrentUser,
    Json(new): Json<SuspensionNew>,
) -> Result<(StatusCode, Json<Suspension>), ApiError> {
    let suspension = suspensions::create(&deployment, Some(&user), &new).await?;
    updates.close_of_user(suspension.user_id);
    Ok((StatusCode::CREATED, Json(suspension)))
}

/// `POST /api/ops/suspensions/end`: ends the live suspension of the
/// account with the email.
pub async fn end(
    State(deployment): State<Deployment>,
    CurrentUser(user): CurrentUser,
    Json(end): Json<SuspensionEnd>,
) -> Result<Json<Suspension>, ApiError> {
    Ok(Json(
        suspensions::end(&deployment, Some(&user), &end).await?,
    ))
}

/// `POST /api/ops/suspensions/delete-account-and-block-email`: deletes
/// the suspended account with the email and blocks the email, which the
/// suspension's end unblocks.
pub async fn delete_account_and_block_email(
    State(deployment): State<Deployment>,
    State(updates): State<Updates>,
    CurrentUser(user): CurrentUser,
    Json(suspension): Json<SuspensionEmail>,
) -> Result<Json<Suspension>, ApiError> {
    let suspension =
        suspensions::delete_account_and_block_email(&deployment, Some(&user), &suspension.email)
            .await?;
    updates.close_of_user(suspension.user_id);
    Ok(Json(suspension))
}
