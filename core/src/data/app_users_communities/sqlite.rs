//! The `app_users_communities` table:
//! a user in a community, see `memberships`.

use chrono::{DateTime, Utc};
use sqlx::{FromRow, SqliteConnection};
use uuid::Uuid;
use uuid::fmt::Hyphenated;

use super::Membership;
use crate::sync::VersionRange;

#[derive(FromRow)]
struct MembershipRow {
    id: Hyphenated,
    user_id: Hyphenated,
    community_id: Hyphenated,
    role: String,
    inserted_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
    version: i64,
    global_sync_version: Option<i64>,
    deleted_at: Option<DateTime<Utc>>,
    deleted_by_id: Option<Hyphenated>,
}

impl From<MembershipRow> for Membership {
    fn from(row: MembershipRow) -> Membership {
        Membership {
            id: row.id.into_uuid(),
            user_id: row.user_id.into_uuid(),
            community_id: row.community_id.into_uuid(),
            role: row.role,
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
            "SELECT id, user_id, community_id, role, inserted_at, updated_at, version, global_sync_version, deleted_at, deleted_by_id FROM app_users_communities ",
            $($rest),+
        )
    };
}

/// The memberships the user, `$1`, sees: their own, and every one in
/// a community they are a live member of.
macro_rules! visible_to {
    () => {
        "(user_id = $1 OR community_id IN (SELECT community_id FROM app_users_communities WHERE user_id = $1 AND deleted_at IS NULL))"
    };
}

/// The row by its id, deleted or not.
pub async fn get(
    connection: &mut SqliteConnection,
    id: Uuid,
) -> Result<Option<Membership>, sqlx::Error> {
    let row: Option<MembershipRow> = sqlx::query_as(select!("WHERE id = $1"))
        .bind(id.hyphenated())
        .fetch_optional(connection)
        .await?;
    Ok(row.map(Membership::from))
}

/// The user's row for the community, deleted or not: there is one at
/// most, revived by a rejoin.
pub async fn get_by_user_and_community(
    connection: &mut SqliteConnection,
    user_id: Uuid,
    community_id: Uuid,
) -> Result<Option<Membership>, sqlx::Error> {
    let row: Option<MembershipRow> =
        sqlx::query_as(select!("WHERE user_id = $1 AND community_id = $2"))
            .bind(user_id.hyphenated())
            .bind(community_id.hyphenated())
            .fetch_optional(connection)
            .await?;
    Ok(row.map(Membership::from))
}

/// The user's live memberships.
pub async fn list_live_of_user(
    connection: &mut SqliteConnection,
    user_id: Uuid,
) -> Result<Vec<Membership>, sqlx::Error> {
    let rows: Vec<MembershipRow> = sqlx::query_as(select!(
        "WHERE user_id = $1 AND deleted_at IS NULL ORDER BY inserted_at, id"
    ))
    .bind(user_id.hyphenated())
    .fetch_all(connection)
    .await?;
    Ok(rows.into_iter().map(Membership::from).collect())
}

/// The community's live memberships.
pub async fn list_live_of_community(
    connection: &mut SqliteConnection,
    community_id: Uuid,
) -> Result<Vec<Membership>, sqlx::Error> {
    let rows: Vec<MembershipRow> = sqlx::query_as(select!(
        "WHERE community_id = $1 AND deleted_at IS NULL ORDER BY inserted_at, id"
    ))
    .bind(community_id.hyphenated())
    .fetch_all(connection)
    .await?;
    Ok(rows.into_iter().map(Membership::from).collect())
}

/// The rows the server wrote after the cursor that the user sees, in
/// cursor order, deleted or not: a page of a pull.
pub async fn list_synced_after(
    connection: &mut SqliteConnection,
    user_id: Uuid,
    range: &VersionRange,
    limit: usize,
) -> Result<Vec<Membership>, sqlx::Error> {
    let rows: Vec<MembershipRow> = sqlx::query_as(select!(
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
    Ok(rows.into_iter().map(Membership::from).collect())
}

pub async fn insert(
    connection: &mut SqliteConnection,
    membership: &Membership,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO app_users_communities (id, user_id, community_id, role, inserted_at, updated_at, version, global_sync_version, deleted_at, deleted_by_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
    )
    .bind(membership.id.hyphenated())
    .bind(membership.user_id.hyphenated())
    .bind(membership.community_id.hyphenated())
    .bind(&membership.role)
    .bind(membership.inserted_at)
    .bind(membership.updated_at)
    .bind(membership.version)
    .bind(membership.global_sync_version)
    .bind(membership.deleted_at)
    .bind(membership.deleted_by_id.map(Uuid::hyphenated))
    .execute(connection)
    .await?;
    Ok(())
}

/// Writes the membership over its row; false when there is no such row.
pub async fn update(
    connection: &mut SqliteConnection,
    membership: &Membership,
) -> Result<bool, sqlx::Error> {
    let result = sqlx::query(
        "UPDATE app_users_communities SET role = $2, updated_at = $3, version = $4, global_sync_version = $5, deleted_at = $6, deleted_by_id = $7
         WHERE id = $1",
    )
    .bind(membership.id.hyphenated())
    .bind(&membership.role)
    .bind(membership.updated_at)
    .bind(membership.version)
    .bind(membership.global_sync_version)
    .bind(membership.deleted_at)
    .bind(membership.deleted_by_id.map(Uuid::hyphenated))
    .execute(connection)
    .await?;
    Ok(result.rows_affected() == 1)
}

/// Writes the server's row over the device's, or inserts it.
pub async fn upsert(
    connection: &mut SqliteConnection,
    membership: &Membership,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO app_users_communities (id, user_id, community_id, role, inserted_at, updated_at, version, global_sync_version, deleted_at, deleted_by_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
         ON CONFLICT (id) DO UPDATE SET
           user_id = excluded.user_id, community_id = excluded.community_id, role = excluded.role,
           inserted_at = excluded.inserted_at, updated_at = excluded.updated_at, version = excluded.version,
           global_sync_version = excluded.global_sync_version, deleted_at = excluded.deleted_at, deleted_by_id = excluded.deleted_by_id",
    )
    .bind(membership.id.hyphenated())
    .bind(membership.user_id.hyphenated())
    .bind(membership.community_id.hyphenated())
    .bind(&membership.role)
    .bind(membership.inserted_at)
    .bind(membership.updated_at)
    .bind(membership.version)
    .bind(membership.global_sync_version)
    .bind(membership.deleted_at)
    .bind(membership.deleted_by_id.map(Uuid::hyphenated))
    .execute(connection)
    .await?;
    Ok(())
}

/// Removes the row itself, when a device's row was replaced by the
/// server's under another id, or its create refused.
pub async fn delete_row(connection: &mut SqliteConnection, id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM app_users_communities WHERE id = $1")
        .bind(id.hyphenated())
        .execute(connection)
        .await?;
    Ok(())
}

pub async fn list_of_user_deleted_at(
    connection: &mut SqliteConnection,
    user_id: Uuid,
    deleted_at: DateTime<Utc>,
) -> Result<Vec<Membership>, sqlx::Error> {
    let rows: Vec<MembershipRow> = sqlx::query_as(select!(
        "WHERE user_id = $1 AND deleted_at = $2 ORDER BY inserted_at, id"
    ))
    .bind(user_id.hyphenated())
    .bind(deleted_at)
    .fetch_all(connection)
    .await?;
    Ok(rows.into_iter().map(Membership::from).collect())
}

pub async fn list_of_community_deleted_at(
    connection: &mut SqliteConnection,
    community_id: Uuid,
    deleted_at: DateTime<Utc>,
) -> Result<Vec<Membership>, sqlx::Error> {
    let rows: Vec<MembershipRow> = sqlx::query_as(select!(
        "WHERE community_id = $1 AND deleted_at = $2 ORDER BY inserted_at, id"
    ))
    .bind(community_id.hyphenated())
    .bind(deleted_at)
    .fetch_all(connection)
    .await?;
    Ok(rows.into_iter().map(Membership::from).collect())
}
