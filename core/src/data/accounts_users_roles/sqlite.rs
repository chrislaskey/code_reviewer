//! The `accounts_users_roles` table. Ids are UUIDv7 text; the row type
//! here turns them into `UserRole`'s types.

use chrono::{DateTime, Utc};
use sqlx::{FromRow, SqliteConnection};
use uuid::Uuid;
use uuid::fmt::Hyphenated;

use super::UserRole;
use crate::sync::VersionRange;

#[derive(FromRow)]
struct UserRoleRow {
    id: Hyphenated,
    user_id: Hyphenated,
    role: String,
    inserted_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
    version: i64,
    global_sync_version: Option<i64>,
    deleted_at: Option<DateTime<Utc>>,
    deleted_by_id: Option<Hyphenated>,
}

impl From<UserRoleRow> for UserRole {
    fn from(row: UserRoleRow) -> UserRole {
        UserRole {
            id: row.id.into_uuid(),
            user_id: row.user_id.into_uuid(),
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
            "SELECT id, user_id, role, inserted_at, updated_at, version, global_sync_version, deleted_at, deleted_by_id FROM accounts_users_roles ",
            $($rest),+
        )
    };
}

pub async fn get(
    connection: &mut SqliteConnection,
    id: Uuid,
) -> Result<Option<UserRole>, sqlx::Error> {
    let row: Option<UserRoleRow> = sqlx::query_as(select!("WHERE id = $1"))
        .bind(id.hyphenated())
        .fetch_optional(connection)
        .await?;
    Ok(row.map(UserRole::from))
}

pub async fn get_by_user_and_role(
    connection: &mut SqliteConnection,
    user_id: Uuid,
    role: &str,
) -> Result<Option<UserRole>, sqlx::Error> {
    let row: Option<UserRoleRow> = sqlx::query_as(select!("WHERE user_id = $1 AND role = $2"))
        .bind(user_id.hyphenated())
        .bind(role)
        .fetch_optional(connection)
        .await?;
    Ok(row.map(UserRole::from))
}

pub async fn list_live_of_user(
    connection: &mut SqliteConnection,
    user_id: Uuid,
) -> Result<Vec<UserRole>, sqlx::Error> {
    let rows: Vec<UserRoleRow> = sqlx::query_as(select!(
        "WHERE user_id = $1 AND deleted_at IS NULL ORDER BY role"
    ))
    .bind(user_id.hyphenated())
    .fetch_all(connection)
    .await?;
    Ok(rows.into_iter().map(UserRole::from).collect())
}

pub async fn list_synced_after(
    connection: &mut SqliteConnection,
    user_id: Uuid,
    range: &VersionRange,
    limit: usize,
) -> Result<Vec<UserRole>, sqlx::Error> {
    let rows: Vec<UserRoleRow> = sqlx::query_as(select!(
        "WHERE global_sync_version > $2 AND global_sync_version <= $3 AND user_id = $1
         ORDER BY global_sync_version LIMIT $4"
    ))
    .bind(user_id.hyphenated())
    .bind(range.after)
    .bind(range.through)
    .bind(i64::try_from(limit).unwrap_or(i64::MAX))
    .fetch_all(connection)
    .await?;
    Ok(rows.into_iter().map(UserRole::from).collect())
}

pub async fn insert(
    connection: &mut SqliteConnection,
    user_role: &UserRole,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO accounts_users_roles (id, user_id, role, inserted_at, updated_at, version, global_sync_version, deleted_at, deleted_by_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
    )
    .bind(user_role.id.hyphenated())
    .bind(user_role.user_id.hyphenated())
    .bind(&user_role.role)
    .bind(user_role.inserted_at)
    .bind(user_role.updated_at)
    .bind(user_role.version)
    .bind(user_role.global_sync_version)
    .bind(user_role.deleted_at)
    .bind(user_role.deleted_by_id.map(Uuid::hyphenated))
    .execute(connection)
    .await?;
    Ok(())
}

pub async fn update(
    connection: &mut SqliteConnection,
    user_role: &UserRole,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE accounts_users_roles SET updated_at = $2, version = $3, global_sync_version = $4, deleted_at = $5, deleted_by_id = $6
         WHERE id = $1",
    )
    .bind(user_role.id.hyphenated())
    .bind(user_role.updated_at)
    .bind(user_role.version)
    .bind(user_role.global_sync_version)
    .bind(user_role.deleted_at)
    .bind(user_role.deleted_by_id.map(Uuid::hyphenated))
    .execute(connection)
    .await?;
    Ok(())
}

pub async fn upsert(
    connection: &mut SqliteConnection,
    user_role: &UserRole,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO accounts_users_roles (id, user_id, role, inserted_at, updated_at, version, global_sync_version, deleted_at, deleted_by_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
         ON CONFLICT (id) DO UPDATE SET
           user_id = excluded.user_id, role = excluded.role,
           inserted_at = excluded.inserted_at, updated_at = excluded.updated_at,
           version = excluded.version, global_sync_version = excluded.global_sync_version,
           deleted_at = excluded.deleted_at, deleted_by_id = excluded.deleted_by_id",
    )
    .bind(user_role.id.hyphenated())
    .bind(user_role.user_id.hyphenated())
    .bind(&user_role.role)
    .bind(user_role.inserted_at)
    .bind(user_role.updated_at)
    .bind(user_role.version)
    .bind(user_role.global_sync_version)
    .bind(user_role.deleted_at)
    .bind(user_role.deleted_by_id.map(Uuid::hyphenated))
    .execute(connection)
    .await?;
    Ok(())
}

pub async fn delete(connection: &mut SqliteConnection, id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM accounts_users_roles WHERE id = $1")
        .bind(id.hyphenated())
        .execute(connection)
        .await?;
    Ok(())
}

pub async fn delete_of_user(
    connection: &mut SqliteConnection,
    user_id: Uuid,
) -> Result<u64, sqlx::Error> {
    let result = sqlx::query("DELETE FROM accounts_users_roles WHERE user_id = $1")
        .bind(user_id.hyphenated())
        .execute(connection)
        .await?;
    Ok(result.rows_affected())
}

pub async fn delete_without_account(connection: &mut SqliteConnection) -> Result<u64, sqlx::Error> {
    let result = sqlx::query(
        "DELETE FROM accounts_users_roles WHERE user_id NOT IN (SELECT id FROM accounts_users)",
    )
    .execute(connection)
    .await?;
    Ok(result.rows_affected())
}
