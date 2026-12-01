//! The `app_notifications` table. Ids are UUIDv7 text, as in every
//! SQLite table; the row type here turns them into `Notification`'s
//! `Uuid`.

use chrono::{DateTime, Utc};
use sqlx::types::Json;
use sqlx::{FromRow, SqliteConnection};
use uuid::Uuid;
use uuid::fmt::Hyphenated;

use super::{Counted, Notification};

#[derive(FromRow)]
struct NotificationRow {
    id: Hyphenated,
    kind: String,
    channel: String,
    recipient: Option<String>,
    user_id: Option<Hyphenated>,
    actor_id: Option<Hyphenated>,
    subject_id: Option<Hyphenated>,
    outcome: String,
    inserted_at: DateTime<Utc>,
}

impl From<NotificationRow> for Notification {
    fn from(row: NotificationRow) -> Notification {
        Notification {
            id: row.id.into_uuid(),
            kind: row.kind,
            channel: row.channel,
            recipient: row.recipient,
            user_id: row.user_id.map(Hyphenated::into_uuid),
            actor_id: row.actor_id.map(Hyphenated::into_uuid),
            subject_id: row.subject_id.map(Hyphenated::into_uuid),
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
            "AND ($2 OR kind IN (SELECT value FROM json_each($3)))",
            $($rest),*
        )
    };
}

pub async fn count_sent_since(
    connection: &mut SqliteConnection,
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
                .bind(Json(kinds))
                .bind(recipient)
                .bind(channel)
                .fetch_one(connection)
                .await
        }
        Counted::User(user_id) => {
            sqlx::query_scalar(count_sent!(" AND user_id = $4 AND channel = $5"))
                .bind(since)
                .bind(every_kind)
                .bind(Json(kinds))
                .bind(user_id.hyphenated())
                .bind(channel)
                .fetch_one(connection)
                .await
        }
        Counted::Actor(actor_id) => {
            sqlx::query_scalar(count_sent!(" AND actor_id = $4 AND channel = $5"))
                .bind(since)
                .bind(every_kind)
                .bind(Json(kinds))
                .bind(actor_id.hyphenated())
                .bind(channel)
                .fetch_one(connection)
                .await
        }
        Counted::Server => {
            sqlx::query_scalar(count_sent!(" AND channel = $4"))
                .bind(since)
                .bind(every_kind)
                .bind(Json(kinds))
                .bind(channel)
                .fetch_one(connection)
                .await
        }
    }
}

pub async fn update_outcome(
    connection: &mut SqliteConnection,
    id: uuid::Uuid,
    outcome: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE app_notifications SET outcome = $1 WHERE id = $2")
        .bind(outcome)
        .bind(id.hyphenated())
        .execute(connection)
        .await?;
    Ok(())
}

pub async fn list_users_of_channel_since(
    connection: &mut SqliteConnection,
    channel: &str,
    since: DateTime<Utc>,
) -> Result<Vec<Uuid>, sqlx::Error> {
    let users: Vec<Hyphenated> = sqlx::query_scalar(
        "SELECT DISTINCT user_id FROM app_notifications
         WHERE channel = $1 AND inserted_at > $2 AND user_id IS NOT NULL",
    )
    .bind(channel)
    .bind(since)
    .fetch_all(connection)
    .await?;
    Ok(users.into_iter().map(Hyphenated::into_uuid).collect())
}

pub async fn get_latest_to_user_of_kind(
    connection: &mut SqliteConnection,
    user_id: Uuid,
    kind: &str,
) -> Result<Option<Notification>, sqlx::Error> {
    let row: Option<NotificationRow> = sqlx::query_as(
        "SELECT id, kind, channel, recipient, user_id, actor_id, subject_id, outcome, inserted_at
         FROM app_notifications WHERE user_id = $1 AND kind = $2
         ORDER BY inserted_at DESC, id DESC LIMIT 1",
    )
    .bind(user_id.hyphenated())
    .bind(kind)
    .fetch_optional(connection)
    .await?;
    Ok(row.map(Notification::from))
}

pub async fn list_to_user(
    connection: &mut SqliteConnection,
    user_id: Uuid,
    limit: i64,
) -> Result<Vec<Notification>, sqlx::Error> {
    let rows: Vec<NotificationRow> = sqlx::query_as(
        "SELECT id, kind, channel, recipient, user_id, actor_id, subject_id, outcome, inserted_at
         FROM app_notifications WHERE user_id = $1 ORDER BY inserted_at DESC, id DESC LIMIT $2",
    )
    .bind(user_id.hyphenated())
    .bind(limit)
    .fetch_all(connection)
    .await?;
    Ok(rows.into_iter().map(Notification::from).collect())
}

pub async fn list_to_recipient(
    connection: &mut SqliteConnection,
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
    connection: &mut SqliteConnection,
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
    connection: &mut SqliteConnection,
    notification: &Notification,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO app_notifications
           (id, kind, channel, recipient, user_id, actor_id, subject_id, outcome, inserted_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
    )
    .bind(notification.id.hyphenated())
    .bind(&notification.kind)
    .bind(&notification.channel)
    .bind(&notification.recipient)
    .bind(notification.user_id.map(|id| id.hyphenated()))
    .bind(notification.actor_id.map(|id| id.hyphenated()))
    .bind(notification.subject_id.map(|id| id.hyphenated()))
    .bind(&notification.outcome)
    .bind(notification.inserted_at)
    .execute(connection)
    .await?;
    Ok(())
}

pub async fn delete_inserted_before(
    connection: &mut SqliteConnection,
    before: DateTime<Utc>,
) -> Result<u64, sqlx::Error> {
    let done = sqlx::query("DELETE FROM app_notifications WHERE inserted_at < $1")
        .bind(before)
        .execute(connection)
        .await?;
    Ok(done.rows_affected())
}
