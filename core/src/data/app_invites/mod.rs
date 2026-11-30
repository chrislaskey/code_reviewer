//! Invite records: the `Invite` schema, its baseline validation, and the
//! reads and writes of `app_invites`. Only the server holds them: an
//! invite carries a code, kept as its hash, and is mailed, see
//! `app::invites`. Every invite is kept, with when it was accepted or
//! declined, so an admin can see those sent. Callers own and commit the
//! transaction.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::data::accounts_users::{self, AccountUserError};
use crate::database::Transaction;

pub const TABLE: &str = "app_invites";

/// An email invited to a community, by one of its admins.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Invite {
    pub id: Uuid,
    pub community_id: Uuid,
    pub email: String,
    /// The SHA-256 of the code mailed, never sent to the pages.
    #[serde(skip)]
    pub code_hash: String,
    pub created_by_id: Uuid,
    /// Who accepted it, set before they are made a member, see
    /// `app::memberships`.
    pub accepted_by_id: Option<Uuid>,
    pub expires_at: DateTime<Utc>,
    pub accepted_at: Option<DateTime<Utc>>,
    pub declined_at: Option<DateTime<Utc>>,
    pub inserted_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// An invite that passed validation, which `create` requires.
pub struct AcceptedInvite(Invite);

impl AcceptedInvite {
    /// Checks the invite, with its email as it is kept.
    pub fn new(invite: Invite) -> Result<AcceptedInvite, AccountUserError> {
        let email = accounts_users::checked_email(&invite.email)?;
        Ok(AcceptedInvite(Invite { email, ..invite }))
    }

    /// The accepted invite, owned.
    pub fn into_row(self) -> Invite {
        self.0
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

/// The row by its id.
pub async fn get(tx: &mut Transaction, id: Uuid) -> Result<Option<Invite>, sqlx::Error> {
    query!(tx, get(id))
}

/// The row whose code has the hash.
pub async fn get_by_code_hash(
    tx: &mut Transaction,
    code_hash: &str,
) -> Result<Option<Invite>, sqlx::Error> {
    query!(tx, get_by_code_hash(code_hash))
}

/// The invites to the email not yet answered or expired, oldest first.
pub async fn list_pending_for_email(
    tx: &mut Transaction,
    email: &str,
    now: DateTime<Utc>,
) -> Result<Vec<Invite>, sqlx::Error> {
    query!(tx, list_pending_for_email(email, now))
}

/// Whether the user is accepting an invite to the community now: one
/// marked theirs, not yet accepted.
pub async fn is_being_accepted_by(
    tx: &mut Transaction,
    user_id: Uuid,
    community_id: Uuid,
) -> Result<bool, sqlx::Error> {
    query!(tx, is_being_accepted_by(user_id, community_id))
}

/// How many invites the user sent since the time.
pub async fn count_created_by_since(
    tx: &mut Transaction,
    user_id: Uuid,
    since: DateTime<Utc>,
) -> Result<i64, sqlx::Error> {
    query!(tx, count_created_by_since(user_id, since))
}

/// How many invites the email was sent since the time, by anyone.
pub async fn count_to_email_since(
    tx: &mut Transaction,
    email: &str,
    since: DateTime<Utc>,
) -> Result<i64, sqlx::Error> {
    query!(tx, count_to_email_since(email, since))
}

/// Inserts a new row, expiring the earlier invites of the email to the
/// community not yet answered, whose codes then stop working.
pub(crate) async fn create(
    tx: &mut Transaction,
    invite: AcceptedInvite,
) -> Result<Invite, sqlx::Error> {
    let invite = invite.into_row();
    query!(
        &mut *tx,
        expire_pending_of_community_and_email(
            invite.community_id,
            &invite.email,
            invite.inserted_at
        )
    )?;
    query!(tx, insert(&invite))?;
    Ok(invite)
}

/// Expires the invites the user sent not yet answered, whose codes
/// then stop working; how many.
pub(crate) async fn expire_pending_created_by(
    tx: &mut Transaction,
    user_id: Uuid,
    now: DateTime<Utc>,
) -> Result<u64, sqlx::Error> {
    query!(tx, expire_pending_created_by(user_id, now))
}

/// Marks the invite as being accepted by the user.
pub(crate) async fn update_accepted_by(
    tx: &mut Transaction,
    id: Uuid,
    user_id: Uuid,
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    query!(tx, update_accepted_by(id, user_id, now))
}

/// Marks the invite accepted, once its user is a member.
pub(crate) async fn update_accepted(
    tx: &mut Transaction,
    id: Uuid,
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    query!(tx, update_accepted(id, now))
}

/// Marks the invite declined.
pub(crate) async fn update_declined(
    tx: &mut Transaction,
    id: Uuid,
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    query!(tx, update_declined(id, now))
}
