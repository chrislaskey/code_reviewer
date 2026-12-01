//! The server task that turns changes into notifications, see
//! `docs/design/notifications.md`: it reads the change log,
//! `app_sync_changes`, from where it last stopped, kept in
//! `app_notifications_cursor`, and for each row a notification kind names
//! someone for, writes one row of the log, channel `push`, for each of
//! them. A restart catches up rather than skipping. The cursor is locked
//! in the transaction that writes the rows, so two servers on one
//! database never log the same change twice. The log is what the email
//! digest reads.
//!
//! A push is skipped when the change is older than `STALE_AFTER`, as
//! after a restart; when the person has a stream of updates open on this
//! server, so is in the app; when the server has no push key, they
//! turned push off, `notifications_push`, or they have no phone; and
//! suppressed past a push limit of `core/limits.toml`, channel `push`. A
//! push sent goes out once its row committed, to each of their phones,
//! with the count of what they have not seen as the app's badge. A phone
//! whose service no longer takes its token is forgotten; a push no phone
//! took is logged `failed`.

use std::sync::Arc;

use async_trait::async_trait;
use chrono::{DateTime, Duration, Utc};
use uuid::Uuid;

use crate::accounts::preferences;
use crate::app::identity::APP_NAME;
use crate::app::personal_feed;
use crate::app::server_state::ServerState;
use crate::data::accounts_preferences::{self, NOTIFICATIONS_PUSH, NOTIFICATIONS_PUSH_OFF};
use crate::data::accounts_push_tokens::{self, PushToken};
use crate::data::app_notifications::{self, Notification};
use crate::data::app_notifications_cursor;
use crate::data::app_sync_changes::{self, Change};
use crate::data::app_sync_versions;
use crate::data::app_users::{self, User};
use crate::database::Transaction;
use crate::deployment::{Deployment, now};
use crate::helpers::translations::t;
use crate::limits;
use crate::notifications::{self, CHANNEL_PUSH, NotificationKind, Notified, Sent};
use crate::server_tasks::{ServerTask, TaskFailure};
use crate::services::push::{Push, PushError};
use crate::sync::synced_table::TableError;
use crate::updates::{READ_EVERY, Updates};

/// A change older than this is logged but never pushed.
pub const STALE_AFTER: Duration = Duration::minutes(10);

/// The most changes logged in one transaction.
const CHANGES_PER_READ: i64 = 200;

/// The page a push opens: the personal feed.
const FEED_PATH: &str = "/users/current/feed";

/// The server task, with the streams open on this server, which say who
/// is in the app.
#[derive(Debug)]
pub struct ChangesLogger {
    pub updates: Updates,
}

#[async_trait]
impl ServerTask for ChangesLogger {
    fn name(&self) -> &'static str {
        "notifications_changes_logger"
    }

    async fn run(
        &self,
        deployment: &Deployment,
        _state: &Arc<ServerState>,
    ) -> Result<(), TaskFailure> {
        loop {
            if log_changes(deployment, &self.updates, now()).await? == 0 {
                tokio::time::sleep(READ_EVERY).await;
            }
        }
    }
}

/// A push decided on, sent once its row committed.
struct PushToSend {
    notification_id: Uuid,
    user: User,
    tokens: Vec<PushToken>,
    push: Push,
}

/// Logs the notifications of the changes after the cursor, a batch at
/// most, as of `now`, then sends the pushes: how many changes it read.
/// Before its first read it moves the cursor to the newest change and
/// reads none.
pub async fn log_changes(
    deployment: &Deployment,
    updates: &Updates,
    now: DateTime<Utc>,
) -> Result<usize, sqlx::Error> {
    if !has_unread(deployment).await? {
        return Ok(0);
    }
    let mut tx = deployment.begin().await?;
    let Some(after) = app_notifications_cursor::get_locked(&mut tx).await? else {
        let head = app_sync_versions::get(&mut tx).await?.head;
        app_notifications_cursor::update(&mut tx, head).await?;
        tx.commit().await?;
        return Ok(0);
    };
    let changes = app_sync_changes::list_after(&mut tx, after, CHANGES_PER_READ).await?;
    let Some(last) = changes.last().map(|change| change.global_sync_version) else {
        tx.commit().await?;
        return Ok(0);
    };
    let mut pushes = Vec::new();
    for change in &changes {
        match log_change(&mut tx, deployment, updates, change, now).await {
            Ok(decided) => pushes.extend(decided),
            Err(error) => tracing::warn!(
                table = change.table_name,
                row_id = %change.row_id,
                "the notifications of a change not logged: {error}"
            ),
        }
    }
    app_notifications_cursor::update(&mut tx, last).await?;
    tx.commit().await?;
    for push in pushes {
        if let Err(error) = send(deployment, push).await {
            tracing::warn!("a push not sent: {error}");
        }
    }
    Ok(changes.len())
}

/// Whether the change log has changes after the cursor, read without the
/// write lock, so an idle server never waits for it.
async fn has_unread(deployment: &Deployment) -> Result<bool, sqlx::Error> {
    let mut tx = deployment.database.begin_snapshot().await?;
    let cursor = app_notifications_cursor::get(&mut tx).await?;
    let head = app_sync_versions::get(&mut tx).await?.head;
    tx.commit().await?;
    Ok(cursor.is_none_or(|cursor| cursor < head))
}

/// Logs one row per person each kind names for the change: the pushes
/// to send.
async fn log_change(
    tx: &mut Transaction,
    deployment: &Deployment,
    updates: &Updates,
    change: &Change,
    now: DateTime<Utc>,
) -> Result<Vec<PushToSend>, TableError> {
    let mut pushes = Vec::new();
    for kind in notifications::kinds() {
        if kind.table() != change.table_name {
            continue;
        }
        let Some(notified) = kind.notified_of_row(tx, change.row_id).await? else {
            continue;
        };
        for &user_id in &notified.user_ids {
            let notification_id = Uuid::now_v7();
            let decided = decided_push(
                tx, deployment, updates, kind, &notified, user_id, change, now,
            )
            .await?;
            let outcome = match &decided {
                Decided::Skipped => app_notifications::OUTCOME_SKIPPED,
                Decided::Suppressed => app_notifications::OUTCOME_SUPPRESSED,
                Decided::Sent(_) => app_notifications::OUTCOME_SENT,
            };
            let notification = Notification {
                id: notification_id,
                kind: kind.name().to_string(),
                channel: CHANNEL_PUSH.to_string(),
                recipient: user_id.to_string(),
                actor_id: Some(notified.actor_id),
                subject_id: Some(change.row_id),
                outcome: outcome.to_string(),
                inserted_at: now,
            };
            app_notifications::create(tx, &notification).await?;
            if let Decided::Sent(sending) = decided {
                let Sending { user, tokens, push } = *sending;
                pushes.push(PushToSend {
                    notification_id,
                    user,
                    tokens,
                    push,
                });
            }
        }
    }
    Ok(pushes)
}

/// What becomes of one person's push.
enum Decided {
    Skipped,
    Suppressed,
    Sent(Box<Sending>),
}

/// A push to send: to whom, to which phones, and what it says.
struct Sending {
    user: User,
    tokens: Vec<PushToken>,
    push: Push,
}

#[allow(clippy::too_many_arguments)]
async fn decided_push(
    tx: &mut Transaction,
    deployment: &Deployment,
    updates: &Updates,
    kind: &dyn NotificationKind,
    notified: &Notified,
    user_id: Uuid,
    change: &Change,
    now: DateTime<Utc>,
) -> Result<Decided, sqlx::Error> {
    let stale = now - change.written_at > STALE_AFTER;
    let in_the_app = updates.count_of_user(user_id) > 0;
    if stale || in_the_app || deployment.push.is_none() {
        return Ok(Decided::Skipped);
    }
    let Some(user) = app_users::get(tx, user_id).await? else {
        return Ok(Decided::Skipped);
    };
    let chosen = accounts_preferences::get_by_user_and_key(tx, user_id, NOTIFICATIONS_PUSH)
        .await?
        .and_then(|row| row.value.as_str().map(str::to_string));
    if chosen.as_deref() == Some(NOTIFICATIONS_PUSH_OFF) {
        return Ok(Decided::Skipped);
    }
    let tokens = accounts_push_tokens::list_of_user(tx, user_id).await?;
    if tokens.is_empty() {
        return Ok(Decided::Skipped);
    }
    let recipient = user_id.to_string();
    let sent = Sent {
        channel: CHANNEL_PUSH,
        kind: kind.name(),
        recipient: &recipient,
        actor_id: Some(notified.actor_id),
    };
    if !notifications::reached_in(tx, limits::notifications(), &sent, now)
        .await?
        .is_empty()
    {
        return Ok(Decided::Suppressed);
    }
    let locale = preferences::mail_locale_in(tx, Some(user_id), "en").await?;
    let actor_name = match app_users::get(tx, notified.actor_id).await? {
        Some(actor) => actor.name,
        None => t!(locale, "Someone"),
    };
    let push = Push {
        title: APP_NAME.to_string(),
        body: kind.push_text(locale, &actor_name),
        badge: None,
        thread: kind.name().to_string(),
        path: FEED_PATH.to_string(),
    };
    Ok(Decided::Sent(Box::new(Sending { user, tokens, push })))
}

/// Sends the push to each of the person's phones, with their unseen
/// count as the badge: forgets a token its service no longer takes, and
/// logs the push `failed` when no phone took it.
async fn send(deployment: &Deployment, to_send: PushToSend) -> Result<(), sqlx::Error> {
    let Some(sender) = &deployment.push else {
        return Ok(());
    };
    let PushToSend {
        notification_id,
        user,
        tokens,
        mut push,
    } = to_send;
    push.badge = personal_feed::unseen_count(deployment, &user)
        .await
        .ok()
        .map(|unseen| i64::from(unseen.count));
    let mut taken = false;
    for token in &tokens {
        match sender.send(token, &push).await {
            Ok(()) => taken = true,
            Err(PushError::TokenNotValid(reason)) => {
                tracing::info!(user_id = %user.id, "a phone's push token forgotten: {reason}");
                let mut tx = deployment.begin().await?;
                accounts_push_tokens::delete_by_token(&mut tx, &token.token).await?;
                tx.commit().await?;
            }
            Err(PushError::Failed(reason)) => {
                tracing::warn!(user_id = %user.id, "a push not taken: {reason}");
            }
        }
    }
    if !taken {
        let mut tx = deployment.begin().await?;
        app_notifications::update_outcome(
            &mut tx,
            notification_id,
            app_notifications::OUTCOME_FAILED,
        )
        .await?;
        tx.commit().await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{communities, memberships};
    use crate::database::with_each_database;
    use crate::deployment::Role;
    use crate::sync::test_notes;
    use crate::sync::tests::user_with_token;

    async fn pushes_to(deployment: &Deployment, user_id: Uuid) -> Vec<Notification> {
        let mut tx = deployment.begin().await.expect("begin");
        let rows = app_notifications::list(
            &mut tx,
            app_notifications::Filter::Recipient(&user_id.to_string()),
            100,
        )
        .await
        .expect("listed");
        tx.commit().await.expect("commit");
        rows
    }

    #[tokio::test]
    async fn notifications_changes_logger_logs_each_person_a_row_is_for_once() {
        with_each_database(|database| async move {
            let server = Deployment::new(database, Role::Server);
            let updates = Updates::default();
            let (alice, _) = user_with_token(&server, "alice@example.com").await;
            let (bob, _) = user_with_token(&server, "bob@example.com").await;
            let community = communities::create(
                &server,
                &alice,
                &communities::CommunityNew::public_open("Gardening"),
            )
            .await
            .expect("a community");
            memberships::create(&server, &bob, community.id)
                .await
                .expect("joined");
            let before = test_notes::create(&server, &bob, "Before", Some(community.id))
                .await
                .expect("a note");

            assert_eq!(
                log_changes(&server, &updates, now()).await.expect("logged"),
                0
            );
            assert!(
                pushes_to(&server, alice.id).await.is_empty(),
                "the first read starts at the newest change"
            );

            let note = test_notes::create(&server, &bob, "Hello", Some(community.id))
                .await
                .expect("a note");
            assert!(log_changes(&server, &updates, now()).await.expect("logged") > 0);
            let logged = pushes_to(&server, alice.id).await;
            assert_eq!(logged.len(), 1);
            assert_eq!(logged[0].kind, "note");
            assert_eq!(logged[0].channel, CHANNEL_PUSH);
            assert_eq!(logged[0].actor_id, Some(bob.id));
            assert_eq!(logged[0].subject_id, Some(note.id));
            assert_eq!(logged[0].outcome, app_notifications::OUTCOME_SKIPPED);
            assert!(pushes_to(&server, bob.id).await.is_empty(), "not his own");
            assert_ne!(logged[0].subject_id, Some(before.id));

            assert_eq!(
                log_changes(&server, &updates, now()).await.expect("logged"),
                0
            );
            assert_eq!(pushes_to(&server, alice.id).await.len(), 1, "logged once");
        })
        .await;
    }

    #[tokio::test]
    async fn notifications_changes_logger_pushes_a_phone_unless_its_person_is_in_the_app_or_said_no()
     {
        with_each_database(|database| async move {
            let sender = crate::services::push::PushSender::memory();
            let server = Deployment::new(database, Role::Server).with_push(sender.clone());
            let updates = Updates::default();
            let (alice, alices_sign_in) = user_with_token(&server, "alice@example.com").await;
            let (bob, _) = user_with_token(&server, "bob@example.com").await;
            let (carol, _) = user_with_token(&server, "carol@example.com").await;
            let community = communities::create(
                &server,
                &alice,
                &communities::CommunityNew::public_open("Gardening"),
            )
            .await
            .expect("a community");
            for member in [&bob, &carol] {
                memberships::create(&server, member, community.id)
                    .await
                    .expect("joined");
            }
            let phone = crate::accounts::push_tokens::PushTokenNew {
                platform: "apple".to_string(),
                environment: "sandbox".to_string(),
                token: "alicesphone".to_string(),
            };
            crate::accounts::push_tokens::update(&server, &alices_sign_in, &alice, &phone)
                .await
                .expect("her phone");
            log_changes(&server, &updates, now())
                .await
                .expect("started");

            test_notes::create(&server, &bob, "Hello", Some(community.id))
                .await
                .expect("a note");
            log_changes(&server, &updates, now()).await.expect("logged");
            let sent = sender.sent();
            assert_eq!(sent.len(), 1, "alice's phone; carol has none");
            assert_eq!(sent[0].0, "alicesphone");
            assert_eq!(sent[0].1.body, format!("{} wrote a note", bob.name));
            assert_eq!(sent[0].1.path, "/users/current/feed");
            assert_eq!(pushes_to(&server, alice.id).await[0].outcome, "sent");
            assert_eq!(pushes_to(&server, carol.id).await[0].outcome, "skipped");

            let in_the_app = updates.open(alice.id);
            test_notes::create(&server, &bob, "Again", Some(community.id))
                .await
                .expect("a note");
            log_changes(&server, &updates, now()).await.expect("logged");
            assert_eq!(sender.sent().len(), 1, "she is in the app");
            drop(in_the_app);

            crate::accounts::preferences::update(
                &server,
                &alice,
                NOTIFICATIONS_PUSH,
                serde_json::json!("off"),
            )
            .await
            .expect("no pushes");
            test_notes::create(&server, &bob, "Once more", Some(community.id))
                .await
                .expect("a note");
            log_changes(&server, &updates, now()).await.expect("logged");
            assert_eq!(sender.sent().len(), 1, "she said no");

            let later = now() + STALE_AFTER + Duration::minutes(1);
            crate::accounts::preferences::update(
                &server,
                &alice,
                NOTIFICATIONS_PUSH,
                serde_json::json!("on"),
            )
            .await
            .expect("pushes again");
            test_notes::create(&server, &bob, "Late", Some(community.id))
                .await
                .expect("a note");
            log_changes(&server, &updates, later).await.expect("logged");
            assert_eq!(sender.sent().len(), 1, "too late to push");
        })
        .await;
    }
}
