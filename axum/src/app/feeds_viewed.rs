//! How far the request's user has seen a feed: `app_core::app::feeds_viewed`
//! as JSON, written as a page shows the feed. Each feed's marker is at
//! its feed's path.

use axum::Json;
use axum::extract::{Path, State};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use uuid::Uuid;

use app_core::app::feeds_viewed;
use app_core::data::app_feeds_viewed::{Feed, FeedViewed};
use app_core::deployment::Deployment;

use crate::api_error::ApiError;
use crate::user_auth::CurrentUser;

/// What a request writes: the time of the newest item shown.
#[derive(Deserialize)]
pub struct FeedViewedFields {
    pub viewed_until: DateTime<Utc>,
}

/// `PUT /api/communities/:community_id/feed/viewed`.
pub async fn community_update(
    State(deployment): State<Deployment>,
    CurrentUser(user): CurrentUser,
    Path(community_id): Path<Uuid>,
    Json(fields): Json<FeedViewedFields>,
) -> Result<Json<FeedViewed>, ApiError> {
    Ok(Json(
        feeds_viewed::update(
            &deployment,
            &user,
            Feed::Community,
            Some(community_id),
            fields.viewed_until,
        )
        .await?,
    ))
}

/// `PUT /api/users/current/feed/viewed`.
pub async fn personal_update(
    State(deployment): State<Deployment>,
    CurrentUser(user): CurrentUser,
    Json(fields): Json<FeedViewedFields>,
) -> Result<Json<FeedViewed>, ApiError> {
    Ok(Json(
        feeds_viewed::update(
            &deployment,
            &user,
            Feed::Personal,
            None,
            fields.viewed_until,
        )
        .await?,
    ))
}
