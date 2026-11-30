//! Comment records: the `Comment` schema, its baseline validation, and
//! the reads and writes of `app_comments`. An online table: no device
//! holds it. A delete sets `deleted_at`, every read skips the row, and
//! the purge removes it after 90 days. Who sees a comment is who
//! sees its post, which `app::comments` checks. Callers own and commit
//! the transaction. Writes are crate-private: each is an event applied
//! by `app::comments`.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

use crate::database::Transaction;

pub const TABLE: &str = "app_comments";
/// The longest body, in characters.
pub const MAX_BODY_LENGTH: usize = 2_000;

/// A comment on a post, by its user.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Comment {
    pub id: Uuid,
    pub post_id: Uuid,
    pub user_id: Uuid,
    pub body: String,
    pub inserted_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub version: i64,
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

/// The post's comments, oldest first, with an ID tie-breaker.
pub async fn list_of_post(
    tx: &mut Transaction,
    post_id: Uuid,
) -> Result<Vec<Comment>, sqlx::Error> {
    query!(tx, list_of_post(post_id))
}

/// The row by its id, whoever sees it.
pub async fn get(tx: &mut Transaction, id: Uuid) -> Result<Option<Comment>, sqlx::Error> {
    query!(tx, get(id))
}

/// Inserts a new row.
pub(crate) async fn create(
    tx: &mut Transaction,
    comment: AcceptedComment,
) -> Result<Comment, sqlx::Error> {
    let comment = comment.into_row();
    query!(tx, insert(&comment))?;
    Ok(comment)
}

/// Writes the row over its stored one.
pub(crate) async fn update(
    tx: &mut Transaction,
    comment: AcceptedComment,
) -> Result<Comment, sqlx::Error> {
    let comment = comment.into_row();
    query!(tx, update(&comment))?;
    Ok(comment)
}

/// Soft-deletes the row at the time: a comment's delete.
pub(crate) async fn delete(
    tx: &mut Transaction,
    id: Uuid,
    at: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    query!(tx, delete(id, at))
}

/// Soft-deletes the user's live comments at the time; how many.
pub(crate) async fn delete_of_user(
    tx: &mut Transaction,
    user_id: Uuid,
    at: DateTime<Utc>,
) -> Result<u64, sqlx::Error> {
    query!(tx, delete_of_user(user_id, at))
}

/// Revives the user's comments deleted at the time; how many.
pub(crate) async fn revive_of_user(
    tx: &mut Transaction,
    user_id: Uuid,
    at: DateTime<Utc>,
    now: DateTime<Utc>,
) -> Result<u64, sqlx::Error> {
    query!(tx, revive_of_user(user_id, at, now))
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
