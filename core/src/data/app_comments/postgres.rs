//! The `app_comments` table, the counterpart of `sqlite` with native
//! uuid and timestamptz columns.

use chrono::{DateTime, Utc};
use sqlx::{FromRow, PgConnection};
use uuid::Uuid;

use super::Comment;

#[derive(FromRow)]
struct CommentRow {
    id: Uuid,
    post_id: Uuid,
    user_id: Uuid,
    body: String,
    inserted_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
    version: i64,
}

impl From<CommentRow> for Comment {
    fn from(row: CommentRow) -> Comment {
        Comment {
            id: row.id,
            post_id: row.post_id,
            user_id: row.user_id,
            body: row.body,
            inserted_at: row.inserted_at,
            updated_at: row.updated_at,
            version: row.version,
        }
    }
}

macro_rules! select {
    ($($rest:expr),+ $(,)?) => {
        concat!(
            "SELECT id, post_id, user_id, body, inserted_at, updated_at, version FROM app_comments ",
            $($rest),+
        )
    };
}

/// The post's comments, oldest first.
pub async fn list_of_post(
    connection: &mut PgConnection,
    post_id: Uuid,
) -> Result<Vec<Comment>, sqlx::Error> {
    let rows: Vec<CommentRow> =
        sqlx::query_as(select!("WHERE post_id = $1 ORDER BY inserted_at, id"))
            .bind(post_id)
            .fetch_all(connection)
            .await?;
    Ok(rows.into_iter().map(Comment::from).collect())
}

pub async fn get(connection: &mut PgConnection, id: Uuid) -> Result<Option<Comment>, sqlx::Error> {
    let row: Option<CommentRow> = sqlx::query_as(select!("WHERE id = $1"))
        .bind(id)
        .fetch_optional(connection)
        .await?;
    Ok(row.map(Comment::from))
}

pub async fn insert(connection: &mut PgConnection, comment: &Comment) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO app_comments (id, post_id, user_id, body, inserted_at, updated_at, version)
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(comment.id)
    .bind(comment.post_id)
    .bind(comment.user_id)
    .bind(&comment.body)
    .bind(comment.inserted_at)
    .bind(comment.updated_at)
    .bind(comment.version)
    .execute(connection)
    .await?;
    Ok(())
}

pub async fn update(connection: &mut PgConnection, comment: &Comment) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE app_comments SET body = $2, updated_at = $3, version = $4 WHERE id = $1")
        .bind(comment.id)
        .bind(&comment.body)
        .bind(comment.updated_at)
        .bind(comment.version)
        .execute(connection)
        .await?;
    Ok(())
}

pub async fn delete(connection: &mut PgConnection, id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM app_comments WHERE id = $1")
        .bind(id)
        .execute(connection)
        .await?;
    Ok(())
}
