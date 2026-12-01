//! Updates: what the server tells a signed-in client at once, that
//! something it shows has changed, so it reads it again, see
//! `docs/design/updates.md`. An update is a hint, never the change. The
//! web server keeps one `Updates`, the streams open now, by user; each
//! route's stream is a `Stream` of it, gone from it when dropped.
//!
//! `ChangesReader` finds what to send: it reads the change log,
//! `app_sync_changes`, as it grows. A change to a row of an `own` table
//! sends `Sync` to the row's user; a change to a row a notification
//! kind names someone for, `notifications::NotificationKind`, sends them
//! `Notification`. A remote
//! backend, which holds the log, answers the same reading,
//! `updates/list_after`, see `docs/design/backend-protocol.md`.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;
use uuid::Uuid;

use crate::app::server_state::ServerState;
use crate::data::app_feeds_viewed::Feed;
use crate::data::app_sync_changes::{self, Change};
use crate::data::app_sync_versions;
use crate::database::Transaction;
use crate::deployment::Deployment;
use crate::notifications;
use crate::server_tasks::{ServerTask, TaskFailure};
use crate::sync::synced_table::TableError;
use crate::sync::tables;

/// The most streams a user has open; opening one more closes the oldest.
pub const STREAMS_PER_USER: usize = 8;

/// The most updates waiting on one stream. Past it an update is dropped:
/// each asks the client to read again, which one waiting does as well.
const WAITING_PER_STREAM: usize = 16;

/// How long the reader waits when the change log has nothing new.
pub const READ_EVERY: Duration = Duration::from_millis(500);

/// The most changes the reader takes at once.
const CHANGES_PER_READ: i64 = 500;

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

/// The server task that reads the change log as it grows, and sends
/// each change's updates to the streams open on this server.
#[derive(Debug)]
pub struct ChangesReader {
    pub updates: Updates,
}

#[async_trait]
impl ServerTask for ChangesReader {
    fn name(&self) -> &'static str {
        "updates_changes_reader"
    }

    /// Starts after the newest change, since a client reads everything
    /// again when it opens its stream.
    async fn run(
        &self,
        deployment: &Deployment,
        _state: &Arc<ServerState>,
    ) -> Result<(), TaskFailure> {
        #[cfg(feature = "remote-backend")]
        if let Some(backend) = &deployment.remote_backend {
            return read_from_backend(backend, &self.updates).await;
        }
        let mut after = head(deployment).await?;
        loop {
            let read = read_after(deployment, &self.updates, after).await?;
            if read == after {
                tokio::time::sleep(READ_EVERY).await;
            }
            after = read;
        }
    }
}

/// What a remote backend answers for `updates/list_after`: the updates
/// of the changes after the version asked, each to its user, and the
/// version of the last change read.
#[cfg(feature = "remote-backend")]
#[derive(Debug, Deserialize)]
struct ListedByBackend {
    updates: Vec<SentByBackend>,
    last: i64,
}

#[cfg(feature = "remote-backend")]
#[derive(Debug, Deserialize)]
struct SentByBackend {
    user_id: Uuid,
    update: Update,
}

/// Reads the updates of a remote backend's changes as `ChangesReader`
/// reads its own, starting from its head: `after` null. A backend that
/// answers `not_implemented` sends none, which is logged once; the task
/// is then done, and the streams stay open and silent.
#[cfg(feature = "remote-backend")]
async fn read_from_backend(
    backend: &crate::services::backend::RemoteBackend,
    updates: &Updates,
) -> Result<(), TaskFailure> {
    let mut after: Option<i64> = None;
    loop {
        let request = serde_json::json!({ "after": after, "limit": CHANGES_PER_READ });
        let listed: ListedByBackend = match backend.call("updates/list_after", &request).await {
            Err(error) if error.code() == Some("not_implemented") => {
                tracing::warn!("the backend sends no updates: {error}");
                return Ok(());
            }
            listed => listed?,
        };
        for sent in listed.updates {
            updates.send(sent.user_id, sent.update);
        }
        if after == Some(listed.last) {
            tokio::time::sleep(READ_EVERY).await;
        }
        after = Some(listed.last);
    }
}

/// The newest change's version, where the reader starts.
pub async fn head(deployment: &Deployment) -> Result<i64, sqlx::Error> {
    let mut tx = deployment.database.begin_snapshot().await?;
    let head = app_sync_versions::get(&mut tx).await?.head;
    tx.commit().await?;
    Ok(head)
}

/// Sends the updates of the changes after the version, a batch at most:
/// the version of the last one read, else the one given. A change whose
/// updates cannot be read is logged and passed over.
pub async fn read_after(
    deployment: &Deployment,
    updates: &Updates,
    after: i64,
) -> Result<i64, sqlx::Error> {
    let mut tx = deployment.database.begin_snapshot().await?;
    let changes = app_sync_changes::list_after(&mut tx, after, CHANGES_PER_READ).await?;
    let mut last = after;
    for change in changes {
        match list_of_change(&mut tx, &change).await {
            Ok(sent) => {
                for (user_id, update) in sent {
                    updates.send(user_id, update);
                }
            }
            Err(error) => tracing::warn!(
                table = change.table_name,
                row_id = %change.row_id,
                "the updates of a change not sent: {error}"
            ),
        }
        last = change.global_sync_version;
    }
    tx.commit().await?;
    Ok(last)
}

/// The updates a change sends, each to its user, once each.
async fn list_of_change(
    tx: &mut Transaction,
    change: &Change,
) -> Result<Vec<(Uuid, Update)>, TableError> {
    let mut sent = Vec::new();
    if let Some(synced) = tables::get(&change.table_name)
        && let Some(column) = synced.own_user_column()
        && let Some(user_id) =
            app_sync_changes::user_of_row(tx, &change.table_name, column, change.row_id).await?
    {
        sent.push((user_id, Update::Sync));
    }
    for kind in notifications::kinds() {
        if kind.table() != change.table_name {
            continue;
        }
        let Some(notified) = kind.notified_of_row(tx, change.row_id).await? else {
            continue;
        };
        for user_id in notified.user_ids {
            let update = (user_id, Update::Notification { feed: kind.feed() });
            if !sent.contains(&update) {
                sent.push(update);
            }
        }
    }
    Ok(sent)
}

#[cfg(test)]
pub(crate) mod tests {
    use serde_json::json;

    use super::*;
    use crate::accounts::preferences;
    use crate::app::{communities, memberships};
    use crate::database::with_each_database;
    use crate::deployment::Role;
    use crate::sync::test_notes;
    use crate::sync::tests::user_with_token;

    /// The updates waiting on the stream, each taken.
    pub(crate) fn taken(stream: &mut Stream) -> Vec<Update> {
        let mut taken = Vec::new();
        while let Ok(update) = stream.receiver.try_recv() {
            taken.push(update);
        }
        taken
    }

    const PERSONAL: Update = Update::Notification {
        feed: Feed::Personal,
    };

    /// A table in `own` mode the app adds tells its user of its changes
    /// only when it names the column holding them.
    #[test]
    fn updates_know_the_user_of_every_own_table() {
        for synced in tables::list() {
            if synced.mode() == crate::sync::event_table::Mode::Own {
                assert!(synced.own_user_column().is_some(), "{}", synced.table());
            }
        }
    }

    #[tokio::test]
    async fn updates_reader_tells_the_user_of_an_own_row_to_sync() {
        with_each_database(|database| async move {
            let server = Deployment::new(database, Role::Server);
            let (alice, _) = user_with_token(&server, "alice@example.com").await;
            let (bob, _) = user_with_token(&server, "bob@example.com").await;
            let updates = Updates::default();
            let mut alices = updates.open(alice.id);
            let mut bobs = updates.open(bob.id);
            let after = head(&server).await.expect("the head");

            preferences::update(&server, &alice, "theme", json!("dark"))
                .await
                .expect("a preference");
            let read = read_after(&server, &updates, after).await.expect("read");
            assert!(read > after);
            assert_eq!(taken(&mut alices), [Update::Sync]);
            assert!(taken(&mut bobs).is_empty());

            assert_eq!(
                read_after(&server, &updates, read).await.expect("read"),
                read,
                "nothing new"
            );
            assert!(taken(&mut alices).is_empty());
        })
        .await;
    }

    #[tokio::test]
    async fn updates_reader_tells_whose_personal_feed_shows_a_row() {
        with_each_database(|database| async move {
            let server = Deployment::new(database, Role::Server);
            let (alice, _) = user_with_token(&server, "alice@example.com").await;
            let (bob, _) = user_with_token(&server, "bob@example.com").await;
            let community = communities::create(
                &server,
                &alice,
                &communities::CommunityNew::public_open("Gardening"),
            )
            .await
            .expect("a community");
            memberships::create(&server, &bob, community.id)
                .await
                .expect("joined");
            let updates = Updates::default();
            let mut alices = updates.open(alice.id);
            let mut bobs = updates.open(bob.id);
            let after = head(&server).await.expect("the head");

            let note = test_notes::create(&server, &bob, "Hello", Some(community.id))
                .await
                .expect("a note");
            let read = read_after(&server, &updates, after).await.expect("read");
            assert_eq!(taken(&mut alices), [PERSONAL]);
            assert!(taken(&mut bobs).is_empty(), "not his own");

            test_notes::delete(&server, &bob, note.id)
                .await
                .expect("deleted");
            read_after(&server, &updates, read).await.expect("read");
            assert!(taken(&mut alices).is_empty(), "a deleted row tells nobody");
        })
        .await;
    }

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

#[cfg(all(test, feature = "remote-backend"))]
mod remote_backend_tests {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    use super::*;
    use crate::services::backend::RemoteBackend;

    /// A backend on a free port answering each request with the next of
    /// `answers`, a status and a JSON body; its base URL.
    async fn backend_answering(answers: Vec<(u16, String)>) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("a port");
        let url = format!("http://{}", listener.local_addr().expect("its address"));
        tokio::spawn(async move {
            for (status, body) in answers {
                let (mut socket, _) = listener.accept().await.expect("a request");
                let mut request = [0; 8192];
                let _ = socket.read(&mut request).await;
                let answer = format!(
                    "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
                socket.write_all(answer.as_bytes()).await.expect("answered");
            }
        });
        url
    }

    #[tokio::test]
    async fn updates_reader_sends_a_backends_updates_until_it_answers_not_implemented() {
        let alice = Uuid::now_v7();
        let url = backend_answering(vec![
            (
                200,
                serde_json::json!({
                    "updates": [{ "user_id": alice, "update": { "kind": "sync" } }],
                    "last": 7
                })
                .to_string(),
            ),
            (
                501,
                serde_json::json!({
                    "error": { "code": "not_implemented", "message": "not in the sample" }
                })
                .to_string(),
            ),
        ])
        .await;
        let backend = RemoteBackend::new(&url, "service".to_string().into()).expect("a backend");
        let updates = Updates::default();
        let mut alices = updates.open(alice);

        read_from_backend(&backend, &updates)
            .await
            .expect("done, not failed");
        assert_eq!(tests::taken(&mut alices), [Update::Sync]);
    }
}
