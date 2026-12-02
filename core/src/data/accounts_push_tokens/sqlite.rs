//! The `accounts_push_tokens` table on SQLite.

use chrono::{DateTime, Utc};
use sqlx::{FromRow, SqliteConnection};
use uuid::Uuid;
use uuid::fmt::Hyphenated;

use super::PushToken;

#[derive(FromRow)]
struct PushTokenRow {
    id: Hyphenated,
    user_id: Hyphenated,
    accounts_token_id: Hyphenated,
    platform: String,
    environment: String,
    token: String,
    inserted_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

impl From<PushTokenRow> for PushToken {
    fn from(row: PushTokenRow) -> PushToken {
        PushToken {
            id: row.id.into_uuid(),
            user_id: row.user_id.into_uuid(),
            accounts_token_id: row.accounts_token_id.into_uuid(),
            platform: row.platform,
            environment: row.environment,
            token: row.token,
            inserted_at: row.inserted_at,
            updated_at: row.updated_at,
        }
    }
}

pub async fn upsert(
    connection: &mut SqliteConnection,
    token: &PushToken,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO accounts_push_tokens
           (id, user_id, accounts_token_id, platform, environment, token, inserted_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
         ON CONFLICT (token) DO UPDATE SET user_id = excluded.user_id,
           accounts_token_id = excluded.accounts_token_id, platform = excluded.platform,
           environment = excluded.environment, updated_at = excluded.updated_at",
    )
    .bind(token.id.hyphenated())
    .bind(token.user_id.hyphenated())
    .bind(token.accounts_token_id.hyphenated())
    .bind(&token.platform)
    .bind(&token.environment)
    .bind(&token.token)
    .bind(token.inserted_at)
    .bind(token.updated_at)
    .execute(connection)
    .await?;
    Ok(())
}

pub async fn list_of_user(
    connection: &mut SqliteConnection,
    user_id: Uuid,
) -> Result<Vec<PushToken>, sqlx::Error> {
    let rows: Vec<PushTokenRow> = sqlx::query_as(
        "SELECT id, user_id, accounts_token_id, platform, environment, token, inserted_at, updated_at
         FROM accounts_push_tokens WHERE user_id = $1 ORDER BY inserted_at, id",
    )
    .bind(user_id.hyphenated())
    .fetch_all(connection)
    .await?;
    Ok(rows.into_iter().map(PushToken::from).collect())
}

pub async fn delete_by_token(
    connection: &mut SqliteConnection,
    token: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM accounts_push_tokens WHERE token = $1")
        .bind(token)
        .execute(connection)
        .await?;
    Ok(())
}
