//! The `app_communities` table, the counterpart of `sqlite::communities`.

use chrono::{DateTime, Utc};
use sqlx::types::Json;
use sqlx::{FromRow, PgConnection};
use uuid::Uuid;

use super::Community;
use crate::app::community_settings::CommunitySettings;
use crate::sync::VersionRange;

#[derive(FromRow)]
struct CommunityRow {
    id: Uuid,
    name: String,
    settings: Json<CommunitySettings>,
    inserted_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
    version: i64,
    global_sync_version: Option<i64>,
    deleted_at: Option<DateTime<Utc>>,
    deleted_by_id: Option<Uuid>,
}

impl From<CommunityRow> for Community {
    fn from(row: CommunityRow) -> Community {
        Community {
            id: row.id,
            name: row.name,
            settings: row.settings.0,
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
            "SELECT id, name, settings, inserted_at, updated_at, version, global_sync_version, deleted_at, deleted_by_id FROM app_communities ",
            $($rest),+
        )
    };
}

/// Every community the user, `$1`, sees: all of them but a trial
/// user's, which only that trial user sees, and for a trial user only
/// those they are or were in, see `trial_users`.
macro_rules! visible_to {
    () => {
        "id NOT IN (
            SELECT uc.community_id FROM app_users_communities uc
            JOIN accounts_users a ON a.id = uc.user_id
            WHERE a.trial_expires_at IS NOT NULL AND uc.user_id != $1)
         AND ((SELECT trial_expires_at FROM accounts_users WHERE id = $1) IS NULL
            OR id IN (SELECT community_id FROM app_users_communities WHERE user_id = $1))"
    };
}

/// Every community the user sees, not deleted, by name.
pub async fn list_live(
    connection: &mut PgConnection,
    user_id: Uuid,
) -> Result<Vec<Community>, sqlx::Error> {
    let rows: Vec<CommunityRow> = sqlx::query_as(select!(
        "WHERE deleted_at IS NULL AND ",
        visible_to!(),
        " ORDER BY name, id"
    ))
    .bind(user_id)
    .fetch_all(connection)
    .await?;
    Ok(rows.into_iter().map(Community::from).collect())
}

/// The rows with the ids, deleted or not.
pub async fn list_by_ids(
    connection: &mut PgConnection,
    ids: &[Uuid],
) -> Result<Vec<Community>, sqlx::Error> {
    let rows: Vec<CommunityRow> = sqlx::query_as(select!("WHERE id = ANY($1)"))
        .bind(ids)
        .fetch_all(connection)
        .await?;
    Ok(rows.into_iter().map(Community::from).collect())
}

/// The row by its id, deleted or not.
pub async fn get(
    connection: &mut PgConnection,
    id: Uuid,
) -> Result<Option<Community>, sqlx::Error> {
    let row: Option<CommunityRow> = sqlx::query_as(select!("WHERE id = $1"))
        .bind(id)
        .fetch_optional(connection)
        .await?;
    Ok(row.map(Community::from))
}

/// The rows the server wrote after the cursor, in cursor order, deleted
/// or not: a page of a pull, of the communities the user sees.
pub async fn list_synced_after(
    connection: &mut PgConnection,
    user_id: Uuid,
    range: &VersionRange,
    limit: usize,
) -> Result<Vec<Community>, sqlx::Error> {
    let rows: Vec<CommunityRow> = sqlx::query_as(select!(
        "WHERE ",
        visible_to!(),
        " AND global_sync_version > $2 AND global_sync_version <= $3
         ORDER BY global_sync_version LIMIT $4"
    ))
    .bind(user_id)
    .bind(range.after)
    .bind(range.through)
    .bind(i64::try_from(limit).unwrap_or(i64::MAX))
    .fetch_all(connection)
    .await?;
    Ok(rows.into_iter().map(Community::from).collect())
}

pub async fn insert(
    connection: &mut PgConnection,
    community: &Community,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO app_communities (id, name, settings, inserted_at, updated_at, version, global_sync_version, deleted_at, deleted_by_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
    )
    .bind(community.id)
    .bind(&community.name)
    .bind(Json(&community.settings))
    .bind(community.inserted_at)
    .bind(community.updated_at)
    .bind(community.version)
    .bind(community.global_sync_version)
    .bind(community.deleted_at)
    .bind(community.deleted_by_id)
    .execute(connection)
    .await?;
    Ok(())
}

pub async fn update(
    connection: &mut PgConnection,
    community: &Community,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE app_communities SET name = $2, settings = $3, updated_at = $4, version = $5, global_sync_version = $6, deleted_at = $7, deleted_by_id = $8
         WHERE id = $1",
    )
    .bind(community.id)
    .bind(&community.name)
    .bind(Json(&community.settings))
    .bind(community.updated_at)
    .bind(community.version)
    .bind(community.global_sync_version)
    .bind(community.deleted_at)
    .bind(community.deleted_by_id)
    .execute(connection)
    .await?;
    Ok(())
}

/// Writes the server's row over the device's, or inserts it.
pub async fn upsert(
    connection: &mut PgConnection,
    community: &Community,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO app_communities (id, name, settings, inserted_at, updated_at, version, global_sync_version, deleted_at, deleted_by_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
         ON CONFLICT (id) DO UPDATE SET
           name = excluded.name, settings = excluded.settings, inserted_at = excluded.inserted_at, updated_at = excluded.updated_at,
           version = excluded.version, global_sync_version = excluded.global_sync_version,
           deleted_at = excluded.deleted_at, deleted_by_id = excluded.deleted_by_id",
    )
    .bind(community.id)
    .bind(&community.name)
    .bind(Json(&community.settings))
    .bind(community.inserted_at)
    .bind(community.updated_at)
    .bind(community.version)
    .bind(community.global_sync_version)
    .bind(community.deleted_at)
    .bind(community.deleted_by_id)
    .execute(connection)
    .await?;
    Ok(())
}

/// Removes the row itself, when a device's create was refused by the
/// server.
pub async fn delete_row(connection: &mut PgConnection, id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM app_communities WHERE id = $1")
        .bind(id)
        .execute(connection)
        .await?;
    Ok(())
}
