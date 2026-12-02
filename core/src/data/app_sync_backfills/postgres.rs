//! The `app_sync_backfills` table: the grants a device still has to ask
//! the server for everything of, one row each.

use sqlx::PgConnection;
use uuid::Uuid;

pub async fn insert_if_missing(
    connection: &mut PgConnection,
    kind: &str,
    id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO app_sync_backfills (grant_kind, grant_id) VALUES ($1, $2)
         ON CONFLICT (grant_kind, grant_id) DO NOTHING",
    )
    .bind(kind)
    .bind(id)
    .execute(connection)
    .await?;
    Ok(())
}

pub async fn list(
    connection: &mut PgConnection,
) -> Result<Vec<(String, Uuid, Option<String>)>, sqlx::Error> {
    sqlx::query_as(
        "SELECT grant_kind, grant_id, continuation FROM app_sync_backfills ORDER BY grant_kind, grant_id",
    )
    .fetch_all(connection)
    .await
}

pub async fn delete(
    connection: &mut PgConnection,
    kind: &str,
    id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM app_sync_backfills WHERE grant_kind = $1 AND grant_id = $2")
        .bind(kind)
        .bind(id)
        .execute(connection)
        .await?;
    Ok(())
}

pub async fn update_continuation(
    connection: &mut PgConnection,
    kind: &str,
    id: Uuid,
    continuation: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE app_sync_backfills SET continuation = $3 WHERE grant_kind = $1 AND grant_id = $2",
    )
    .bind(kind)
    .bind(id)
    .bind(continuation)
    .execute(connection)
    .await?;
    Ok(())
}
