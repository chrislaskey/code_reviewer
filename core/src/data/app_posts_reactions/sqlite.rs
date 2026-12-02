//! The `app_posts_reactions` table: a person's reaction to a post in a
//! community, see `posts_reactions`.

use chrono::{DateTime, Utc};
use sqlx::types::Json;
use sqlx::{FromRow, SqliteConnection};
use uuid::Uuid;
use uuid::fmt::Hyphenated;

use super::PostReaction;
use crate::helpers::search::Before;
use crate::sync::VersionRange;

#[derive(FromRow)]
struct PostReactionRow {
    id: Hyphenated,
    post_id: Hyphenated,
    community_id: Hyphenated,
    user_id: Hyphenated,
    users_communities_id: Hyphenated,
    emoji: Option<String>,
    file_id: Option<Hyphenated>,
    inserted_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
    version: i64,
    global_sync_version: Option<i64>,
    deleted_at: Option<DateTime<Utc>>,
    deleted_by_id: Option<Hyphenated>,
}

impl From<PostReactionRow> for PostReaction {
    fn from(row: PostReactionRow) -> PostReaction {
        PostReaction {
            id: row.id.into_uuid(),
            post_id: row.post_id.into_uuid(),
            community_id: row.community_id.into_uuid(),
            user_id: row.user_id.into_uuid(),
            users_communities_id: row.users_communities_id.into_uuid(),
            emoji: row.emoji,
            file_id: row.file_id.map(Hyphenated::into_uuid),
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
            "SELECT id, post_id, community_id, user_id, users_communities_id, emoji, file_id, inserted_at, updated_at, version, global_sync_version, deleted_at, deleted_by_id FROM app_posts_reactions ",
            $($rest),+
        )
    };
}

/// The rows the user, `$1`, sees: their own, and every one in a
/// community they are a live member of.
macro_rules! visible_to {
    () => {
        "(user_id = $1 OR community_id IN (SELECT community_id FROM app_users_communities WHERE user_id = $1 AND deleted_at IS NULL))"
    };
}

/// The row by its id, deleted or not.
pub async fn get(
    connection: &mut SqliteConnection,
    id: Uuid,
) -> Result<Option<PostReaction>, sqlx::Error> {
    let row: Option<PostReactionRow> = sqlx::query_as(select!("WHERE id = $1"))
        .bind(id.hyphenated())
        .fetch_optional(connection)
        .await?;
    Ok(row.map(PostReaction::from))
}

/// The person's row for the same reaction to the post in the community,
/// deleted or not.
pub async fn get_same(
    connection: &mut SqliteConnection,
    row: &PostReaction,
) -> Result<Option<PostReaction>, sqlx::Error> {
    let row: Option<PostReactionRow> = sqlx::query_as(select!(
        "WHERE post_id = $1 AND community_id = $2 AND user_id = $3 AND emoji IS $4 AND file_id IS $5"
    ))
    .bind(row.post_id.hyphenated())
    .bind(row.community_id.hyphenated())
    .bind(row.user_id.hyphenated())
    .bind(row.emoji.as_deref())
    .bind(row.file_id.map(Uuid::hyphenated))
    .fetch_optional(connection)
    .await?;
    Ok(row.map(PostReaction::from))
}

/// The live rows of the posts the user sees: in a community they are a
/// live member of, while the post is in it. Newest first.
pub async fn list_live_of_posts_visible_to(
    connection: &mut SqliteConnection,
    user_id: Uuid,
    post_ids: &[Uuid],
    community_id: Option<Uuid>,
) -> Result<Vec<PostReaction>, sqlx::Error> {
    let rows: Vec<PostReactionRow> = sqlx::query_as(select!(
        "WHERE deleted_at IS NULL AND post_id IN (SELECT value FROM json_each($2))
           AND community_id IN (SELECT community_id FROM app_users_communities WHERE user_id = $1 AND deleted_at IS NULL)
           AND EXISTS (SELECT 1 FROM app_posts_communities
                       WHERE app_posts_communities.post_id = app_posts_reactions.post_id
                         AND app_posts_communities.community_id = app_posts_reactions.community_id
                         AND app_posts_communities.deleted_at IS NULL)
           AND ($3 IS NULL OR community_id = $3)
         ORDER BY inserted_at DESC, id DESC"
    ))
    .bind(user_id.hyphenated())
    .bind(Json(
        post_ids
            .iter()
            .map(|id| id.hyphenated().to_string())
            .collect::<Vec<String>>(),
    ))
    .bind(community_id.map(|id| id.hyphenated()))
    .fetch_all(connection)
    .await?;
    Ok(rows.into_iter().map(PostReaction::from).collect())
}

/// The live rows given under the membership.
pub async fn list_live_of_membership(
    connection: &mut SqliteConnection,
    membership_id: Uuid,
) -> Result<Vec<PostReaction>, sqlx::Error> {
    let rows: Vec<PostReactionRow> = sqlx::query_as(select!(
        "WHERE users_communities_id = $1 AND deleted_at IS NULL ORDER BY inserted_at, id"
    ))
    .bind(membership_id.hyphenated())
    .fetch_all(connection)
    .await?;
    Ok(rows.into_iter().map(PostReaction::from).collect())
}

/// The rows under the membership deleted at the moment it was.
pub async fn list_of_membership_deleted_at(
    connection: &mut SqliteConnection,
    membership_id: Uuid,
    deleted_at: DateTime<Utc>,
) -> Result<Vec<PostReaction>, sqlx::Error> {
    let rows: Vec<PostReactionRow> = sqlx::query_as(select!(
        "WHERE users_communities_id = $1 AND deleted_at = $2 ORDER BY inserted_at, id"
    ))
    .bind(membership_id.hyphenated())
    .bind(deleted_at)
    .fetch_all(connection)
    .await?;
    Ok(rows.into_iter().map(PostReaction::from).collect())
}

/// The rows the server wrote after the cursor that the user sees, in
/// cursor order, deleted or not: a page of a pull.
pub async fn list_synced_after(
    connection: &mut SqliteConnection,
    user_id: Uuid,
    range: &VersionRange,
    limit: usize,
) -> Result<Vec<PostReaction>, sqlx::Error> {
    let rows: Vec<PostReactionRow> = sqlx::query_as(select!(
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
    Ok(rows.into_iter().map(PostReaction::from).collect())
}

/// The live rows of the community after the cursor, in cursor order: a
/// page of a backfill.
pub async fn list_live_of_community_after(
    connection: &mut SqliteConnection,
    community_id: Uuid,
    range: &VersionRange,
    limit: usize,
) -> Result<Vec<PostReaction>, sqlx::Error> {
    let rows: Vec<PostReactionRow> = sqlx::query_as(select!(
        "WHERE community_id = $1 AND deleted_at IS NULL
           AND global_sync_version > $2 AND global_sync_version <= $3
         ORDER BY global_sync_version LIMIT $4"
    ))
    .bind(community_id.hyphenated())
    .bind(range.after)
    .bind(range.through)
    .bind(i64::try_from(limit).unwrap_or(i64::MAX))
    .fetch_all(connection)
    .await?;
    Ok(rows.into_iter().map(PostReaction::from).collect())
}

/// The user's rows, live or not, oldest first.
pub async fn list_of_user(
    connection: &mut SqliteConnection,
    user_id: Uuid,
) -> Result<Vec<PostReaction>, sqlx::Error> {
    let rows: Vec<PostReactionRow> =
        sqlx::query_as(select!("WHERE user_id = $1 ORDER BY inserted_at, id"))
            .bind(user_id.hyphenated())
            .fetch_all(connection)
            .await?;
    Ok(rows.into_iter().map(PostReaction::from).collect())
}

pub async fn insert(
    connection: &mut SqliteConnection,
    row: &PostReaction,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO app_posts_reactions (id, post_id, community_id, user_id, users_communities_id, emoji, file_id, inserted_at, updated_at, version, global_sync_version, deleted_at, deleted_by_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)",
    )
    .bind(row.id.hyphenated())
    .bind(row.post_id.hyphenated())
    .bind(row.community_id.hyphenated())
    .bind(row.user_id.hyphenated())
    .bind(row.users_communities_id.hyphenated())
    .bind(row.emoji.as_deref())
    .bind(row.file_id.map(Uuid::hyphenated))
    .bind(row.inserted_at)
    .bind(row.updated_at)
    .bind(row.version)
    .bind(row.global_sync_version)
    .bind(row.deleted_at)
    .bind(row.deleted_by_id.map(Uuid::hyphenated))
    .execute(connection)
    .await?;
    Ok(())
}

/// Writes the row's membership and delete over itself; false when there
/// is no such row.
pub async fn update(
    connection: &mut SqliteConnection,
    row: &PostReaction,
) -> Result<bool, sqlx::Error> {
    let result = sqlx::query(
        "UPDATE app_posts_reactions SET users_communities_id = $2, updated_at = $3, version = $4, global_sync_version = $5, deleted_at = $6, deleted_by_id = $7
         WHERE id = $1",
    )
    .bind(row.id.hyphenated())
    .bind(row.users_communities_id.hyphenated())
    .bind(row.updated_at)
    .bind(row.version)
    .bind(row.global_sync_version)
    .bind(row.deleted_at)
    .bind(row.deleted_by_id.map(Uuid::hyphenated))
    .execute(connection)
    .await?;
    Ok(result.rows_affected() == 1)
}

/// Writes the server's row over the device's, or inserts it.
pub async fn upsert(
    connection: &mut SqliteConnection,
    row: &PostReaction,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO app_posts_reactions (id, post_id, community_id, user_id, users_communities_id, emoji, file_id, inserted_at, updated_at, version, global_sync_version, deleted_at, deleted_by_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)
         ON CONFLICT (id) DO UPDATE SET
           post_id = excluded.post_id, community_id = excluded.community_id, user_id = excluded.user_id,
           users_communities_id = excluded.users_communities_id, emoji = excluded.emoji, file_id = excluded.file_id,
           inserted_at = excluded.inserted_at, updated_at = excluded.updated_at, version = excluded.version,
           global_sync_version = excluded.global_sync_version, deleted_at = excluded.deleted_at, deleted_by_id = excluded.deleted_by_id",
    )
    .bind(row.id.hyphenated())
    .bind(row.post_id.hyphenated())
    .bind(row.community_id.hyphenated())
    .bind(row.user_id.hyphenated())
    .bind(row.users_communities_id.hyphenated())
    .bind(row.emoji.as_deref())
    .bind(row.file_id.map(Uuid::hyphenated))
    .bind(row.inserted_at)
    .bind(row.updated_at)
    .bind(row.version)
    .bind(row.global_sync_version)
    .bind(row.deleted_at)
    .bind(row.deleted_by_id.map(Uuid::hyphenated))
    .execute(connection)
    .await?;
    Ok(())
}

/// Removes the row itself, when a device's row was replaced by the
/// server's under another id, or its create refused.
pub async fn delete_row(connection: &mut SqliteConnection, id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM app_posts_reactions WHERE id = $1")
        .bind(id.hyphenated())
        .execute(connection)
        .await?;
    Ok(())
}

/// Removes the rows of others the user no longer sees.
pub async fn delete_unreachable(
    connection: &mut SqliteConnection,
    user_id: Uuid,
) -> Result<u64, sqlx::Error> {
    let result = sqlx::query(concat!(
        "DELETE FROM app_posts_reactions WHERE user_id != $1 AND NOT ",
        visible_to!()
    ))
    .bind(user_id.hyphenated())
    .execute(connection)
    .await?;
    Ok(result.rows_affected())
}

pub async fn move_rows_to_community(
    connection: &mut SqliteConnection,
    from_community_id: Uuid,
    to_community_id: Uuid,
    to_membership_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "DELETE FROM app_posts_reactions WHERE community_id = $1 AND EXISTS (
           SELECT 1 FROM app_posts_reactions AS kept WHERE kept.community_id = $2
             AND kept.post_id = app_posts_reactions.post_id AND kept.user_id = app_posts_reactions.user_id
             AND kept.emoji IS app_posts_reactions.emoji AND kept.file_id IS app_posts_reactions.file_id)",
    )
    .bind(from_community_id.hyphenated())
    .bind(to_community_id.hyphenated())
    .execute(&mut *connection)
    .await?;
    sqlx::query(
        "UPDATE app_posts_reactions SET community_id = $2, users_communities_id = $3 \
         WHERE community_id = $1",
    )
    .bind(from_community_id.hyphenated())
    .bind(to_community_id.hyphenated())
    .bind(to_membership_id.hyphenated())
    .execute(connection)
    .await?;
    Ok(())
}

/// The live reactions given in the community to live posts still in it, newest first, before the cursor, at most `limit`.
pub async fn list_live_in_community_before(
    connection: &mut SqliteConnection,
    community_id: Uuid,
    before: Option<Before>,
    limit: usize,
) -> Result<Vec<PostReaction>, sqlx::Error> {
    let rows: Vec<PostReactionRow> = sqlx::query_as(select!(
        "WHERE community_id = $1 AND deleted_at IS NULL
           AND EXISTS (SELECT 1 FROM app_posts_communities pc JOIN app_posts p ON p.id = pc.post_id WHERE pc.post_id = app_posts_reactions.post_id AND pc.community_id = app_posts_reactions.community_id AND pc.deleted_at IS NULL AND p.deleted_at IS NULL)
           AND ($2 IS NULL OR inserted_at < $2 OR (inserted_at = $2 AND id < $3))
         ORDER BY inserted_at DESC, id DESC LIMIT $4"
    ))
    .bind(community_id.hyphenated())
    .bind(before.map(|before| before.at))
    .bind(before.map(|before| before.id).map(Uuid::hyphenated))
    .bind(i64::try_from(limit).unwrap_or(i64::MAX))
    .fetch_all(connection)
    .await?;
    Ok(rows.into_iter().map(PostReaction::from).collect())
}

/// The live reactions of others to the user's live posts, in the communities the user is a live member of while the post is in them, newest first, before the cursor, at most `limit`.
pub async fn list_live_by_others_to_posts_of_user_before(
    connection: &mut SqliteConnection,
    user_id: Uuid,
    before: Option<Before>,
    limit: usize,
) -> Result<Vec<PostReaction>, sqlx::Error> {
    let rows: Vec<PostReactionRow> = sqlx::query_as(select!(
        "WHERE deleted_at IS NULL AND user_id <> $1
           AND community_id IN (SELECT community_id FROM app_users_communities WHERE user_id = $1 AND deleted_at IS NULL)
           AND EXISTS (SELECT 1 FROM app_posts_communities pc JOIN app_posts p ON p.id = pc.post_id WHERE pc.post_id = app_posts_reactions.post_id AND pc.community_id = app_posts_reactions.community_id AND pc.deleted_at IS NULL AND p.deleted_at IS NULL AND p.user_id = $1)
           AND ($2 IS NULL OR inserted_at < $2 OR (inserted_at = $2 AND id < $3))
         ORDER BY inserted_at DESC, id DESC LIMIT $4"
    ))
    .bind(user_id.hyphenated())
    .bind(before.map(|before| before.at))
    .bind(before.map(|before| before.id).map(Uuid::hyphenated))
    .bind(i64::try_from(limit).unwrap_or(i64::MAX))
    .fetch_all(connection)
    .await?;
    Ok(rows.into_iter().map(PostReaction::from).collect())
}
