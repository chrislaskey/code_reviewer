//! The `accounts_users` table: a person's email and when they proved it,
//! server only.

use chrono::{DateTime, Utc};
use sqlx::{FromRow, SqliteConnection};
use uuid::Uuid;
use uuid::fmt::Hyphenated;

use super::AccountUser;

#[derive(FromRow)]
struct AccountUserRow {
    id: Hyphenated,
    email: String,
    confirmed_at: Option<DateTime<Utc>>,
    trial_expires_at: Option<DateTime<Utc>>,
    terms_version: Option<String>,
    terms_accepted_at: Option<DateTime<Utc>>,
    inserted_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
    deleted_at: Option<DateTime<Utc>>,
}

impl From<AccountUserRow> for AccountUser {
    fn from(row: AccountUserRow) -> AccountUser {
        AccountUser {
            id: row.id.into_uuid(),
            email: row.email,
            confirmed_at: row.confirmed_at,
            trial_expires_at: row.trial_expires_at,
            terms_version: row.terms_version,
            terms_accepted_at: row.terms_accepted_at,
            inserted_at: row.inserted_at,
            updated_at: row.updated_at,
            deleted_at: row.deleted_at,
        }
    }
}

macro_rules! select {
    ($rest:expr) => {
        concat!(
            "SELECT id, email, confirmed_at, trial_expires_at, terms_version, terms_accepted_at, inserted_at, updated_at, deleted_at FROM accounts_users ",
            $rest
        )
    };
}

/// The row by its id, deleted or not.
pub async fn get(
    connection: &mut SqliteConnection,
    id: Uuid,
) -> Result<Option<AccountUser>, sqlx::Error> {
    let row: Option<AccountUserRow> = sqlx::query_as(select!("WHERE id = $1"))
        .bind(id.hyphenated())
        .fetch_optional(connection)
        .await?;
    Ok(row.map(AccountUser::from))
}

/// Whether any account is live.
pub async fn exists_live(connection: &mut SqliteConnection) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM accounts_users WHERE deleted_at IS NULL)")
        .fetch_one(connection)
        .await
}

/// The live account with the email.
pub async fn get_by_email(
    connection: &mut SqliteConnection,
    email: &str,
) -> Result<Option<AccountUser>, sqlx::Error> {
    let row: Option<AccountUserRow> =
        sqlx::query_as(select!("WHERE email = $1 AND deleted_at IS NULL"))
            .bind(email)
            .fetch_optional(connection)
            .await?;
    Ok(row.map(AccountUser::from))
}

pub async fn insert(
    connection: &mut SqliteConnection,
    account: &AccountUser,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO accounts_users (id, email, confirmed_at, trial_expires_at, terms_version, terms_accepted_at, inserted_at, updated_at, deleted_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
    )
    .bind(account.id.hyphenated())
    .bind(&account.email)
    .bind(account.confirmed_at)
    .bind(account.trial_expires_at)
    .bind(&account.terms_version)
    .bind(account.terms_accepted_at)
    .bind(account.inserted_at)
    .bind(account.updated_at)
    .bind(account.deleted_at)
    .execute(connection)
    .await?;
    Ok(())
}

/// Marks the account's email as proved.
pub async fn set_confirmed_at(
    connection: &mut SqliteConnection,
    id: Uuid,
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE accounts_users SET confirmed_at = $2, updated_at = $2 WHERE id = $1")
        .bind(id.hyphenated())
        .bind(now)
        .execute(connection)
        .await?;
    Ok(())
}

/// Records the terms version the person accepted, now, unless it is the
/// one they already accepted.
pub async fn set_terms_accepted(
    connection: &mut SqliteConnection,
    id: Uuid,
    version: &str,
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE accounts_users SET terms_version = $2, terms_accepted_at = $3, updated_at = $3
         WHERE id = $1 AND (terms_version IS NULL OR terms_version <> $2)",
    )
    .bind(id.hyphenated())
    .bind(version)
    .bind(now)
    .execute(connection)
    .await?;
    Ok(())
}

/// Marks the account deleted, see `accounts::deletions`.
pub async fn set_deleted_at(
    connection: &mut SqliteConnection,
    id: Uuid,
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE accounts_users SET deleted_at = $2, updated_at = $2 WHERE id = $1")
        .bind(id.hyphenated())
        .bind(now)
        .execute(connection)
        .await?;
    Ok(())
}

/// Deletes the accounts that never proved their email and were made
/// before the time, with their credentials and tokens; how many. Their
/// `app_users` rows go first, see `users::delete_of_unconfirmed_accounts_before`.
pub async fn delete_unconfirmed_before(
    connection: &mut SqliteConnection,
    time: DateTime<Utc>,
) -> Result<u64, sqlx::Error> {
    let result =
        sqlx::query("DELETE FROM accounts_users WHERE confirmed_at IS NULL AND trial_expires_at IS NULL AND inserted_at < $1")
            .bind(time)
            .execute(connection)
            .await?;
    Ok(result.rows_affected())
}

/// Deletes the accounts whose `app_users` row the purge removed, with
/// their credentials and tokens; how many.
pub async fn delete_without_user(connection: &mut SqliteConnection) -> Result<u64, sqlx::Error> {
    let result =
        sqlx::query("DELETE FROM accounts_users WHERE id NOT IN (SELECT id FROM app_users)")
            .execute(connection)
            .await?;
    Ok(result.rows_affected())
}

/// Makes a trial user's account the person's own: the email they
/// proved, now, and no longer a trial.
pub async fn set_signed_up(
    connection: &mut SqliteConnection,
    id: Uuid,
    email: &str,
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE accounts_users
         SET email = $2, confirmed_at = $3, trial_expires_at = NULL, updated_at = $3 WHERE id = $1",
    )
    .bind(id.hyphenated())
    .bind(email)
    .bind(now)
    .execute(connection)
    .await?;
    Ok(())
}

/// Deletes an account outright, with its credentials and tokens: an
/// unconfirmed sign-up whose email someone else then proved. Its
/// `app_users` row goes first.
pub async fn delete_row(connection: &mut SqliteConnection, id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM app_users WHERE id = $1")
        .bind(id.hyphenated())
        .execute(&mut *connection)
        .await?;
    sqlx::query("DELETE FROM accounts_users WHERE id = $1")
        .bind(id.hyphenated())
        .execute(connection)
        .await?;
    Ok(())
}

/// The account's Stripe customer, `cus_...`, once it has bought.
#[cfg(feature = "stripe")]
pub async fn get_stripe_customer_id(
    connection: &mut SqliteConnection,
    id: Uuid,
) -> Result<Option<String>, sqlx::Error> {
    let customer_id: Option<Option<String>> =
        sqlx::query_scalar("SELECT stripe_customer_id FROM accounts_users WHERE id = $1")
            .bind(id.hyphenated())
            .fetch_optional(connection)
            .await?;
    Ok(customer_id.flatten())
}

/// Sets the account's Stripe customer, unless it has one already.
#[cfg(feature = "stripe")]
pub async fn set_stripe_customer_id_if_missing(
    connection: &mut SqliteConnection,
    id: Uuid,
    customer_id: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE accounts_users SET stripe_customer_id = $2 WHERE id = $1 AND stripe_customer_id IS NULL",
    )
    .bind(id.hyphenated())
    .bind(customer_id)
    .execute(connection)
    .await?;
    Ok(())
}

/// The account whose Stripe customer it is.
#[cfg(feature = "stripe")]
pub async fn get_id_by_stripe_customer_id(
    connection: &mut SqliteConnection,
    customer_id: &str,
) -> Result<Option<Uuid>, sqlx::Error> {
    let id: Option<Hyphenated> =
        sqlx::query_scalar("SELECT id FROM accounts_users WHERE stripe_customer_id = $1")
            .bind(customer_id)
            .fetch_optional(connection)
            .await?;
    Ok(id.map(Hyphenated::into_uuid))
}
