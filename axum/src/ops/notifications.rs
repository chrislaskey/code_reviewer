//! The ops API of the notifications log: `app_core::notifications::list`
//! as JSON, for staff, see `docs/design/limits.md`.

use axum::Json;
use axum::extract::{Query, State};
use serde::Deserialize;

use app_core::data::app_notifications::Notification;
use app_core::deployment::Deployment;
use app_core::notifications;

use crate::api_error::ApiError;
use crate::user_auth::CurrentUser;

#[derive(Deserialize)]
pub struct NotificationsFilter {
    pub recipient: Option<String>,
}

/// `GET /api/ops/notifications?recipient=`: the log, newest first, to the
/// address or to everyone.
pub async fn list(
    State(deployment): State<Deployment>,
    CurrentUser(user): CurrentUser,
    Query(filter): Query<NotificationsFilter>,
) -> Result<Json<Vec<Notification>>, ApiError> {
    let recipient = filter
        .recipient
        .as_deref()
        .filter(|recipient| !recipient.trim().is_empty());
    Ok(Json(
        notifications::list(&deployment, &user, recipient).await?,
    ))
}
