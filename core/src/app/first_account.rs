//! The first account of a server that has none, made by the person at
//! the desktop app that runs it, see `docs/plans/first-account-desktop.md`.
//! No route calls it: only the app's own process does, so nothing on the
//! network can claim the server. It refuses once any account is live.

use thiserror::Error;
use uuid::Uuid;

use crate::accounts::{AccountError, SIGN_UP_COMMUNITY_NAME};
use crate::data::accounts_credentials;
use crate::data::accounts_users::{self, AccountUser, AccountUserError};
use crate::deployment::{Deployment, Role};

#[derive(Debug, Error)]
pub enum FirstAccountError {
    #[error("This server already has an account")]
    AccountsExist,
    #[error("The two passwords are not the same")]
    PasswordsDiffer,
    #[error(transparent)]
    Account(#[from] AccountError),
}

impl From<sqlx::Error> for FirstAccountError {
    fn from(error: sqlx::Error) -> FirstAccountError {
        AccountError::from(error).into()
    }
}

impl From<AccountUserError> for FirstAccountError {
    fn from(error: AccountUserError) -> FirstAccountError {
        AccountError::from(error).into()
    }
}

/// Whether the server has any account.
pub async fn exists(deployment: &Deployment) -> Result<bool, FirstAccountError> {
    if deployment.role != Role::Server {
        return Err(AccountError::ServerOnly.into());
    }
    let mut tx = deployment.begin().await?;
    let exists = accounts_users::exists_live(&mut tx).await?;
    tx.commit().await?;
    Ok(exists)
}

/// Makes the server's first account, as a finished sign-up would:
/// confirmed, with its user and first community, and nothing mailed. The
/// check that none exists and the writes are one transaction.
pub async fn create(
    deployment: &Deployment,
    email: &str,
    password: &str,
    password_again: &str,
) -> Result<AccountUser, FirstAccountError> {
    if deployment.role != Role::Server {
        return Err(AccountError::ServerOnly.into());
    }
    if password != password_again {
        return Err(FirstAccountError::PasswordsDiffer);
    }
    let mut tx = deployment.begin().await?;
    if accounts_users::exists_live(&mut tx).await? {
        return Err(FirstAccountError::AccountsExist);
    }
    let account = accounts_users::create(&mut tx, Uuid::now_v7(), email, true).await?;
    accounts_credentials::set(&mut tx, account.id, password)
        .await
        .map_err(AccountError::from)?;
    let name = crate::app::users::name_from_email_in(&mut tx, &account.email, account.id)
        .await
        .map_err(AccountError::from)?;
    let user = crate::app::users::create_in(&mut tx, account.id, &name)
        .await
        .map_err(AccountError::from)?;
    crate::app::communities::create_in(
        &mut tx,
        Role::Server,
        &user,
        &crate::app::communities::CommunityNew::private_invite(SIGN_UP_COMMUNITY_NAME),
    )
    .await
    .map_err(AccountError::from)?;
    tx.commit().await?;
    Ok(account)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounts::sign_in_with_password;
    use crate::database::with_each_database;

    const PASSWORD: &str = "correct horse battery";

    #[tokio::test]
    async fn first_account_create_makes_an_account_that_signs_in_and_refuses_a_second() {
        with_each_database(|database| async move {
            let deployment = Deployment::new(database, Role::Server);
            assert!(!exists(&deployment).await.expect("exists"));
            create(&deployment, "me@example.com", PASSWORD, PASSWORD)
                .await
                .expect("first account");
            assert!(exists(&deployment).await.expect("exists"));
            sign_in_with_password(&deployment, "me@example.com", PASSWORD)
                .await
                .expect("signs in");
            let second = create(&deployment, "you@example.com", PASSWORD, PASSWORD).await;
            assert!(matches!(second, Err(FirstAccountError::AccountsExist)));
        })
        .await;
    }

    #[tokio::test]
    async fn first_account_create_refuses_passwords_that_differ_and_makes_nothing() {
        with_each_database(|database| async move {
            let deployment = Deployment::new(database, Role::Server);
            let result = create(&deployment, "me@example.com", PASSWORD, "another one here").await;
            assert!(matches!(result, Err(FirstAccountError::PasswordsDiffer)));
            assert!(!exists(&deployment).await.expect("exists"));
        })
        .await;
    }

    #[tokio::test]
    async fn first_account_create_refuses_a_short_password_and_a_bad_email_and_makes_nothing() {
        with_each_database(|database| async move {
            let deployment = Deployment::new(database, Role::Server);
            assert!(
                create(&deployment, "me@example.com", "short", "short")
                    .await
                    .is_err()
            );
            assert!(
                create(&deployment, "not an email", PASSWORD, PASSWORD)
                    .await
                    .is_err()
            );
            assert!(!exists(&deployment).await.expect("exists"));
        })
        .await;
    }
}
