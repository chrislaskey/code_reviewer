//! Grants: synced rows that let their user see rows of others, see
//! "Audience and grants" in `docs/design/sync-modes.md`. Gaining one
//! backfills what it grants, `sync::backfill`. Losing one prunes it,
//! each table's `SyncedTable::prune`. A membership is the only kind:
//! it grants what is in its community. Another kind, such as a
//! friendship, is a variant here with its own backfill and prune.

use std::fmt;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::app::memberships;
use crate::app::memberships::MembershipError;
use crate::data::app_users::User;
use crate::database::Transaction;

/// One grant, by what it grants.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Grant {
    /// A live membership: grants the rows in its community.
    Membership { community_id: Uuid },
}

impl Grant {
    /// The kind, as `app_sync_backfills.grant_kind` keeps it.
    pub fn kind(&self) -> &'static str {
        match self {
            Grant::Membership { .. } => "membership",
        }
    }

    /// The id of what it grants, as `app_sync_backfills.grant_id` keeps it.
    pub fn id(&self) -> Uuid {
        match self {
            Grant::Membership { community_id } => *community_id,
        }
    }

    /// The grant of the kind and id, or none for a kind this app does
    /// not have.
    pub fn of_kind(kind: &str, id: Uuid) -> Option<Grant> {
        match kind {
            "membership" => Some(Grant::Membership { community_id: id }),
            _ => None,
        }
    }

    /// Whether the user holds the grant now.
    pub(crate) async fn is_held_in(
        &self,
        tx: &mut Transaction,
        user: &User,
    ) -> Result<bool, MembershipError> {
        match self {
            Grant::Membership { community_id } => {
                Ok(memberships::get_live_in(tx, user.id, *community_id)
                    .await?
                    .is_some())
            }
        }
    }
}

impl fmt::Display for Grant {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Grant::Membership { community_id } => {
                write!(formatter, "a membership of community {community_id}")
            }
        }
    }
}
