//! Suspensions: staff take a person who abuses the app out of every
//! community at once, with a record of why, and can undo it, see
//! `docs/design/suspensions.md`. Suspending soft-deletes the person's
//! content at the suspension's moment, `user_content::delete_in`, ends
//! their invites and join requests, and signs them out everywhere; the
//! account stays, so its email stays taken, and signing in refuses it,
//! see `accounts::finish_in`. Ending a suspension revives the content
//! deleted at that moment, `user_content::revive_in`; the 90-day purge
//! removes it before then. Each suspension is a row of its own, kept
//! after it ends, so a person's history shows. The final decision,
//! `delete_account_and_block_email`, deletes the account and keeps the
//! suspension live, so the email cannot sign up again until it ends.
//!
//! Staff act from the ops pages, holding `ops:suspensions:*:all`, or
//! from the server's command line, with no actor.

use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

use crate::accounts::deletions::{self, DeletionError};
use crate::accounts::user_content::{self, UserContentError};
use crate::app::users::{self, UserError};
use crate::data::accounts_suspensions::{
    self, AcceptedSuspension, SOURCE_STAFF, Suspension, SuspensionInvalid,
};
use crate::data::accounts_tokens::{self, Context};
use crate::data::accounts_users::{self, AccountUser, AccountUserError};
use crate::data::app_events::{
    EventSource, SOURCE_REASON_SUSPENSION, SOURCE_REASON_SUSPENSION_END,
};
use crate::data::app_invites;
use crate::data::app_join_requests;
use crate::data::app_users::User;
use crate::database::Transaction;
use crate::deployment::{Deployment, Role, now};
use crate::permissions;

/// The most suspensions a list answers.
pub const LIST_LIMIT: i64 = 200;

/// A suspension to make: whose, and why.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SuspensionNew {
    pub email: String,
    /// One of `accounts_suspensions::REASONS`.
    pub reason: String,
    #[serde(default)]
    pub notes: Option<String>,
}

/// A suspension to end: whose, and why.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SuspensionEnd {
    pub email: String,
    #[serde(default)]
    pub notes: Option<String>,
}

#[derive(Debug, Error)]
pub enum SuspensionError {
    #[error("only the server suspends accounts")]
    ServerOnly,
    #[error("Only staff can do this")]
    PermissionMissing,
    #[error("No account has the email {email}")]
    NoAccount { email: String },
    #[error("This account is suspended already")]
    AlreadySuspended,
    #[error("This account is not suspended")]
    NotSuspended,
    #[error(transparent)]
    Invalid(#[from] SuspensionInvalid),
    #[error(transparent)]
    AccountUser(#[from] AccountUserError),
    #[error(transparent)]
    User(#[from] UserError),
    #[error(transparent)]
    UserContent(#[from] UserContentError),
    #[error(transparent)]
    Deletion(#[from] DeletionError),
    /// The remote backend failed, or answered what this error has no
    /// variant for.
    #[cfg(feature = "remote-backend")]
    #[error(transparent)]
    Backend(#[from] crate::services::backend::BackendError),
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
}

/// Suspends the account with the email, as the actor, staff, or from the
/// command line with none: everything of theirs leaves every community at
/// this moment, their invites expire, their join requests are cancelled,
/// and they are signed out everywhere.
pub async fn create(
    deployment: &Deployment,
    actor: Option<&User>,
    new: &SuspensionNew,
) -> Result<Suspension, SuspensionError> {
    if deployment.role != Role::Server {
        return Err(SuspensionError::ServerOnly);
    }
    #[cfg(feature = "remote-backend")]
    if let Some(backend) = &deployment.remote_backend {
        let request = serde_json::json!({
            "actor_id": actor.map(|actor| actor.id),
            "email": new.email,
            "reason": new.reason,
            "notes": new.notes,
        });
        return Ok(backend
            .call("accounts/suspensions/create", &request)
            .await?);
    }
    let mut tx = deployment.begin().await?;
    crate::data::app_sync_versions::lock(&mut tx).await?;
    permitted_in(&mut tx, actor, "ops:suspensions:create:all").await?;
    let (account, user) = account_and_user_in(&mut tx, &new.email).await?;
    if accounts_suspensions::get_live_of_user(&mut tx, user.id)
        .await?
        .is_some()
    {
        return Err(SuspensionError::AlreadySuspended);
    }
    let at = now();
    let suspension = AcceptedSuspension::new(Suspension {
        id: Uuid::now_v7(),
        user_id: user.id,
        email: account.email,
        reason: new.reason.trim().to_string(),
        notes: new.notes.clone(),
        source: SOURCE_STAFF.to_string(),
        created_by_id: actor.map(|actor| actor.id),
        ended_at: None,
        ended_by_id: None,
        end_notes: None,
        account_deleted_at: None,
        account_deleted_by_id: None,
        inserted_at: at,
        updated_at: at,
    })?;
    let suspension = accounts_suspensions::create(&mut tx, suspension).await?;
    let source = EventSource::staff(actor.map(|actor| actor.id), SOURCE_REASON_SUSPENSION);
    user_content::delete_in(&mut tx, &user, at, &source).await?;
    app_invites::expire_pending_created_by(&mut tx, user.id, at).await?;
    for request in app_join_requests::list_waiting_of_user(&mut tx, user.id).await? {
        app_join_requests::update_cancelled(&mut tx, request.id, at).await?;
    }
    for context in [
        Context::Api,
        Context::Session,
        Context::SignInCode,
        Context::SignInConfirm,
        Context::DeviceCode,
        Context::DeleteCode,
    ] {
        accounts_tokens::delete_of_user(&mut tx, user.id, context).await?;
    }
    tx.commit().await?;
    tracing::warn!(
        user_id = %user.id,
        reason = suspension.reason,
        "account suspended"
    );
    Ok(suspension)
}

/// Ends the live suspension of the email, as the actor, or from the
/// command line with none: what was deleted with it comes back, unless
/// the purge removed it. Invites and join requests do not. When staff
/// deleted the account, nothing comes back, and the email may sign up
/// again.
pub async fn end(
    deployment: &Deployment,
    actor: Option<&User>,
    end: &SuspensionEnd,
) -> Result<Suspension, SuspensionError> {
    if deployment.role != Role::Server {
        return Err(SuspensionError::ServerOnly);
    }
    #[cfg(feature = "remote-backend")]
    if let Some(backend) = &deployment.remote_backend {
        let request = serde_json::json!({
            "actor_id": actor.map(|actor| actor.id),
            "email": end.email,
            "notes": end.notes,
        });
        return Ok(backend.call("accounts/suspensions/end", &request).await?);
    }
    let mut tx = deployment.begin().await?;
    crate::data::app_sync_versions::lock(&mut tx).await?;
    permitted_in(&mut tx, actor, "ops:suspensions:update:all").await?;
    let email = accounts_users::checked_email(&end.email)?;
    let Some(live) = accounts_suspensions::list_live(&mut tx)
        .await?
        .into_iter()
        .find(|live| live.email == email)
    else {
        return Err(SuspensionError::NotSuspended);
    };
    let user = match live.account_deleted_at {
        Some(_) => None,
        None => Some(users::get_in(&mut tx, live.user_id).await?.ok_or(
            SuspensionError::NoAccount {
                email: email.clone(),
            },
        )?),
    };
    let at = now();
    let ended = AcceptedSuspension::new(Suspension {
        ended_at: Some(at),
        ended_by_id: actor.map(|actor| actor.id),
        end_notes: end.notes.clone(),
        updated_at: at,
        ..live
    })?;
    let ended = accounts_suspensions::update_ended(&mut tx, ended).await?;
    if let Some(user) = &user {
        let source = EventSource::staff(actor.map(|actor| actor.id), SOURCE_REASON_SUSPENSION_END);
        user_content::revive_in(&mut tx, user, ended.inserted_at, &source).await?;
    }
    tx.commit().await?;
    tracing::warn!(user_id = %ended.user_id, "suspension ended");
    Ok(ended)
}

/// Deletes the suspended account with the email and blocks the email, as
/// the actor, or from the command line with none: the final decision.
/// The suspension stays live, so no account with the email, or with it
/// and a `+tag`, can be made until it ends, see `email_blocked_in`. The
/// account goes as any delete by staff does.
pub async fn delete_account_and_block_email(
    deployment: &Deployment,
    actor: Option<&User>,
    email: &str,
) -> Result<Suspension, SuspensionError> {
    if deployment.role != Role::Server {
        return Err(SuspensionError::ServerOnly);
    }
    #[cfg(feature = "remote-backend")]
    if let Some(backend) = &deployment.remote_backend {
        let request = serde_json::json!({
            "actor_id": actor.map(|actor| actor.id),
            "email": email,
        });
        return Ok(backend
            .call(
                "accounts/suspensions/delete_account_and_block_email",
                &request,
            )
            .await?);
    }
    let mut tx = deployment.begin().await?;
    crate::data::app_sync_versions::lock(&mut tx).await?;
    permitted_in(&mut tx, actor, "ops:suspensions:update:all").await?;
    let (_account, user) = account_and_user_in(&mut tx, email).await?;
    let Some(live) = accounts_suspensions::get_live_of_user(&mut tx, user.id).await? else {
        return Err(SuspensionError::NotSuspended);
    };
    let at = now();
    let blocked = AcceptedSuspension::new(Suspension {
        account_deleted_at: Some(at),
        account_deleted_by_id: actor.map(|actor| actor.id),
        updated_at: at,
        ..live
    })?;
    let blocked = accounts_suspensions::update_account_deleted(&mut tx, blocked).await?;
    deletions::delete_suspended_and_commit(deployment, tx, &user, actor.map(|actor| actor.id))
        .await?;
    tracing::warn!(user_id = %user.id, "suspended account deleted and its email blocked");
    Ok(blocked)
}

/// Whether a live suspension blocks the email from getting an account:
/// one of the same mailbox, each email with any `+tag` taken off. Its
/// own account's email is taken anyway; this stops another account with
/// a tag, and the email again once staff deleted the account.
pub(crate) async fn email_blocked_in(
    tx: &mut Transaction,
    email: &str,
) -> Result<bool, sqlx::Error> {
    let mailbox = mailbox_of(email);
    Ok(accounts_suspensions::list_live(tx)
        .await?
        .iter()
        .any(|live| mailbox_of(&live.email) == mailbox))
}

/// The email lowercased, with any `+tag` taken off its local part.
fn mailbox_of(email: &str) -> String {
    let email = email.trim().to_lowercase();
    match email.split_once('@') {
        Some((local, domain)) => {
            let local = local.split_once('+').map_or(local, |(local, _)| local);
            format!("{local}@{domain}")
        }
        None => email,
    }
}

/// The suspensions, newest first, of the email or of everyone, live and
/// ended, at most `LIST_LIMIT`.
pub async fn list(
    deployment: &Deployment,
    actor: Option<&User>,
    email: Option<&str>,
) -> Result<Vec<Suspension>, SuspensionError> {
    if deployment.role != Role::Server {
        return Err(SuspensionError::ServerOnly);
    }
    #[cfg(feature = "remote-backend")]
    if let Some(backend) = &deployment.remote_backend {
        let request = serde_json::json!({
            "actor_id": actor.map(|actor| actor.id),
            "email": email,
        });
        return Ok(backend.call("accounts/suspensions/list", &request).await?);
    }
    let mut tx = deployment.begin().await?;
    permitted_in(&mut tx, actor, "ops:suspensions:list:all").await?;
    let email = email.map(accounts_users::checked_email).transpose()?;
    let filter = match &email {
        Some(email) => accounts_suspensions::Filter::Email(email),
        None => accounts_suspensions::Filter::All,
    };
    let suspensions = accounts_suspensions::list(&mut tx, filter, LIST_LIMIT).await?;
    tx.commit().await?;
    Ok(suspensions)
}

/// The user's live suspension, if any, in the caller's transaction.
pub(crate) async fn get_live_in(
    tx: &mut Transaction,
    user_id: Uuid,
) -> Result<Option<Suspension>, sqlx::Error> {
    accounts_suspensions::get_live_of_user(tx, user_id).await
}

/// Lets the actor through when they hold the permission; the command
/// line, with no actor, always.
async fn permitted_in(
    tx: &mut Transaction,
    actor: Option<&User>,
    permission: &str,
) -> Result<(), SuspensionError> {
    let Some(actor) = actor else {
        return Ok(());
    };
    let access = permissions::of_user_in(tx, actor).await?;
    if permissions::enabled_for_user(&access, permission) {
        Ok(())
    } else {
        Err(SuspensionError::PermissionMissing)
    }
}

/// The live account with the email, and its user.
async fn account_and_user_in(
    tx: &mut Transaction,
    email: &str,
) -> Result<(AccountUser, User), SuspensionError> {
    let email = accounts_users::checked_email(email)?;
    let no_account = || SuspensionError::NoAccount {
        email: email.clone(),
    };
    let account = accounts_users::get_by_email(tx, &email)
        .await?
        .ok_or_else(no_account)?;
    let user = users::get_in(tx, account.id)
        .await?
        .ok_or_else(no_account)?;
    Ok((account, user))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounts::{self, AccountError};
    use crate::app::communities::{self, CommunityNew};
    use crate::app::{join_requests, memberships};
    use crate::data::app_communities::JOIN_POLICY_REQUEST;
    use crate::data::app_events::{self, Source};
    use crate::database::with_each_database;
    use crate::helpers::locales::DEFAULT;
    use crate::services::mailer::Mailer;

    const PASSWORD: &str = crate::accounts::tests::PASSWORD;

    async fn signed_up(server: &Deployment, email: &str) -> User {
        let account = accounts::users::create(server, email, PASSWORD)
            .await
            .expect("an account");
        let mut tx = server.begin().await.expect("begin");
        let user = users::get_in(&mut tx, account.id)
            .await
            .expect("read")
            .expect("its user");
        tx.commit().await.expect("commit");
        user
    }

    fn new(email: &str) -> SuspensionNew {
        SuspensionNew {
            email: email.to_string(),
            reason: "flooding".to_string(),
            notes: Some(" invites, again and again ".to_string()),
        }
    }

    fn end_of(email: &str) -> SuspensionEnd {
        SuspensionEnd {
            email: email.to_string(),
            notes: Some("a mistake".to_string()),
        }
    }

    #[tokio::test]
    async fn suspensions_take_a_person_out_and_end_brings_them_back() {
        with_each_database(|database| async move {
            let server = Deployment::new(database, Role::Server);
            let alice = signed_up(&server, "alice@example.com").await;
            let bob = signed_up(&server, "bob@example.com").await;
            let shared = communities::create(&server, &bob, &CommunityNew::public_open("Shared"))
                .await
                .expect("shared");
            memberships::create(&server, &alice, shared.id)
                .await
                .expect("joined");
            // Her community with another member: she is its last admin
            let hers = communities::create(&server, &alice, &CommunityNew::public_open("Hers"))
                .await
                .expect("hers");
            memberships::create(&server, &bob, hers.id)
                .await
                .expect("bob joined");
            let asking = CommunityNew {
                join_policy: JOIN_POLICY_REQUEST.to_string(),
                ..CommunityNew::public_open("Asking")
            };
            let asking = communities::create(&server, &bob, &asking)
                .await
                .expect("asking");
            let request = join_requests::create(&server, &alice, asking.id)
                .await
                .expect("asked");
            let session = accounts::sign_in_with_password(&server, "alice@example.com", PASSWORD)
                .await
                .expect("signed in");
            let before = memberships::list_mine(&server, &alice)
                .await
                .expect("listed");
            assert_eq!(before.len(), 3, "her Personal community, shared and hers");

            let suspension = create(&server, None, &new("Alice@Example.com"))
                .await
                .expect("suspended");
            assert_eq!(suspension.email, "alice@example.com");
            assert_eq!(
                suspension.notes.as_deref(),
                Some("invites, again and again")
            );
            let mine = memberships::list_mine(&server, &alice)
                .await
                .expect("listed");
            assert!(mine.is_empty(), "out of every community");
            assert!(
                users::get_by_token(&server, &session.token).await.is_err(),
                "signed out everywhere"
            );
            let mut tx = server.begin().await.expect("begin");
            let request = app_join_requests::get(&mut tx, request.id)
                .await
                .expect("read")
                .expect("kept");
            tx.commit().await.expect("commit");
            assert!(request.cancelled_at.is_some(), "the request is cancelled");
            let error = accounts::sign_in_with_password(&server, "alice@example.com", PASSWORD)
                .await
                .expect_err("refused");
            assert!(matches!(error, AccountError::Suspended));
            let error = create(&server, None, &new("alice@example.com"))
                .await
                .expect_err("once");
            assert!(matches!(error, SuspensionError::AlreadySuspended));

            let ended = end(&server, None, &end_of("alice@example.com"))
                .await
                .expect("ended");
            assert!(ended.ended_at.is_some());
            assert_eq!(ended.end_notes.as_deref(), Some("a mistake"));
            let mine = memberships::list_mine(&server, &alice)
                .await
                .expect("listed");
            let roles = |memberships: &[crate::data::app_users_communities::Membership]| {
                memberships
                    .iter()
                    .map(|membership| (membership.community_id, membership.role.clone()))
                    .collect::<Vec<_>>()
            };
            assert_eq!(roles(&mine), roles(&before), "back in both, as she was");
            accounts::sign_in_with_password(&server, "alice@example.com", PASSWORD)
                .await
                .expect("signs in again");
            let by_staff: Vec<_> = events_of(&server, &alice)
                .await
                .into_iter()
                .filter(|(_, source, _)| *source != Source::User)
                .collect();
            let suspended = Some(SOURCE_REASON_SUSPENSION.to_string());
            let lifted = Some(SOURCE_REASON_SUSPENSION_END.to_string());
            let expected = [
                ("app_communities", &suspended),
                ("app_users_communities", &suspended),
                ("app_users_communities", &suspended),
                ("app_communities", &lifted),
                ("app_users_communities", &lifted),
                ("app_users_communities", &lifted),
            ]
            .map(|(table, reason)| (table.to_string(), Source::Staff, reason.clone()));
            assert_eq!(by_staff, expected, "every write an event of hers, with why");
            let error = end(&server, None, &end_of("alice@example.com"))
                .await
                .expect_err("nothing live");
            assert!(matches!(error, SuspensionError::NotSuspended));
            let history = list(&server, None, Some("alice@example.com"))
                .await
                .expect("listed");
            assert_eq!(history.len(), 1);
            assert_eq!(list(&server, None, None).await.expect("listed").len(), 1);
        })
        .await;
    }

    /// The user's events in the log, in the order they were made: the
    /// table, the source and its reason.
    async fn events_of(server: &Deployment, user: &User) -> Vec<(String, Source, Option<String>)> {
        let mut tx = server.begin().await.expect("begin");
        let mut events = Vec::new();
        for table in ["app_communities", "app_users_communities"] {
            events.extend(
                app_events::list_of_table(&mut tx, table)
                    .await
                    .expect("listed")
                    .into_iter()
                    .filter(|stored| stored.user_id == user.id),
            );
        }
        tx.commit().await.expect("commit");
        events.sort_by_key(|stored| (stored.event.made_at, stored.event.id));
        events
            .into_iter()
            .map(|stored| {
                let source = stored.event.source;
                (stored.event.table, source.source, source.reason)
            })
            .collect()
    }

    #[test]
    fn suspensions_mailbox_of_takes_the_tag_off() {
        assert_eq!(mailbox_of(" Alice+Spam@Example.com"), "alice@example.com");
        assert_eq!(mailbox_of("alice@example.com"), "alice@example.com");
        assert_eq!(mailbox_of("a+b+c@example.com"), "a@example.com");
    }

    /// The subject of the last mail to the address, after asking to sign in.
    async fn sign_in_answer(server: &Deployment, mailer: &Mailer, email: &str) -> String {
        accounts::sign_in(server, mailer, email, true, DEFAULT)
            .await
            .expect("answered");
        mailer.last_sent_to(email).expect("a mail").subject
    }

    #[tokio::test]
    async fn suspensions_delete_account_and_block_email_keeps_the_email_out_until_the_end() {
        with_each_database(|database| async move {
            let server = Deployment::new(database, Role::Server);
            let mailer = Mailer::memory();
            let alice = signed_up(&server, "alice@example.com").await;
            let error = delete_account_and_block_email(&server, None, "alice@example.com")
                .await
                .expect_err("not suspended");
            assert!(matches!(error, SuspensionError::NotSuspended));
            create(&server, None, &new("alice@example.com"))
                .await
                .expect("suspended");
            // A tag makes no new account while she is suspended
            let tagged = sign_in_answer(&server, &mailer, "alice+again@example.com").await;
            assert!(tagged.contains("No "), "answered as no sign-ups");
            let error = deletions::create_from_command_line(&server, "alice@example.com")
                .await
                .expect_err("only with the email blocked");
            assert!(matches!(error, DeletionError::Suspended));

            let blocked = delete_account_and_block_email(&server, None, "alice@example.com")
                .await
                .expect("deleted and blocked");
            assert!(blocked.account_deleted_at.is_some());
            assert!(blocked.ended_at.is_none(), "still live");
            let mut tx = server.begin().await.expect("begin");
            let user = users::get_in(&mut tx, alice.id)
                .await
                .expect("read")
                .expect("kept until the purge");
            tx.commit().await.expect("commit");
            assert!(user.deleted_at.is_some(), "the account is deleted");

            let answer = sign_in_answer(&server, &mailer, "alice@example.com").await;
            assert!(answer.contains("No "), "no sign-up for the email");
            let error = accounts::users::create(&server, "Alice+1@example.com", PASSWORD)
                .await
                .expect_err("blocked");
            assert!(matches!(error, AccountError::EmailBlocked { .. }));
            let trial = crate::accounts::trial_users::create(&server, 10)
                .await
                .expect("a trial");
            accounts::sign_in_from_trial(
                &server,
                &mailer,
                &trial.user,
                "alice@example.com",
                DEFAULT,
            )
            .await
            .expect("answered");
            let last = mailer.last_sent_to("alice@example.com").expect("a mail");
            assert_eq!(last.subject, answer, "a trial gets no code for it");

            let ended = end(&server, None, &end_of("alice@example.com"))
                .await
                .expect("unblocked");
            assert!(ended.ended_at.is_some());
            let answer = sign_in_answer(&server, &mailer, "alice@example.com").await;
            assert!(!answer.contains("No "), "a code for a new account");
        })
        .await;
    }

    #[tokio::test]
    async fn suspensions_need_staff_and_a_known_reason() {
        with_each_database(|database| async move {
            let server = Deployment::new(database, Role::Server);
            let alice = signed_up(&server, "alice@example.com").await;
            signed_up(&server, "bob@example.com").await;
            let error = create(&server, Some(&alice), &new("bob@example.com"))
                .await
                .expect_err("not staff");
            assert!(matches!(error, SuspensionError::PermissionMissing));
            crate::accounts::user_roles::create(&server, "alice@example.com", "ops_staff")
                .await
                .expect("staff");
            let unknown = SuspensionNew {
                reason: "boredom".to_string(),
                ..new("bob@example.com")
            };
            let error = create(&server, Some(&alice), &unknown)
                .await
                .expect_err("no such reason");
            assert!(matches!(error, SuspensionError::Invalid(_)));
            let suspension = create(&server, Some(&alice), &new("bob@example.com"))
                .await
                .expect("suspended by staff");
            assert_eq!(suspension.created_by_id, Some(alice.id));
            let mut tx = server.begin().await.expect("begin");
            // His Personal community, which only he was in
            let deleted = app_events::list_of_table(&mut tx, "app_communities")
                .await
                .expect("listed")
                .into_iter()
                .filter(|stored| stored.event.source.source == Source::Staff)
                .map(|stored| stored.event.source.id)
                .collect::<Vec<_>>();
            tx.commit().await.expect("commit");
            assert_eq!(deleted, [Some(alice.id)], "the staff member who acted");
            let error = create(&server, None, &new("nobody@example.com"))
                .await
                .expect_err("no account");
            assert!(matches!(error, SuspensionError::NoAccount { .. }));
        })
        .await;
    }
}
