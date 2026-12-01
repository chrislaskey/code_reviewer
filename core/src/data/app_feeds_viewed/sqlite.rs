//! The `app_feeds_viewed` table. Ids are UUIDv7 text; the row type here
//! turns them and the feed's name into `FeedViewed`'s types.

use chrono::{DateTime, Utc};
use sqlx::{FromRow, SqliteConnection};
use uuid::Uuid;
use uuid::fmt::Hyphenated;

use super::{Feed, FeedViewed};
use crate::sync::VersionRange;

#[derive(FromRow)]
struct FeedViewedRow {
    id: Hyphenated,
    user_id: Hyphenated,
    feed: String,
    community_id: Option<Hyphenated>,
    viewed_until: DateTime<Utc>,
    inserted_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
    version: i64,
    global_sync_version: Option<i64>,
    deleted_at: Option<DateTime<Utc>>,
    deleted_by_id: Option<Hyphenated>,
}

impl TryFrom<FeedViewedRow> for FeedViewed {
    type Error = sqlx::Error;

    fn try_from(row: FeedViewedRow) -> Result<FeedViewed, sqlx::Error> {
        let feed = Feed::from_name(&row.feed).ok_or_else(|| sqlx::Error::ColumnDecode {
            index: "feed".to_string(),
            source: format!("unknown feed: {}", row.feed).into(),
        })?;
        Ok(FeedViewed {
            id: row.id.into_uuid(),
            user_id: row.user_id.into_uuid(),
            feed,
            community_id: row.community_id.map(Hyphenated::into_uuid),
            viewed_until: row.viewed_until,
            inserted_at: row.inserted_at,
            updated_at: row.updated_at,
            version: row.version,
            global_sync_version: row.global_sync_version,
            deleted_at: row.deleted_at,
            deleted_by_id: row.deleted_by_id.map(Hyphenated::into_uuid),
        })
    }
}

fn rows_into(rows: Vec<FeedViewedRow>) -> Result<Vec<FeedViewed>, sqlx::Error> {
    rows.into_iter().map(FeedViewed::try_from).collect()
}

macro_rules! select {
    ($($rest:expr),+ $(,)?) => {
        concat!(
            "SELECT id, user_id, feed, community_id, viewed_until, inserted_at, updated_at, version, global_sync_version, deleted_at, deleted_by_id FROM app_feeds_viewed ",
            $($rest),+
        )
    };
}

/// The row by its id, deleted or not.
pub async fn get(
    connection: &mut SqliteConnection,
    id: Uuid,
) -> Result<Option<FeedViewed>, sqlx::Error> {
    let row: Option<FeedViewedRow> = sqlx::query_as(select!("WHERE id = $1"))
        .bind(id.hyphenated())
        .fetch_optional(connection)
        .await?;
    row.map(FeedViewed::try_from).transpose()
}

/// The user's row for the feed, deleted or not.
pub async fn get_by_user_and_feed(
    connection: &mut SqliteConnection,
    user_id: Uuid,
    feed: Feed,
    community_id: Option<Uuid>,
) -> Result<Option<FeedViewed>, sqlx::Error> {
    let row: Option<FeedViewedRow> = sqlx::query_as(select!(
        "WHERE user_id = $1 AND feed = $2 AND community_id IS $3"
    ))
    .bind(user_id.hyphenated())
    .bind(feed.as_str())
    .bind(community_id.map(Uuid::hyphenated))
    .fetch_optional(connection)
    .await?;
    row.map(FeedViewed::try_from).transpose()
}

/// The user's live rows, by feed and community.
pub async fn list_by_user(
    connection: &mut SqliteConnection,
    user_id: Uuid,
) -> Result<Vec<FeedViewed>, sqlx::Error> {
    let rows: Vec<FeedViewedRow> = sqlx::query_as(select!(
        "WHERE user_id = $1 AND deleted_at IS NULL ORDER BY feed, community_id"
    ))
    .bind(user_id.hyphenated())
    .fetch_all(connection)
    .await?;
    rows_into(rows)
}

/// The user's rows the server wrote after the cursor, in cursor order.
pub async fn list_synced_after(
    connection: &mut SqliteConnection,
    user_id: Uuid,
    range: &VersionRange,
    limit: usize,
) -> Result<Vec<FeedViewed>, sqlx::Error> {
    let rows: Vec<FeedViewedRow> = sqlx::query_as(select!(
        "WHERE global_sync_version > $2 AND global_sync_version <= $3 AND user_id = $1
         ORDER BY global_sync_version LIMIT $4"
    ))
    .bind(user_id.hyphenated())
    .bind(range.after)
    .bind(range.through)
    .bind(i64::try_from(limit).unwrap_or(i64::MAX))
    .fetch_all(connection)
    .await?;
    rows_into(rows)
}

pub async fn insert(
    connection: &mut SqliteConnection,
    viewed: &FeedViewed,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO app_feeds_viewed (id, user_id, feed, community_id, viewed_until, inserted_at, updated_at, version, global_sync_version, deleted_at, deleted_by_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)",
    )
    .bind(viewed.id.hyphenated())
    .bind(viewed.user_id.hyphenated())
    .bind(viewed.feed.as_str())
    .bind(viewed.community_id.map(Uuid::hyphenated))
    .bind(viewed.viewed_until)
    .bind(viewed.inserted_at)
    .bind(viewed.updated_at)
    .bind(viewed.version)
    .bind(viewed.global_sync_version)
    .bind(viewed.deleted_at)
    .bind(viewed.deleted_by_id.map(Uuid::hyphenated))
    .execute(connection)
    .await?;
    Ok(())
}

/// Writes the time an event may change, with the sync columns.
pub async fn update(
    connection: &mut SqliteConnection,
    viewed: &FeedViewed,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE app_feeds_viewed SET viewed_until = $2, updated_at = $3, version = $4, global_sync_version = $5
         WHERE id = $1",
    )
    .bind(viewed.id.hyphenated())
    .bind(viewed.viewed_until)
    .bind(viewed.updated_at)
    .bind(viewed.version)
    .bind(viewed.global_sync_version)
    .execute(connection)
    .await?;
    Ok(())
}

pub async fn upsert(
    connection: &mut SqliteConnection,
    viewed: &FeedViewed,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO app_feeds_viewed (id, user_id, feed, community_id, viewed_until, inserted_at, updated_at, version, global_sync_version, deleted_at, deleted_by_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
         ON CONFLICT (id) DO UPDATE SET
           user_id = excluded.user_id, feed = excluded.feed, community_id = excluded.community_id,
           viewed_until = excluded.viewed_until,
           inserted_at = excluded.inserted_at, updated_at = excluded.updated_at,
           version = excluded.version, global_sync_version = excluded.global_sync_version,
           deleted_at = excluded.deleted_at, deleted_by_id = excluded.deleted_by_id",
    )
    .bind(viewed.id.hyphenated())
    .bind(viewed.user_id.hyphenated())
    .bind(viewed.feed.as_str())
    .bind(viewed.community_id.map(Uuid::hyphenated))
    .bind(viewed.viewed_until)
    .bind(viewed.inserted_at)
    .bind(viewed.updated_at)
    .bind(viewed.version)
    .bind(viewed.global_sync_version)
    .bind(viewed.deleted_at)
    .bind(viewed.deleted_by_id.map(Uuid::hyphenated))
    .execute(connection)
    .await?;
    Ok(())
}

pub async fn delete(connection: &mut SqliteConnection, id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM app_feeds_viewed WHERE id = $1")
        .bind(id.hyphenated())
        .execute(connection)
        .await?;
    Ok(())
}

pub async fn delete_of_user(
    connection: &mut SqliteConnection,
    user_id: Uuid,
) -> Result<u64, sqlx::Error> {
    let result = sqlx::query("DELETE FROM app_feeds_viewed WHERE user_id = $1")
        .bind(user_id.hyphenated())
        .execute(connection)
        .await?;
    Ok(result.rows_affected())
}
