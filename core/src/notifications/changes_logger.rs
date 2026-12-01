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
//! No phone can be pushed to yet, so every push is logged skipped; step
//! 3 of the design sends them.

use std::sync::Arc;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::app::server_state::ServerState;
use crate::data::app_notifications::{self, Notification};
use crate::data::app_notifications_cursor;
use crate::data::app_sync_changes::{self, Change};
use crate::data::app_sync_versions;
use crate::database::Transaction;
use crate::deployment::{Deployment, now};
use crate::notifications::{self, CHANNEL_PUSH};
use crate::server_tasks::{ServerTask, TaskFailure};
use crate::updates::READ_EVERY;

/// The most changes logged in one transaction.
const CHANGES_PER_READ: i64 = 200;

/// The server task.
#[derive(Debug)]
pub struct ChangesLogger;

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
            if log_changes(deployment, now()).await? == 0 {
                tokio::time::sleep(READ_EVERY).await;
            }
        }
    }
}

/// Logs the notifications of the changes after the cursor, a batch at
/// most, as of `now`: how many changes it read. Before its first read it
/// moves the cursor to the newest change and reads none.
pub async fn log_changes(
    deployment: &Deployment,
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
    for change in &changes {
        if let Err(error) = log_change(&mut tx, change, now).await {
            tracing::warn!(
                table = change.table_name,
                row_id = %change.row_id,
                "the notifications of a change not logged: {error}"
            );
        }
    }
    app_notifications_cursor::update(&mut tx, last).await?;
    tx.commit().await?;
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

/// Logs one row per person each kind names for the change.
async fn log_change(
    tx: &mut Transaction,
    change: &Change,
    now: DateTime<Utc>,
) -> Result<(), crate::sync::synced_table::TableError> {
    for kind in notifications::kinds() {
        if kind.table() != change.table_name {
            continue;
        }
        let Some(notified) = kind.notified_of_row(tx, change.row_id).await? else {
            continue;
        };
        for user_id in notified.user_ids {
            let notification = Notification {
                id: Uuid::now_v7(),
                kind: kind.name().to_string(),
                channel: CHANNEL_PUSH.to_string(),
                recipient: user_id.to_string(),
                actor_id: Some(notified.actor_id),
                subject_id: Some(change.row_id),
                outcome: app_notifications::OUTCOME_SKIPPED.to_string(),
                inserted_at: now,
            };
            app_notifications::create(tx, &notification).await?;
        }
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

            assert_eq!(log_changes(&server, now()).await.expect("logged"), 0);
            assert!(
                pushes_to(&server, alice.id).await.is_empty(),
                "the first read starts at the newest change"
            );

            let note = test_notes::create(&server, &bob, "Hello", Some(community.id))
                .await
                .expect("a note");
            assert!(log_changes(&server, now()).await.expect("logged") > 0);
            let logged = pushes_to(&server, alice.id).await;
            assert_eq!(logged.len(), 1);
            assert_eq!(logged[0].kind, "note");
            assert_eq!(logged[0].channel, CHANNEL_PUSH);
            assert_eq!(logged[0].actor_id, Some(bob.id));
            assert_eq!(logged[0].subject_id, Some(note.id));
            assert_eq!(logged[0].outcome, app_notifications::OUTCOME_SKIPPED);
            assert!(pushes_to(&server, bob.id).await.is_empty(), "not his own");
            assert_ne!(logged[0].subject_id, Some(before.id));

            assert_eq!(log_changes(&server, now()).await.expect("logged"), 0);
            assert_eq!(pushes_to(&server, alice.id).await.len(), 1, "logged once");
        })
        .await;
    }
}
