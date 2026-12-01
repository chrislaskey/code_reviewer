//! The personal feed: `app_core::app::personal_feed` as JSON, for the
//! request's user. A device reads the comments of its feed here, see
//! `app_core::sync::online_reads`.

use axum::Json;
use axum::extract::{Query, State};

use app_core::app::feeds::{FeedFilter, FeedPage, FeedUnseen};
use app_core::app::personal_feed;
use app_core::deployment::Deployment;

use crate::api_error::ApiError;
use crate::app::feeds::FeedQuery;
use crate::user_auth::CurrentUser;

pub async fn get(
    State(deployment): State<Deployment>,
    CurrentUser(user): CurrentUser,
    Query(query): Query<FeedQuery>,
) -> Result<Json<FeedPage>, ApiError> {
    let filter = FeedFilter::try_from(query).map_err(ApiError::from_field_errors)?;
    Ok(Json(personal_feed::get(&deployment, &user, &filter).await?))
}

pub async fn unseen_count(
    State(deployment): State<Deployment>,
    CurrentUser(user): CurrentUser,
) -> Result<Json<FeedUnseen>, ApiError> {
    Ok(Json(personal_feed::unseen_count(&deployment, &user).await?))
}
