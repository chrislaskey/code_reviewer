//! The current user's own routes, `GET` and `PUT /api/users/current`:
//! who the request is from, as their own pages show them, and their new
//! name, see `app_core::app::users`.

use axum::extract::State;
use serde::{Deserialize, Serialize};

use app_core::accounts::plans::{self, Plan};
use app_core::accounts::preferences::{self, Preferences};
use app_core::accounts::user_roles;
use app_core::app::users::{self, Kind};
use app_core::data::app_users::User;
use app_core::deployment::Deployment;
use app_core::entitlements::{self, Entitlements};
use app_core::permissions;
use chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::api_error::ApiError;
use crate::user_auth::CurrentUser;

/// The request's user as their own pages show them: with their
/// account's email, which nobody else is sent, the permissions of their
/// user roles, `ops:app:get` for the link to the ops app, whether they are a trial user, with
/// when the trial ends, for the banner, their plan, with the
/// subscription whose payment failed, for that banner, their
/// preferences, the language their pages are shown in, and what they may
/// do because of what they bought.
#[derive(Serialize)]
pub struct CurrentUserShown {
    #[serde(flatten)]
    pub user: User,
    pub email: String,
    pub permissions: Vec<&'static str>,
    pub kind: Kind,
    pub trial_expires_at: Option<DateTime<Utc>>,
    pub plan: Option<Plan>,
    pub payment_failed_subscription_id: Option<Uuid>,
    pub preferences: Preferences,
    pub entitlements: Entitlements,
}

/// `GET /api/users/current`: the user the request is from.
pub async fn get(
    State(deployment): State<Deployment>,
    CurrentUser(user): CurrentUser,
) -> Result<axum::Json<CurrentUserShown>, ApiError> {
    shown(&deployment, user).await.map(axum::Json)
}

#[derive(Deserialize)]
pub struct CurrentUserUpdate {
    pub name: String,
}

/// `PUT /api/users/current`: the user's new name.
pub async fn update(
    State(deployment): State<Deployment>,
    CurrentUser(user): CurrentUser,
    axum::Json(update): axum::Json<CurrentUserUpdate>,
) -> Result<axum::Json<CurrentUserShown>, ApiError> {
    let user = users::update(&deployment, &user, &update.name).await?;
    shown(&deployment, user).await.map(axum::Json)
}

async fn shown(deployment: &Deployment, user: User) -> Result<CurrentUserShown, ApiError> {
    let account = app_core::accounts::users::get(deployment, user.id).await?;
    let roles = user_roles::list(deployment, &user).await?;
    let permissions = permissions::list_for_user(&permissions::of_user_roles(&roles));
    let kind = match account.trial_expires_at {
        Some(_) => Kind::Trial,
        None => Kind::Full,
    };
    let plan = plans::current(deployment, &user).await?;
    let payment_failed_subscription_id = plans::payment_failed(deployment, &user).await?;
    let preferences = preferences::get(deployment, &user).await?;
    let entitlements = entitlements::of_user(deployment, &user, kind).await?;
    Ok(CurrentUserShown {
        user,
        email: account.email,
        permissions,
        kind,
        trial_expires_at: account.trial_expires_at,
        plan,
        payment_failed_subscription_id,
        preferences,
        entitlements,
    })
}
