//! The `app_comments` table. Ids are UUIDv7 text, as in every SQLite
//! table; the row type here turns them into `Comment`'s `Uuid`.

use chrono::{DateTime, Utc};
use sqlx::{FromRow, SqliteConnection};
use uuid::Uuid;
use uuid::fmt::Hyphenated;

use super::Comment;
use crate::helpers::search::Before;

#[derive(FromRow)]
struct CommentRow {
    id: Hyphenated,
    post_id: Hyphenated,
    community_id: Hyphenated,
    user_id: Hyphenated,
    users_communities_id: Hyphenated,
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
            community_id: row.community_id.into_uuid(),
            user_id: row.user_id.into_uuid(),
            users_communities_id: row.users_communities_id.into_uuid(),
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
            "SELECT id, post_id, community_id, user_id, users_communities_id, body, inserted_at, updated_at, version, deleted_at FROM app_comments ",
            $($rest),+
        )
    };
}

/// The comments the user, `$1`, sees: in a community they are a live
/// member of, while the post is in it.
macro_rules! visible_to {
    () => {
        "community_id IN (SELECT community_id FROM app_users_communities WHERE user_id = $1 AND deleted_at IS NULL)
         AND EXISTS (SELECT 1 FROM app_posts_communities
                     WHERE app_posts_communities.post_id = app_comments.post_id
                       AND app_posts_communities.community_id = app_comments.community_id
                       AND app_posts_communities.deleted_at IS NULL)"
    };
}

/// The post's comments the user sees, oldest first.
pub async fn list_of_post_visible_to(
    connection: &mut SqliteConnection,
    user_id: Uuid,
    post_id: Uuid,
    community_id: Option<Uuid>,
) -> Result<Vec<Comment>, sqlx::Error> {
    let rows: Vec<CommentRow> = sqlx::query_as(select!(
        "WHERE post_id = $2 AND deleted_at IS NULL AND ",
        "($3 IS NULL OR community_id = $3) AND ",
        visible_to!(),
        " ORDER BY inserted_at, id"
    ))
    .bind(user_id.hyphenated())
    .bind(post_id.hyphenated())
    .bind(community_id.map(|id| id.hyphenated()))
    .fetch_all(connection)
    .await?;
    Ok(rows.into_iter().map(Comment::from).collect())
}

/// Whether the user sees a comment on the post in the community.
pub async fn is_visible_to(
    connection: &mut SqliteConnection,
    user_id: Uuid,
    post_id: Uuid,
    community_id: Uuid,
) -> Result<bool, sqlx::Error> {
    let visible: bool = sqlx::query_scalar(concat!(
        "SELECT EXISTS (SELECT 1 FROM app_comments WHERE post_id = $2 AND community_id = $3 AND ",
        visible_to!(),
        ")"
    ))
    .bind(user_id.hyphenated())
    .bind(post_id.hyphenated())
    .bind(community_id.hyphenated())
    .fetch_one(connection)
    .await?;
    Ok(visible)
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

pub async fn list_live_of_membership(
    connection: &mut SqliteConnection,
    membership_id: Uuid,
) -> Result<Vec<Comment>, sqlx::Error> {
    let rows: Vec<CommentRow> = sqlx::query_as(select!(
        "WHERE users_communities_id = $1 AND deleted_at IS NULL ORDER BY inserted_at, id"
    ))
    .bind(membership_id.hyphenated())
    .fetch_all(connection)
    .await?;
    Ok(rows.into_iter().map(Comment::from).collect())
}

pub async fn list_of_membership_deleted_at(
    connection: &mut SqliteConnection,
    membership_id: Uuid,
    at: DateTime<Utc>,
) -> Result<Vec<Comment>, sqlx::Error> {
    let rows: Vec<CommentRow> = sqlx::query_as(select!(
        "WHERE users_communities_id = $1 AND deleted_at = $2 ORDER BY inserted_at, id"
    ))
    .bind(membership_id.hyphenated())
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
        "INSERT INTO app_comments (id, post_id, community_id, user_id, users_communities_id, body, inserted_at, updated_at, version)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
    )
    .bind(comment.id.hyphenated())
    .bind(comment.post_id.hyphenated())
    .bind(comment.community_id.hyphenated())
    .bind(comment.user_id.hyphenated())
    .bind(comment.users_communities_id.hyphenated())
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

/// The live comments written in the community on live posts still in it, newest first, before the cursor, at most `limit`.
pub async fn list_live_in_community_before(
    connection: &mut SqliteConnection,
    community_id: Uuid,
    before: Option<Before>,
    limit: usize,
) -> Result<Vec<Comment>, sqlx::Error> {
    let rows: Vec<CommentRow> = sqlx::query_as(select!(
        "WHERE community_id = $1 AND deleted_at IS NULL
           AND EXISTS (SELECT 1 FROM app_posts_communities pc JOIN app_posts p ON p.id = pc.post_id WHERE pc.post_id = app_comments.post_id AND pc.community_id = app_comments.community_id AND pc.deleted_at IS NULL AND p.deleted_at IS NULL)
           AND ($2 IS NULL OR inserted_at < $2 OR (inserted_at = $2 AND id < $3))
         ORDER BY inserted_at DESC, id DESC LIMIT $4"
    ))
    .bind(community_id.hyphenated())
    .bind(before.map(|before| before.at))
    .bind(before.map(|before| before.id).map(Uuid::hyphenated))
    .bind(i64::try_from(limit).unwrap_or(i64::MAX))
    .fetch_all(connection)
    .await?;
    Ok(rows.into_iter().map(Comment::from).collect())
}

/// The live comments of others on the user's live posts, in the communities the user is a live member of while the post is in them, newest first, before the cursor, at most `limit`.
pub async fn list_live_by_others_on_posts_of_user_before(
    connection: &mut SqliteConnection,
    user_id: Uuid,
    before: Option<Before>,
    limit: usize,
) -> Result<Vec<Comment>, sqlx::Error> {
    let rows: Vec<CommentRow> = sqlx::query_as(select!(
        "WHERE deleted_at IS NULL AND user_id <> $1
           AND community_id IN (SELECT community_id FROM app_users_communities WHERE user_id = $1 AND deleted_at IS NULL)
           AND EXISTS (SELECT 1 FROM app_posts_communities pc JOIN app_posts p ON p.id = pc.post_id WHERE pc.post_id = app_comments.post_id AND pc.community_id = app_comments.community_id AND pc.deleted_at IS NULL AND p.deleted_at IS NULL AND p.user_id = $1)
           AND ($2 IS NULL OR inserted_at < $2 OR (inserted_at = $2 AND id < $3))
         ORDER BY inserted_at DESC, id DESC LIMIT $4"
    ))
    .bind(user_id.hyphenated())
    .bind(before.map(|before| before.at))
    .bind(before.map(|before| before.id).map(Uuid::hyphenated))
    .bind(i64::try_from(limit).unwrap_or(i64::MAX))
    .fetch_all(connection)
    .await?;
    Ok(rows.into_iter().map(Comment::from).collect())
}
