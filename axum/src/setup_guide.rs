//! `GET /api/setup-guide`: the guide at a moment, see
//! `app_core::setup_guide`, for whoever the browser is signed in as, or
//! nobody. The web stores no progress: the page sends the steps the
//! person marked done or skipped since it opened, `done` and `skipped`,
//! each a comma-separated list of keys. The web has no native answers.

use axum::Json;
use axum::extract::{Query, State};
use axum_extra::extract::CookieJar;
use serde::Deserialize;
use uuid::Uuid;

use app_core::app::current_community;
use app_core::app::users::Kind;
use app_core::deployment::{Deployment, now};
use app_core::setup_guide::{
    self, Context, CurrentUser, DeviceFacts, Moment, Platform, Progress, SetupGuide, StoredStatus,
    StoredStep,
};

use crate::api_error::ApiError;
use crate::app::current_community::CURRENT_COMMUNITY_COOKIE;
use crate::user_auth::signed_in_user_of;

#[derive(Deserialize)]
pub struct SetupGuideQuery {
    pub moment: Moment,
    #[serde(default)]
    pub done: String,
    #[serde(default)]
    pub skipped: String,
}

pub async fn get(
    State(deployment): State<Deployment>,
    jar: CookieJar,
    Query(query): Query<SetupGuideQuery>,
) -> Result<Json<SetupGuide>, ApiError> {
    let user = signed_in_user_of(&deployment, &jar).await?;
    let (user, community_id) = match user {
        Some(user) => {
            let chosen_id = jar
                .get(CURRENT_COMMUNITY_COOKIE)
                .and_then(|cookie| Uuid::parse_str(cookie.value()).ok());
            let community = current_community::get(&deployment, &user, chosen_id).await?;
            let account = app_core::accounts::users::get(&deployment, user.id).await?;
            let kind = match account.trial_expires_at {
                Some(_) => Kind::Trial,
                None => Kind::Full,
            };
            (
                Some(CurrentUser { user, kind }),
                community.map(|community| community.id),
            )
        }
        None => (None, None),
    };
    let context = Context {
        moment: query.moment,
        platform: Platform::Web,
        deployment: Some(deployment),
        user,
        community_id,
        progress: progress_of(&query),
        device: DeviceFacts::default(),
    };
    Ok(Json(setup_guide::get(&context).await?))
}

/// The page's progress, in both scopes, since the web has no device.
fn progress_of(query: &SetupGuideQuery) -> Progress {
    let mut progress = Progress::default();
    let updated_at = now();
    let marked = [
        (&query.done, StoredStatus::Done),
        (&query.skipped, StoredStatus::Skipped),
    ];
    for (keys, status) in marked {
        for key in keys.split(',').filter(|key| !key.is_empty()) {
            let stored = StoredStep { status, updated_at };
            progress.device.insert(key.to_string(), stored);
            progress.account.insert(key.to_string(), stored);
        }
    }
    progress
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setup_guide_progress_of_the_page() {
        let query = SetupGuideQuery {
            moment: Moment::SignedIn,
            done: "welcome".to_string(),
            skipped: "theme,,notifications".to_string(),
        };
        let progress = progress_of(&query);
        assert_eq!(progress.device, progress.account);
        let statuses: Vec<_> = progress
            .device
            .iter()
            .map(|(key, stored)| (key.as_str(), stored.status))
            .collect();
        assert_eq!(
            statuses,
            [
                ("notifications", StoredStatus::Skipped),
                ("theme", StoredStatus::Skipped),
                ("welcome", StoredStatus::Done),
            ]
        );
    }
}
