//! The `app_files_reactions` table: a person's reaction to a file in a
//! community, see `files_reactions`.

use chrono::{DateTime, Utc};
use sqlx::types::Json;
use sqlx::{FromRow, SqliteConnection};
use uuid::Uuid;
use uuid::fmt::Hyphenated;

use super::FileReaction;
use crate::helpers::search::Before;
use crate::sync::VersionRange;

#[derive(FromRow)]
struct FileReactionRow {
    id: Hyphenated,
    file_id: Hyphenated,
    community_id: Hyphenated,
    user_id: Hyphenated,
    users_communities_id: Hyphenated,
    emoji: Option<String>,
    reaction_file_id: Option<Hyphenated>,
    inserted_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
    version: i64,
    global_sync_version: Option<i64>,
    deleted_at: Option<DateTime<Utc>>,
    deleted_by_id: Option<Hyphenated>,
}

impl From<FileReactionRow> for FileReaction {
    fn from(row: FileReactionRow) -> FileReaction {
        FileReaction {
            id: row.id.into_uuid(),
            file_id: row.file_id.into_uuid(),
            community_id: row.community_id.into_uuid(),
            user_id: row.user_id.into_uuid(),
            users_communities_id: row.users_communities_id.into_uuid(),
            emoji: row.emoji,
            reaction_file_id: row.reaction_file_id.map(Hyphenated::into_uuid),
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
            "SELECT id, file_id, community_id, user_id, users_communities_id, emoji, reaction_file_id, inserted_at, updated_at, version, global_sync_version, deleted_at, deleted_by_id FROM app_files_reactions ",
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
) -> Result<Option<FileReaction>, sqlx::Error> {
    let row: Option<FileReactionRow> = sqlx::query_as(select!("WHERE id = $1"))
        .bind(id.hyphenated())
        .fetch_optional(connection)
        .await?;
    Ok(row.map(FileReaction::from))
}

/// The person's row for the same reaction to the file in the community,
/// deleted or not.
pub async fn get_same(
    connection: &mut SqliteConnection,
    row: &FileReaction,
) -> Result<Option<FileReaction>, sqlx::Error> {
    let row: Option<FileReactionRow> = sqlx::query_as(select!(
        "WHERE file_id = $1 AND community_id = $2 AND user_id = $3 AND emoji IS $4 AND reaction_file_id IS $5"
    ))
    .bind(row.file_id.hyphenated())
    .bind(row.community_id.hyphenated())
    .bind(row.user_id.hyphenated())
    .bind(row.emoji.as_deref())
    .bind(row.reaction_file_id.map(Uuid::hyphenated))
    .fetch_optional(connection)
    .await?;
    Ok(row.map(FileReaction::from))
}

/// The live rows of the files the user sees: in a community they are a
/// live member of, while the file is in it. Newest first.
pub async fn list_live_of_files_visible_to(
    connection: &mut SqliteConnection,
    user_id: Uuid,
    file_ids: &[Uuid],
    community_id: Option<Uuid>,
) -> Result<Vec<FileReaction>, sqlx::Error> {
    let rows: Vec<FileReactionRow> = sqlx::query_as(select!(
        "WHERE deleted_at IS NULL AND file_id IN (SELECT value FROM json_each($2))
           AND community_id IN (SELECT community_id FROM app_users_communities WHERE user_id = $1 AND deleted_at IS NULL)
           AND EXISTS (SELECT 1 FROM app_files_communities
                       WHERE app_files_communities.file_id = app_files_reactions.file_id
                         AND app_files_communities.community_id = app_files_reactions.community_id
                         AND app_files_communities.deleted_at IS NULL)
           AND ($3 IS NULL OR community_id = $3)
         ORDER BY inserted_at DESC, id DESC"
    ))
    .bind(user_id.hyphenated())
    .bind(Json(
        file_ids
            .iter()
            .map(|id| id.hyphenated().to_string())
            .collect::<Vec<String>>(),
    ))
    .bind(community_id.map(|id| id.hyphenated()))
    .fetch_all(connection)
    .await?;
    Ok(rows.into_iter().map(FileReaction::from).collect())
}

/// The live rows given under the membership.
pub async fn list_live_of_membership(
    connection: &mut SqliteConnection,
    membership_id: Uuid,
) -> Result<Vec<FileReaction>, sqlx::Error> {
    let rows: Vec<FileReactionRow> = sqlx::query_as(select!(
        "WHERE users_communities_id = $1 AND deleted_at IS NULL ORDER BY inserted_at, id"
    ))
    .bind(membership_id.hyphenated())
    .fetch_all(connection)
    .await?;
    Ok(rows.into_iter().map(FileReaction::from).collect())
}

/// The rows under the membership deleted at the moment it was.
pub async fn list_of_membership_deleted_at(
    connection: &mut SqliteConnection,
    membership_id: Uuid,
    deleted_at: DateTime<Utc>,
) -> Result<Vec<FileReaction>, sqlx::Error> {
    let rows: Vec<FileReactionRow> = sqlx::query_as(select!(
        "WHERE users_communities_id = $1 AND deleted_at = $2 ORDER BY inserted_at, id"
    ))
    .bind(membership_id.hyphenated())
    .bind(deleted_at)
    .fetch_all(connection)
    .await?;
    Ok(rows.into_iter().map(FileReaction::from).collect())
}

/// The rows the server wrote after the cursor that the user sees, in
/// cursor order, deleted or not: a page of a pull.
pub async fn list_synced_after(
    connection: &mut SqliteConnection,
    user_id: Uuid,
    range: &VersionRange,
    limit: usize,
) -> Result<Vec<FileReaction>, sqlx::Error> {
    let rows: Vec<FileReactionRow> = sqlx::query_as(select!(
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
    Ok(rows.into_iter().map(FileReaction::from).collect())
}

/// The live rows of the community after the cursor, in cursor order: a
/// page of a backfill.
pub async fn list_live_of_community_after(
    connection: &mut SqliteConnection,
    community_id: Uuid,
    range: &VersionRange,
    limit: usize,
) -> Result<Vec<FileReaction>, sqlx::Error> {
    let rows: Vec<FileReactionRow> = sqlx::query_as(select!(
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
    Ok(rows.into_iter().map(FileReaction::from).collect())
}

/// The user's rows, live or not, oldest first.
pub async fn list_of_user(
    connection: &mut SqliteConnection,
    user_id: Uuid,
) -> Result<Vec<FileReaction>, sqlx::Error> {
    let rows: Vec<FileReactionRow> =
        sqlx::query_as(select!("WHERE user_id = $1 ORDER BY inserted_at, id"))
            .bind(user_id.hyphenated())
            .fetch_all(connection)
            .await?;
    Ok(rows.into_iter().map(FileReaction::from).collect())
}

pub async fn insert(
    connection: &mut SqliteConnection,
    row: &FileReaction,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO app_files_reactions (id, file_id, community_id, user_id, users_communities_id, emoji, reaction_file_id, inserted_at, updated_at, version, global_sync_version, deleted_at, deleted_by_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)",
    )
    .bind(row.id.hyphenated())
    .bind(row.file_id.hyphenated())
    .bind(row.community_id.hyphenated())
    .bind(row.user_id.hyphenated())
    .bind(row.users_communities_id.hyphenated())
    .bind(row.emoji.as_deref())
    .bind(row.reaction_file_id.map(Uuid::hyphenated))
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
    row: &FileReaction,
) -> Result<bool, sqlx::Error> {
    let result = sqlx::query(
        "UPDATE app_files_reactions SET users_communities_id = $2, updated_at = $3, version = $4, global_sync_version = $5, deleted_at = $6, deleted_by_id = $7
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
    row: &FileReaction,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO app_files_reactions (id, file_id, community_id, user_id, users_communities_id, emoji, reaction_file_id, inserted_at, updated_at, version, global_sync_version, deleted_at, deleted_by_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)
         ON CONFLICT (id) DO UPDATE SET
           file_id = excluded.file_id, community_id = excluded.community_id, user_id = excluded.user_id,
           users_communities_id = excluded.users_communities_id, emoji = excluded.emoji, reaction_file_id = excluded.reaction_file_id,
           inserted_at = excluded.inserted_at, updated_at = excluded.updated_at, version = excluded.version,
           global_sync_version = excluded.global_sync_version, deleted_at = excluded.deleted_at, deleted_by_id = excluded.deleted_by_id",
    )
    .bind(row.id.hyphenated())
    .bind(row.file_id.hyphenated())
    .bind(row.community_id.hyphenated())
    .bind(row.user_id.hyphenated())
    .bind(row.users_communities_id.hyphenated())
    .bind(row.emoji.as_deref())
    .bind(row.reaction_file_id.map(Uuid::hyphenated))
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
    sqlx::query("DELETE FROM app_files_reactions WHERE id = $1")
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
        "DELETE FROM app_files_reactions WHERE user_id != $1 AND NOT ",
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
        "DELETE FROM app_files_reactions WHERE community_id = $1 AND EXISTS (
           SELECT 1 FROM app_files_reactions AS kept WHERE kept.community_id = $2
             AND kept.file_id = app_files_reactions.file_id AND kept.user_id = app_files_reactions.user_id
             AND kept.emoji IS app_files_reactions.emoji AND kept.reaction_file_id IS app_files_reactions.reaction_file_id)",
    )
    .bind(from_community_id.hyphenated())
    .bind(to_community_id.hyphenated())
    .execute(&mut *connection)
    .await?;
    sqlx::query(
        "UPDATE app_files_reactions SET community_id = $2, users_communities_id = $3 \
         WHERE community_id = $1",
    )
    .bind(from_community_id.hyphenated())
    .bind(to_community_id.hyphenated())
    .bind(to_membership_id.hyphenated())
    .execute(connection)
    .await?;
    Ok(())
}

/// The live reactions given in the community to live files still in it, newest first, before the cursor, at most `limit`.
pub async fn list_live_in_community_before(
    connection: &mut SqliteConnection,
    community_id: Uuid,
    before: Option<Before>,
    limit: usize,
) -> Result<Vec<FileReaction>, sqlx::Error> {
    let rows: Vec<FileReactionRow> = sqlx::query_as(select!(
        "WHERE community_id = $1 AND deleted_at IS NULL
           AND EXISTS (SELECT 1 FROM app_files_communities fc JOIN app_files f ON f.id = fc.file_id WHERE fc.file_id = app_files_reactions.file_id AND fc.community_id = app_files_reactions.community_id AND fc.deleted_at IS NULL AND f.deleted_at IS NULL)
           AND ($2 IS NULL OR inserted_at < $2 OR (inserted_at = $2 AND id < $3))
         ORDER BY inserted_at DESC, id DESC LIMIT $4"
    ))
    .bind(community_id.hyphenated())
    .bind(before.map(|before| before.at))
    .bind(before.map(|before| before.id).map(Uuid::hyphenated))
    .bind(i64::try_from(limit).unwrap_or(i64::MAX))
    .fetch_all(connection)
    .await?;
    Ok(rows.into_iter().map(FileReaction::from).collect())
}

/// The live reactions of others to the live files the user created, in the communities the user is a live member of while the file is in them, newest first, before the cursor, at most `limit`.
pub async fn list_live_by_others_to_files_created_by_user_before(
    connection: &mut SqliteConnection,
    user_id: Uuid,
    before: Option<Before>,
    limit: usize,
) -> Result<Vec<FileReaction>, sqlx::Error> {
    let rows: Vec<FileReactionRow> = sqlx::query_as(select!(
        "WHERE deleted_at IS NULL AND user_id <> $1
           AND community_id IN (SELECT community_id FROM app_users_communities WHERE user_id = $1 AND deleted_at IS NULL)
           AND EXISTS (SELECT 1 FROM app_files_communities fc JOIN app_files f ON f.id = fc.file_id WHERE fc.file_id = app_files_reactions.file_id AND fc.community_id = app_files_reactions.community_id AND fc.deleted_at IS NULL AND f.deleted_at IS NULL AND f.created_by_id = $1)
           AND ($2 IS NULL OR inserted_at < $2 OR (inserted_at = $2 AND id < $3))
         ORDER BY inserted_at DESC, id DESC LIMIT $4"
    ))
    .bind(user_id.hyphenated())
    .bind(before.map(|before| before.at))
    .bind(before.map(|before| before.id).map(Uuid::hyphenated))
    .bind(i64::try_from(limit).unwrap_or(i64::MAX))
    .fetch_all(connection)
    .await?;
    Ok(rows.into_iter().map(FileReaction::from).collect())
}
