//! The `accounts_users_product_grants` table. Ids are UUIDv7 text; the row type
//! here turns them into `UserProductGrant`'s types.

use chrono::{DateTime, Utc};
use sqlx::{FromRow, SqliteConnection};
use uuid::Uuid;
use uuid::fmt::Hyphenated;

use super::UserProductGrant;
use crate::sync::VersionRange;

#[derive(FromRow)]
struct UserProductGrantRow {
    id: Hyphenated,
    user_id: Hyphenated,
    product_grant: String,
    ends_at: Option<DateTime<Utc>>,
    inserted_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
    version: i64,
    global_sync_version: Option<i64>,
    deleted_at: Option<DateTime<Utc>>,
    deleted_by_id: Option<Hyphenated>,
}

impl From<UserProductGrantRow> for UserProductGrant {
    fn from(row: UserProductGrantRow) -> UserProductGrant {
        UserProductGrant {
            id: row.id.into_uuid(),
            user_id: row.user_id.into_uuid(),
            product_grant: row.product_grant,
            ends_at: row.ends_at,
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
            "SELECT id, user_id, product_grant, ends_at, inserted_at, updated_at, version, global_sync_version, deleted_at, deleted_by_id FROM accounts_users_product_grants ",
            $($rest),+
        )
    };
}

pub async fn get(
    connection: &mut SqliteConnection,
    id: Uuid,
) -> Result<Option<UserProductGrant>, sqlx::Error> {
    let row: Option<UserProductGrantRow> = sqlx::query_as(select!("WHERE id = $1"))
        .bind(id.hyphenated())
        .fetch_optional(connection)
        .await?;
    Ok(row.map(UserProductGrant::from))
}

pub async fn get_by_user_and_product_grant(
    connection: &mut SqliteConnection,
    user_id: Uuid,
    product_grant: &str,
) -> Result<Option<UserProductGrant>, sqlx::Error> {
    let row: Option<UserProductGrantRow> =
        sqlx::query_as(select!("WHERE user_id = $1 AND product_grant = $2"))
            .bind(user_id.hyphenated())
            .bind(product_grant)
            .fetch_optional(connection)
            .await?;
    Ok(row.map(UserProductGrant::from))
}

pub async fn list_live_of_user(
    connection: &mut SqliteConnection,
    user_id: Uuid,
) -> Result<Vec<UserProductGrant>, sqlx::Error> {
    let rows: Vec<UserProductGrantRow> = sqlx::query_as(select!(
        "WHERE user_id = $1 AND deleted_at IS NULL ORDER BY product_grant"
    ))
    .bind(user_id.hyphenated())
    .fetch_all(connection)
    .await?;
    Ok(rows.into_iter().map(UserProductGrant::from).collect())
}

pub async fn list_synced_after(
    connection: &mut SqliteConnection,
    user_id: Uuid,
    range: &VersionRange,
    limit: usize,
) -> Result<Vec<UserProductGrant>, sqlx::Error> {
    let rows: Vec<UserProductGrantRow> = sqlx::query_as(select!(
        "WHERE global_sync_version > $2 AND global_sync_version <= $3 AND user_id = $1
         ORDER BY global_sync_version LIMIT $4"
    ))
    .bind(user_id.hyphenated())
    .bind(range.after)
    .bind(range.through)
    .bind(i64::try_from(limit).unwrap_or(i64::MAX))
    .fetch_all(connection)
    .await?;
    Ok(rows.into_iter().map(UserProductGrant::from).collect())
}

#[cfg(feature = "stripe")]
pub async fn insert(
    connection: &mut SqliteConnection,
    user_product_grant: &UserProductGrant,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO accounts_users_product_grants (id, user_id, product_grant, ends_at, inserted_at, updated_at, version, global_sync_version, deleted_at, deleted_by_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
    )
    .bind(user_product_grant.id.hyphenated())
    .bind(user_product_grant.user_id.hyphenated())
    .bind(&user_product_grant.product_grant)
    .bind(user_product_grant.ends_at)
    .bind(user_product_grant.inserted_at)
    .bind(user_product_grant.updated_at)
    .bind(user_product_grant.version)
    .bind(user_product_grant.global_sync_version)
    .bind(user_product_grant.deleted_at)
    .bind(user_product_grant.deleted_by_id.map(Uuid::hyphenated))
    .execute(connection)
    .await?;
    Ok(())
}

#[cfg(feature = "stripe")]
pub async fn update(
    connection: &mut SqliteConnection,
    user_product_grant: &UserProductGrant,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE accounts_users_product_grants SET ends_at = $2, updated_at = $3, version = $4, global_sync_version = $5, deleted_at = $6, deleted_by_id = $7
         WHERE id = $1",
    )
    .bind(user_product_grant.id.hyphenated())
    .bind(user_product_grant.ends_at)
    .bind(user_product_grant.updated_at)
    .bind(user_product_grant.version)
    .bind(user_product_grant.global_sync_version)
    .bind(user_product_grant.deleted_at)
    .bind(user_product_grant.deleted_by_id.map(Uuid::hyphenated))
    .execute(connection)
    .await?;
    Ok(())
}

pub async fn upsert(
    connection: &mut SqliteConnection,
    user_product_grant: &UserProductGrant,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO accounts_users_product_grants (id, user_id, product_grant, ends_at, inserted_at, updated_at, version, global_sync_version, deleted_at, deleted_by_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
         ON CONFLICT (id) DO UPDATE SET
           user_id = excluded.user_id, product_grant = excluded.product_grant, ends_at = excluded.ends_at,
           inserted_at = excluded.inserted_at, updated_at = excluded.updated_at,
           version = excluded.version, global_sync_version = excluded.global_sync_version,
           deleted_at = excluded.deleted_at, deleted_by_id = excluded.deleted_by_id",
    )
    .bind(user_product_grant.id.hyphenated())
    .bind(user_product_grant.user_id.hyphenated())
    .bind(&user_product_grant.product_grant)
    .bind(user_product_grant.ends_at)
    .bind(user_product_grant.inserted_at)
    .bind(user_product_grant.updated_at)
    .bind(user_product_grant.version)
    .bind(user_product_grant.global_sync_version)
    .bind(user_product_grant.deleted_at)
    .bind(user_product_grant.deleted_by_id.map(Uuid::hyphenated))
    .execute(connection)
    .await?;
    Ok(())
}

pub async fn delete(connection: &mut SqliteConnection, id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM accounts_users_product_grants WHERE id = $1")
        .bind(id.hyphenated())
        .execute(connection)
        .await?;
    Ok(())
}

pub async fn delete_of_user(
    connection: &mut SqliteConnection,
    user_id: Uuid,
) -> Result<u64, sqlx::Error> {
    let result = sqlx::query("DELETE FROM accounts_users_product_grants WHERE user_id = $1")
        .bind(user_id.hyphenated())
        .execute(connection)
        .await?;
    Ok(result.rows_affected())
}

pub async fn delete_without_account(connection: &mut SqliteConnection) -> Result<u64, sqlx::Error> {
    let result = sqlx::query(
        "DELETE FROM accounts_users_product_grants WHERE user_id NOT IN (SELECT id FROM accounts_users)",
    )
    .execute(connection)
    .await?;
    Ok(result.rows_affected())
}
