//! Product grant records: the `UserProductGrant` schema and the reads
//! and writes of `accounts_users_product_grants`, the grants of the
//! products a person holds, synced to their own devices, with the sync
//! columns every synced row carries. Callers own and commit the
//! transaction. Writes are crate-private: only the server writes them,
//! from its copy of the stores, through `accounts::user_product_grants`.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[cfg(feature = "stripe")]
use crate::data::app_sync_changes;
use crate::database::Transaction;
#[cfg(feature = "stripe")]
use crate::deployment::Role;
use crate::sync::VersionRange;

pub const TABLE: &str = "accounts_users_product_grants";

/// One grant an account holds, such as `single_user_subscription`, by
/// its key in `core/entitlements.toml`; deleted once no longer held.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserProductGrant {
    pub id: Uuid,
    pub user_id: Uuid,
    pub product_grant: String,
    /// A plan's period end; none for a one-time purchase.
    pub ends_at: Option<DateTime<Utc>>,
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

/// The account's live grants, by key.
pub async fn list_of_user(
    tx: &mut Transaction,
    user_id: Uuid,
) -> Result<Vec<UserProductGrant>, sqlx::Error> {
    query!(tx, list_live_of_user(user_id))
}

/// The account's row for the grant, deleted or not.
pub async fn get_by_user_and_product_grant(
    tx: &mut Transaction,
    user_id: Uuid,
    product_grant: &str,
) -> Result<Option<UserProductGrant>, sqlx::Error> {
    query!(tx, get_by_user_and_product_grant(user_id, product_grant))
}

/// Inserts a new row. On the server this publishes it: the row gets the
/// next global sync version, recorded in `app_sync_changes` in this
/// transaction.
#[cfg(feature = "stripe")]
pub(crate) async fn create(
    tx: &mut Transaction,
    role: Role,
    mut user_product_grant: UserProductGrant,
) -> Result<UserProductGrant, sqlx::Error> {
    user_product_grant.global_sync_version = app_sync_changes::stamp(
        tx,
        role,
        TABLE,
        user_product_grant.id,
        user_product_grant.global_sync_version,
    )
    .await?;
    query!(tx, insert(&user_product_grant))?;
    Ok(user_product_grant)
}

/// Writes the row over its stored one, a soft delete or its undoing,
/// and publishes it on the server as `create` does.
#[cfg(feature = "stripe")]
pub(crate) async fn update(
    tx: &mut Transaction,
    role: Role,
    mut user_product_grant: UserProductGrant,
) -> Result<UserProductGrant, sqlx::Error> {
    user_product_grant.global_sync_version = app_sync_changes::stamp(
        tx,
        role,
        TABLE,
        user_product_grant.id,
        user_product_grant.global_sync_version,
    )
    .await?;
    query!(tx, update(&user_product_grant))?;
    Ok(user_product_grant)
}

/// Explicit replication access for internal resource workflows.
pub mod replication {
    use super::*;

    /// Reads protocol state, including tombstones, in the caller transaction.
    pub async fn get(
        tx: &mut Transaction,
        id: Uuid,
    ) -> Result<Option<UserProductGrant>, sqlx::Error> {
        query!(tx, get(id))
    }

    /// The user's own rows the server wrote after the cursor: a grant is
    /// seen by its user alone.
    pub async fn list_synced_after(
        tx: &mut Transaction,
        user_id: Uuid,
        range: &VersionRange,
        limit: usize,
    ) -> Result<Vec<UserProductGrant>, sqlx::Error> {
        query!(tx, list_synced_after(user_id, range, limit))
    }

    /// Persists the server's row as it is.
    pub(crate) async fn upsert(
        tx: &mut Transaction,
        user_product_grant: &UserProductGrant,
    ) -> Result<(), sqlx::Error> {
        query!(tx, upsert(user_product_grant))
    }

    /// Removes the row outright.
    pub(crate) async fn delete(tx: &mut Transaction, id: Uuid) -> Result<(), sqlx::Error> {
        query!(tx, delete(id))
    }
}

/// Explicit maintenance access for internal resource workflows.
pub(crate) mod maintenance {
    use super::*;

    /// Deletes every grant of the account, with it.
    pub(crate) async fn delete_of_user(
        tx: &mut Transaction,
        user_id: Uuid,
    ) -> Result<u64, sqlx::Error> {
        query!(tx, delete_of_user(user_id))
    }

    /// Deletes the grants whose account is gone, which the purge removed;
    /// how many.
    pub(crate) async fn delete_without_account(tx: &mut Transaction) -> Result<u64, sqlx::Error> {
        query!(tx, delete_without_account())
    }
}
