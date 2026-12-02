//! Feed marker records: the `FeedViewed` schema, its baseline validation,
//! and the reads and writes of `app_feeds_viewed`, one row per user and
//! feed, see `docs/design/feeds.md`. Callers own and commit the
//! transaction. Writes are crate-private: a marker syncs to its user's
//! devices, so each write goes with its event, see `app::feeds_viewed`.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

use crate::data::app_sync_changes;
use crate::database::Transaction;
use crate::deployment::Role;
use crate::sync::VersionRange;

pub const TABLE: &str = "app_feeds_viewed";

/// Which feed a marker is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Feed {
    /// A community's feed, which names its community.
    Community,
    /// The user's own feed: what people do with what they made.
    Personal,
}

impl Feed {
    /// The feed as it is stored and sent.
    pub fn as_str(self) -> &'static str {
        match self {
            Feed::Community => "community",
            Feed::Personal => "personal",
        }
    }

    /// The feed by its stored name.
    pub fn from_name(name: &str) -> Option<Feed> {
        match name {
            "community" => Some(Feed::Community),
            "personal" => Some(Feed::Personal),
            _ => None,
        }
    }
}

/// How far a person has seen one of their feeds, with the sync columns
/// every synced row carries, see `docs/design/offline-sync.md`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FeedViewed {
    pub id: Uuid,
    pub user_id: Uuid,
    pub feed: Feed,
    /// The community of a community's feed; none for any other feed.
    pub community_id: Option<Uuid>,
    /// The time of the newest item the person was shown.
    pub viewed_until: DateTime<Utc>,
    pub inserted_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub version: i64,
    #[serde(with = "crate::sync::version::optional")]
    pub global_sync_version: Option<i64>,
    pub deleted_at: Option<DateTime<Utc>>,
    pub deleted_by_id: Option<Uuid>,
}

/// Why a marker may not be written.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum FeedViewedInvalid {
    #[error("a community's feed needs its community")]
    CommunityMissing,
    #[error("only a community's feed names a community")]
    CommunityNotTaken,
}

/// A marker that passed validation, which every write requires.
pub struct AcceptedFeedViewed(FeedViewed);

impl AcceptedFeedViewed {
    /// Checks that the community is named by a community's feed alone.
    pub fn new(viewed: FeedViewed) -> Result<AcceptedFeedViewed, FeedViewedInvalid> {
        checked_community(viewed.feed, viewed.community_id)?;
        Ok(AcceptedFeedViewed(viewed))
    }

    /// The accepted marker.
    pub fn row(&self) -> &FeedViewed {
        &self.0
    }

    /// The accepted marker, owned.
    pub fn into_row(self) -> FeedViewed {
        self.0
    }
}

/// Checks that a community's feed names its community and no other feed
/// names one.
pub fn checked_community(feed: Feed, community_id: Option<Uuid>) -> Result<(), FeedViewedInvalid> {
    match (feed, community_id) {
        (Feed::Community, None) => Err(FeedViewedInvalid::CommunityMissing),
        (Feed::Community, Some(_)) => Ok(()),
        (_, Some(_)) => Err(FeedViewedInvalid::CommunityNotTaken),
        (_, None) => Ok(()),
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

/// The user's live markers.
pub async fn list(tx: &mut Transaction, user_id: Uuid) -> Result<Vec<FeedViewed>, sqlx::Error> {
    query!(tx, list_by_user(user_id))
}

/// The user's marker for the feed, deleted or not.
pub async fn get_by_user_and_feed(
    tx: &mut Transaction,
    user_id: Uuid,
    feed: Feed,
    community_id: Option<Uuid>,
) -> Result<Option<FeedViewed>, sqlx::Error> {
    query!(tx, get_by_user_and_feed(user_id, feed, community_id))
}

/// Inserts a new row. On the server this publishes it: the row gets the
/// next global sync version, recorded in `app_sync_changes` in this
/// transaction. On a device the row keeps the version it has.
pub(crate) async fn create(
    tx: &mut Transaction,
    role: Role,
    viewed: AcceptedFeedViewed,
) -> Result<FeedViewed, sqlx::Error> {
    let mut viewed = viewed.into_row();
    viewed.global_sync_version =
        app_sync_changes::stamp(tx, role, TABLE, viewed.id, viewed.global_sync_version).await?;
    query!(tx, insert(&viewed))?;
    Ok(viewed)
}

/// Writes `viewed_until` over the stored row, and publishes it on the
/// server as `create` does.
pub(crate) async fn update(
    tx: &mut Transaction,
    role: Role,
    viewed: AcceptedFeedViewed,
) -> Result<FeedViewed, sqlx::Error> {
    let mut viewed = viewed.into_row();
    viewed.global_sync_version =
        app_sync_changes::stamp(tx, role, TABLE, viewed.id, viewed.global_sync_version).await?;
    query!(tx, update(&viewed))?;
    Ok(viewed)
}

/// Explicit replication access for internal resource workflows.
pub mod replication {
    use super::*;

    /// Reads protocol state, including tombstones, in the caller transaction.
    pub async fn get(tx: &mut Transaction, id: Uuid) -> Result<Option<FeedViewed>, sqlx::Error> {
        query!(tx, get(id))
    }

    /// The user's own rows the server wrote after the cursor: a marker
    /// is seen by its user alone.
    pub async fn list_synced_after(
        tx: &mut Transaction,
        user_id: Uuid,
        range: &VersionRange,
        limit: usize,
    ) -> Result<Vec<FeedViewed>, sqlx::Error> {
        query!(tx, list_synced_after(user_id, range, limit))
    }

    /// Persists the server's row as it is.
    pub(crate) async fn upsert(
        tx: &mut Transaction,
        viewed: &FeedViewed,
    ) -> Result<(), sqlx::Error> {
        query!(tx, upsert(viewed))
    }

    /// Removes the row outright, as a device does with one the server refused.
    pub(crate) async fn delete(tx: &mut Transaction, id: Uuid) -> Result<(), sqlx::Error> {
        query!(tx, delete(id))
    }
}

/// Explicit maintenance access for internal resource workflows.
pub(crate) mod maintenance {
    use super::*;

    /// Deletes every marker of the user, with their account.
    pub(crate) async fn delete_of_user(
        tx: &mut Transaction,
        user_id: Uuid,
    ) -> Result<u64, sqlx::Error> {
        query!(tx, delete_of_user(user_id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_feeds_viewed_checked_community_names_one_for_a_communitys_feed_alone() {
        let community_id = Uuid::now_v7();
        assert_eq!(
            checked_community(Feed::Community, Some(community_id)),
            Ok(())
        );
        assert_eq!(checked_community(Feed::Personal, None), Ok(()));
        assert_eq!(
            checked_community(Feed::Community, None),
            Err(FeedViewedInvalid::CommunityMissing)
        );
        assert_eq!(
            checked_community(Feed::Personal, Some(community_id)),
            Err(FeedViewedInvalid::CommunityNotTaken)
        );
    }

    #[test]
    fn app_feeds_viewed_feed_names_round_trip() {
        for feed in [Feed::Community, Feed::Personal] {
            assert_eq!(Feed::from_name(feed.as_str()), Some(feed));
        }
        assert_eq!(Feed::from_name("friends"), None);
    }
}
