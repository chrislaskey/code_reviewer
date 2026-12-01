//! File reaction records: the `FileReaction` schema, its baseline
//! validation, and the reads and writes of `app_files_reactions`. Callers
//! own and commit the transaction. Writes are crate-private: a reaction
//! syncs, so each write is an event applied by `app::files_reactions`.
//! See `docs/design/reactions.md`.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

use crate::data::app_sync_changes;
use crate::database::Transaction;
use crate::deployment::Role;
use crate::helpers::emojis;
use crate::helpers::search::Before;
use crate::sync::VersionRange;

pub const TABLE: &str = "app_files_reactions";

/// A person's reaction to a file in a community, with the sync columns
/// every synced row carries.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileReaction {
    pub id: Uuid,
    pub file_id: Uuid,
    pub community_id: Uuid,
    pub user_id: Uuid,

    /// The person's membership it was given under, which it goes with.
    pub users_communities_id: Uuid,
    pub emoji: Option<String>,
    pub reaction_file_id: Option<Uuid>,
    pub inserted_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub version: i64,
    #[serde(with = "crate::sync::version::optional")]
    pub global_sync_version: Option<i64>,
    pub deleted_at: Option<DateTime<Utc>>,
    pub deleted_by_id: Option<Uuid>,
}

/// Why a reaction may not be written.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum FileReactionInvalid {
    #[error("a reaction is an emoji or a file, exactly one")]
    EmojiOrFile,
    #[error("a reaction's emoji is one emoji")]
    NotOneEmoji,
}

impl FileReactionInvalid {
    /// The reason an event's answer gives.
    pub fn reason(&self) -> &'static str {
        match self {
            FileReactionInvalid::EmojiOrFile => "emoji_or_file",
            FileReactionInvalid::NotOneEmoji => "not_one_emoji",
        }
    }
}

/// A reaction that passed validation, which `create` requires.
pub struct AcceptedFileReaction(FileReaction);

impl AcceptedFileReaction {
    /// Checks the reaction, with its emoji as it is kept.
    pub fn new(row: FileReaction) -> Result<AcceptedFileReaction, FileReactionInvalid> {
        let emoji = match (&row.emoji, row.reaction_file_id) {
            (Some(emoji), None) => Some(
                emojis::one_as_kept(emoji)
                    .ok_or(FileReactionInvalid::NotOneEmoji)?
                    .to_string(),
            ),
            (None, Some(_)) => None,
            _ => return Err(FileReactionInvalid::EmojiOrFile),
        };
        Ok(AcceptedFileReaction(FileReaction { emoji, ..row }))
    }

    /// The accepted reaction.
    pub fn row(&self) -> &FileReaction {
        &self.0
    }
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

/// A required scope for the reads of live rows.
pub enum Filter<'a> {
    /// The reactions to the files the user sees: in a community they are
    /// a live member of, while the file is in it. Newest first.
    /// With a community, only the reactions given in it.
    FilesVisibleTo {
        user_id: Uuid,
        file_ids: &'a [Uuid],
        community_id: Option<Uuid>,
    },
    /// The reactions given under the membership.
    Membership(Uuid),
}

/// Lists live rows within the scope.
pub async fn list(
    tx: &mut Transaction,
    filter: Filter<'_>,
) -> Result<Vec<FileReaction>, sqlx::Error> {
    match filter {
        Filter::FilesVisibleTo { file_ids: [], .. } => Ok(Vec::new()),
        Filter::FilesVisibleTo {
            user_id,
            file_ids,
            community_id,
        } => query!(
            tx,
            list_live_of_files_visible_to(user_id, file_ids, community_id)
        ),
        Filter::Membership(id) => query!(tx, list_live_of_membership(id)),
    }
}

/// The live reactions given in the community to live files still in it, newest first, before the cursor, at most `limit`: a page of
/// its feed, see `docs/design/feeds.md`.
pub async fn list_live_in_community_before(
    tx: &mut Transaction,
    community_id: Uuid,
    before: Option<Before>,
    limit: usize,
) -> Result<Vec<FileReaction>, sqlx::Error> {
    query!(
        tx,
        list_live_in_community_before(community_id, before, limit)
    )
}

/// The live reactions of others to the live files the user created, in the communities the user is a live member of while the file is in them, newest first, before the cursor, at most `limit`: a page of
/// the user's personal feed, see `docs/design/feeds.md`.
pub async fn list_live_by_others_to_files_created_by_user_before(
    tx: &mut Transaction,
    user_id: Uuid,
    before: Option<Before>,
    limit: usize,
) -> Result<Vec<FileReaction>, sqlx::Error> {
    query!(
        tx,
        list_live_by_others_to_files_created_by_user_before(user_id, before, limit)
    )
}

/// Inserts a new row. On the server this publishes it: the row gets the
/// next global sync version, recorded in `app_sync_changes` in this
/// transaction. On a device the row keeps the version it has.
pub(crate) async fn create(
    tx: &mut Transaction,
    role: Role,
    row: AcceptedFileReaction,
) -> Result<FileReaction, sqlx::Error> {
    let mut row = row.0;
    row.global_sync_version =
        app_sync_changes::stamp(tx, role, TABLE, row.id, row.global_sync_version).await?;
    query!(tx, insert(&row))?;
    Ok(row)
}

/// Writes the row's membership and delete over its stored one, and
/// publishes it on the server as `create` does.
pub(crate) async fn update(
    tx: &mut Transaction,
    role: Role,
    row: FileReaction,
) -> Result<FileReaction, sqlx::Error> {
    let mut row = row;
    row.global_sync_version =
        app_sync_changes::stamp(tx, role, TABLE, row.id, row.global_sync_version).await?;
    query!(tx, update(&row))?;
    Ok(row)
}

/// Explicit replication access for internal resource workflows.
pub mod replication {
    use super::*;

    /// Reads protocol state, including tombstones, in the caller transaction.
    pub async fn get(tx: &mut Transaction, id: Uuid) -> Result<Option<FileReaction>, sqlx::Error> {
        query!(tx, get(id))
    }

    /// The person's row for the same reaction to the file in the
    /// community, deleted or not: there is one at most.
    pub async fn get_same(
        tx: &mut Transaction,
        row: &FileReaction,
    ) -> Result<Option<FileReaction>, sqlx::Error> {
        query!(tx, get_same(row))
    }

    /// The rows under the membership deleted at the moment it was: what
    /// left the community with the member.
    pub async fn list_of_membership_deleted_at(
        tx: &mut Transaction,
        membership_id: Uuid,
        deleted_at: DateTime<Utc>,
    ) -> Result<Vec<FileReaction>, sqlx::Error> {
        query!(tx, list_of_membership_deleted_at(membership_id, deleted_at))
    }

    /// The rows the server wrote after the cursor that the user sees, in
    /// cursor order, deleted or not: a page of a pull.
    pub async fn list_synced_after(
        tx: &mut Transaction,
        user_id: Uuid,
        range: &VersionRange,
        limit: usize,
    ) -> Result<Vec<FileReaction>, sqlx::Error> {
        query!(tx, list_synced_after(user_id, range, limit))
    }

    /// The live rows of the community after the cursor, in cursor order:
    /// a page of a backfill.
    pub async fn list_live_of_community_after(
        tx: &mut Transaction,
        community_id: Uuid,
        range: &VersionRange,
        limit: usize,
    ) -> Result<Vec<FileReaction>, sqlx::Error> {
        query!(tx, list_live_of_community_after(community_id, range, limit))
    }

    /// The user's rows, live or not, oldest first: a local user's move.
    pub async fn list_of_user(
        tx: &mut Transaction,
        user_id: Uuid,
    ) -> Result<Vec<FileReaction>, sqlx::Error> {
        query!(tx, list_of_user(user_id))
    }

    /// Writes the server's row over the device's, or inserts it.
    pub(crate) async fn upsert(
        tx: &mut Transaction,
        row: &FileReaction,
    ) -> Result<(), sqlx::Error> {
        query!(tx, upsert(row))
    }
}

/// Explicit maintenance access for internal resource workflows.
pub(crate) mod maintenance {
    use super::*;

    /// Physically removes a refused local row.
    pub(crate) async fn delete(tx: &mut Transaction, id: Uuid) -> Result<(), sqlx::Error> {
        query!(tx, delete_row(id))
    }

    /// Removes from a device the rows of others the user no longer sees;
    /// how many.
    pub(crate) async fn prune(tx: &mut Transaction, user_id: Uuid) -> Result<u64, sqlx::Error> {
        query!(tx, delete_unreachable(user_id))
    }

    /// Moves every reaction from one community to another, through the
    /// membership given, when a local user's communities are merged; a
    /// reaction already given in both keeps only its row in the second.
    pub(crate) async fn move_rows_to_community(
        tx: &mut Transaction,
        from_community_id: Uuid,
        to_community_id: Uuid,
        to_membership_id: Uuid,
    ) -> Result<(), sqlx::Error> {
        query!(
            tx,
            move_rows_to_community(from_community_id, to_community_id, to_membership_id)
        )
    }
}
