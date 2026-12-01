//! A community's feed: `app_core::app::communities_feed` as JSON, for the
//! request's user. A device reads the comments of its feed here, see
//! `app_core::sync::online_reads`.

use axum::Json;
use axum::extract::{Path, Query, State};
use uuid::Uuid;

use app_core::app::communities_feed;
use app_core::app::feeds::{FeedFilter, FeedPage, FeedUnseen};
use app_core::deployment::Deployment;

use crate::api_error::ApiError;
use crate::app::feeds::FeedQuery;
use crate::user_auth::CurrentUser;

pub async fn get(
    State(deployment): State<Deployment>,
    CurrentUser(user): CurrentUser,
    Path(community_id): Path<Uuid>,
    Query(query): Query<FeedQuery>,
) -> Result<Json<FeedPage>, ApiError> {
    let filter = FeedFilter::try_from(query).map_err(ApiError::from_field_errors)?;
    Ok(Json(
        communities_feed::get(&deployment, &user, community_id, &filter).await?,
    ))
}

pub async fn unseen_count(
    State(deployment): State<Deployment>,
    CurrentUser(user): CurrentUser,
    Path(community_id): Path<Uuid>,
) -> Result<Json<FeedUnseen>, ApiError> {
    Ok(Json(
        communities_feed::unseen_count(&deployment, &user, community_id).await?,
    ))
}
