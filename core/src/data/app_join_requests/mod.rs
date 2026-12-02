//! Join request records: the `JoinRequest` schema and the reads and
//! writes of `app_join_requests`. Only the server holds them, see
//! `app::join_requests`. Every request is kept, with who answered it and
//! when, or when its person cancelled it; one waiting has none of those.
//! Callers own and commit the transaction.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::database::Transaction;

pub const TABLE: &str = "app_join_requests";

/// A person's request to join a community.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JoinRequest {
    pub id: Uuid,
    pub community_id: Uuid,
    /// Who asked.
    pub user_id: Uuid,
    /// The admin who approved it, set before its person is made a
    /// member, see `app::memberships`.
    pub approved_by_id: Option<Uuid>,
    pub approved_at: Option<DateTime<Utc>>,
    pub declined_by_id: Option<Uuid>,
    pub declined_at: Option<DateTime<Utc>>,
    pub cancelled_at: Option<DateTime<Utc>>,
    pub inserted_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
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

/// The row by its id.
pub async fn get(tx: &mut Transaction, id: Uuid) -> Result<Option<JoinRequest>, sqlx::Error> {
    query!(tx, get(id))
}

/// The user's request waiting to join the community, if any.
pub async fn get_waiting_of_user_and_community(
    tx: &mut Transaction,
    user_id: Uuid,
    community_id: Uuid,
) -> Result<Option<JoinRequest>, sqlx::Error> {
    query!(tx, get_waiting_of_user_and_community(user_id, community_id))
}

/// The user's requests waiting, oldest first.
pub async fn list_waiting_of_user(
    tx: &mut Transaction,
    user_id: Uuid,
) -> Result<Vec<JoinRequest>, sqlx::Error> {
    query!(tx, list_waiting_of_user(user_id))
}

/// The community's requests waiting, oldest first.
pub async fn list_waiting_of_community(
    tx: &mut Transaction,
    community_id: Uuid,
) -> Result<Vec<JoinRequest>, sqlx::Error> {
    query!(tx, list_waiting_of_community(community_id))
}

/// Whether the user's request to join the community is being approved
/// now: marked approved by an admin, its membership not yet made.
pub async fn is_being_approved_for(
    tx: &mut Transaction,
    user_id: Uuid,
    community_id: Uuid,
) -> Result<bool, sqlx::Error> {
    query!(tx, is_being_approved_for(user_id, community_id))
}

/// How many requests the user made since the time, to any community.
pub async fn count_of_user_since(
    tx: &mut Transaction,
    user_id: Uuid,
    since: DateTime<Utc>,
) -> Result<i64, sqlx::Error> {
    query!(tx, count_of_user_since(user_id, since))
}

/// How many requests the user made to the community since the time.
pub async fn count_of_user_and_community_since(
    tx: &mut Transaction,
    user_id: Uuid,
    community_id: Uuid,
    since: DateTime<Utc>,
) -> Result<i64, sqlx::Error> {
    query!(
        tx,
        count_of_user_and_community_since(user_id, community_id, since)
    )
}

/// Inserts a new row.
pub(crate) async fn create(tx: &mut Transaction, request: &JoinRequest) -> Result<(), sqlx::Error> {
    query!(tx, insert(request))
}

/// Marks the request approved by the admin, before its person is made a
/// member.
pub(crate) async fn update_approved_by(
    tx: &mut Transaction,
    id: Uuid,
    admin_id: Uuid,
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    query!(tx, update_approved_by(id, admin_id, now))
}

/// Marks the request approved, once its person is a member.
pub(crate) async fn update_approved(
    tx: &mut Transaction,
    id: Uuid,
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    query!(tx, update_approved(id, now))
}

/// Marks the request declined by the admin.
pub(crate) async fn update_declined(
    tx: &mut Transaction,
    id: Uuid,
    admin_id: Uuid,
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    query!(tx, update_declined(id, admin_id, now))
}

/// Marks the request cancelled by its person.
pub(crate) async fn update_cancelled(
    tx: &mut Transaction,
    id: Uuid,
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    query!(tx, update_cancelled(id, now))
}
