//! A table written through events: every app table, synced or online,
//! see `docs/design/sync-modes.md`. A push answers an event through it,
//! whichever list holds its table, `app::synced_tables` or
//! `app::online_tables`; a synced table adds its sync, `SyncedTable`.

use async_trait::async_trait;
use serde::Serialize;

use crate::data::app_events::Event;
use crate::data::app_users::User;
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
}
