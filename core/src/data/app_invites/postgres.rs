//! The `app_invites` table, the counterpart of `sqlite`.

use chrono::{DateTime, Utc};
use sqlx::{FromRow, PgConnection};
use uuid::Uuid;

use super::Invite;

#[derive(FromRow)]
struct InviteRow {
    id: Uuid,
    community_id: Uuid,
    email: String,
    code_hash: String,
    created_by_id: Uuid,
    accepted_by_id: Option<Uuid>,
    expires_at: DateTime<Utc>,
    accepted_at: Option<DateTime<Utc>>,
    declined_at: Option<DateTime<Utc>>,
    inserted_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

impl From<InviteRow> for Invite {
    fn from(row: InviteRow) -> Invite {
        Invite {
            id: row.id,
            community_id: row.community_id,
            email: row.email,
            code_hash: row.code_hash,
            created_by_id: row.created_by_id,
            accepted_by_id: row.accepted_by_id,
            expires_at: row.expires_at,
            accepted_at: row.accepted_at,
            declined_at: row.declined_at,
            inserted_at: row.inserted_at,
            updated_at: row.updated_at,
        }
    }
}

macro_rules! select {
    ($($rest:expr),+ $(,)?) => {
        concat!(
            "SELECT id, community_id, email, code_hash, created_by_id, accepted_by_id, expires_at, accepted_at, declined_at, inserted_at, updated_at FROM app_invites ",
            $($rest),+
        )
    };
}

pub async fn get(connection: &mut PgConnection, id: Uuid) -> Result<Option<Invite>, sqlx::Error> {
    let row: Option<InviteRow> = sqlx::query_as(select!("WHERE id = $1"))
        .bind(id)
        .fetch_optional(connection)
        .await?;
    Ok(row.map(Invite::from))
}

pub async fn get_by_code_hash(
    connection: &mut PgConnection,
    code_hash: &str,
) -> Result<Option<Invite>, sqlx::Error> {
    let row: Option<InviteRow> = sqlx::query_as(select!("WHERE code_hash = $1"))
        .bind(code_hash)
        .fetch_optional(connection)
        .await?;
    Ok(row.map(Invite::from))
}

pub async fn list_pending_for_email(
    connection: &mut PgConnection,
    email: &str,
    now: DateTime<Utc>,
) -> Result<Vec<Invite>, sqlx::Error> {
    let rows: Vec<InviteRow> = sqlx::query_as(select!(
        "WHERE email = $1 AND expires_at > $2 AND accepted_at IS NULL AND declined_at IS NULL
         ORDER BY inserted_at, id"
    ))
    .bind(email)
    .bind(now)
    .fetch_all(connection)
    .await?;
    Ok(rows.into_iter().map(Invite::from).collect())
}

pub async fn is_being_accepted_by(
    connection: &mut PgConnection,
    user_id: Uuid,
    community_id: Uuid,
) -> Result<bool, sqlx::Error> {
    let (accepting,): (bool,) = sqlx::query_as(
        "SELECT EXISTS (SELECT 1 FROM app_invites WHERE accepted_by_id = $1 AND community_id = $2 AND accepted_at IS NULL)",
    )
    .bind(user_id)
    .bind(community_id)
    .fetch_one(connection)
    .await?;
    Ok(accepting)
}

pub async fn count_created_by_since(
    connection: &mut PgConnection,
    user_id: Uuid,
    since: DateTime<Utc>,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT COUNT(*) FROM app_invites WHERE created_by_id = $1 AND inserted_at > $2",
    )
    .bind(user_id)
    .bind(since)
    .fetch_one(connection)
    .await
}

pub async fn count_to_email_since(
    connection: &mut PgConnection,
    email: &str,
    since: DateTime<Utc>,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT COUNT(*) FROM app_invites WHERE email = $1 AND inserted_at > $2")
        .bind(email)
        .bind(since)
        .fetch_one(connection)
        .await
}

pub async fn insert(connection: &mut PgConnection, invite: &Invite) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO app_invites (id, community_id, email, code_hash, created_by_id, accepted_by_id, expires_at, accepted_at, declined_at, inserted_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)",
    )
    .bind(invite.id)
    .bind(invite.community_id)
    .bind(&invite.email)
    .bind(&invite.code_hash)
    .bind(invite.created_by_id)
    .bind(invite.accepted_by_id)
    .bind(invite.expires_at)
    .bind(invite.accepted_at)
    .bind(invite.declined_at)
    .bind(invite.inserted_at)
    .bind(invite.updated_at)
    .execute(connection)
    .await?;
    Ok(())
}

pub async fn update_accepted_by(
    connection: &mut PgConnection,
    id: Uuid,
    user_id: Uuid,
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE app_invites SET accepted_by_id = $2, updated_at = $3 WHERE id = $1")
        .bind(id)
        .bind(user_id)
        .bind(now)
        .execute(connection)
        .await?;
    Ok(())
}

pub async fn expire_pending_of_community_and_email(
    connection: &mut PgConnection,
    community_id: Uuid,
    email: &str,
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE app_invites SET expires_at = $3, updated_at = $3
         WHERE community_id = $1 AND email = $2 AND expires_at > $3
           AND accepted_at IS NULL AND declined_at IS NULL",
    )
    .bind(community_id)
    .bind(email)
    .bind(now)
    .execute(connection)
    .await?;
    Ok(())
}

pub async fn update_accepted(
    connection: &mut PgConnection,
    id: Uuid,
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE app_invites SET accepted_at = $2, updated_at = $2 WHERE id = $1")
        .bind(id)
        .bind(now)
        .execute(connection)
        .await?;
    Ok(())
}

pub async fn update_declined(
    connection: &mut PgConnection,
    id: Uuid,
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE app_invites SET declined_at = $2, updated_at = $2 WHERE id = $1")
        .bind(id)
        .bind(now)
        .execute(connection)
        .await?;
    Ok(())
}

pub async fn expire_pending_created_by(
    connection: &mut PgConnection,
    user_id: Uuid,
    now: DateTime<Utc>,
) -> Result<u64, sqlx::Error> {
    let done = sqlx::query(
        "UPDATE app_invites SET expires_at = $2, updated_at = $2
         WHERE created_by_id = $1 AND expires_at > $2
           AND accepted_at IS NULL AND declined_at IS NULL",
    )
    .bind(user_id)
    .bind(now)
    .execute(connection)
    .await?;
    Ok(done.rows_affected())
}
