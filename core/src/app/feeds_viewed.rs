//! How far a person has seen each of their feeds: one row per user and
//! feed in `app_feeds_viewed`, synced to the person's own devices, so an
//! item seen on one is seen on all. Each write is an event. A marker
//! only moves forward: the server keeps the later time of its row and an
//! event's, so two devices never conflict, and two that each made the
//! same marker converge on the server's row. See `docs/design/feeds.md`.

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use thiserror::Error;
use uuid::Uuid;

use crate::data::app_events::{self, Conflicts, Event, EventKind, Fields};
use crate::data::app_feeds_viewed::{
    self, AcceptedFeedViewed, Feed, FeedViewed, FeedViewedInvalid, TABLE,
};
use crate::data::app_users::User;
use crate::database::Transaction;
use crate::deployment::{Deployment, Role, now};
use crate::sync::TableRow;
use crate::sync::VersionRange;
use crate::sync::event_table::{EventTable, Mode, Owner};
use crate::sync::events::{self, Answer};
use crate::sync::synced_table::{LocalCreate, SyncedTable, SyncedTableServer, TableError};

/// The fields a create sets.
const CREATE_FIELDS: &[&str] = &["user_id", "feed", "community_id", "viewed_until"];
/// The field an update may change.
const UPDATE_FIELDS: &[&str] = &["viewed_until"];

#[derive(Debug, Error)]
pub enum FeedViewedError {
    #[error(transparent)]
    Invalid(#[from] FeedViewedInvalid),
    #[error("the change was rejected: {0}")]
    Rejected(String),
    #[error(transparent)]
    Record(#[from] crate::sync::events::RecordError),
    /// The remote backend failed, or answered what this error has no
    /// variant for.
    #[cfg(feature = "remote-backend")]
    #[error(transparent)]
    Backend(#[from] crate::services::backend::BackendError),
    #[error("{0}")]
    Json(#[from] serde_json::Error),
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
}

/// The user's marker for the feed, or none before their first view.
pub async fn get(
    deployment: &Deployment,
    user: &User,
    feed: Feed,
    community_id: Option<Uuid>,
) -> Result<Option<FeedViewed>, FeedViewedError> {
    app_feeds_viewed::checked_community(feed, community_id)?;
    #[cfg(feature = "remote-backend")]
    if let Some(backend) = &deployment.remote_backend {
        let request = json!({ "user_id": user.id, "feed": feed, "community_id": community_id });
        return Ok(backend.call("app/feeds_viewed/get", &request).await?);
    }
    let mut tx = deployment.begin().await?;
    let row = app_feeds_viewed::get_by_user_and_feed(&mut tx, user.id, feed, community_id).await?;
    tx.commit().await?;
    Ok(row)
}

/// Moves the user's marker for the feed forward to `viewed_until`, the
/// time of the newest item they were shown: an event like any change a
/// person makes, so a device writes it offline and the next sync carries
/// it. A time no later than the marker's changes nothing.
pub async fn update(
    deployment: &Deployment,
    user: &User,
    feed: Feed,
    community_id: Option<Uuid>,
    viewed_until: DateTime<Utc>,
) -> Result<FeedViewed, FeedViewedError> {
    app_feeds_viewed::checked_community(feed, community_id)?;
    #[cfg(feature = "remote-backend")]
    if let Some(backend) = &deployment.remote_backend {
        let request = json!({
            "user_id": user.id,
            "feed": feed,
            "community_id": community_id,
            "viewed_until": viewed_until,
        });
        return Ok(backend.call("app/feeds_viewed/update", &request).await?);
    }
    let mut tx = deployment.begin().await?;
    let event =
        match app_feeds_viewed::get_by_user_and_feed(&mut tx, user.id, feed, community_id).await? {
            Some(row) if row.viewed_until >= viewed_until => {
                tx.commit().await?;
                return Ok(row);
            }
            Some(row) => Event::update(
                TABLE,
                row.id,
                row.version,
                Fields::from_iter([("viewed_until".to_string(), json!(row.viewed_until))]),
                Fields::from_iter([("viewed_until".to_string(), json!(viewed_until))]),
                now(),
            ),
            None => Event::create(
                TABLE,
                Uuid::now_v7(),
                Fields::from_iter([
                    ("user_id".to_string(), json!(user.id)),
                    ("feed".to_string(), json!(feed)),
                    ("community_id".to_string(), json!(community_id)),
                    ("viewed_until".to_string(), json!(viewed_until)),
                ]),
                now(),
            ),
        };
    let answer = apply_in(&mut tx, deployment.role, user, &event).await?;
    if let Some(reason) = answer.reason {
        return Err(FeedViewedError::Rejected(reason));
    }
    let row = app_feeds_viewed::get_by_user_and_feed(&mut tx, user.id, feed, community_id)
        .await?
        .ok_or_else(|| FeedViewedError::Rejected("the marker was not written".to_string()))?;
    tx.commit().await?;
    Ok(row)
}

/// Applies the event in the transaction. A create for a feed the user
/// already has a marker for is applied to that row, which the answer
/// carries, so the device's row under the other id goes. The later time
/// is kept, and the answer is never a conflict. Only the user's own rows
/// change.
pub(crate) async fn apply_in(
    tx: &mut Transaction,
    role: Role,
    user: &User,
    event: &Event,
) -> Result<Answer, FeedViewedError> {
    if role == Role::Server
        && let Some(recorded) = app_events::get(tx, event.id).await?
    {
        let row = app_feeds_viewed::replication::get(tx, event.row_id).await?;
        let server = row.as_ref().map(table_row).transpose()?;
        return Ok(recorded.answer(server));
    }
    // A retry is answered above without waiting for the feed. Two at once
    // both reach here, and the second fails on the event's id.
    crate::data::app_sync_versions::lock_for_role(tx, role).await?;
    let allowed = match event.kind {
        EventKind::Create => CREATE_FIELDS,
        EventKind::Update => UPDATE_FIELDS,
    };
    if let Some(reason) = events::not_editable(&event.changes, allowed) {
        let row = app_feeds_viewed::replication::get(tx, event.row_id).await?;
        return rejected(event, reason, row.as_ref());
    }
    let Some(viewed_until) = time_field(&event.changes, "viewed_until") else {
        let row = app_feeds_viewed::replication::get(tx, event.row_id).await?;
        return rejected(event, "invalid: a time is needed", row.as_ref());
    };
    let row = match event.kind {
        EventKind::Create => {
            let user_id = event.changes.get("user_id").and_then(Value::as_str);
            if user_id != Some(user.id.to_string().as_str()) {
                return rejected(event, "not_yours", None);
            }
            let Some(feed) = event
                .changes
                .get("feed")
                .and_then(Value::as_str)
                .and_then(Feed::from_name)
            else {
                return rejected(event, "invalid: a known feed is needed", None);
            };
            let community_id = match event.changes.get("community_id") {
                None | Some(Value::Null) => None,
                Some(value) => match value.as_str().and_then(|id| Uuid::parse_str(id).ok()) {
                    Some(id) => Some(id),
                    None => return rejected(event, "invalid: not a community id", None),
                },
            };
            match app_feeds_viewed::get_by_user_and_feed(tx, user.id, feed, community_id).await? {
                Some(existing) => existing,
                None => {
                    if let Some(other) =
                        app_feeds_viewed::replication::get(tx, event.row_id).await?
                    {
                        return rejected(event, "exists", Some(&other));
                    }
                    return create(tx, role, user, event, feed, community_id, viewed_until).await;
                }
            }
        }
        EventKind::Update => {
            let Some(row) = app_feeds_viewed::replication::get(tx, event.row_id).await? else {
                return rejected(event, "unknown_feed_viewed", None);
            };
            if row.user_id != user.id {
                return rejected(event, "not_yours", None);
            }
            row
        }
    };
    if viewed_until <= row.viewed_until {
        return finish(tx, role, user, event, &row).await;
    }
    let mut updated = FeedViewed {
        viewed_until,
        updated_at: now(),
        ..row.clone()
    };
    if role == Role::Server {
        updated.version += 1;
    }
    let updated = match AcceptedFeedViewed::new(updated) {
        Ok(updated) => updated,
        Err(invalid) => return rejected(event, format!("invalid: {invalid}"), Some(&row)),
    };
    let updated = app_feeds_viewed::update(tx, role, updated).await?;
    finish(tx, role, user, event, &updated).await
}

/// The field as a time, if it is one.
fn time_field(fields: &Fields, name: &str) -> Option<DateTime<Utc>> {
    let value = fields.get(name)?;
    serde_json::from_value(value.clone()).ok()
}

async fn create(
    tx: &mut Transaction,
    role: Role,
    user: &User,
    event: &Event,
    feed: Feed,
    community_id: Option<Uuid>,
    viewed_until: DateTime<Utc>,
) -> Result<Answer, FeedViewedError> {
    let now = now();
    let version = match role {
        Role::Server => 1,
        Role::Device => 0,
    };
    let viewed = FeedViewed {
        id: event.row_id,
        user_id: user.id,
        feed,
        community_id,
        viewed_until,
        inserted_at: event.row_inserted_at(now),
        updated_at: now,
        version,
        global_sync_version: None,
        deleted_at: None,
        deleted_by_id: None,
    };
    let viewed = match AcceptedFeedViewed::new(viewed) {
        Ok(viewed) => viewed,
        Err(invalid) => return rejected(event, format!("invalid: {invalid}"), None),
    };
    let viewed = app_feeds_viewed::create(tx, role, viewed).await?;
    finish(tx, role, user, event, &viewed).await
}

/// Answers an applied event and does the role's part.
async fn finish(
    tx: &mut Transaction,
    role: Role,
    user: &User,
    event: &Event,
    row: &FeedViewed,
) -> Result<Answer, FeedViewedError> {
    let answer = Answer::applied(event.id, row.version, Conflicts::new(), table_row(row)?);
    match role {
        Role::Server => events::record(tx, user.id, event, &answer).await?,
        Role::Device => events::queue(tx, user.id, event).await?,
    }
    Ok(answer)
}

fn rejected(
    event: &Event,
    reason: impl Into<String>,
    row: Option<&FeedViewed>,
) -> Result<Answer, FeedViewedError> {
    let server = row.map(table_row).transpose()?;
    Ok(Answer::rejected(event.id, reason, server))
}

/// The marker as it travels on the wire.
pub fn table_row(viewed: &FeedViewed) -> Result<TableRow, serde_json::Error> {
    Ok(TableRow {
        table: TABLE.to_string(),
        row: serde_json::to_value(viewed)?,
    })
}

/// Deletes every marker of the user, with their account.
pub(crate) async fn delete_of_user_in(
    tx: &mut Transaction,
    user_id: Uuid,
) -> Result<(), sqlx::Error> {
    app_feeds_viewed::maintenance::delete_of_user(tx, user_id).await?;
    Ok(())
}

/// Writes the server's row over the device's, unless an event of the
/// device's for it is still pending. The device's own row for the feed
/// under another id goes first, unless it waits to be pushed, whose
/// answer then brings the server's.
async fn apply_server_row(tx: &mut Transaction, row: &Value) -> Result<bool, FeedViewedError> {
    let viewed: FeedViewed = serde_json::from_value(row.clone())?;
    if app_events::has_pending(tx, TABLE, viewed.id).await? {
        return Ok(false);
    }
    let mine = app_feeds_viewed::get_by_user_and_feed(
        tx,
        viewed.user_id,
        viewed.feed,
        viewed.community_id,
    )
    .await?;
    if let Some(mine) = mine.filter(|mine| mine.id != viewed.id) {
        if app_events::has_pending(tx, TABLE, mine.id).await? {
            return Ok(false);
        }
        app_feeds_viewed::replication::delete(tx, mine.id).await?;
    }
    app_feeds_viewed::replication::upsert(tx, &viewed).await?;
    Ok(true)
}

/// Feed markers as a synced table, see `app::synced_tables`.
pub struct Synced;

#[async_trait]
impl EventTable for Synced {
    fn table(&self) -> &'static str {
        TABLE
    }

    fn mode(&self) -> Mode {
        Mode::Own
    }

    fn owner(&self) -> Owner {
        Owner::User { column: "user_id" }
    }

    async fn apply_in(
        &self,
        tx: &mut Transaction,
        role: Role,
        user: &User,
        event: &Event,
    ) -> Result<Answer, TableError> {
        Ok(apply_in(tx, role, user, event).await?)
    }
}

#[async_trait]
impl SyncedTable for Synced {
    fn server(&self) -> Option<&dyn SyncedTableServer> {
        Some(self)
    }

    fn maker_column(&self) -> Option<&'static str> {
        Some("user_id")
    }

    fn foreign_keys(&self) -> &'static [(&'static str, &'static str)] {
        &[("user_id", "app_users")]
    }

    async fn apply_server_row(
        &self,
        tx: &mut Transaction,
        _user: &User,
        row: &TableRow,
    ) -> Result<bool, TableError> {
        Ok(apply_server_row(tx, &row.row).await?)
    }

    async fn delete_row(&self, tx: &mut Transaction, id: Uuid) -> Result<(), TableError> {
        Ok(app_feeds_viewed::replication::delete(tx, id).await?)
    }

    async fn local_user_creates(
        &self,
        tx: &mut Transaction,
        user: &User,
    ) -> Result<Vec<LocalCreate>, TableError> {
        let rows = app_feeds_viewed::list(tx, user.id).await?;
        Ok(rows
            .into_iter()
            .map(|row| LocalCreate {
                id: row.id,
                inserted_at: row.inserted_at,
                parents: Vec::new(),
                changes: Fields::from_iter([
                    ("user_id".to_string(), json!(row.user_id)),
                    ("feed".to_string(), json!(row.feed)),
                    ("community_id".to_string(), json!(row.community_id)),
                    ("viewed_until".to_string(), json!(row.viewed_until)),
                ]),
            })
            .collect())
    }

    async fn label(&self, tx: &mut Transaction, id: Uuid) -> Result<Option<String>, TableError> {
        let row = app_feeds_viewed::replication::get(tx, id).await?;
        Ok(row.map(|row| row.feed.as_str().to_string()))
    }
}

#[async_trait]
impl SyncedTableServer for Synced {
    async fn list_synced_after(
        &self,
        tx: &mut Transaction,
        user: &User,
        range: &VersionRange,
        limit: usize,
    ) -> Result<Vec<TableRow>, TableError> {
        let rows =
            app_feeds_viewed::replication::list_synced_after(tx, user.id, range, limit).await?;
        Ok(rows.iter().map(table_row).collect::<Result<_, _>>()?)
    }

    /// A marker points at its user, whose own row a device always has.
    /// Its community is not a parent: a device may not hold it.
    async fn parents(
        &self,
        _tx: &mut Transaction,
        _row: &TableRow,
    ) -> Result<Vec<TableRow>, TableError> {
        Ok(Vec::new())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounts;
    use crate::app::{local_users, users};
    use crate::database::{Database, with_each_database};
    use crate::services::web_server::InProcess;
    use crate::sync;
    use chrono::Duration;

    fn server(database: Database) -> Deployment {
        Deployment::new(database, Role::Server)
    }

    async fn rows_of(deployment: &Deployment, user_id: Uuid) -> Vec<FeedViewed> {
        let mut tx = deployment.begin().await.expect("a transaction");
        app_feeds_viewed::list(&mut tx, user_id)
            .await
            .expect("the rows")
    }

    async fn synced(device: &Deployment, server: &Deployment) {
        sync::run(device, &InProcess { server })
            .await
            .expect("a sync");
    }

    async fn settled(device: &Deployment) {
        let status = sync::status(device).await.expect("status");
        assert_eq!(status.pending, 0, "nothing waits");
        assert_eq!(status.conflicts, 0, "never a conflict");
    }

    #[tokio::test]
    async fn feeds_viewed_update_writes_one_row_per_feed_and_only_moves_forward() {
        with_each_database(|database| async move {
            let server = server(database);
            let alice = accounts::tests::signed_up_for_a_device(&server, "alice@example.com")
                .await
                .user;
            let community_id = Uuid::now_v7();
            let monday = now() - Duration::days(3);
            let tuesday = monday + Duration::days(1);
            assert_eq!(
                get(&server, &alice, Feed::Personal, None)
                    .await
                    .expect("read"),
                None
            );

            update(&server, &alice, Feed::Personal, None, monday)
                .await
                .expect("viewed");
            let moved = update(&server, &alice, Feed::Personal, None, tuesday)
                .await
                .expect("viewed further");
            assert_eq!(moved.viewed_until, tuesday);
            assert_eq!(moved.version, 2);
            let kept = update(&server, &alice, Feed::Personal, None, monday)
                .await
                .expect("an older view");
            assert_eq!(kept.viewed_until, tuesday, "never back");
            assert_eq!(kept.version, 2, "nothing written");

            update(&server, &alice, Feed::Community, Some(community_id), monday)
                .await
                .expect("a community's");
            let rows = rows_of(&server, alice.id).await;
            assert_eq!(rows.len(), 2, "one row per feed");
            assert!(rows.iter().all(|row| row.global_sync_version.is_some()));
        })
        .await;
    }

    #[tokio::test]
    async fn feeds_viewed_update_refuses_a_community_on_the_wrong_feed() {
        with_each_database(|database| async move {
            let server = server(database);
            let alice = accounts::tests::signed_up_for_a_device(&server, "alice@example.com")
                .await
                .user;
            assert!(matches!(
                update(&server, &alice, Feed::Community, None, now()).await,
                Err(FeedViewedError::Invalid(
                    FeedViewedInvalid::CommunityMissing
                ))
            ));
            assert!(matches!(
                update(&server, &alice, Feed::Personal, Some(Uuid::now_v7()), now()).await,
                Err(FeedViewedError::Invalid(
                    FeedViewedInvalid::CommunityNotTaken
                ))
            ));
            assert!(rows_of(&server, alice.id).await.is_empty());
        })
        .await;
    }

    #[tokio::test]
    async fn feeds_viewed_sync_to_the_users_other_devices_and_to_nobody_else() {
        with_each_database(|database| async move {
            let server = server(database);
            let alice = accounts::tests::signed_up_for_a_device(&server, "alice@example.com").await;
            let bob = accounts::tests::signed_up_for_a_device(&server, "bob@example.com").await;
            let laptop = users::tests::device_of(&alice.user, &alice.token).await;
            let phone = users::tests::device_of(&alice.user, &alice.token).await;
            let bobs = users::tests::device_of(&bob.user, &bob.token).await;
            let seen = now() - Duration::hours(1);

            update(&laptop, &alice.user, Feed::Personal, None, seen)
                .await
                .expect("viewed offline");
            synced(&laptop, &server).await;
            synced(&phone, &server).await;
            synced(&bobs, &server).await;

            let on_phone = get(&phone, &alice.user, Feed::Personal, None)
                .await
                .expect("read")
                .expect("the laptop's view");
            assert_eq!(on_phone.viewed_until, seen);
            assert!(
                rows_of(&bobs, alice.user.id).await.is_empty(),
                "never Bob's"
            );
        })
        .await;
    }

    #[tokio::test]
    async fn feeds_viewed_made_on_two_devices_offline_keep_the_later_time_in_either_order() {
        with_each_database(|database| async move {
            let server = server(database);
            let alice = accounts::tests::signed_up_for_a_device(&server, "alice@example.com").await;
            let earlier = now() - Duration::hours(2);
            let later = now() - Duration::hours(1);

            for (first_pushed, second_pushed) in [(later, earlier), (earlier, later)] {
                let laptop = users::tests::device_of(&alice.user, &alice.token).await;
                let phone = users::tests::device_of(&alice.user, &alice.token).await;
                let feed = Feed::Community;
                let community_id = Some(Uuid::now_v7());
                update(&laptop, &alice.user, feed, community_id, first_pushed)
                    .await
                    .expect("on the laptop");
                update(&phone, &alice.user, feed, community_id, second_pushed)
                    .await
                    .expect("on the phone");

                synced(&laptop, &server).await;
                synced(&phone, &server).await;
                synced(&laptop, &server).await;

                let mut tx = server.begin().await.expect("a transaction");
                let kept = app_feeds_viewed::get_by_user_and_feed(
                    &mut tx,
                    alice.user.id,
                    feed,
                    community_id,
                )
                .await
                .expect("read")
                .expect("one marker");
                tx.commit().await.expect("committed");
                assert_eq!(kept.viewed_until, later, "the later time");
                for device in [&laptop, &phone] {
                    let row = get(device, &alice.user, feed, community_id)
                        .await
                        .expect("read")
                        .expect("the marker");
                    assert_eq!(row.id, kept.id, "the server's row on both");
                    assert_eq!(row.viewed_until, later);
                    settled(device).await;
                }
            }
        })
        .await;
    }

    #[tokio::test]
    async fn feeds_viewed_moved_on_two_devices_offline_keep_the_later_time_without_a_conflict() {
        with_each_database(|database| async move {
            let server = server(database);
            let alice = accounts::tests::signed_up_for_a_device(&server, "alice@example.com").await;
            let laptop = users::tests::device_of(&alice.user, &alice.token).await;
            let phone = users::tests::device_of(&alice.user, &alice.token).await;
            let start = now() - Duration::hours(3);
            let earlier = now() - Duration::hours(2);
            let later = now() - Duration::hours(1);
            update(&laptop, &alice.user, Feed::Personal, None, start)
                .await
                .expect("the first view");
            synced(&laptop, &server).await;
            synced(&phone, &server).await;

            update(&laptop, &alice.user, Feed::Personal, None, later)
                .await
                .expect("further on the laptop");
            update(&phone, &alice.user, Feed::Personal, None, earlier)
                .await
                .expect("less far on the phone, from the same version");
            synced(&laptop, &server).await;
            synced(&phone, &server).await;

            let on_server = get(&server, &alice.user, Feed::Personal, None)
                .await
                .expect("read")
                .expect("the marker");
            assert_eq!(on_server.viewed_until, later);
            let on_phone = get(&phone, &alice.user, Feed::Personal, None)
                .await
                .expect("read")
                .expect("the marker");
            assert_eq!(on_phone.viewed_until, later, "the server's answer");
            settled(&phone).await;
        })
        .await;
    }

    #[tokio::test]
    async fn feeds_viewed_apply_refuses_another_users_row() {
        with_each_database(|database| async move {
            let server = server(database);
            let alice = accounts::tests::signed_up_for_a_device(&server, "alice@example.com")
                .await
                .user;
            let bob = accounts::tests::signed_up_for_a_device(&server, "bob@example.com")
                .await
                .user;
            let seen = now() - Duration::hours(1);
            let row = update(&server, &alice, Feed::Personal, None, seen)
                .await
                .expect("viewed");

            let event = Event::update(
                TABLE,
                row.id,
                row.version,
                Fields::from_iter([("viewed_until".to_string(), json!(seen))]),
                Fields::from_iter([("viewed_until".to_string(), json!(now()))]),
                now(),
            );
            let mut tx = server.begin().await.expect("a transaction");
            let answer = apply_in(&mut tx, Role::Server, &bob, &event)
                .await
                .expect("answered");
            assert_eq!(answer.reason.as_deref(), Some("not_yours"));
            let create = Event::create(
                TABLE,
                Uuid::now_v7(),
                Fields::from_iter([
                    ("user_id".to_string(), json!(alice.id)),
                    ("feed".to_string(), json!(Feed::Personal)),
                    ("community_id".to_string(), Value::Null),
                    ("viewed_until".to_string(), json!(now())),
                ]),
                now(),
            );
            let answer = apply_in(&mut tx, Role::Server, &bob, &create)
                .await
                .expect("answered");
            assert_eq!(answer.reason.as_deref(), Some("not_yours"));
            tx.commit().await.expect("committed");
            assert_eq!(rows_of(&server, alice.id).await[0].viewed_until, seen);
        })
        .await;
    }

    #[tokio::test]
    async fn feeds_viewed_of_a_local_user_move_with_them_to_their_account() {
        with_each_database(|database| async move {
            let server = server(database);
            let device = users::tests::device().await;
            let local =
                local_users::create(&device, Uuid::now_v7(), &local_users::new_name(), "Laptop")
                    .await
                    .expect("a local user");
            let seen = now() - Duration::hours(1);
            update(&device, &local, Feed::Personal, None, seen)
                .await
                .expect("viewed before signing up");
            assert_eq!(
                sync::status(&device).await.expect("status").pending,
                0,
                "never queued"
            );

            let session =
                accounts::tests::signed_up_for_a_device(&server, "alice@example.com").await;
            let alice = local_users::move_to_account(&device, session, None)
                .await
                .expect("moved");
            synced(&device, &server).await;

            let on_server = get(&server, &alice, Feed::Personal, None)
                .await
                .expect("read")
                .expect("moved");
            assert_eq!(on_server.viewed_until, seen);
        })
        .await;
    }
}
