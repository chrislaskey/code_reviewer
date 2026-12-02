//! Community records: the `Community` schema, its baseline validation,
//! and the reads and writes of `app_communities`. Callers own and commit
//! the transaction. Writes are crate-private: a community syncs, so each
//! write is an event applied by `app::communities`.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::app::community_settings::CommunitySettings;
use crate::data::app_sync_changes;
use crate::database::Transaction;
use crate::deployment::Role;
use crate::helpers::field_errors::FieldErrors;
use crate::sync::VersionRange;

pub const TABLE: &str = "app_communities";
/// The longest name, in characters.
pub const MAX_NAME_LENGTH: usize = 80;

/// Anyone finds the community. See
/// `docs/design/communities-visibility-and-joining.md`.
pub const VISIBILITY_PUBLIC: &str = "public";
/// Only the community's live members see it.
pub const VISIBILITY_PRIVATE: &str = "private";

/// Anyone who sees the community joins it.
pub const JOIN_POLICY_OPEN: &str = "open";
/// Anyone who sees the community asks to join, and an admin approves.
pub const JOIN_POLICY_REQUEST: &str = "request";
/// Only someone an admin invited joins.
pub const JOIN_POLICY_INVITE: &str = "invite";

/// A community as the pages show it, with the sync columns every synced
/// row carries.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Community {
    pub id: Uuid,
    pub name: String,
    /// What its admins chose for it, see `app::community_settings`.
    #[serde(default)]
    pub settings: CommunitySettings,
    /// Who sees it: `public` or `private`.
    pub visibility: String,
    /// How someone joins it: `open`, `request` or `invite`.
    pub join_policy: String,
    /// The global sync version at which it last went private, so a pull
    /// tells the devices that held it to remove it, see
    /// `replication::list_synced_after`.
    #[serde(default)]
    pub made_private_global_sync_version: Option<i64>,
    pub inserted_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub version: i64,
    #[serde(with = "crate::sync::version::optional")]
    pub global_sync_version: Option<i64>,
    pub deleted_at: Option<DateTime<Utc>>,
    pub deleted_by_id: Option<Uuid>,
}

/// A community that passed validation, which `create` and `update` require.
pub struct AcceptedCommunity(Community);

impl AcceptedCommunity {
    /// Checks the community, with its name as it is kept.
    pub fn new(community: Community) -> Result<AcceptedCommunity, FieldErrors> {
        let name = checked_name(&community.name)?;
        check_visibility_and_join_policy(&community.visibility, &community.join_policy)?;
        Ok(AcceptedCommunity(Community { name, ..community }))
    }

    /// The accepted community.
    pub fn row(&self) -> &Community {
        &self.0
    }

    /// The accepted community, owned.
    pub fn into_row(self) -> Community {
        self.0
    }
}

/// The name as it is kept: trimmed, not blank and not too long.
pub fn checked_name(name: &str) -> Result<String, FieldErrors> {
    let name = name.trim();
    if name.is_empty() {
        return Err(FieldErrors::one("name", "is blank"));
    }
    if name.chars().count() > MAX_NAME_LENGTH {
        return Err(FieldErrors::one(
            "name",
            format!("has {MAX_NAME_LENGTH} characters at most"),
        ));
    }
    Ok(name.to_string())
}

/// Refuses an unknown visibility or join policy, and the combinations
/// that leave nobody able to join: public and invite only, private and
/// open or by request.
pub fn check_visibility_and_join_policy(
    visibility: &str,
    join_policy: &str,
) -> Result<(), FieldErrors> {
    match (visibility, join_policy) {
        (VISIBILITY_PUBLIC, JOIN_POLICY_OPEN | JOIN_POLICY_REQUEST)
        | (VISIBILITY_PRIVATE, JOIN_POLICY_INVITE) => Ok(()),
        (VISIBILITY_PRIVATE, _) => Err(FieldErrors::one(
            "join_policy",
            "is invite for a private community",
        )),
        (VISIBILITY_PUBLIC, _) => Err(FieldErrors::one(
            "join_policy",
            "is open or request for a public community",
        )),
        _ => Err(FieldErrors::one("visibility", "is public or private")),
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

/// Lists live communities visible to this user, ordered by name and ID.
pub async fn list(tx: &mut Transaction, user_id: Uuid) -> Result<Vec<Community>, sqlx::Error> {
    query!(tx, list_live(user_id))
}

/// The live communities the user sees whose names contain `name` in any
/// case, only those they are a live member of when `only_member_of`: how
/// many in all, and `limit` of them from `offset`, by name and ID.
pub async fn search(
    tx: &mut Transaction,
    user_id: Uuid,
    name: &str,
    only_member_of: bool,
    offset: i64,
    limit: i64,
) -> Result<(u64, Vec<Community>), sqlx::Error> {
    query!(
        tx,
        search_visible(user_id, name, only_member_of, offset, limit)
    )
}

/// Gets a live community visible to this user: public or theirs, and
/// apart from trials, as `list` sees it.
pub async fn get(
    tx: &mut Transaction,
    user_id: Uuid,
    id: Uuid,
) -> Result<Option<Community>, sqlx::Error> {
    Ok(query!(tx, get_visible(user_id, id))?.filter(|row| row.deleted_at.is_none()))
}

/// Inserts a new row. On the server this publishes it: the row gets the
/// next global sync version, recorded in `app_sync_changes` in this
/// transaction. On a device the row keeps the version it has.
pub(crate) async fn create(
    tx: &mut Transaction,
    role: Role,
    community: AcceptedCommunity,
) -> Result<Community, sqlx::Error> {
    let mut community = community.into_row();
    community.global_sync_version =
        app_sync_changes::stamp(tx, role, TABLE, community.id, community.global_sync_version)
            .await?;
    query!(tx, insert(&community))?;
    Ok(community)
}

/// Writes the row over its stored one, a soft delete included, and
/// publishes it on the server as `create` does.
pub(crate) async fn update(
    tx: &mut Transaction,
    role: Role,
    community: AcceptedCommunity,
) -> Result<Community, sqlx::Error> {
    let mut community = community.into_row();
    community.global_sync_version =
        app_sync_changes::stamp(tx, role, TABLE, community.id, community.global_sync_version)
            .await?;
    query!(tx, update(&community))?;
    Ok(community)
}

/// Explicit replication access for internal resource workflows.
pub mod replication {
    use super::*;

    /// Reads protocol state, including tombstones, in the caller transaction.
    pub async fn list_by_ids(
        tx: &mut Transaction,
        ids: &[Uuid],
    ) -> Result<Vec<Community>, sqlx::Error> {
        query!(tx, list_by_ids(ids))
    }

    /// Reads protocol state, including tombstones, in the caller transaction.
    pub async fn get(tx: &mut Transaction, id: Uuid) -> Result<Option<Community>, sqlx::Error> {
        query!(tx, get(id))
    }

    /// The rows of a pull page, each with whether the user sees it: the
    /// others are private ones that went private after the cursor, which
    /// a device that held them removes.
    pub async fn list_synced_after(
        tx: &mut Transaction,
        user_id: Uuid,
        range: &VersionRange,
        limit: usize,
    ) -> Result<Vec<(Community, bool)>, sqlx::Error> {
        query!(tx, list_synced_after(user_id, range, limit))
    }

    /// Marks the community as gone private at the version, once its
    /// update is published.
    pub(crate) async fn update_made_private(
        tx: &mut Transaction,
        id: Uuid,
        version: i64,
    ) -> Result<(), sqlx::Error> {
        query!(tx, update_made_private(id, version))
    }

    /// Persists a row accepted by the resource workflow.
    pub(crate) async fn upsert(
        tx: &mut Transaction,
        community: &Community,
    ) -> Result<(), sqlx::Error> {
        query!(tx, upsert(community))
    }
}

/// Explicit maintenance access for internal resource workflows.
pub(crate) mod maintenance {
    use super::*;

    /// Physically removes a refused local row and cascading children.
    pub(crate) async fn delete(tx: &mut Transaction, id: Uuid) -> Result<(), sqlx::Error> {
        query!(tx, delete_row(id))
    }

    /// Removes from a device the communities the user no longer sees.
    pub(crate) async fn prune(tx: &mut Transaction, user_id: Uuid) -> Result<u64, sqlx::Error> {
        query!(tx, delete_unreachable(user_id))
    }
}
