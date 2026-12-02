//! Pushing a notification to a person's phone, through its platform's
//! push service, see `docs/design/notifications.md`. `Apple` sends to
//! APNs, behind the `apple-push` feature; `Memory` keeps what was sent,
//! for tests and a server with no key. Android, through FCM, comes later.

#[cfg(feature = "apple-push")]
pub mod apple;

use std::sync::{Arc, Mutex, PoisonError};

use thiserror::Error;

use crate::data::accounts_push_tokens::PushToken;

/// One notification, as a phone shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Push {
    pub title: String,
    pub body: String,
    /// The number on the app's icon: the person's unseen items.
    pub badge: Option<i64>,
    /// Which notifications a phone shows together: the kind's name.
    pub thread: String,
    /// The page the app opens when the person taps it.
    pub path: String,
}

#[derive(Debug, Error)]
pub enum PushError {
    /// The service no longer takes the token: the app was removed, or the
    /// token is of the other environment. It should be forgotten.
    #[error("the push service no longer takes the token: {0}")]
    TokenNotValid(String),
    #[error("the push was not sent: {0}")]
    Failed(String),
}

/// Where the server's pushes go.
#[derive(Clone, Debug)]
pub enum PushSender {
    /// Kept in a list, with the token each went to, for tests.
    Memory(Arc<Mutex<Vec<(String, Push)>>>),
    #[cfg(feature = "apple-push")]
    Apple(apple::ApplePush),
}

impl PushSender {
    pub fn memory() -> PushSender {
        PushSender::Memory(Arc::new(Mutex::new(Vec::new())))
    }

    /// Sends the push to the phone of the token.
    pub async fn send(&self, token: &PushToken, push: &Push) -> Result<(), PushError> {
        match self {
            PushSender::Memory(sent) => {
                sent.lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push((token.token.clone(), push.clone()));
                Ok(())
            }
            #[cfg(feature = "apple-push")]
            PushSender::Apple(apple) => {
                if token.platform != crate::data::accounts_push_tokens::PLATFORM_APPLE {
                    return Err(PushError::Failed(format!(
                        "no sender for the platform {}",
                        token.platform
                    )));
                }
                apple.send(&token.token, &token.environment, push).await
            }
        }
    }

    /// The pushes sent so far, with their tokens; only `Memory` keeps them.
    pub fn sent(&self) -> Vec<(String, Push)> {
        match self {
            PushSender::Memory(sent) => sent.lock().unwrap_or_else(PoisonError::into_inner).clone(),
            #[cfg(feature = "apple-push")]
            PushSender::Apple(_) => Vec::new(),
        }
    }
}
