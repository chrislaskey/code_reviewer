//! Transaction-scoped sync backfills storage: the grants a device still
//! has to backfill, see `sync::grants`. Workflows own policy and commits.

use crate::data::app_sync_state::{from_json, to_json};
use crate::database::Transaction;
use crate::sync::Continuation;
use crate::sync::grants::Grant;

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

/// Queues a grant's backfill idempotently.
pub(crate) async fn create(tx: &mut Transaction, grant: Grant) -> Result<(), sqlx::Error> {
    query!(tx, insert_if_missing(grant.kind(), grant.id()))
}

/// A grant the device still has to backfill, with where its backfill
/// got to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Backfill {
    pub grant: Grant,
    /// The continuation of the next page, once one page is in.
    pub continuation: Option<Continuation>,
}

/// Lists queued backfills in grant order, leaving out a kind this app
/// does not have.
pub(crate) async fn list(tx: &mut Transaction) -> Result<Vec<Backfill>, sqlx::Error> {
    query!(tx, list())?
        .into_iter()
        .filter_map(|(kind, id, continuation)| {
            let grant = Grant::of_kind(&kind, id)?;
            Some(
                continuation
                    .as_deref()
                    .map(from_json)
                    .transpose()
                    .map(|continuation| Backfill {
                        grant,
                        continuation,
                    }),
            )
        })
        .collect()
}

/// Updates where a grant's backfill got to, in the same transaction as
/// its applied page.
pub(crate) async fn update_continuation(
    tx: &mut Transaction,
    grant: Grant,
    continuation: &Continuation,
) -> Result<(), sqlx::Error> {
    query!(
        tx,
        update_continuation(grant.kind(), grant.id(), &to_json(continuation)?)
    )
}

/// Removes the grant's backfill.
pub(crate) async fn delete(tx: &mut Transaction, grant: Grant) -> Result<(), sqlx::Error> {
    query!(tx, delete(grant.kind(), grant.id()))
}
