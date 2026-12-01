//! Turning the email digest off from a link in it, with no sign-in, see
//! `docs/design/notifications.md`. Each digest carries a token of its
//! own, `accounts_tokens::Context::Unsubscribe`, good for ninety days,
//! which sets the person's `notifications_email` to `off`. It works any
//! number of times. The token signs nobody in.

use serde_json::json;
use thiserror::Error;
use uuid::Uuid;

use crate::accounts::preferences::{self, PreferenceError};
use crate::data::accounts_preferences::{NOTIFICATIONS_EMAIL, NOTIFICATIONS_EMAIL_OFF};
use crate::data::accounts_tokens::{self, Context};
use crate::data::app_users;
use crate::database::Transaction;
use crate::deployment::{Deployment, now};

#[derive(Debug, Error)]
pub enum UnsubscribeError {
    #[error("This link no longer works. Change your email setting on your profile page.")]
    UnknownToken,
    #[error(transparent)]
    Preference(#[from] PreferenceError),
    #[cfg(feature = "remote-backend")]
    #[error(transparent)]
    Backend(#[from] crate::services::backend::BackendError),
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
}

/// Turns off the email digest of the token's person.
pub async fn create(deployment: &Deployment, token: &str) -> Result<(), UnsubscribeError> {
    #[cfg(feature = "remote-backend")]
    if let Some(backend) = &deployment.remote_backend {
        let request = json!({ "token": token });
        backend
            .call::<_, serde_json::Value>("accounts/unsubscribes/create", &request)
            .await?;
        return Ok(());
    }
    let mut tx = deployment.begin().await?;
    let row = accounts_tokens::get_valid(
        &mut tx,
        &accounts_tokens::hash(token.trim()),
        Context::Unsubscribe,
        now(),
    )
    .await?
    .ok_or(UnsubscribeError::UnknownToken)?;
    let user = app_users::get(&mut tx, row.user_id)
        .await?
        .ok_or(UnsubscribeError::UnknownToken)?;
    tx.commit().await?;
    preferences::update(
        deployment,
        &user,
        NOTIFICATIONS_EMAIL,
        json!(NOTIFICATIONS_EMAIL_OFF),
    )
    .await?;
    Ok(())
}

/// Makes the token for one digest's links.
pub(crate) async fn token_create_in(
    tx: &mut Transaction,
    user_id: Uuid,
) -> Result<String, sqlx::Error> {
    accounts_tokens::create(tx, user_id, Context::Unsubscribe).await
}
