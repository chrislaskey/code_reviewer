//! Push token records: the `PushToken` schema, its baseline validation,
//! and the reads and writes of `accounts_push_tokens`, the phones the
//! server pushes notifications to, see `accounts::push_tokens`. Only the
//! server holds it. Callers own and commit the transaction.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

use crate::database::Transaction;

/// Apple's push service, APNs.
pub const PLATFORM_APPLE: &str = "apple";
/// The platforms a token may be of.
pub const PLATFORMS: &[&str] = &[PLATFORM_APPLE];

/// The push service of a release build.
pub const ENVIRONMENT_PRODUCTION: &str = "production";
/// The push service of a development build.
pub const ENVIRONMENT_SANDBOX: &str = "sandbox";
/// The environments a token may be of.
pub const ENVIRONMENTS: &[&str] = &[ENVIRONMENT_PRODUCTION, ENVIRONMENT_SANDBOX];

/// The longest token kept: Apple's are 64 hex characters, Google's longer.
const TOKEN_LENGTH_MAX: usize = 4096;

/// One phone's token, under the app's sign-in that gave it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PushToken {
    pub id: Uuid,
    pub user_id: Uuid,
    /// The sign-in, an `accounts_tokens` row, it goes with.
    pub accounts_token_id: Uuid,
    pub platform: String,
    pub environment: String,
    pub token: String,
    pub inserted_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// Why a token may not be kept.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum PushTokenInvalid {
    #[error("not a push platform: {0}")]
    Platform(String),
    #[error("not a push environment: {0}")]
    Environment(String),
    #[error("not a push token")]
    Token,
}

/// A token that passed validation, which every write requires.
pub struct AcceptedPushToken(PushToken);

impl AcceptedPushToken {
    /// Checks the platform, the environment and the token's shape.
    pub fn new(token: PushToken) -> Result<AcceptedPushToken, PushTokenInvalid> {
        if !PLATFORMS.contains(&token.platform.as_str()) {
            return Err(PushTokenInvalid::Platform(token.platform));
        }
        if !ENVIRONMENTS.contains(&token.environment.as_str()) {
            return Err(PushTokenInvalid::Environment(token.environment));
        }
        let shaped = !token.token.is_empty()
            && token.token.len() <= TOKEN_LENGTH_MAX
            && token
                .token
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"-_:".contains(&byte));
        if !shaped {
            return Err(PushTokenInvalid::Token);
        }
        Ok(AcceptedPushToken(token))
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

/// Keeps the token, under its sign-in: a token already kept moves to it,
/// as when another person signs in on the same phone.
pub async fn upsert(tx: &mut Transaction, token: AcceptedPushToken) -> Result<(), sqlx::Error> {
    query!(tx, upsert(&token.0))
}

/// The user's tokens, oldest first.
pub async fn list_of_user(
    tx: &mut Transaction,
    user_id: Uuid,
) -> Result<Vec<PushToken>, sqlx::Error> {
    query!(tx, list_of_user(user_id))
}

/// Forgets the token, which its push service no longer takes.
pub async fn delete_by_token(tx: &mut Transaction, token: &str) -> Result<(), sqlx::Error> {
    query!(tx, delete_by_token(token))
}
