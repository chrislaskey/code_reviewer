//! Updates: what the server tells a signed-in client at once, that
//! something it shows has changed, so it reads it again, see
//! `docs/design/updates.md`. An update is a hint, never the change. The
//! web server keeps one `Updates`, the streams open now, by user; each
//! route's stream is a `Stream` of it, gone from it when dropped.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;
use uuid::Uuid;

use crate::data::app_feeds_viewed::Feed;

/// The most streams a user has open; opening one more closes the oldest.
pub const STREAMS_PER_USER: usize = 8;

/// The most updates waiting on one stream. Past it an update is dropped:
/// each asks the client to read again, which one waiting does as well.
const WAITING_PER_STREAM: usize = 16;

/// What a client is told to read again.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Update {
    /// A row the person's devices hold changed: the app syncs.
    Sync,
    /// Something happened that is for the person, in the feed.
    Notification { feed: Feed },
}

/// The streams open on this server, by user.
#[derive(Clone, Debug, Default)]
pub struct Updates {
    open: Arc<Mutex<HashMap<Uuid, Vec<Opened>>>>,
    last_id: Arc<AtomicU64>,
}

#[derive(Debug)]
struct Opened {
    id: u64,
    sender: mpsc::Sender<Update>,
}

/// One open stream: its updates, until it is closed.
#[derive(Debug)]
pub struct Stream {
    user_id: Uuid,
    id: u64,
    receiver: mpsc::Receiver<Update>,
    updates: Updates,
}

impl Updates {
    /// Opens a stream for the user, closing their oldest past
    /// `STREAMS_PER_USER`.
    pub fn open(&self, user_id: Uuid) -> Stream {
        let id = self.last_id.fetch_add(1, Ordering::Relaxed) + 1;
        let (sender, receiver) = mpsc::channel(WAITING_PER_STREAM);
        let mut open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        let streams = open.entry(user_id).or_default();
        streams.push(Opened { id, sender });
        if streams.len() > STREAMS_PER_USER {
            streams.remove(0);
        }
        Stream {
            user_id,
            id,
            receiver,
            updates: self.clone(),
        }
    }

    /// Sends the update to each of the user's open streams.
    pub fn send(&self, user_id: Uuid, update: Update) {
        let open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        for opened in open.get(&user_id).into_iter().flatten() {
            // A full stream has an update waiting, which asks for the same read
            let _ = opened.sender.try_send(update);
        }
    }

    /// Closes every stream of the user, when a token of theirs ends. A
    /// client whose token still holds opens its stream again.
    pub fn close_of_user(&self, user_id: Uuid) {
        let mut open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        open.remove(&user_id);
    }

    /// How many streams the user has open.
    pub fn count_of_user(&self, user_id: Uuid) -> usize {
        let open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        open.get(&user_id).map_or(0, Vec::len)
    }

    fn forget(&self, user_id: Uuid, id: u64) {
        let mut open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(streams) = open.get_mut(&user_id) {
            streams.retain(|opened| opened.id != id);
            if streams.is_empty() {
                open.remove(&user_id);
            }
        }
    }
}

impl Stream {
    /// The next update; none once the stream is closed.
    pub async fn next(&mut self) -> Option<Update> {
        self.receiver.recv().await
    }

    /// The user the stream is open for.
    pub fn user_id(&self) -> Uuid {
        self.user_id
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        self.updates.forget(self.user_id, self.id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn updates_go_to_each_stream_of_their_user_alone() {
        let updates = Updates::default();
        let (alice, bob) = (Uuid::now_v7(), Uuid::now_v7());
        let mut phone = updates.open(alice);
        let mut laptop = updates.open(alice);
        let mut bobs = updates.open(bob);

        updates.send(alice, Update::Sync);
        assert_eq!(phone.next().await, Some(Update::Sync));
        assert_eq!(laptop.next().await, Some(Update::Sync));
        updates.send(
            bob,
            Update::Notification {
                feed: Feed::Personal,
            },
        );
        assert_eq!(
            bobs.next().await,
            Some(Update::Notification {
                feed: Feed::Personal
            })
        );
        assert!(phone.receiver.try_recv().is_err(), "nothing for alice");
    }

    #[tokio::test]
    async fn updates_close_the_oldest_stream_past_the_limit() {
        let updates = Updates::default();
        let alice = Uuid::now_v7();
        let mut oldest = updates.open(alice);
        let _others: Vec<Stream> = (0..STREAMS_PER_USER).map(|_| updates.open(alice)).collect();

        assert_eq!(updates.count_of_user(alice), STREAMS_PER_USER);
        assert_eq!(oldest.next().await, None, "closed");
    }

    #[tokio::test]
    async fn updates_close_every_stream_of_a_user_and_forget_a_dropped_one() {
        let updates = Updates::default();
        let alice = Uuid::now_v7();
        let mut phone = updates.open(alice);
        let laptop = updates.open(alice);
        drop(laptop);
        assert_eq!(updates.count_of_user(alice), 1, "the dropped one forgotten");

        updates.close_of_user(alice);
        assert_eq!(phone.next().await, None);
        assert_eq!(updates.count_of_user(alice), 0);
    }

    #[test]
    fn updates_are_sent_as_their_kind() {
        let sent = serde_json::to_value(Update::Notification {
            feed: Feed::Personal,
        })
        .expect("serialized");
        assert_eq!(
            sent,
            serde_json::json!({ "kind": "notification", "feed": "personal" })
        );
        let sent = serde_json::to_value(Update::Sync).expect("serialized");
        assert_eq!(sent, serde_json::json!({ "kind": "sync" }));
    }
}
