//! `GET /api/feature-flags/current`: the keys of the feature flags on for
//! the request's user in the community they work in, from this server's
//! settings, see `app_core::feature_flags`.

use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use axum_extra::extract::CookieJar;
use uuid::Uuid;

use app_core::app::current_community;
use app_core::deployment::Deployment;
use app_core::feature_flags;
use app_core::servers::settings::SettingsDocument;

use crate::api_error::ApiError;
use crate::app::current_community::CURRENT_COMMUNITY_COOKIE;
use crate::user_auth::CurrentUser;

pub async fn list_current(
    State(deployment): State<Deployment>,
    State(document): State<Arc<SettingsDocument>>,
    CurrentUser(user): CurrentUser,
    jar: CookieJar,
) -> Result<Json<Vec<String>>, ApiError> {
    let chosen_id = jar
        .get(CURRENT_COMMUNITY_COOKIE)
        .and_then(|cookie| Uuid::parse_str(cookie.value()).ok());
    let community = current_community::get(&deployment, &user, chosen_id).await?;
    Ok(Json(feature_flags::list_enabled(
        &document.settings.feature_flags,
        user.id,
        community.map(|community| community.id),
    )))
}
