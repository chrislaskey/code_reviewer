//! User role records: the `UserRole` schema and the reads and writes of
//! `accounts_users_roles`, a person's roles on the server, outside any
//! community, synced to their own devices, with the sync columns every
//! synced row carries. Callers own and commit the transaction. Writes
//! are crate-private: only the server's command line gives or takes a
//! role, through `accounts::user_roles`.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::data::app_sync_changes;
use crate::database::Transaction;
use crate::deployment::Role;
use crate::sync::VersionRange;

pub const TABLE: &str = "accounts_users_roles";

/// One role of an account's, such as `ops_staff`; deleted once taken.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserRole {
    pub id: Uuid,
    pub user_id: Uuid,
    pub role: String,
    pub inserted_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub version: i64,
    #[serde(with = "crate::sync::version::optional")]
    pub global_sync_version: Option<i64>,
    pub deleted_at: Option<DateTime<Utc>>,
    pub deleted_by_id: Option<Uuid>,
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

/// The account's live roles, by name.
pub async fn list_of_user(
    tx: &mut Transaction,
    user_id: Uuid,
) -> Result<Vec<UserRole>, sqlx::Error> {
    query!(tx, list_live_of_user(user_id))
}

/// The account's row for the role, deleted or not.
pub async fn get_by_user_and_role(
    tx: &mut Transaction,
    user_id: Uuid,
    role: &str,
) -> Result<Option<UserRole>, sqlx::Error> {
    query!(tx, get_by_user_and_role(user_id, role))
}

/// Inserts a new row. On the server this publishes it: the row gets the
/// next global sync version, recorded in `app_sync_changes` in this
/// transaction.
pub(crate) async fn create(
    tx: &mut Transaction,
    role: Role,
    mut user_role: UserRole,
) -> Result<UserRole, sqlx::Error> {
    user_role.global_sync_version =
        app_sync_changes::stamp(tx, role, TABLE, user_role.id, user_role.global_sync_version)
            .await?;
    query!(tx, insert(&user_role))?;
    Ok(user_role)
}

/// Writes the row over its stored one, a soft delete or its undoing,
/// and publishes it on the server as `create` does.
pub(crate) async fn update(
    tx: &mut Transaction,
    role: Role,
    mut user_role: UserRole,
) -> Result<UserRole, sqlx::Error> {
    user_role.global_sync_version =
        app_sync_changes::stamp(tx, role, TABLE, user_role.id, user_role.global_sync_version)
            .await?;
    query!(tx, update(&user_role))?;
    Ok(user_role)
}

/// Explicit replication access for internal resource workflows.
pub mod replication {
    use super::*;

    /// Reads protocol state, including tombstones, in the caller transaction.
    pub async fn get(tx: &mut Transaction, id: Uuid) -> Result<Option<UserRole>, sqlx::Error> {
        query!(tx, get(id))
    }

    /// The user's own rows the server wrote after the cursor: a role is
    /// seen by its user alone.
    pub async fn list_synced_after(
        tx: &mut Transaction,
        user_id: Uuid,
        range: &VersionRange,
        limit: usize,
    ) -> Result<Vec<UserRole>, sqlx::Error> {
        query!(tx, list_synced_after(user_id, range, limit))
    }

    /// Persists the server's row as it is.
    pub(crate) async fn upsert(
        tx: &mut Transaction,
        user_role: &UserRole,
    ) -> Result<(), sqlx::Error> {
        query!(tx, upsert(user_role))
    }

    /// Removes the row outright.
    pub(crate) async fn delete(tx: &mut Transaction, id: Uuid) -> Result<(), sqlx::Error> {
        query!(tx, delete(id))
    }
}

/// Explicit maintenance access for internal resource workflows.
pub(crate) mod maintenance {
    use super::*;

    /// Deletes every role of the account, with it.
    pub(crate) async fn delete_of_user(
        tx: &mut Transaction,
        user_id: Uuid,
    ) -> Result<u64, sqlx::Error> {
        query!(tx, delete_of_user(user_id))
    }

    /// Deletes the roles whose account is gone, which the purge removed;
    /// how many.
    pub(crate) async fn delete_without_account(tx: &mut Transaction) -> Result<u64, sqlx::Error> {
        query!(tx, delete_without_account())
    }
}
