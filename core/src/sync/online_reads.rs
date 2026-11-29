//! A device's reads of an online table, which it holds none of, see
//! `docs/design/sync-modes.md`: asked of the web server at once, at the
//! path of the API the browser reads, with the device's token.

use serde::de::DeserializeOwned;
use thiserror::Error;

use crate::app::users::{self, UserError};
use crate::deployment::Deployment;
use crate::sync::{self, SyncError};

#[derive(Debug, Error)]
pub enum OnlineReadError {
    /// Working offline, or no server to ask.
    #[error("This needs a connection to the server")]
    NotConnected,
    #[error(transparent)]
    User(#[from] UserError),
    #[error(transparent)]
    Sync(#[from] SyncError),
}

/// The web server's answer to a GET of the API's path, as the device's
/// user.
pub async fn get<Answer: DeserializeOwned>(
    deployment: &Deployment,
    path: &str,
) -> Result<Answer, OnlineReadError> {
    if sync::status(deployment).await?.offline {
        return Err(OnlineReadError::NotConnected);
    }
    let web_server = deployment
        .web_server
        .as_ref()
        .ok_or(OnlineReadError::NotConnected)?;
    let (_, token) = users::signed_in_with_token(deployment).await?;
    Ok(web_server.get(&token, path).await?)
}
