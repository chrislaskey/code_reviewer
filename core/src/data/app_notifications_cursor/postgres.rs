//! The `app_notifications_cursor` table, one row, on PostgreSQL, the counterpart of `sqlite`.

use sqlx::PgConnection;

pub async fn get(connection: &mut PgConnection) -> Result<Option<i64>, sqlx::Error> {
    sqlx::query_scalar("SELECT last_read_version FROM app_notifications_cursor WHERE id = 1")
        .fetch_one(connection)
        .await
}

pub async fn get_locked(connection: &mut PgConnection) -> Result<Option<i64>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT last_read_version FROM app_notifications_cursor WHERE id = 1 FOR UPDATE",
    )
    .fetch_one(connection)
    .await
}

pub async fn update(connection: &mut PgConnection, version: i64) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE app_notifications_cursor SET last_read_version = $1 WHERE id = 1")
        .bind(version)
        .execute(connection)
        .await?;
    Ok(())
}
