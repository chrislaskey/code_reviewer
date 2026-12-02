//! The phones the server pushes notifications to, see
//! `docs/design/notifications.md`. The app gives the server its phone's
//! token, `update`, at each launch once the person allowed notifications,
//! since a token changes when the app is reinstalled. A token is kept
//! under the app's sign-in that gave it, an `accounts_tokens` row, so a
//! sign-out, a suspension or the account's delete takes it.

use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

use crate::data::accounts_push_tokens::{self, AcceptedPushToken, PushToken, PushTokenInvalid};
use crate::data::accounts_tokens::{self, Context};
use crate::data::app_users::User;
use crate::deployment::{Deployment, now};

/// A phone's token, as the app gives it.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PushTokenNew {
    /// `apple`, later `google`.
    pub platform: String,
    /// The push service the app's build uses: `production` or `sandbox`.
    pub environment: String,
    pub token: String,
}

#[derive(Debug, Error)]
pub enum PushTokenError {
    #[error(transparent)]
    Invalid(#[from] PushTokenInvalid),
    /// Only an app's sign-in has a phone to push to.
    #[error("Only the app can be pushed to")]
    NotTheApp,
    #[cfg(feature = "remote-backend")]
    #[error(transparent)]
    Backend(#[from] crate::services::backend::BackendError),
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
}

/// Keeps the phone's token for the user, under the app's sign-in whose
/// bearer token, `sign_in_token`, made the request.
pub async fn update(
    deployment: &Deployment,
    sign_in_token: &str,
    user: &User,
    new: &PushTokenNew,
) -> Result<(), PushTokenError> {
    #[cfg(feature = "remote-backend")]
    if let Some(backend) = &deployment.remote_backend {
        let request = serde_json::json!({
            "actor_id": user.id,
            "sign_in_token": sign_in_token,
            "platform": new.platform,
            "environment": new.environment,
            "token": new.token,
        });
        backend
            .call::<_, serde_json::Value>("accounts/push_tokens/update", &request)
            .await?;
        return Ok(());
    }
    let now = now();
    let mut tx = deployment.begin().await?;
    let sign_in = accounts_tokens::get_valid(
        &mut tx,
        &accounts_tokens::hash(sign_in_token),
        Context::Api,
        now,
    )
    .await?
    .filter(|sign_in| sign_in.user_id == user.id)
    .ok_or(PushTokenError::NotTheApp)?;
    let token = AcceptedPushToken::new(PushToken {
        id: Uuid::now_v7(),
        user_id: user.id,
        accounts_token_id: sign_in.id,
        platform: new.platform.clone(),
        environment: new.environment.clone(),
        token: new.token.trim().to_string(),
        inserted_at: now,
        updated_at: now,
    })?;
    accounts_push_tokens::upsert(&mut tx, token).await?;
    tx.commit().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounts;
    use crate::database::with_each_database;
    use crate::deployment::Role;
    use crate::sync::tests::user_with_token;

    async fn tokens_of(deployment: &Deployment, user_id: Uuid) -> Vec<PushToken> {
        let mut tx = deployment.begin().await.expect("begin");
        let tokens = accounts_push_tokens::list_of_user(&mut tx, user_id)
            .await
            .expect("listed");
        tx.commit().await.expect("commit");
        tokens
    }

    fn phone(token: &str) -> PushTokenNew {
        PushTokenNew {
            platform: "apple".to_string(),
            environment: "sandbox".to_string(),
            token: token.to_string(),
        }
    }

    #[tokio::test]
    async fn push_tokens_are_kept_under_the_apps_sign_in_and_go_with_it() {
        with_each_database(|database| async move {
            let server = Deployment::new(database, Role::Server);
            let (alice, alices_sign_in) = user_with_token(&server, "alice@example.com").await;
            let (bob, bobs_sign_in) = user_with_token(&server, "bob@example.com").await;

            update(&server, &alices_sign_in, &alice, &phone("abc123"))
                .await
                .expect("kept");
            update(&server, &alices_sign_in, &alice, &phone("abc123"))
                .await
                .expect("kept again");
            assert_eq!(tokens_of(&server, alice.id).await.len(), 1);

            update(&server, &bobs_sign_in, &bob, &phone("abc123"))
                .await
                .expect("the same phone, another person");
            assert!(tokens_of(&server, alice.id).await.is_empty(), "moved");
            assert_eq!(tokens_of(&server, bob.id).await.len(), 1);

            let error = update(&server, &alices_sign_in, &alice, &phone("not a token"))
                .await
                .expect_err("invalid");
            assert!(matches!(
                error,
                PushTokenError::Invalid(PushTokenInvalid::Token)
            ));
            let error = update(&server, &bobs_sign_in, &alice, &phone("def456"))
                .await
                .expect_err("not her sign-in");
            assert!(matches!(error, PushTokenError::NotTheApp));

            accounts::sign_out(&server, &bobs_sign_in)
                .await
                .expect("signed out");
            assert!(tokens_of(&server, bob.id).await.is_empty(), "gone with it");
        })
        .await;
    }
}
