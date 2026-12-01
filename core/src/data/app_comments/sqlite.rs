//! The `app_comments` table. Ids are UUIDv7 text, as in every SQLite
//! table; the row type here turns them into `Comment`'s `Uuid`.

use chrono::{DateTime, Utc};
use sqlx::{FromRow, SqliteConnection};
use uuid::Uuid;
use uuid::fmt::Hyphenated;

use super::Comment;

#[derive(FromRow)]
struct CommentRow {
    id: Hyphenated,
    post_id: Hyphenated,
    user_id: Hyphenated,
    body: String,
    inserted_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
    version: i64,
    deleted_at: Option<DateTime<Utc>>,
}

impl From<CommentRow> for Comment {
    fn from(row: CommentRow) -> Comment {
        Comment {
            id: row.id.into_uuid(),
            post_id: row.post_id.into_uuid(),
            user_id: row.user_id.into_uuid(),
            body: row.body,
            inserted_at: row.inserted_at,
            updated_at: row.updated_at,
            version: row.version,
            deleted_at: row.deleted_at,
        }
    }
}

macro_rules! select {
    ($($rest:expr),+ $(,)?) => {
        concat!(
            "SELECT id, post_id, user_id, body, inserted_at, updated_at, version, deleted_at FROM app_comments ",
            $($rest),+
        )
    };
}

/// The post's comments, oldest first.
pub async fn list_of_post(
    connection: &mut SqliteConnection,
    post_id: Uuid,
) -> Result<Vec<Comment>, sqlx::Error> {
    let rows: Vec<CommentRow> = sqlx::query_as(select!(
        "WHERE post_id = $1 AND deleted_at IS NULL ORDER BY inserted_at, id"
    ))
    .bind(post_id.hyphenated())
    .fetch_all(connection)
    .await?;
    Ok(rows.into_iter().map(Comment::from).collect())
}

pub async fn get(
    connection: &mut SqliteConnection,
    id: Uuid,
) -> Result<Option<Comment>, sqlx::Error> {
    let row: Option<CommentRow> = sqlx::query_as(select!("WHERE id = $1 AND deleted_at IS NULL"))
        .bind(id.hyphenated())
        .fetch_optional(connection)
        .await?;
    Ok(row.map(Comment::from))
}

pub async fn get_including_deleted(
    connection: &mut SqliteConnection,
    id: Uuid,
) -> Result<Option<Comment>, sqlx::Error> {
    let row: Option<CommentRow> = sqlx::query_as(select!("WHERE id = $1"))
        .bind(id.hyphenated())
        .fetch_optional(connection)
        .await?;
    Ok(row.map(Comment::from))
}

pub async fn list_of_user(
    connection: &mut SqliteConnection,
    user_id: Uuid,
) -> Result<Vec<Comment>, sqlx::Error> {
    let rows: Vec<CommentRow> = sqlx::query_as(select!(
        "WHERE user_id = $1 AND deleted_at IS NULL ORDER BY inserted_at, id"
    ))
    .bind(user_id.hyphenated())
    .fetch_all(connection)
    .await?;
    Ok(rows.into_iter().map(Comment::from).collect())
}

pub async fn list_of_user_deleted_at(
    connection: &mut SqliteConnection,
    user_id: Uuid,
    at: DateTime<Utc>,
) -> Result<Vec<Comment>, sqlx::Error> {
    let rows: Vec<CommentRow> = sqlx::query_as(select!(
        "WHERE user_id = $1 AND deleted_at = $2 ORDER BY inserted_at, id"
    ))
    .bind(user_id.hyphenated())
    .bind(at)
    .fetch_all(connection)
    .await?;
    Ok(rows.into_iter().map(Comment::from).collect())
}

pub async fn insert(
    connection: &mut SqliteConnection,
    comment: &Comment,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO app_comments (id, post_id, user_id, body, inserted_at, updated_at, version)
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(comment.id.hyphenated())
    .bind(comment.post_id.hyphenated())
    .bind(comment.user_id.hyphenated())
    .bind(&comment.body)
    .bind(comment.inserted_at)
    .bind(comment.updated_at)
    .bind(comment.version)
    .execute(connection)
    .await?;
    Ok(())
}

pub async fn update(
    connection: &mut SqliteConnection,
    comment: &Comment,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE app_comments SET body = $2, updated_at = $3, version = $4, deleted_at = $5 WHERE id = $1")
        .bind(comment.id.hyphenated())
        .bind(&comment.body)
        .bind(comment.updated_at)
        .bind(comment.version)
        .bind(comment.deleted_at)
        .execute(connection)
        .await?;
    Ok(())
}

pub async fn delete_deleted_before(
    connection: &mut SqliteConnection,
    before: DateTime<Utc>,
) -> Result<u64, sqlx::Error> {
    let done = sqlx::query("DELETE FROM app_comments WHERE deleted_at < $1")
        .bind(before)
        .execute(connection)
        .await?;
    Ok(done.rows_affected())
}
