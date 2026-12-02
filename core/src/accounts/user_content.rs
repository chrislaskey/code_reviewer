//! A person's content, soft-deleted as one at one moment and revived
//! from that moment: what an account delete and a suspension both take
//! out of every community, see `docs/design/suspensions.md`. Reviving
//! brings back exactly what was deleted then, never a row the person
//! had deleted themselves, as rejoining a community does, see
//! `docs/design/offline-sync.md`. The purge removes it all 90 days on.

use chrono::{DateTime, Utc};
use thiserror::Error;

use crate::app::communities::{self, CommunityError};
use crate::app::memberships::{self, MembershipError};
use crate::data::app_communities;
use crate::data::app_events::EventSource;
use crate::data::app_users::User;
use crate::data::app_users_communities;
use crate::database::Transaction;
use crate::deployment::Role;
use crate::sync::synced_table::TableError;
use crate::sync::tables;

#[derive(Debug, Error)]
pub enum UserContentError {
    #[error(transparent)]
    Community(#[from] CommunityError),
    #[error(transparent)]
    Membership(#[from] MembershipError),
    /// A table's own module failed.
    #[error(transparent)]
    Table(#[from] TableError),
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
}

/// Soft-deletes the user's content at `at`, in the caller's transaction,
/// which holds the feed lock, each row by an event of the user's with
/// the source: each table's `delete_of_user`, children first, while
/// their memberships still let them write; then each community nobody
/// else is in, with what is in it; then each other membership, left
/// with the rows under it. The person's checks run only when the source
/// is `user`: an account delete refuses a last admin first, and a
/// suspension leaves a community without an admin.
pub async fn delete_in(
    tx: &mut Transaction,
    user: &User,
    at: DateTime<Utc>,
    source: &EventSource,
) -> Result<(), UserContentError> {
    let role = Role::Server;
    for table in tables::list_event_tables().iter().rev() {
        table.delete_of_user(tx, role, user, at, source).await?;
    }
    for membership in
        app_users_communities::list(&mut *tx, app_users_communities::Filter::User(user.id)).await?
    {
        let members = app_users_communities::list(
            &mut *tx,
            app_users_communities::Filter::Community(membership.community_id),
        )
        .await?;
        if members.iter().all(|member| member.user_id == user.id) {
            if let Some(community) = communities::get_in(tx, membership.community_id).await? {
                communities::delete_at_in(tx, role, user, &community, at, source).await?;
            }
        } else {
            memberships::leave_in(tx, role, user, &membership, at, source).await?;
        }
    }
    Ok(())
}

/// Revives what `delete_in` deleted at `at`, in reverse, each row by an
/// event of the user's with the source: each community deleted then
/// with the user's membership, with what was in it; each other
/// membership, with its role and the rows under it; then each table's
/// `revive_of_user`.
pub async fn revive_in(
    tx: &mut Transaction,
    user: &User,
    at: DateTime<Utc>,
    source: &EventSource,
) -> Result<(), UserContentError> {
    let role = Role::Server;
    for membership in
        app_users_communities::replication::list_of_user_deleted_at(&mut *tx, user.id, at).await?
    {
        if let Some(community) =
            app_communities::replication::get(&mut *tx, membership.community_id).await?
            && community.deleted_at == Some(at)
        {
            communities::revive_at_in(tx, role, user, &community, at, source).await?;
        }
    }
    memberships::revive_of_user(tx, role, user, at, source).await?;
    for table in tables::list_event_tables() {
        table.revive_of_user(tx, role, user, at, source).await?;
    }
    Ok(())
}
