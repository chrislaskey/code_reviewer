//! The `accounts_push_tokens` table on PostgreSQL, the counterpart of
//! `sqlite`.

use chrono::{DateTime, Utc};
use sqlx::{FromRow, PgConnection};
use uuid::Uuid;

use super::PushToken;

#[derive(FromRow)]
struct PushTokenRow {
    id: Uuid,
    user_id: Uuid,
    accounts_token_id: Uuid,
    platform: String,
    environment: String,
    token: String,
    inserted_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

impl From<PushTokenRow> for PushToken {
    fn from(row: PushTokenRow) -> PushToken {
        PushToken {
            id: row.id,
            user_id: row.user_id,
            accounts_token_id: row.accounts_token_id,
            platform: row.platform,
            environment: row.environment,
            token: row.token,
            inserted_at: row.inserted_at,
            updated_at: row.updated_at,
        }
    }
}

pub async fn upsert(connection: &mut PgConnection, token: &PushToken) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO accounts_push_tokens
           (id, user_id, accounts_token_id, platform, environment, token, inserted_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
         ON CONFLICT (token) DO UPDATE SET user_id = excluded.user_id,
           accounts_token_id = excluded.accounts_token_id, platform = excluded.platform,
           environment = excluded.environment, updated_at = excluded.updated_at",
    )
    .bind(token.id)
    .bind(token.user_id)
    .bind(token.accounts_token_id)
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
    connection: &mut PgConnection,
    user_id: Uuid,
) -> Result<Vec<PushToken>, sqlx::Error> {
    let rows: Vec<PushTokenRow> = sqlx::query_as(
        "SELECT id, user_id, accounts_token_id, platform, environment, token, inserted_at, updated_at
         FROM accounts_push_tokens WHERE user_id = $1 ORDER BY inserted_at, id",
    )
    .bind(user_id)
    .fetch_all(connection)
    .await?;
    Ok(rows.into_iter().map(PushToken::from).collect())
}

pub async fn delete_by_token(
    connection: &mut PgConnection,
    token: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM accounts_push_tokens WHERE token = $1")
        .bind(token)
        .execute(connection)
        .await?;
    Ok(())
}
