//! Suspension records: the `Suspension` schema, its baseline validation,
//! and the reads and writes of `accounts_suspensions`, one row per
//! suspension of a person, kept after it ends, see
//! `accounts::suspensions`. Only the server holds them. Callers own and
//! commit the transaction.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

use crate::database::Transaction;

pub const TABLE: &str = "accounts_suspensions";

/// Why a person was suspended.
pub const REASONS: &[&str] = &["flooding", "spam", "harassment", "other"];

/// A suspension by staff.
pub const SOURCE_STAFF: &str = "staff";
/// A suspension the server made itself.
pub const SOURCE_SERVER: &str = "server";

/// The longest notes, in characters.
pub const MAX_NOTES_LENGTH: usize = 2_000;

/// One suspension of a person: live until `ended_at`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Suspension {
    pub id: Uuid,
    pub user_id: Uuid,
    /// Their email at the time.
    pub email: String,
    /// One of `REASONS`.
    pub reason: String,
    pub notes: Option<String>,
    /// `SOURCE_STAFF` or `SOURCE_SERVER`.
    pub source: String,
    /// The staff member; none from the command line or the server.
    pub created_by_id: Option<Uuid>,
    pub ended_at: Option<DateTime<Utc>>,
    pub ended_by_id: Option<Uuid>,
    pub end_notes: Option<String>,
    /// When staff deleted the account and blocked its email: the row
    /// stays live, so the email cannot sign up again until it ends.
    pub account_deleted_at: Option<DateTime<Utc>>,
    pub account_deleted_by_id: Option<Uuid>,
    /// When it began: the moment the person's content was deleted at.
    pub inserted_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// Why a suspension may not be written.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum SuspensionInvalid {
    #[error("A reason is one of: flooding, spam, harassment, other")]
    UnknownReason,
    #[error("unknown source {0}")]
    UnknownSource(String),
    #[error("Notes have {MAX_NOTES_LENGTH} characters at most")]
    NotesTooLong,
}

/// A suspension that passed validation, which `create` and
/// `update_ended` require.
pub struct AcceptedSuspension(Suspension);

impl AcceptedSuspension {
    /// Checks the suspension, with its notes as they are kept.
    pub fn new(suspension: Suspension) -> Result<AcceptedSuspension, SuspensionInvalid> {
        if !REASONS.contains(&suspension.reason.as_str()) {
            return Err(SuspensionInvalid::UnknownReason);
        }
        if ![SOURCE_STAFF, SOURCE_SERVER].contains(&suspension.source.as_str()) {
            return Err(SuspensionInvalid::UnknownSource(suspension.source));
        }
        let notes = checked_notes(suspension.notes.as_deref())?;
        let end_notes = checked_notes(suspension.end_notes.as_deref())?;
        Ok(AcceptedSuspension(Suspension {
            notes,
            end_notes,
            ..suspension
        }))
    }

    /// The accepted suspension, owned.
    pub fn into_row(self) -> Suspension {
        self.0
    }
}

/// Notes as they are kept: trimmed, none when blank, not too long.
pub fn checked_notes(notes: Option<&str>) -> Result<Option<String>, SuspensionInvalid> {
    let Some(notes) = notes.map(str::trim).filter(|notes| !notes.is_empty()) else {
        return Ok(None);
    };
    if notes.chars().count() > MAX_NOTES_LENGTH {
        return Err(SuspensionInvalid::NotesTooLong);
    }
    Ok(Some(notes.to_string()))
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

/// Which suspensions a list holds.
#[derive(Clone, Copy, Debug)]
pub enum Filter<'a> {
    /// Every one, newest first.
    All,
    /// Those of the email, newest first.
    Email(&'a str),
}

/// The suspensions, newest first, at most `limit`.
pub async fn list(
    tx: &mut Transaction,
    filter: Filter<'_>,
    limit: i64,
) -> Result<Vec<Suspension>, sqlx::Error> {
    match filter {
        Filter::All => query!(tx, list_all(limit)),
        Filter::Email(email) => query!(tx, list_of_email(email, limit)),
    }
}

/// The row by its id.
pub async fn get(tx: &mut Transaction, id: Uuid) -> Result<Option<Suspension>, sqlx::Error> {
    query!(tx, get(id))
}

/// The user's live suspension, if any.
pub async fn get_live_of_user(
    tx: &mut Transaction,
    user_id: Uuid,
) -> Result<Option<Suspension>, sqlx::Error> {
    query!(tx, get_live_of_user(user_id))
}

/// Every live suspension, newest first: few, so a sign-up reads them all.
pub async fn list_live(tx: &mut Transaction) -> Result<Vec<Suspension>, sqlx::Error> {
    query!(tx, list_live())
}

/// Inserts a new row.
pub(crate) async fn create(
    tx: &mut Transaction,
    suspension: AcceptedSuspension,
) -> Result<Suspension, sqlx::Error> {
    let suspension = suspension.into_row();
    query!(tx, insert(&suspension))?;
    Ok(suspension)
}

/// Writes its end over the row.
pub(crate) async fn update_ended(
    tx: &mut Transaction,
    suspension: AcceptedSuspension,
) -> Result<Suspension, sqlx::Error> {
    let suspension = suspension.into_row();
    query!(tx, update_ended(&suspension))?;
    Ok(suspension)
}

/// Writes the account's delete over the row.
pub(crate) async fn update_account_deleted(
    tx: &mut Transaction,
    suspension: AcceptedSuspension,
) -> Result<Suspension, sqlx::Error> {
    let suspension = suspension.into_row();
    query!(tx, update_account_deleted(&suspension))?;
    Ok(suspension)
}
