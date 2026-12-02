//! Comment records: the `Comment` schema, its baseline validation, and
//! the reads and writes of `app_comments`. An online table: no device
//! holds it. A delete sets `deleted_at`, every read skips the row, and
//! the purge removes it after 90 days. A comment is written in a
//! community, under its writer's membership: its members see it while
//! the post is in it. Callers own and commit
//! the transaction. Writes are crate-private: each is an event applied
//! by `app::comments`.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

use crate::data::app_sync_changes;
use crate::database::Transaction;
use crate::deployment::Role;
use crate::helpers::search::Before;

pub const TABLE: &str = "app_comments";
/// The longest body, in characters.
pub const MAX_BODY_LENGTH: usize = 2_000;

/// A comment on a post, by its user.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Comment {
    pub id: Uuid,
    pub post_id: Uuid,
    pub community_id: Uuid,
    pub user_id: Uuid,
    /// The writer's membership it was written under, which it goes with.
    pub users_communities_id: Uuid,
    pub body: String,
    pub inserted_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub version: i64,
    /// When it was deleted; every read but `get_including_deleted` and
    /// `list_of_membership_deleted_at` skips a deleted comment.
    pub deleted_at: Option<DateTime<Utc>>,
}

/// Why a comment may not be written.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum CommentInvalid {
    #[error("a comment needs some text")]
    BlankBody,
    #[error("a comment has {MAX_BODY_LENGTH} characters at most")]
    BodyTooLong,
}

/// A comment that passed validation, which `create` and `update` require.
pub struct AcceptedComment(Comment);

impl AcceptedComment {
    /// Checks the comment, with its body as it is kept.
    pub fn new(comment: Comment) -> Result<AcceptedComment, CommentInvalid> {
        let body = checked_body(&comment.body)?;
        Ok(AcceptedComment(Comment { body, ..comment }))
    }

    /// The accepted comment.
    pub fn row(&self) -> &Comment {
        &self.0
    }

    /// The accepted comment, owned.
    pub fn into_row(self) -> Comment {
        self.0
    }
}

/// The body as it is kept: trimmed, not blank and not too long.
pub fn checked_body(body: &str) -> Result<String, CommentInvalid> {
    let body = body.trim();
    if body.is_empty() {
        return Err(CommentInvalid::BlankBody);
    }
    if body.chars().count() > MAX_BODY_LENGTH {
        return Err(CommentInvalid::BodyTooLong);
    }
    Ok(body.to_string())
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

/// The post's comments the user sees, oldest first, with an ID
/// tie-breaker: in a community they are a live member of, while the post
/// is in it; with a community, only those written in it.
pub async fn list_of_post_visible_to(
    tx: &mut Transaction,
    user_id: Uuid,
    post_id: Uuid,
    community_id: Option<Uuid>,
) -> Result<Vec<Comment>, sqlx::Error> {
    query!(tx, list_of_post_visible_to(user_id, post_id, community_id))
}

/// Whether the user sees the comment: a live member of its community,
/// while its post is in it.
pub async fn is_visible_to(
    tx: &mut Transaction,
    user_id: Uuid,
    comment: &Comment,
) -> Result<bool, sqlx::Error> {
    query!(
        tx,
        is_visible_to(user_id, comment.post_id, comment.community_id)
    )
}

/// The row by its id, whoever sees it.
pub async fn get(tx: &mut Transaction, id: Uuid) -> Result<Option<Comment>, sqlx::Error> {
    query!(tx, get(id))
}

/// The row by its id, deleted or not: for a revive.
pub async fn get_including_deleted(
    tx: &mut Transaction,
    id: Uuid,
) -> Result<Option<Comment>, sqlx::Error> {
    query!(tx, get_including_deleted(id))
}

/// The live comments written under the membership, oldest first.
pub async fn list_live_of_membership(
    tx: &mut Transaction,
    membership_id: Uuid,
) -> Result<Vec<Comment>, sqlx::Error> {
    query!(tx, list_live_of_membership(membership_id))
}

/// The comments under the membership deleted at the moment it was: what
/// left the community with the writer.
pub async fn list_of_membership_deleted_at(
    tx: &mut Transaction,
    membership_id: Uuid,
    at: DateTime<Utc>,
) -> Result<Vec<Comment>, sqlx::Error> {
    query!(tx, list_of_membership_deleted_at(membership_id, at))
}

/// The live comments written in the community on live posts still in it, newest first, before the cursor, at most `limit`: a page of
/// its feed, see `docs/design/feeds.md`.
pub async fn list_live_in_community_before(
    tx: &mut Transaction,
    community_id: Uuid,
    before: Option<Before>,
    limit: usize,
) -> Result<Vec<Comment>, sqlx::Error> {
    query!(
        tx,
        list_live_in_community_before(community_id, before, limit)
    )
}

/// The live comments of others on the user's live posts, in the communities the user is a live member of while the post is in them, newest first, before the cursor, at most `limit`: a page of
/// the user's personal feed, see `docs/design/feeds.md`.
pub async fn list_live_by_others_on_posts_of_user_before(
    tx: &mut Transaction,
    user_id: Uuid,
    before: Option<Before>,
    limit: usize,
) -> Result<Vec<Comment>, sqlx::Error> {
    query!(
        tx,
        list_live_by_others_on_posts_of_user_before(user_id, before, limit)
    )
}

/// Inserts a new row, and records its change in `app_sync_changes` on
/// the server, for the updates, see `docs/design/updates.md`.
pub(crate) async fn create(
    tx: &mut Transaction,
    role: Role,
    comment: AcceptedComment,
) -> Result<Comment, sqlx::Error> {
    let comment = comment.into_row();
    app_sync_changes::record(tx, role, TABLE, comment.id).await?;
    query!(tx, insert(&comment))?;
    Ok(comment)
}

/// Writes the row over its stored one: a delete or a revive sets
/// `deleted_at`. Records its change as `create` does.
pub(crate) async fn update(
    tx: &mut Transaction,
    role: Role,
    comment: AcceptedComment,
) -> Result<Comment, sqlx::Error> {
    let comment = comment.into_row();
    app_sync_changes::record(tx, role, TABLE, comment.id).await?;
    query!(tx, update(&comment))?;
    Ok(comment)
}

pub(crate) mod maintenance {
    use super::*;

    /// Removes the rows deleted before the time, for the purge; how many.
    pub(crate) async fn delete_deleted_before(
        tx: &mut Transaction,
        before: DateTime<Utc>,
    ) -> Result<u64, sqlx::Error> {
        query!(tx, delete_deleted_before(before))
    }
}
