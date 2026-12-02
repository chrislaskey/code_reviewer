//! The `app_sync_backfills` table: the grants a device still has to ask
//! the server for everything of, one row each.

use sqlx::SqliteConnection;
use uuid::Uuid;
use uuid::fmt::Hyphenated;

pub async fn insert_if_missing(
    connection: &mut SqliteConnection,
    kind: &str,
    id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO app_sync_backfills (grant_kind, grant_id) VALUES ($1, $2)
         ON CONFLICT (grant_kind, grant_id) DO NOTHING",
    )
    .bind(kind)
    .bind(id.hyphenated())
    .execute(connection)
    .await?;
    Ok(())
}

pub async fn list(
    connection: &mut SqliteConnection,
) -> Result<Vec<(String, Uuid, Option<String>)>, sqlx::Error> {
    let rows: Vec<(String, Hyphenated, Option<String>)> = sqlx::query_as(
        "SELECT grant_kind, grant_id, continuation FROM app_sync_backfills ORDER BY grant_kind, grant_id",
    )
    .fetch_all(connection)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(kind, id, continuation)| (kind, id.into_uuid(), continuation))
        .collect())
}

pub async fn delete(
    connection: &mut SqliteConnection,
    kind: &str,
    id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM app_sync_backfills WHERE grant_kind = $1 AND grant_id = $2")
        .bind(kind)
        .bind(id.hyphenated())
        .execute(connection)
        .await?;
    Ok(())
}

pub async fn update_continuation(
    connection: &mut SqliteConnection,
    kind: &str,
    id: Uuid,
    continuation: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE app_sync_backfills SET continuation = $3 WHERE grant_kind = $1 AND grant_id = $2",
    )
    .bind(kind)
    .bind(id.hyphenated())
    .bind(continuation)
    .execute(connection)
    .await?;
    Ok(())
}
