//! User role records: the `UserRole` schema and the reads and writes of
//! `accounts_users_roles`, a person's roles on the server, outside any
//! community. Callers own and commit the transaction.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::database::Transaction;

pub const TABLE: &str = "accounts_users_roles";

/// One role of an account's, such as `ops_staff`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserRole {
    pub user_id: Uuid,
    pub role: String,
    pub inserted_at: DateTime<Utc>,
}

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

/// Lists the account's roles, by name.
pub async fn list_of_user(
    tx: &mut Transaction,
    user_id: Uuid,
) -> Result<Vec<UserRole>, sqlx::Error> {
    query!(tx, list_of_user(user_id))
}

/// Gives the account the role; one it has already stays as it was.
pub async fn create(tx: &mut Transaction, role: &UserRole) -> Result<(), sqlx::Error> {
    query!(
        tx,
        insert_if_missing(role.user_id, &role.role, role.inserted_at)
    )
}

/// Takes the role from the account, answering how many rows went: one,
/// or none when it did not have it.
pub async fn delete(tx: &mut Transaction, user_id: Uuid, role: &str) -> Result<u64, sqlx::Error> {
    query!(tx, delete(user_id, role))
}

/// Takes every role from the account, as its delete does.
pub async fn delete_of_user(tx: &mut Transaction, user_id: Uuid) -> Result<u64, sqlx::Error> {
    query!(tx, delete_of_user(user_id))
}
