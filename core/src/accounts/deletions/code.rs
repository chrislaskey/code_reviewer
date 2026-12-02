//! The code that confirms deleting an account, mailed as a sign-in's
//! is, see `docs/design/accounts-delete.md`.

use crate::accounts::deletions::DeletionError;
use crate::accounts::preferences;
use crate::data::accounts_tokens;
use crate::data::app_users::User;
use crate::deployment::{Deployment, Role};
use crate::notifications::{self, Cause};
use crate::services::mailer::Mailer;
use crate::services::mailer::mails;

/// Mails the signed-in full user a code to confirm deleting their
/// account, replacing any earlier one; ten minutes. In their language,
/// else `requested`, the request's.
pub async fn create(
    deployment: &Deployment,
    mailer: &Mailer,
    user: &User,
    requested: &str,
) -> Result<(), DeletionError> {
    if deployment.role != Role::Server {
        return Err(DeletionError::ServerOnly);
    }
    #[cfg(feature = "remote-backend")]
    if let Some(backend) = &deployment.remote_backend {
        return super::from_backend::code_create(backend, mailer, user, requested).await;
    }
    let mut tx = deployment.begin().await?;
    let account = super::live_account_in(&mut tx, user.id).await?;
    if account.trial_expires_at.is_some() {
        return Err(DeletionError::TrialHasNoCode);
    }
    let code = accounts_tokens::create_delete_code(&mut tx, account.id).await?;
    let locale = preferences::mail_locale_in(&mut tx, Some(account.id), requested).await?;
    let mail = mails::delete_code(locale, &account.email, &code);
    let mail = notifications::create_in(&mut tx, mail, Cause::actor(user.id)).await?;
    tx.commit().await?;
    if let Some(mail) = mail {
        mailer.send(mail).await?;
    }
    Ok(())
}
