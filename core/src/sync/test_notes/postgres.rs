//! The `app_test_notes` table on PostgreSQL, the counterpart of `sqlite`
//! with native uuid and timestamptz columns.

use chrono::{DateTime, Utc};
use sqlx::{FromRow, PgConnection};
use uuid::Uuid;

use super::Note;
use crate::helpers::search::Before;
use crate::sync::VersionRange;

#[derive(FromRow)]
struct NoteRow {
    id: Uuid,
    user_id: Uuid,
    community_id: Option<Uuid>,
    body: String,
    inserted_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
    version: i64,
    global_sync_version: Option<i64>,
    deleted_at: Option<DateTime<Utc>>,
    deleted_by_id: Option<Uuid>,
}

impl From<NoteRow> for Note {
    fn from(row: NoteRow) -> Note {
        Note {
            id: row.id,
            user_id: row.user_id,
            community_id: row.community_id,
            body: row.body,
            inserted_at: row.inserted_at,
            updated_at: row.updated_at,
            version: row.version,
            global_sync_version: row.global_sync_version,
            deleted_at: row.deleted_at,
            deleted_by_id: row.deleted_by_id,
        }
    }
}

macro_rules! select {
    ($($rest:expr),+ $(,)?) => {
        concat!(
            "SELECT id, user_id, community_id, body, inserted_at, updated_at, version, global_sync_version, deleted_at, deleted_by_id FROM app_test_notes ",
            $($rest),+
        )
    };
}

/// The notes the user, `$1`, sees: their own, and every note in a
/// community they are a live member of.
macro_rules! visible_to {
    () => {
        "(user_id = $1 OR community_id IN (SELECT community_id FROM app_users_communities WHERE user_id = $1 AND deleted_at IS NULL))"
    };
}

pub async fn list_visible(
    connection: &mut PgConnection,
    user_id: Uuid,
) -> Result<Vec<Note>, sqlx::Error> {
    let rows: Vec<NoteRow> = sqlx::query_as(select!(
        "WHERE deleted_at IS NULL AND ",
        visible_to!(),
        " ORDER BY inserted_at DESC, id DESC"
    ))
    .bind(user_id)
    .fetch_all(connection)
    .await?;
    Ok(rows.into_iter().map(Note::from).collect())
}

pub async fn list_live_of_user(
    connection: &mut PgConnection,
    user_id: Uuid,
) -> Result<Vec<Note>, sqlx::Error> {
    let rows: Vec<NoteRow> = sqlx::query_as(select!(
        "WHERE deleted_at IS NULL AND user_id = $1 ORDER BY inserted_at, id"
    ))
    .bind(user_id)
    .fetch_all(connection)
    .await?;
    Ok(rows.into_iter().map(Note::from).collect())
}

pub async fn list_live_in_community(
    connection: &mut PgConnection,
    community_id: Uuid,
) -> Result<Vec<Note>, sqlx::Error> {
    let rows: Vec<NoteRow> = sqlx::query_as(select!(
        "WHERE deleted_at IS NULL AND community_id = $1 ORDER BY inserted_at, id"
    ))
    .bind(community_id)
    .fetch_all(connection)
    .await?;
    Ok(rows.into_iter().map(Note::from).collect())
}

pub async fn list_live_of_user_in_community(
    connection: &mut PgConnection,
    user_id: Uuid,
    community_id: Uuid,
) -> Result<Vec<Note>, sqlx::Error> {
    let rows: Vec<NoteRow> = sqlx::query_as(select!(
        "WHERE deleted_at IS NULL AND user_id = $1 AND community_id = $2 ORDER BY inserted_at, id"
    ))
    .bind(user_id)
    .bind(community_id)
    .fetch_all(connection)
    .await?;
    Ok(rows.into_iter().map(Note::from).collect())
}

pub async fn list_of_user_in_community_deleted_at(
    connection: &mut PgConnection,
    user_id: Uuid,
    community_id: Uuid,
    deleted_at: DateTime<Utc>,
) -> Result<Vec<Note>, sqlx::Error> {
    let rows: Vec<NoteRow> = sqlx::query_as(select!(
        "WHERE deleted_at = $3 AND user_id = $1 AND community_id = $2 ORDER BY inserted_at, id"
    ))
    .bind(user_id)
    .bind(community_id)
    .bind(deleted_at)
    .fetch_all(connection)
    .await?;
    Ok(rows.into_iter().map(Note::from).collect())
}

pub async fn list_live_in_community_after(
    connection: &mut PgConnection,
    community_id: Uuid,
    range: &VersionRange,
    limit: usize,
) -> Result<Vec<Note>, sqlx::Error> {
    let rows: Vec<NoteRow> = sqlx::query_as(select!(
        "WHERE deleted_at IS NULL AND community_id = $1
           AND global_sync_version > $2 AND global_sync_version <= $3 ORDER BY global_sync_version LIMIT $4"
    ))
    .bind(community_id)
    .bind(range.after)
    .bind(range.through)
    .bind(i64::try_from(limit).unwrap_or(i64::MAX))
    .fetch_all(connection)
    .await?;
    Ok(rows.into_iter().map(Note::from).collect())
}

pub async fn list_synced_after(
    connection: &mut PgConnection,
    user_id: Uuid,
    range: &VersionRange,
    limit: usize,
) -> Result<Vec<Note>, sqlx::Error> {
    let rows: Vec<NoteRow> = sqlx::query_as(select!(
        "WHERE global_sync_version > $2 AND global_sync_version <= $3 AND ",
        visible_to!(),
        " ORDER BY global_sync_version LIMIT $4"
    ))
    .bind(user_id)
    .bind(range.after)
    .bind(range.through)
    .bind(i64::try_from(limit).unwrap_or(i64::MAX))
    .fetch_all(connection)
    .await?;
    Ok(rows.into_iter().map(Note::from).collect())
}

pub async fn get(connection: &mut PgConnection, id: Uuid) -> Result<Option<Note>, sqlx::Error> {
    let row: Option<NoteRow> = sqlx::query_as(select!("WHERE id = $1"))
        .bind(id)
        .fetch_optional(connection)
        .await?;
    Ok(row.map(Note::from))
}

pub async fn get_visible(
    connection: &mut PgConnection,
    user_id: Uuid,
    id: Uuid,
) -> Result<Option<Note>, sqlx::Error> {
    let row: Option<NoteRow> = sqlx::query_as(select!("WHERE id = $2 AND ", visible_to!()))
        .bind(user_id)
        .bind(id)
        .fetch_optional(connection)
        .await?;
    Ok(row.map(Note::from))
}

pub async fn insert(connection: &mut PgConnection, note: &Note) -> Result<(), sqlx::Error> {
    upsert(connection, note).await
}

pub async fn update(connection: &mut PgConnection, note: &Note) -> Result<(), sqlx::Error> {
    upsert(connection, note).await
}

pub async fn upsert(connection: &mut PgConnection, note: &Note) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO app_test_notes (id, user_id, community_id, body, inserted_at, updated_at, version, global_sync_version, deleted_at, deleted_by_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
         ON CONFLICT (id) DO UPDATE SET
           user_id = excluded.user_id, community_id = excluded.community_id, body = excluded.body,
           inserted_at = excluded.inserted_at, updated_at = excluded.updated_at, version = excluded.version,
           global_sync_version = excluded.global_sync_version, deleted_at = excluded.deleted_at,
           deleted_by_id = excluded.deleted_by_id",
    )
    .bind(note.id)
    .bind(note.user_id)
    .bind(note.community_id)
    .bind(&note.body)
    .bind(note.inserted_at)
    .bind(note.updated_at)
    .bind(note.version)
    .bind(note.global_sync_version)
    .bind(note.deleted_at)
    .bind(note.deleted_by_id)
    .execute(connection)
    .await?;
    Ok(())
}

pub async fn update_community_of_all(
    connection: &mut PgConnection,
    from_community_id: Uuid,
    to_community_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE app_test_notes SET community_id = $2 WHERE community_id = $1")
        .bind(from_community_id)
        .bind(to_community_id)
        .execute(connection)
        .await?;
    Ok(())
}

/// Removes every note the user does not own and no longer sees; how
/// many went.
pub async fn delete_unreachable(
    connection: &mut PgConnection,
    user_id: Uuid,
) -> Result<u64, sqlx::Error> {
    let result = sqlx::query(concat!(
        "DELETE FROM app_test_notes WHERE user_id != $1 AND NOT ",
        visible_to!()
    ))
    .bind(user_id)
    .execute(connection)
    .await?;
    Ok(result.rows_affected())
}

pub async fn delete_row(connection: &mut PgConnection, id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM app_test_notes WHERE id = $1")
        .bind(id)
        .execute(connection)
        .await?;
    Ok(())
}

/// The live notes in the community before the cursor, newest first: those
/// whose body starts `online:`, or the others.
pub async fn list_live_in_community_before(
    connection: &mut PgConnection,
    community_id: Uuid,
    before: Option<Before>,
    limit: usize,
    online: bool,
) -> Result<Vec<Note>, sqlx::Error> {
    let rows: Vec<NoteRow> = sqlx::query_as(select!(
        "WHERE community_id = $1 AND deleted_at IS NULL AND (body LIKE 'online:%') = $5
           AND ($2 IS NULL OR inserted_at < $2 OR (inserted_at = $2 AND id < $3))
         ORDER BY inserted_at DESC, id DESC LIMIT $4"
    ))
    .bind(community_id)
    .bind(before.map(|before| before.at))
    .bind(before.map(|before| before.id))
    .bind(i64::try_from(limit).unwrap_or(i64::MAX))
    .bind(online)
    .fetch_all(connection)
    .await?;
    Ok(rows.into_iter().map(Note::from).collect())
}

/// The live notes of others in the communities the user is a live
/// member of, before the cursor, newest first: those whose body starts
/// `online:`, or the others.
pub async fn list_live_by_others_before(
    connection: &mut PgConnection,
    user_id: Uuid,
    before: Option<Before>,
    limit: usize,
    online: bool,
) -> Result<Vec<Note>, sqlx::Error> {
    let rows: Vec<NoteRow> = sqlx::query_as(select!(
        "WHERE deleted_at IS NULL AND user_id <> $1 AND (body LIKE 'online:%') = $5
           AND community_id IN (SELECT community_id FROM app_users_communities WHERE user_id = $1 AND deleted_at IS NULL)
           AND ($2 IS NULL OR inserted_at < $2 OR (inserted_at = $2 AND id < $3))
         ORDER BY inserted_at DESC, id DESC LIMIT $4"
    ))
    .bind(user_id)
    .bind(before.map(|before| before.at))
    .bind(before.map(|before| before.id))
    .bind(i64::try_from(limit).unwrap_or(i64::MAX))
    .bind(online)
    .fetch_all(connection)
    .await?;
    Ok(rows.into_iter().map(Note::from).collect())
}
