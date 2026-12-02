//! Notification records: the `Notification` schema and the reads and
//! writes of `app_notifications`, the log of every notification the
//! server sends, see `notifications`. Only the server holds it. Callers
//! own and commit the transaction.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::database::Transaction;

pub const TABLE: &str = "app_notifications";

/// The notification went out.
pub const OUTCOME_SENT: &str = "sent";
/// A limit held the notification back; the action that sent it went on.
pub const OUTCOME_SUPPRESSED: &str = "suppressed";
/// Not sent, and no limit's doing: a push to a person in the app, or with
/// no phone to push to, see `notifications::changes_logger`.
pub const OUTCOME_SKIPPED: &str = "skipped";
/// Sent, and refused by the service it went through, such as a push no
/// phone took.
pub const OUTCOME_FAILED: &str = "failed";

/// One notification the server sent, or held back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Notification {
    pub id: Uuid,
    /// Which one, such as `mails::INVITE`.
    pub kind: String,
    /// How it went: `notifications::CHANNEL_EMAIL` or `CHANNEL_PUSH`.
    pub channel: String,
    /// The address an email went to, lowercased; none for a push, which
    /// goes to its person's phones.
    #[serde(default)]
    pub recipient: Option<String>,
    /// The person it went to, when it went to an account: every push,
    /// and a digest.
    #[serde(default)]
    pub user_id: Option<Uuid>,
    /// The person who caused it; none when nobody was signed in.
    pub actor_id: Option<Uuid>,
    /// What it is about, such as the community of an invite.
    pub subject_id: Option<Uuid>,
    /// `OUTCOME_SENT`, `OUTCOME_SUPPRESSED`, `OUTCOME_SKIPPED` or
    /// `OUTCOME_FAILED`.
    pub outcome: String,
    pub inserted_at: DateTime<Utc>,
}

/// Whose notifications a count is of.
#[derive(Clone, Copy, Debug)]
pub enum Counted<'a> {
    /// Those to the address.
    Recipient(&'a str),
    /// Those to the person.
    User(Uuid),
    Actor(Uuid),
    Server,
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

/// How many notifications of the channel and the kinds were sent since
/// the time, to the recipient, by the actor or by the server; of every
/// kind when `kinds` is empty. Those suppressed are not counted.
pub async fn count_sent_since(
    tx: &mut Transaction,
    counted: Counted<'_>,
    channel: &str,
    kinds: &[String],
    since: DateTime<Utc>,
) -> Result<i64, sqlx::Error> {
    query!(tx, count_sent_since(counted, channel, kinds, since))
}

/// Which notifications a list holds.
#[derive(Clone, Copy, Debug)]
pub enum Filter<'a> {
    /// Every one, newest first.
    All,
    /// Those to the address, newest first.
    Recipient(&'a str),
    /// Those to the person, newest first.
    User(Uuid),
}

/// The notifications, newest first, at most `limit`.
pub async fn list(
    tx: &mut Transaction,
    filter: Filter<'_>,
    limit: i64,
) -> Result<Vec<Notification>, sqlx::Error> {
    match filter {
        Filter::All => query!(tx, list_all(limit)),
        Filter::Recipient(recipient) => query!(tx, list_to_recipient(recipient, limit)),
        Filter::User(user_id) => query!(tx, list_to_user(user_id, limit)),
    }
}

/// The people the channel's notifications went to since the time, each
/// once, in no order.
pub(crate) async fn list_users_of_channel_since(
    tx: &mut Transaction,
    channel: &str,
    since: DateTime<Utc>,
) -> Result<Vec<Uuid>, sqlx::Error> {
    query!(tx, list_users_of_channel_since(channel, since))
}

/// The newest notification of the kind to the person, sent or not.
pub(crate) async fn get_latest_to_user_of_kind(
    tx: &mut Transaction,
    user_id: Uuid,
    kind: &str,
) -> Result<Option<Notification>, sqlx::Error> {
    query!(tx, get_latest_to_user_of_kind(user_id, kind))
}

/// Sets the row's outcome, as when the service it was sent through
/// refused it.
pub(crate) async fn update_outcome(
    tx: &mut Transaction,
    id: Uuid,
    outcome: &str,
) -> Result<(), sqlx::Error> {
    query!(tx, update_outcome(id, outcome))
}

/// Inserts a new row.
pub(crate) async fn create(
    tx: &mut Transaction,
    notification: &Notification,
) -> Result<(), sqlx::Error> {
    query!(tx, insert(notification))
}

/// Deletes the rows inserted before the time; how many.
pub(crate) async fn delete_inserted_before(
    tx: &mut Transaction,
    before: DateTime<Utc>,
) -> Result<u64, sqlx::Error> {
    query!(tx, delete_inserted_before(before))
}
