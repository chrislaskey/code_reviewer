//! Deleting the signed-in person's account, see
//! `app_core::accounts::deletions` and `docs/design/accounts-delete.md`:
//! what it would do to the user's communities, a code mailed, then the
//! delete with it, which clears the cookie. A
//! trial deletes with no code. Rate limited with the other accounts
//! routes, see `rate_limits`.

pub mod code;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum_extra::extract::CookieJar;
use axum_extra::extract::cookie::Cookie;
use serde::Deserialize;

use app_core::accounts::deletions;
use app_core::deployment::Deployment;
use app_core::services::mailer::Mailer;
use app_core::updates::Updates;

use crate::api_error::ApiError;
use crate::request_locale::RequestLocale;
use crate::user_auth::{CurrentUser, TOKEN_COOKIE};

#[derive(Deserialize)]
pub struct DeletionNew {
    /// The code mailed by `code::create`; none for a trial.
    pub code: Option<String>,
}

/// `GET /api/accounts/deletions/preview`: what deleting the account
/// would do to the user's communities.
pub async fn preview(
    State(deployment): State<Deployment>,
    CurrentUser(user): CurrentUser,
) -> Result<Json<deletions::DeletionPreview>, ApiError> {
    Ok(Json(deletions::preview(&deployment, &user).await?))
}

/// `POST /api/accounts/deletions`: deletes the account, 204, and clears
/// the cookie.
pub async fn create(
    State(deployment): State<Deployment>,
    State(mailer): State<Mailer>,
    State(updates): State<Updates>,
    CurrentUser(user): CurrentUser,
    jar: CookieJar,
    RequestLocale(requested): RequestLocale,
    Json(deletion): Json<DeletionNew>,
) -> Result<(StatusCode, CookieJar), ApiError> {
    deletions::create(
        &deployment,
        &mailer,
        &user,
        deletion.code.as_deref(),
        requested,
    )
    .await?;
    updates.close_of_user(user.id);
    let jar = jar.remove(Cookie::build(TOKEN_COOKIE).path("/"));
    Ok((StatusCode::NO_CONTENT, jar))
}
