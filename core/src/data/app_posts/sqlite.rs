//! The `app_posts` table. Ids are UUIDv7 text, so the file reads well in
//! the sqlite3 shell; the row type here turns them into `Post`'s `Uuid`.
//! What a user sees is one predicate, `visible_to!`, for every read.

use chrono::{DateTime, Utc};
use sqlx::types::Json;
use sqlx::{FromRow, SqliteConnection};
use uuid::Uuid;
use uuid::fmt::Hyphenated;

use super::Post;
use crate::sync::VersionRange;

#[derive(FromRow)]
struct PostRow {
    id: Hyphenated,
    user_id: Hyphenated,
    body: String,
    inserted_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
    version: i64,
    global_sync_version: Option<i64>,
    deleted_at: Option<DateTime<Utc>>,
    deleted_by_id: Option<Hyphenated>,
}

impl From<PostRow> for Post {
    fn from(row: PostRow) -> Post {
        Post {
            id: row.id.into_uuid(),
            user_id: row.user_id.into_uuid(),
            body: row.body,
            inserted_at: row.inserted_at,
            updated_at: row.updated_at,
            version: row.version,
            global_sync_version: row.global_sync_version,
            deleted_at: row.deleted_at,
            deleted_by_id: row.deleted_by_id.map(Hyphenated::into_uuid),
        }
    }
}

macro_rules! select {
    ($($rest:expr),+ $(,)?) => {
        concat!(
            "SELECT id, user_id, body, inserted_at, updated_at, version, global_sync_version, deleted_at, deleted_by_id FROM app_posts ",
            $($rest),+
        )
    };
}

/// The posts the user, `$1`, sees: their own, and every post in a
/// community they are a live member of.
macro_rules! visible_to {
    () => {
        "(user_id = $1 OR id IN (
            SELECT pc.post_id FROM app_posts_communities pc
            WHERE pc.deleted_at IS NULL AND pc.community_id IN (SELECT community_id FROM app_users_communities WHERE user_id = $1 AND deleted_at IS NULL)))"
    };
}

/// Rows in the community `$n` when it is given, through a live row of
/// `app_posts_communities` in a community the user, `$1`, is a live member of;
/// every row when it is null.
macro_rules! in_community {
    ($n:literal) => {
        concat!(
            "(", $n, " IS NULL OR id IN (SELECT link.post_id FROM app_posts_communities link WHERE link.deleted_at IS NULL AND link.community_id = ", $n, "",
            " AND link.community_id IN (SELECT community_id FROM app_users_communities WHERE user_id = $1 AND deleted_at IS NULL)))"
        )
    };
}

/// The user's own posts, not deleted, oldest first.
pub async fn list_live_of_user(
    connection: &mut SqliteConnection,
    user_id: Uuid,
) -> Result<Vec<Post>, sqlx::Error> {
    let rows: Vec<PostRow> = sqlx::query_as(select!(
        "WHERE deleted_at IS NULL AND user_id = $1 ORDER BY inserted_at, id"
    ))
    .bind(user_id.hyphenated())
    .fetch_all(connection)
    .await?;
    Ok(rows.into_iter().map(Post::from).collect())
}

/// The posts the user sees, not deleted, newest first.
pub async fn list_visible(
    connection: &mut SqliteConnection,
    user_id: Uuid,
    community_id: Option<Uuid>,
) -> Result<Vec<Post>, sqlx::Error> {
    let rows: Vec<PostRow> = sqlx::query_as(select!(
        "WHERE deleted_at IS NULL AND ",
        visible_to!(),
        " AND ",
        in_community!("$2"),
        " ORDER BY inserted_at DESC, id DESC"
    ))
    .bind(user_id.hyphenated())
    .bind(community_id.map(|id| id.hyphenated()))
    .fetch_all(connection)
    .await?;
    Ok(rows.into_iter().map(Post::from).collect())
}

/// Removes every post the user does not own and no longer sees, on a
/// device after a pull; the rows under them go through the foreign
/// keys. Returns how many went.
pub async fn delete_unreachable(
    connection: &mut SqliteConnection,
    user_id: Uuid,
) -> Result<u64, sqlx::Error> {
    let result = sqlx::query(concat!(
        "DELETE FROM app_posts WHERE user_id != $1 AND NOT ",
        visible_to!()
    ))
    .bind(user_id.hyphenated())
    .execute(connection)
    .await?;
    Ok(result.rows_affected())
}

/// The row by its id, deleted or not, whoever sees it.
pub async fn get(connection: &mut SqliteConnection, id: Uuid) -> Result<Option<Post>, sqlx::Error> {
    let row: Option<PostRow> = sqlx::query_as(select!("WHERE id = $1"))
        .bind(id.hyphenated())
        .fetch_optional(connection)
        .await?;
    Ok(row.map(Post::from))
}

/// The row by its id, deleted or not, if the user sees it.
pub async fn get_visible(
    connection: &mut SqliteConnection,
    user_id: Uuid,
    id: Uuid,
) -> Result<Option<Post>, sqlx::Error> {
    let row: Option<PostRow> = sqlx::query_as(select!("WHERE id = $2 AND ", visible_to!()))
        .bind(user_id.hyphenated())
        .bind(id.hyphenated())
        .fetch_optional(connection)
        .await?;
    Ok(row.map(Post::from))
}

/// The rows the server wrote after the cursor that the user sees, in
/// cursor order, deleted or not: a page of a pull.
pub async fn list_synced_after(
    connection: &mut SqliteConnection,
    user_id: Uuid,
    range: &VersionRange,
    limit: usize,
) -> Result<Vec<Post>, sqlx::Error> {
    let rows: Vec<PostRow> = sqlx::query_as(select!(
        "WHERE global_sync_version > $2 AND global_sync_version <= $3 AND ",
        visible_to!(),
        " ORDER BY global_sync_version LIMIT $4"
    ))
    .bind(user_id.hyphenated())
    .bind(range.after)
    .bind(range.through)
    .bind(i64::try_from(limit).unwrap_or(i64::MAX))
    .fetch_all(connection)
    .await?;
    Ok(rows.into_iter().map(Post::from).collect())
}

pub async fn insert(connection: &mut SqliteConnection, post: &Post) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO app_posts (id, user_id, body, inserted_at, updated_at, version, global_sync_version, deleted_at, deleted_by_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
    )
    .bind(post.id.hyphenated())
    .bind(post.user_id.hyphenated())
    .bind(&post.body)
    .bind(post.inserted_at)
    .bind(post.updated_at)
    .bind(post.version)
    .bind(post.global_sync_version)
    .bind(post.deleted_at)
    .bind(post.deleted_by_id.map(Uuid::hyphenated))
    .execute(connection)
    .await?;
    Ok(())
}

/// Writes the post over its row; false when there is no such row.
pub async fn update(connection: &mut SqliteConnection, post: &Post) -> Result<bool, sqlx::Error> {
    let result = sqlx::query(
        "UPDATE app_posts SET body = $2, updated_at = $3, version = $4, global_sync_version = $5, deleted_at = $6, deleted_by_id = $7
         WHERE id = $1",
    )
    .bind(post.id.hyphenated())
    .bind(&post.body)
    .bind(post.updated_at)
    .bind(post.version)
    .bind(post.global_sync_version)
    .bind(post.deleted_at)
    .bind(post.deleted_by_id.map(Uuid::hyphenated))
    .execute(connection)
    .await?;
    Ok(result.rows_affected() == 1)
}

/// Writes the server's row over the device's, or inserts it.
pub async fn upsert(connection: &mut SqliteConnection, post: &Post) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO app_posts (id, user_id, body, inserted_at, updated_at, version, global_sync_version, deleted_at, deleted_by_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
         ON CONFLICT (id) DO UPDATE SET
           user_id = excluded.user_id, body = excluded.body, inserted_at = excluded.inserted_at,
           updated_at = excluded.updated_at, version = excluded.version, global_sync_version = excluded.global_sync_version,
           deleted_at = excluded.deleted_at, deleted_by_id = excluded.deleted_by_id",
    )
    .bind(post.id.hyphenated())
    .bind(post.user_id.hyphenated())
    .bind(&post.body)
    .bind(post.inserted_at)
    .bind(post.updated_at)
    .bind(post.version)
    .bind(post.global_sync_version)
    .bind(post.deleted_at)
    .bind(post.deleted_by_id.map(Uuid::hyphenated))
    .execute(connection)
    .await?;
    Ok(())
}

/// Removes the row itself, when a device's create was refused by the
/// server; a delete the person makes is a soft delete, see `posts::delete`.
pub async fn delete_row(connection: &mut SqliteConnection, id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM app_posts WHERE id = $1")
        .bind(id.hyphenated())
        .execute(connection)
        .await?;
    Ok(())
}

pub async fn list_of_user_deleted_at(
    connection: &mut SqliteConnection,
    user_id: Uuid,
    deleted_at: DateTime<Utc>,
) -> Result<Vec<Post>, sqlx::Error> {
    let rows: Vec<PostRow> = sqlx::query_as(select!(
        "WHERE user_id = $1 AND deleted_at = $2 ORDER BY inserted_at, id"
    ))
    .bind(user_id.hyphenated())
    .bind(deleted_at)
    .fetch_all(connection)
    .await?;
    Ok(rows.into_iter().map(Post::from).collect())
}

/// The live posts of these ids, in no order.
pub async fn list_live_by_ids(
    connection: &mut SqliteConnection,
    ids: &[Uuid],
) -> Result<Vec<Post>, sqlx::Error> {
    let rows: Vec<PostRow> = sqlx::query_as(select!(
        "WHERE deleted_at IS NULL AND id IN (SELECT value FROM json_each($1))"
    ))
    .bind(Json(
        ids.iter()
            .map(|id| id.hyphenated().to_string())
            .collect::<Vec<String>>(),
    ))
    .fetch_all(connection)
    .await?;
    Ok(rows.into_iter().map(Post::from).collect())
}
