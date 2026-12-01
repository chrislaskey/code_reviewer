//! The `app_notifications` table, the counterpart of `sqlite`.

use chrono::{DateTime, Utc};
use sqlx::{FromRow, PgConnection};
use uuid::Uuid;

use super::{Counted, Notification};

#[derive(FromRow)]
struct NotificationRow {
    id: Uuid,
    kind: String,
    channel: String,
    recipient: Option<String>,
    user_id: Option<Uuid>,
    actor_id: Option<Uuid>,
    subject_id: Option<Uuid>,
    outcome: String,
    inserted_at: DateTime<Utc>,
}

impl From<NotificationRow> for Notification {
    fn from(row: NotificationRow) -> Notification {
        Notification {
            id: row.id,
            kind: row.kind,
            channel: row.channel,
            recipient: row.recipient,
            user_id: row.user_id,
            actor_id: row.actor_id,
            subject_id: row.subject_id,
            outcome: row.outcome,
            inserted_at: row.inserted_at,
        }
    }
}

/// The count's start: sent since $1, of every kind when $2, else of the
/// kinds in $3.
macro_rules! count_sent {
    ($($rest:expr),*) => {
        concat!(
            "SELECT COUNT(*) FROM app_notifications WHERE outcome = 'sent' AND inserted_at > $1 ",
            "AND ($2 OR kind = ANY($3))",
            $($rest),*
        )
    };
}

pub async fn count_sent_since(
    connection: &mut PgConnection,
    counted: Counted<'_>,
    channel: &str,
    kinds: &[String],
    since: DateTime<Utc>,
) -> Result<i64, sqlx::Error> {
    let every_kind = kinds.is_empty();
    match counted {
        Counted::Recipient(recipient) => {
            sqlx::query_scalar(count_sent!(" AND recipient = $4 AND channel = $5"))
                .bind(since)
                .bind(every_kind)
                .bind(kinds)
                .bind(recipient)
                .bind(channel)
                .fetch_one(connection)
                .await
        }
        Counted::User(user_id) => {
            sqlx::query_scalar(count_sent!(" AND user_id = $4 AND channel = $5"))
                .bind(since)
                .bind(every_kind)
                .bind(kinds)
                .bind(user_id)
                .bind(channel)
                .fetch_one(connection)
                .await
        }
        Counted::Actor(actor_id) => {
            sqlx::query_scalar(count_sent!(" AND actor_id = $4 AND channel = $5"))
                .bind(since)
                .bind(every_kind)
                .bind(kinds)
                .bind(actor_id)
                .bind(channel)
                .fetch_one(connection)
                .await
        }
        Counted::Server => {
            sqlx::query_scalar(count_sent!(" AND channel = $4"))
                .bind(since)
                .bind(every_kind)
                .bind(kinds)
                .bind(channel)
                .fetch_one(connection)
                .await
        }
    }
}

pub async fn update_outcome(
    connection: &mut PgConnection,
    id: uuid::Uuid,
    outcome: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE app_notifications SET outcome = $1 WHERE id = $2")
        .bind(outcome)
        .bind(id)
        .execute(connection)
        .await?;
    Ok(())
}

pub async fn list_users_of_channel_since(
    connection: &mut PgConnection,
    channel: &str,
    since: DateTime<Utc>,
) -> Result<Vec<Uuid>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT DISTINCT user_id FROM app_notifications
         WHERE channel = $1 AND inserted_at > $2 AND user_id IS NOT NULL",
    )
    .bind(channel)
    .bind(since)
    .fetch_all(connection)
    .await
}

pub async fn get_latest_to_user_of_kind(
    connection: &mut PgConnection,
    user_id: Uuid,
    kind: &str,
) -> Result<Option<Notification>, sqlx::Error> {
    let row: Option<NotificationRow> = sqlx::query_as(
        "SELECT id, kind, channel, recipient, user_id, actor_id, subject_id, outcome, inserted_at
         FROM app_notifications WHERE user_id = $1 AND kind = $2
         ORDER BY inserted_at DESC, id DESC LIMIT 1",
    )
    .bind(user_id)
    .bind(kind)
    .fetch_optional(connection)
    .await?;
    Ok(row.map(Notification::from))
}

pub async fn list_to_user(
    connection: &mut PgConnection,
    user_id: Uuid,
    limit: i64,
) -> Result<Vec<Notification>, sqlx::Error> {
    let rows: Vec<NotificationRow> = sqlx::query_as(
        "SELECT id, kind, channel, recipient, user_id, actor_id, subject_id, outcome, inserted_at
         FROM app_notifications WHERE user_id = $1 ORDER BY inserted_at DESC, id DESC LIMIT $2",
    )
    .bind(user_id)
    .bind(limit)
    .fetch_all(connection)
    .await?;
    Ok(rows.into_iter().map(Notification::from).collect())
}

pub async fn list_to_recipient(
    connection: &mut PgConnection,
    recipient: &str,
    limit: i64,
) -> Result<Vec<Notification>, sqlx::Error> {
    let rows: Vec<NotificationRow> = sqlx::query_as(
        "SELECT id, kind, channel, recipient, user_id, actor_id, subject_id, outcome, inserted_at
         FROM app_notifications WHERE recipient = $1 ORDER BY inserted_at DESC, id DESC LIMIT $2",
    )
    .bind(recipient)
    .bind(limit)
    .fetch_all(connection)
    .await?;
    Ok(rows.into_iter().map(Notification::from).collect())
}

pub async fn list_all(
    connection: &mut PgConnection,
    limit: i64,
) -> Result<Vec<Notification>, sqlx::Error> {
    let rows: Vec<NotificationRow> = sqlx::query_as(
        "SELECT id, kind, channel, recipient, user_id, actor_id, subject_id, outcome, inserted_at
         FROM app_notifications ORDER BY inserted_at DESC, id DESC LIMIT $1",
    )
    .bind(limit)
    .fetch_all(connection)
    .await?;
    Ok(rows.into_iter().map(Notification::from).collect())
}

pub async fn insert(
    connection: &mut PgConnection,
    notification: &Notification,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO app_notifications
           (id, kind, channel, recipient, user_id, actor_id, subject_id, outcome, inserted_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
    )
    .bind(notification.id)
    .bind(&notification.kind)
    .bind(&notification.channel)
    .bind(&notification.recipient)
    .bind(notification.user_id)
    .bind(notification.actor_id)
    .bind(notification.subject_id)
    .bind(&notification.outcome)
    .bind(notification.inserted_at)
    .execute(connection)
    .await?;
    Ok(())
}

pub async fn delete_inserted_before(
    connection: &mut PgConnection,
    before: DateTime<Utc>,
) -> Result<u64, sqlx::Error> {
    let done = sqlx::query("DELETE FROM app_notifications WHERE inserted_at < $1")
        .bind(before)
        .execute(connection)
        .await?;
    Ok(done.rows_affected())
}
