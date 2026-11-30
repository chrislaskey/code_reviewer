//! The `accounts_users_roles` table, server only.

use chrono::{DateTime, Utc};
use sqlx::{FromRow, SqliteConnection};
use uuid::Uuid;
use uuid::fmt::Hyphenated;

use super::UserRole;

#[derive(FromRow)]
struct UserRoleRow {
    user_id: Hyphenated,
    role: String,
    inserted_at: DateTime<Utc>,
}

impl From<UserRoleRow> for UserRole {
    fn from(row: UserRoleRow) -> UserRole {
        UserRole {
            user_id: row.user_id.into_uuid(),
            role: row.role,
            inserted_at: row.inserted_at,
        }
    }
}

pub async fn list_of_user(
    connection: &mut SqliteConnection,
    user_id: Uuid,
) -> Result<Vec<UserRole>, sqlx::Error> {
    let rows: Vec<UserRoleRow> = sqlx::query_as(
        "SELECT user_id, role, inserted_at FROM accounts_users_roles WHERE user_id = $1 ORDER BY role",
    )
    .bind(user_id.hyphenated())
    .fetch_all(connection)
    .await?;
    Ok(rows.into_iter().map(UserRole::from).collect())
}

pub async fn insert_if_missing(
    connection: &mut SqliteConnection,
    user_id: Uuid,
    role: &str,
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO accounts_users_roles (user_id, role, inserted_at) VALUES ($1, $2, $3)
         ON CONFLICT (user_id, role) DO NOTHING",
    )
    .bind(user_id.hyphenated())
    .bind(role)
    .bind(now)
    .execute(connection)
    .await?;
    Ok(())
}

pub async fn delete(
    connection: &mut SqliteConnection,
    user_id: Uuid,
    role: &str,
) -> Result<u64, sqlx::Error> {
    let result = sqlx::query("DELETE FROM accounts_users_roles WHERE user_id = $1 AND role = $2")
        .bind(user_id.hyphenated())
        .bind(role)
        .execute(connection)
        .await?;
    Ok(result.rows_affected())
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
