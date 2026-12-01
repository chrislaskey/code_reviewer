//! Turning the email digest off from the link in it, with no sign-in,
//! `POST /api/accounts/unsubscribes?token=...`, see
//! `app_core::accounts::unsubscribes`. The page the link opens posts
//! here, and so does a mail client's one-click unsubscribe (RFC 8058),
//! whose body is ignored. Rate limited with the other accounts routes,
//! see `rate_limits`.

use axum::extract::{Query, State};
use axum::http::StatusCode;
use serde::Deserialize;

use app_core::accounts::unsubscribes;
use app_core::deployment::Deployment;

use crate::api_error::ApiError;

/// The token in the digest's link.
#[derive(Deserialize)]
pub struct UnsubscribeQuery {
    pub token: String,
}

/// `POST /api/accounts/unsubscribes`: turns the digest off, 204.
pub async fn create(
    State(deployment): State<Deployment>,
    Query(query): Query<UnsubscribeQuery>,
) -> Result<StatusCode, ApiError> {
    unsubscribes::create(&deployment, &query.token).await?;
    Ok(StatusCode::NO_CONTENT)
}
