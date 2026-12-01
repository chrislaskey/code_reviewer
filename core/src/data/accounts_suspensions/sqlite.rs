//! The `accounts_suspensions` table. Ids are UUIDv7 text, as in every
//! SQLite table; the row type here turns them into `Suspension`'s `Uuid`.

use chrono::{DateTime, Utc};
use sqlx::{FromRow, SqliteConnection};
use uuid::Uuid;
use uuid::fmt::Hyphenated;

use super::Suspension;

#[derive(FromRow)]
struct SuspensionRow {
    id: Hyphenated,
    user_id: Hyphenated,
    email: String,
    reason: String,
    notes: Option<String>,
    source: String,
    created_by_id: Option<Hyphenated>,
    ended_at: Option<DateTime<Utc>>,
    ended_by_id: Option<Hyphenated>,
    end_notes: Option<String>,
    account_deleted_at: Option<DateTime<Utc>>,
    account_deleted_by_id: Option<Hyphenated>,
    inserted_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

impl From<SuspensionRow> for Suspension {
    fn from(row: SuspensionRow) -> Suspension {
        Suspension {
            id: row.id.into_uuid(),
            user_id: row.user_id.into_uuid(),
            email: row.email,
            reason: row.reason,
            notes: row.notes,
            source: row.source,
            created_by_id: row.created_by_id.map(Hyphenated::into_uuid),
            ended_at: row.ended_at,
            ended_by_id: row.ended_by_id.map(Hyphenated::into_uuid),
            end_notes: row.end_notes,
            account_deleted_at: row.account_deleted_at,
            account_deleted_by_id: row.account_deleted_by_id.map(Hyphenated::into_uuid),
            inserted_at: row.inserted_at,
            updated_at: row.updated_at,
        }
    }
}

macro_rules! select {
    ($($rest:expr),+ $(,)?) => {
        concat!(
            "SELECT id, user_id, email, reason, notes, source, created_by_id, ended_at, ended_by_id, end_notes, account_deleted_at, account_deleted_by_id, inserted_at, updated_at FROM accounts_suspensions ",
            $($rest),+
        )
    };
}

pub async fn list_all(
    connection: &mut SqliteConnection,
    limit: i64,
) -> Result<Vec<Suspension>, sqlx::Error> {
    let rows: Vec<SuspensionRow> =
        sqlx::query_as(select!("ORDER BY inserted_at DESC, id DESC LIMIT $1"))
            .bind(limit)
            .fetch_all(connection)
            .await?;
    Ok(rows.into_iter().map(Suspension::from).collect())
}

pub async fn list_of_email(
    connection: &mut SqliteConnection,
    email: &str,
    limit: i64,
) -> Result<Vec<Suspension>, sqlx::Error> {
    let rows: Vec<SuspensionRow> = sqlx::query_as(select!(
        "WHERE email = $1 ORDER BY inserted_at DESC, id DESC LIMIT $2"
    ))
    .bind(email)
    .bind(limit)
    .fetch_all(connection)
    .await?;
    Ok(rows.into_iter().map(Suspension::from).collect())
}

pub async fn get(
    connection: &mut SqliteConnection,
    id: Uuid,
) -> Result<Option<Suspension>, sqlx::Error> {
    let row: Option<SuspensionRow> = sqlx::query_as(select!("WHERE id = $1"))
        .bind(id.hyphenated())
        .fetch_optional(connection)
        .await?;
    Ok(row.map(Suspension::from))
}

pub async fn get_live_of_user(
    connection: &mut SqliteConnection,
    user_id: Uuid,
) -> Result<Option<Suspension>, sqlx::Error> {
    let row: Option<SuspensionRow> = sqlx::query_as(select!(
        "WHERE user_id = $1 AND ended_at IS NULL ORDER BY inserted_at DESC LIMIT 1"
    ))
    .bind(user_id.hyphenated())
    .fetch_optional(connection)
    .await?;
    Ok(row.map(Suspension::from))
}

pub async fn insert(
    connection: &mut SqliteConnection,
    suspension: &Suspension,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO accounts_suspensions (id, user_id, email, reason, notes, source, created_by_id, ended_at, ended_by_id, end_notes, account_deleted_at, account_deleted_by_id, inserted_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14)",
    )
    .bind(suspension.id.hyphenated())
    .bind(suspension.user_id.hyphenated())
    .bind(&suspension.email)
    .bind(&suspension.reason)
    .bind(&suspension.notes)
    .bind(&suspension.source)
    .bind(suspension.created_by_id.map(|id| id.hyphenated()))
    .bind(suspension.ended_at)
    .bind(suspension.ended_by_id.map(|id| id.hyphenated()))
    .bind(&suspension.end_notes)
    .bind(suspension.account_deleted_at)
    .bind(suspension.account_deleted_by_id.map(|id| id.hyphenated()))
    .bind(suspension.inserted_at)
    .bind(suspension.updated_at)
    .execute(connection)
    .await?;
    Ok(())
}

pub async fn update_ended(
    connection: &mut SqliteConnection,
    suspension: &Suspension,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE accounts_suspensions SET ended_at = $2, ended_by_id = $3, end_notes = $4, updated_at = $5
         WHERE id = $1",
    )
    .bind(suspension.id.hyphenated())
    .bind(suspension.ended_at)
    .bind(suspension.ended_by_id.map(|id| id.hyphenated()))
    .bind(&suspension.end_notes)
    .bind(suspension.updated_at)
    .execute(connection)
    .await?;
    Ok(())
}

pub async fn list_live(connection: &mut SqliteConnection) -> Result<Vec<Suspension>, sqlx::Error> {
    let rows: Vec<SuspensionRow> = sqlx::query_as(select!(
        "WHERE ended_at IS NULL ORDER BY inserted_at DESC, id DESC"
    ))
    .fetch_all(connection)
    .await?;
    Ok(rows.into_iter().map(Suspension::from).collect())
}

pub async fn update_account_deleted(
    connection: &mut SqliteConnection,
    suspension: &Suspension,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE accounts_suspensions SET account_deleted_at = $2, account_deleted_by_id = $3, updated_at = $4
         WHERE id = $1",
    )
    .bind(suspension.id.hyphenated())
    .bind(suspension.account_deleted_at)
    .bind(suspension.account_deleted_by_id.map(|id| id.hyphenated()))
    .bind(suspension.updated_at)
    .execute(connection)
    .await?;
    Ok(())
}
