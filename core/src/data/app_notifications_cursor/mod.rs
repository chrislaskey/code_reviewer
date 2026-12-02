//! How far the notifications' logger has read the change log: one row of
//! `app_notifications_cursor`, see `notifications::changes_logger`. Only
//! the server uses it. Callers own and commit the transaction.

use crate::database::Transaction;

#[cfg(feature = "postgres")]
mod postgres;
mod sqlite;

macro_rules! query {
    ($tx:expr, $function:ident($($argument:expr),* $(,)?)) => {
        match $tx {
            Transaction::Sqlite(tx) => sqlite::$function(&mut **tx, $($argument),*).await,
            #[cfg(feature = "postgres")]
            Transaction::Postgres(tx) => postgres::$function(&mut **tx, $($argument),*).await,
        }
    };
}

/// The global sync version of the last change read; none before the
/// first read.
pub(crate) async fn get(tx: &mut Transaction) -> Result<Option<i64>, sqlx::Error> {
    query!(tx, get())
}

/// `get`, with the row locked until the transaction ends, so two servers
/// never read the same changes. SQLite has one writer already.
pub(crate) async fn get_locked(tx: &mut Transaction) -> Result<Option<i64>, sqlx::Error> {
    query!(tx, get_locked())
}

/// Sets the global sync version of the last change read.
pub(crate) async fn update(tx: &mut Transaction, version: i64) -> Result<(), sqlx::Error> {
    query!(tx, update(version))
}
