//! The `app_join_requests` table, the counterpart of `sqlite`.

use chrono::{DateTime, Utc};
use sqlx::{FromRow, PgConnection};
use uuid::Uuid;

use super::JoinRequest;

#[derive(FromRow)]
struct JoinRequestRow {
    id: Uuid,
    community_id: Uuid,
    user_id: Uuid,
    approved_by_id: Option<Uuid>,
    approved_at: Option<DateTime<Utc>>,
    declined_by_id: Option<Uuid>,
    declined_at: Option<DateTime<Utc>>,
    cancelled_at: Option<DateTime<Utc>>,
    inserted_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

impl From<JoinRequestRow> for JoinRequest {
    fn from(row: JoinRequestRow) -> JoinRequest {
        JoinRequest {
            id: row.id,
            community_id: row.community_id,
            user_id: row.user_id,
            approved_by_id: row.approved_by_id,
            approved_at: row.approved_at,
            declined_by_id: row.declined_by_id,
            declined_at: row.declined_at,
            cancelled_at: row.cancelled_at,
            inserted_at: row.inserted_at,
            updated_at: row.updated_at,
        }
    }
}

macro_rules! select {
    ($($rest:expr),+ $(,)?) => {
        concat!(
            "SELECT id, community_id, user_id, approved_by_id, approved_at, declined_by_id, declined_at, cancelled_at, inserted_at, updated_at FROM app_join_requests ",
            $($rest),+
        )
    };
}

/// A request waiting: neither answered nor cancelled.
macro_rules! waiting {
    () => {
        "approved_at IS NULL AND declined_at IS NULL AND cancelled_at IS NULL"
    };
}

pub async fn get(
    connection: &mut PgConnection,
    id: Uuid,
) -> Result<Option<JoinRequest>, sqlx::Error> {
    let row: Option<JoinRequestRow> = sqlx::query_as(select!("WHERE id = $1"))
        .bind(id)
        .fetch_optional(connection)
        .await?;
    Ok(row.map(JoinRequest::from))
}

pub async fn get_waiting_of_user_and_community(
    connection: &mut PgConnection,
    user_id: Uuid,
    community_id: Uuid,
) -> Result<Option<JoinRequest>, sqlx::Error> {
    let row: Option<JoinRequestRow> = sqlx::query_as(select!(
        "WHERE user_id = $1 AND community_id = $2 AND ",
        waiting!()
    ))
    .bind(user_id)
    .bind(community_id)
    .fetch_optional(connection)
    .await?;
    Ok(row.map(JoinRequest::from))
}

pub async fn list_waiting_of_user(
    connection: &mut PgConnection,
    user_id: Uuid,
) -> Result<Vec<JoinRequest>, sqlx::Error> {
    let rows: Vec<JoinRequestRow> = sqlx::query_as(select!(
        "WHERE user_id = $1 AND ",
        waiting!(),
        " ORDER BY inserted_at, id"
    ))
    .bind(user_id)
    .fetch_all(connection)
    .await?;
    Ok(rows.into_iter().map(JoinRequest::from).collect())
}

pub async fn list_waiting_of_community(
    connection: &mut PgConnection,
    community_id: Uuid,
) -> Result<Vec<JoinRequest>, sqlx::Error> {
    let rows: Vec<JoinRequestRow> = sqlx::query_as(select!(
        "WHERE community_id = $1 AND ",
        waiting!(),
        " ORDER BY inserted_at, id"
    ))
    .bind(community_id)
    .fetch_all(connection)
    .await?;
    Ok(rows.into_iter().map(JoinRequest::from).collect())
}

pub async fn is_being_approved_for(
    connection: &mut PgConnection,
    user_id: Uuid,
    community_id: Uuid,
) -> Result<bool, sqlx::Error> {
    let (approving,): (bool,) = sqlx::query_as(
        "SELECT EXISTS (SELECT 1 FROM app_join_requests
           WHERE user_id = $1 AND community_id = $2
             AND approved_by_id IS NOT NULL AND approved_at IS NULL)",
    )
    .bind(user_id)
    .bind(community_id)
    .fetch_one(connection)
    .await?;
    Ok(approving)
}

pub async fn count_of_user_since(
    connection: &mut PgConnection,
    user_id: Uuid,
    since: DateTime<Utc>,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT COUNT(*) FROM app_join_requests WHERE user_id = $1 AND inserted_at > $2",
    )
    .bind(user_id)
    .bind(since)
    .fetch_one(connection)
    .await
}

pub async fn count_of_user_and_community_since(
    connection: &mut PgConnection,
    user_id: Uuid,
    community_id: Uuid,
    since: DateTime<Utc>,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT COUNT(*) FROM app_join_requests WHERE user_id = $1 AND community_id = $2 AND inserted_at > $3",
    )
    .bind(user_id)
    .bind(community_id)
    .bind(since)
    .fetch_one(connection)
    .await
}

pub async fn insert(
    connection: &mut PgConnection,
    request: &JoinRequest,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO app_join_requests (id, community_id, user_id, approved_by_id, approved_at, declined_by_id, declined_at, cancelled_at, inserted_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
    )
    .bind(request.id)
    .bind(request.community_id)
    .bind(request.user_id)
    .bind(request.approved_by_id)
    .bind(request.approved_at)
    .bind(request.declined_by_id)
    .bind(request.declined_at)
    .bind(request.cancelled_at)
    .bind(request.inserted_at)
    .bind(request.updated_at)
    .execute(connection)
    .await?;
    Ok(())
}

pub async fn update_approved_by(
    connection: &mut PgConnection,
    id: Uuid,
    admin_id: Uuid,
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE app_join_requests SET approved_by_id = $2, updated_at = $3 WHERE id = $1")
        .bind(id)
        .bind(admin_id)
        .bind(now)
        .execute(connection)
        .await?;
    Ok(())
}

pub async fn update_approved(
    connection: &mut PgConnection,
    id: Uuid,
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE app_join_requests SET approved_at = $2, updated_at = $2 WHERE id = $1")
        .bind(id)
        .bind(now)
        .execute(connection)
        .await?;
    Ok(())
}

pub async fn update_declined(
    connection: &mut PgConnection,
    id: Uuid,
    admin_id: Uuid,
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE app_join_requests SET declined_by_id = $2, declined_at = $3, updated_at = $3 WHERE id = $1",
    )
    .bind(id)
    .bind(admin_id)
    .bind(now)
    .execute(connection)
    .await?;
    Ok(())
}

pub async fn update_cancelled(
    connection: &mut PgConnection,
    id: Uuid,
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE app_join_requests SET cancelled_at = $2, updated_at = $2 WHERE id = $1")
        .bind(id)
        .bind(now)
        .execute(connection)
        .await?;
    Ok(())
}
