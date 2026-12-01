//! A table written through events: every app table, synced or online,
//! see `docs/design/sync-modes.md`. A push answers an event through it,
//! whichever list holds its table, `app::synced_tables` or
//! `app::online_tables`; a synced table adds its sync, `SyncedTable`.

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde::Serialize;

use crate::data::app_events::{Event, EventSource};
use crate::data::app_users::User;
use crate::data::app_users_communities::Membership;
use crate::database::Transaction;
use crate::deployment::{Deployment, Role};
use crate::sync::events::Answer;
use crate::sync::synced_table::TableError;

/// What of a table a device holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// Every row the user may see.
    Offline,
    /// The user's own rows only.
    Own,
    /// Nothing: every read and write goes to the server.
    Online,
}

/// Who owns a table's rows, so may change them offline.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Owner {
    /// The user the column names.
    User { column: &'static str },
    /// Whoever owns the row the column points at.
    Parent { column: &'static str },
    /// Every live member of a community the row is in.
    Communities,
    /// Nobody: every change but a create needs the server.
    Nobody,
}

/// A table's mode and owner, as the pages read them to know what they
/// can change and read offline.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct TableMode {
    pub table: &'static str,
    pub mode: Mode,
    pub owner: Owner,
}

/// One table written through events.
#[async_trait]
pub trait EventTable: Send + Sync {
    /// The table's name, as in `app_events.table_name` and on the wire.
    fn table(&self) -> &'static str;

    /// What of the table a device holds.
    fn mode(&self) -> Mode;

    /// Who owns the table's rows.
    fn owner(&self) -> Owner;

    /// Applies an event of the user's in the caller's transaction and
    /// answers it, recording it on the server or queueing it on a device.
    async fn apply_in(
        &self,
        tx: &mut Transaction,
        role: Role,
        user: &User,
        event: &Event,
    ) -> Result<Answer, TableError>;

    /// Applies an event in a transaction of its own: what the server
    /// does with a pushed event.
    async fn apply_event(
        &self,
        deployment: &Deployment,
        user: &User,
        event: &Event,
    ) -> Result<Answer, TableError> {
        let mut tx = deployment.begin().await?;
        let answer = self.apply_in(&mut tx, deployment.role, user, event).await?;
        tx.commit().await?;
        Ok(answer)
    }

    /// Deletes the live rows under the membership at its moment, when it
    /// is left or its community deleted; nothing for a table whose rows
    /// are not a member's. A synced or an online table's alike.
    async fn delete_with_membership(
        &self,
        _tx: &mut Transaction,
        _role: Role,
        _membership: &Membership,
    ) -> Result<(), TableError> {
        Ok(())
    }

    /// Revives the rows that left with the membership at `left_at`, when
    /// it is joined again.
    async fn revive_with_membership(
        &self,
        _tx: &mut Transaction,
        _role: Role,
        _membership: &Membership,
        _left_at: DateTime<Utc>,
    ) -> Result<(), TableError> {
        Ok(())
    }

    /// Soft-deletes the user's live rows at `at`, when their content goes
    /// with an account delete or a suspension, see
    /// `accounts::user_content`: an event of the user's for each, made
    /// at `at` with the source, applied as a pushed one is; nothing for a
    /// table whose rows outlive their maker. The apply runs the person's
    /// checks only when the source is `user`.
    async fn delete_of_user(
        &self,
        _tx: &mut Transaction,
        _role: Role,
        _user: &User,
        _at: DateTime<Utc>,
        _source: &EventSource,
    ) -> Result<(), TableError> {
        Ok(())
    }

    /// Revives the user's rows `delete_of_user` deleted at `at`, and no
    /// other, when a suspension is lifted: an event of the user's for
    /// each, with the source, clearing `deleted_at`.
    async fn revive_of_user(
        &self,
        _tx: &mut Transaction,
        _role: Role,
        _user: &User,
        _at: DateTime<Utc>,
        _source: &EventSource,
    ) -> Result<(), TableError> {
        Ok(())
    }

    /// Removes the rows deleted before the time, for the purge of an
    /// online table, which has no sync versions; how many. A synced
    /// table's are removed by the purge itself.
    async fn delete_deleted_before(
        &self,
        _tx: &mut Transaction,
        _before: DateTime<Utc>,
    ) -> Result<u64, TableError> {
        Ok(0)
    }
}
