//! Notifications: every email the server sends goes through here first.
//! Each is written to the log, `app_notifications`, with who caused it
//! and what it is about, and checked against the notification limits of
//! `core/limits.toml`, which count the log. Past a limit it is refused,
//! or suppressed: the log keeps it, and the email is not sent. See
//! `docs/design/limits.md`.
//!
//! `create_in` writes the row in the action's own transaction, so a
//! refusal undoes the action, and answers the mail to send once it
//! commits. With a remote backend, which holds the log, `create` asks it
//! to do the same.
//!
//! A `NotificationKind` says whom a change to a row is for, such as the
//! maker of a post someone reacted to, see `docs/design/notifications.md`:
//! the template's and the app's are listed in `app::notifications_kinds`.

pub mod changes_logger;
pub mod digests;

use async_trait::async_trait;
use chrono::{DateTime, Duration, Utc};
use thiserror::Error;
use uuid::Uuid;

use crate::data::app_feeds_viewed::Feed;
use crate::data::app_notifications::{self, Counted, Notification};
use crate::database::Transaction;
use crate::deployment::{Deployment, now};
use crate::limits::{self, LimitReached, NotificationLimit, Per, WhenReached};
use crate::services::mailer::Mail;
use crate::sync::synced_table::TableError;

/// The channel of an email.
pub const CHANNEL_EMAIL: &str = "email";
/// The channel of a push to a person's phone, see `changes_logger`.
pub const CHANNEL_PUSH: &str = "push";

/// One kind of notification: whom a change to a row of its table is for.
/// Listed in `app::notifications_kinds`.
#[async_trait]
pub trait NotificationKind: Send + Sync {
    /// Its name, as the log and the limits of `core/limits.toml` name it.
    fn name(&self) -> &'static str;

    /// The table its rows are in, as the change log names it.
    fn table(&self) -> &'static str;

    /// The feed that shows it, which a live update names.
    fn feed(&self) -> Feed {
        Feed::Personal
    }

    /// What a push says, in the language: who did what, never what the
    /// row holds, which passes through the push service.
    fn push_text(&self, locale: &str, actor_name: &str) -> String;

    /// Who acted on the row, and whom it is for; none for a deleted row.
    async fn notified_of_row(
        &self,
        tx: &mut Transaction,
        id: Uuid,
    ) -> Result<Option<Notified>, TableError>;
}

/// Who acted on a row, and the people it is for, never them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notified {
    pub actor_id: Uuid,
    pub user_ids: Vec<Uuid>,
}

impl Notified {
    /// The users, each once, but the actor.
    pub fn of_others(actor_id: Uuid, users: impl IntoIterator<Item = Uuid>) -> Notified {
        let mut user_ids: Vec<Uuid> = Vec::new();
        for user_id in users {
            if user_id != actor_id && !user_ids.contains(&user_id) {
                user_ids.push(user_id);
            }
        }
        Notified { actor_id, user_ids }
    }
}

/// Every notification kind: the app's, and in tests the framework's own
/// test notes.
#[cfg(not(test))]
pub fn kinds() -> Vec<&'static dyn NotificationKind> {
    crate::app::notifications_kinds::list().to_vec()
}

/// Every notification kind, the test notes last.
#[cfg(test)]
pub fn kinds() -> Vec<&'static dyn NotificationKind> {
    let mut kinds = crate::app::notifications_kinds::list().to_vec();
    kinds.extend(crate::sync::test_notes::NOTIFICATION_KINDS);
    kinds
}

/// The most rows `list` answers.
pub const LIST_LIMIT: i64 = 200;

/// How long the log keeps a row, see `jobs::NotificationsDelete`.
pub const KEPT_FOR: Duration = Duration::days(90);

#[derive(Debug, Error)]
pub enum NotificationError {
    #[error(transparent)]
    LimitReached(#[from] LimitReached),
    /// The remote backend failed, or answered what this error has no
    /// variant for.
    #[cfg(feature = "remote-backend")]
    #[error(transparent)]
    Backend(#[from] crate::services::backend::BackendError),
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
}

/// Why staff could not list the log.
#[derive(Debug, Error)]
pub enum NotificationListError {
    #[error("Only staff can do this")]
    PermissionMissing,
    #[cfg(feature = "remote-backend")]
    #[error(transparent)]
    Backend(#[from] crate::services::backend::BackendError),
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
}

/// Who caused a notification, and what it is about.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cause {
    /// The person who caused it; none when nobody was signed in.
    pub actor_id: Option<Uuid>,
    /// What it is about, such as the community of an invite.
    pub subject_id: Option<Uuid>,
}

impl Cause {
    /// Caused by the person.
    pub fn actor(actor_id: Uuid) -> Cause {
        Cause {
            actor_id: Some(actor_id),
            subject_id: None,
        }
    }
}

/// Logs the mail in the transaction and checks its limits: the mail to
/// send once the transaction commits, none when a limit suppressed it.
/// A limit that refuses it is an error, which rolls the action back.
pub async fn create_in(
    tx: &mut Transaction,
    mail: Mail,
    cause: Cause,
) -> Result<Option<Mail>, NotificationError> {
    create_with_limits_in(tx, mail, cause, None, limits::notifications()).await
}

/// `create_in` in a transaction of its own, for a mail sent after its
/// action committed; on the remote backend when there is one.
pub async fn create(
    deployment: &Deployment,
    mail: Mail,
    cause: Cause,
) -> Result<Option<Mail>, NotificationError> {
    #[cfg(feature = "remote-backend")]
    if let Some(backend) = &deployment.remote_backend {
        return create_on_backend(backend, mail, cause).await;
    }
    let mut tx = deployment.begin().await?;
    let mail = create_in(&mut tx, mail, cause).await?;
    tx.commit().await?;
    Ok(mail)
}

/// `create` of a mail to the person, whose id the log keeps beside the
/// address, as a digest's is.
pub async fn create_for_user(
    deployment: &Deployment,
    mail: Mail,
    user_id: Uuid,
) -> Result<Option<Mail>, NotificationError> {
    #[cfg(feature = "remote-backend")]
    if let Some(backend) = &deployment.remote_backend {
        return create_on_backend(backend, mail, Cause::default()).await;
    }
    let mut tx = deployment.begin().await?;
    let mail = create_with_limits_in(
        &mut tx,
        mail,
        Cause::default(),
        Some(user_id),
        limits::notifications(),
    )
    .await?;
    tx.commit().await?;
    Ok(mail)
}

/// `create` on the remote backend: it logs the mail and checks its
/// limits, answering whether to send it, or `429 limit_reached`.
#[cfg(feature = "remote-backend")]
pub async fn create_on_backend(
    backend: &crate::services::backend::RemoteBackend,
    mail: Mail,
    cause: Cause,
) -> Result<Option<Mail>, NotificationError> {
    #[derive(serde::Deserialize)]
    struct Created {
        sent: bool,
    }
    let request = serde_json::json!({
        "kind": mail.kind,
        "channel": CHANNEL_EMAIL,
        "recipient": mail.to,
        "actor_id": cause.actor_id,
        "subject_id": cause.subject_id,
    });
    match backend
        .call::<_, Created>("notifications/create", &request)
        .await
    {
        Ok(created) => Ok(created.sent.then_some(mail)),
        Err(error) if error.code() == Some("limit_reached") => Err(LimitReached {
            name: error.to_string(),
        }
        .into()),
        Err(error) => Err(error.into()),
    }
}

/// The log, newest first, to the recipient or to everyone, at most
/// `LIST_LIMIT`, for staff holding `ops:notifications:list:all`.
pub async fn list(
    deployment: &Deployment,
    actor: &crate::data::app_users::User,
    recipient: Option<&str>,
) -> Result<Vec<Notification>, NotificationListError> {
    #[cfg(feature = "remote-backend")]
    if let Some(backend) = &deployment.remote_backend {
        let request = serde_json::json!({ "actor_id": actor.id, "recipient": recipient });
        return Ok(backend.call("notifications/list", &request).await?);
    }
    let mut tx = deployment.begin().await?;
    let access = crate::permissions::of_user_in(&mut tx, actor).await?;
    if !crate::permissions::enabled_for_user(&access, "ops:notifications:list:all") {
        return Err(NotificationListError::PermissionMissing);
    }
    let recipient = recipient.map(|recipient| recipient.trim().to_lowercase());
    let filter = match &recipient {
        Some(recipient) => app_notifications::Filter::Recipient(recipient),
        None => app_notifications::Filter::All,
    };
    let rows = app_notifications::list(&mut tx, filter, LIST_LIMIT).await?;
    tx.commit().await?;
    Ok(rows)
}

/// Deletes the log's rows older than `KEPT_FOR`; how many. The remote
/// backend runs its own.
pub async fn delete_old(
    deployment: &Deployment,
    now: DateTime<Utc>,
) -> Result<u64, NotificationError> {
    let mut tx = deployment.begin().await?;
    let rows = app_notifications::delete_inserted_before(&mut tx, now - KEPT_FOR).await?;
    tx.commit().await?;
    Ok(rows)
}

/// A notification about to be sent, as its limits count it: an email
/// to its address, a push to its person.
pub(crate) struct Sent<'a> {
    pub channel: &'a str,
    pub kind: &'a str,
    pub recipient: Option<&'a str>,
    pub user_id: Option<Uuid>,
    pub actor_id: Option<Uuid>,
}

/// The limits of the channel and kind the notification would go past,
/// each logged.
pub(crate) async fn reached_in<'l>(
    tx: &mut Transaction,
    limits: &'l [NotificationLimit],
    sent: &Sent<'_>,
    now: DateTime<Utc>,
) -> Result<Vec<&'l NotificationLimit>, sqlx::Error> {
    let mut reached = Vec::new();
    for limit in limits
        .iter()
        .filter(|limit| limit.counts(sent.channel, sent.kind))
    {
        let counted = match (limit.per, sent.recipient, sent.user_id, sent.actor_id) {
            (Per::Recipient, Some(recipient), _, _) => Counted::Recipient(recipient),
            (Per::Recipient, None, Some(user_id), _) => Counted::User(user_id),
            (Per::Recipient, None, None, _) => continue,
            (Per::Actor, _, _, Some(actor_id)) => Counted::Actor(actor_id),
            (Per::Actor, _, _, None) => continue,
            (Per::Server, ..) => Counted::Server,
        };
        let count = app_notifications::count_sent_since(
            tx,
            counted,
            &limit.channel,
            &limit.kinds,
            limit.since(now),
        )
        .await?;
        if count < limit.max {
            continue;
        }
        tracing::warn!(
            limit = limit.name,
            kind = sent.kind,
            actor_id = ?sent.actor_id,
            "notification limit reached"
        );
        reached.push(limit);
    }
    Ok(reached)
}

async fn create_with_limits_in(
    tx: &mut Transaction,
    mail: Mail,
    cause: Cause,
    user_id: Option<Uuid>,
    limits: &[NotificationLimit],
) -> Result<Option<Mail>, NotificationError> {
    let recipient = mail.to.trim().to_lowercase();
    let now = now();
    let mut suppressed = false;
    let sent = Sent {
        channel: CHANNEL_EMAIL,
        kind: mail.kind,
        recipient: Some(&recipient),
        user_id,
        actor_id: cause.actor_id,
    };
    for limit in reached_in(tx, limits, &sent, now).await? {
        match limit.when_reached {
            WhenReached::Refuse => {
                return Err(LimitReached {
                    name: limit.name.clone(),
                }
                .into());
            }
            WhenReached::Suppress => suppressed = true,
        }
    }
    let outcome = if suppressed {
        app_notifications::OUTCOME_SUPPRESSED
    } else {
        app_notifications::OUTCOME_SENT
    };
    let notification = Notification {
        id: Uuid::now_v7(),
        kind: mail.kind.to_string(),
        channel: CHANNEL_EMAIL.to_string(),
        recipient: Some(recipient),
        user_id,
        actor_id: cause.actor_id,
        subject_id: cause.subject_id,
        outcome: outcome.to_string(),
        inserted_at: now,
    };
    app_notifications::create(tx, &notification).await?;
    Ok((!suppressed).then_some(mail))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::with_each_database;
    use crate::deployment::Role;
    use crate::services::mailer::mails;

    fn limit(name: &str, kinds: &[&str], per: Per, when_reached: WhenReached) -> NotificationLimit {
        NotificationLimit {
            name: name.to_string(),
            channel: CHANNEL_EMAIL.to_string(),
            kinds: kinds.iter().map(|kind| kind.to_string()).collect(),
            per,
            max: 2,
            window_minutes: 60,
            when_reached,
        }
    }

    async fn created(
        deployment: &Deployment,
        mail: Mail,
        cause: Cause,
        limits: &[NotificationLimit],
    ) -> Result<Option<Mail>, NotificationError> {
        let mut tx = deployment.begin().await.expect("begin");
        let mail = create_with_limits_in(&mut tx, mail, cause, None, limits).await;
        tx.commit().await.expect("commit");
        mail
    }

    async fn logged_to(deployment: &Deployment, recipient: &str) -> Vec<Notification> {
        let mut tx = deployment.begin().await.expect("begin");
        let rows = app_notifications::list(
            &mut tx,
            app_notifications::Filter::Recipient(recipient),
            100,
        )
        .await
        .expect("listed");
        tx.commit().await.expect("commit");
        rows
    }

    #[tokio::test]
    async fn notifications_refuse_or_suppress_past_a_limit_and_log_who_caused_them() {
        with_each_database(|database| async move {
            let deployment = Deployment::new(database, Role::Server);
            let alice = Uuid::now_v7();
            let community = Uuid::now_v7();
            let invite = |to: &str| mails::invite("en", to, "Alice", "Hidden", "https://x");
            let by_alice = Cause {
                actor_id: Some(alice),
                subject_id: Some(community),
            };
            let limits = [
                limit(
                    "codes",
                    &[mails::SIGN_IN_CODE],
                    Per::Recipient,
                    WhenReached::Refuse,
                ),
                limit(
                    "from_others",
                    &[mails::INVITE],
                    Per::Recipient,
                    WhenReached::Suppress,
                ),
            ];

            for _ in 0..2 {
                let sent = created(&deployment, invite("Bob@Example.com"), by_alice, &limits)
                    .await
                    .expect("logged");
                assert!(sent.is_some(), "within the limit");
            }
            let held = created(&deployment, invite("bob@example.com"), by_alice, &limits)
                .await
                .expect("logged");
            assert_eq!(held, None, "suppressed past the limit");
            let logged = logged_to(&deployment, "bob@example.com").await;
            assert_eq!(logged.len(), 3);
            assert_eq!(logged[0].outcome, app_notifications::OUTCOME_SUPPRESSED);
            assert_eq!(logged[0].actor_id, Some(alice));
            assert_eq!(logged[0].subject_id, Some(community));
            assert_eq!(logged[2].outcome, app_notifications::OUTCOME_SENT);

            for _ in 0..2 {
                let code = mails::sign_in_code("en", "bob@example.com", "123456");
                created(&deployment, code, Cause::default(), &limits)
                    .await
                    .expect("within the limit");
            }
            let code = mails::sign_in_code("en", "bob@example.com", "123456");
            let error = created(&deployment, code, Cause::default(), &limits)
                .await
                .expect_err("refused past the limit");
            assert!(matches!(error, NotificationError::LimitReached(_)));
            let code = mails::sign_in_code("en", "carol@example.com", "123456");
            created(&deployment, code, Cause::default(), &limits)
                .await
                .expect("another address");
        })
        .await;
    }

    #[tokio::test]
    async fn notifications_count_per_actor_and_per_server_across_kinds() {
        with_each_database(|database| async move {
            let deployment = Deployment::new(database, Role::Server);
            let alice = Uuid::now_v7();
            let per_actor = [limit("per_actor", &[], Per::Actor, WhenReached::Refuse)];
            let changed = |to: &str| mails::password_changed("en", to);

            created(
                &deployment,
                changed("a@example.com"),
                Cause::default(),
                &per_actor,
            )
            .await
            .expect("nobody to count");
            for to in ["b@example.com", "c@example.com"] {
                created(&deployment, changed(to), Cause::actor(alice), &per_actor)
                    .await
                    .expect("within the limit");
            }
            let error = created(
                &deployment,
                changed("d@example.com"),
                Cause::actor(alice),
                &per_actor,
            )
            .await
            .expect_err("past the actor's limit");
            assert!(matches!(error, NotificationError::LimitReached(_)));

            let per_server = [limit("per_server", &[], Per::Server, WhenReached::Refuse)];
            let error = created(
                &deployment,
                changed("e@example.com"),
                Cause::default(),
                &per_server,
            )
            .await
            .expect_err("three sent already");
            assert!(matches!(error, NotificationError::LimitReached(_)));
        })
        .await;
    }
}
