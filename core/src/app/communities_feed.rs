//! A community's feed: what its members do there, newest first, for a
//! live member of it, see `docs/design/feeds.md`. Each kind of item is
//! a resource's, `feeds::community_kinds`, read where it is: on the
//! server every kind, on a device those it holds from its database and
//! the online ones from the server, when it is online.

#[cfg(feature = "remote-backend")]
use serde_json::json;
use uuid::Uuid;

use crate::app::feeds::{self, FeedError, FeedFilter, FeedItem, FeedPage};
use crate::app::users;
use crate::data::app_feeds_viewed::{self, Feed};
use crate::data::app_users::User;
use crate::data::app_users_communities;
use crate::database::Transaction;
use crate::deployment::{Deployment, Role};
use crate::sync::online_reads::{self, OnlineReadError};

/// A page of the community's feed for the user, a live member of it.
pub async fn get(
    deployment: &Deployment,
    user: &User,
    community_id: Uuid,
    filter: &FeedFilter,
) -> Result<FeedPage, FeedError> {
    let kinds = feeds::community_kinds();
    feeds::checked_filter(filter, &kinds)?;
    #[cfg(feature = "remote-backend")]
    if let Some(backend) = &deployment.remote_backend {
        let request = json!({ "user_id": user.id, "community_id": community_id, "filter": filter });
        return Ok(backend.call("app/communities_feed/get", &request).await?);
    }
    let grouped_kinds: Vec<&str> = kinds
        .iter()
        .filter(|kind| kind.grouped())
        .map(|kind| kind.kind())
        .collect();
    let on_device = deployment.role == Role::Device;
    let (from_server, here): (Vec<_>, Vec<_>) = kinds
        .into_iter()
        .filter(|kind| filter.reads(kind.kind()))
        .partition(|kind| on_device && kind.online());
    let limit = usize::try_from(filter.limit).unwrap_or(usize::MAX);
    let mut tx = deployment.begin().await?;
    if app_users_communities::get(&mut tx, user.id, community_id)
        .await?
        .is_none()
    {
        return Err(FeedError::NotAMember { community_id });
    }
    let mut rows = list_here(&mut tx, community_id, filter, &here).await?;
    let viewed = app_feeds_viewed::get_by_user_and_feed(
        &mut tx,
        user.id,
        Feed::Community,
        Some(community_id),
    )
    .await?;
    tx.commit().await?;

    let mut more_on_server = false;
    if !from_server.is_empty() {
        let mut kinds: Vec<String> = from_server
            .iter()
            .map(|kind| kind.kind().to_string())
            .collect();
        kinds.sort();
        kinds.dedup();
        let asked = FeedFilter {
            kinds,
            ..filter.clone()
        };
        let path = format!(
            "/api/communities/{community_id}/feed?{}",
            feeds::query_string(&asked)
        );
        match online_reads::get::<FeedPage>(deployment, &path).await {
            Ok(page) => {
                more_on_server = page.next.is_some();
                rows.extend(page.rows.into_iter().flat_map(FeedItem::ungrouped));
            }
            // Offline, or a local user with no server: the rest still shows
            Err(OnlineReadError::NotConnected) => {}
            Err(error) => return Err(error.into()),
        }
    }
    let (rows, next) = feeds::merged(rows, limit, more_on_server);
    Ok(FeedPage {
        rows: feeds::grouped(rows, &grouped_kinds),
        viewed_until: viewed.map(|viewed| viewed.viewed_until),
        next,
    })
}

/// Each kind's rows from this deployment's database, up to one more
/// than the page, so the merge knows whether more follow, with who did
/// each.
async fn list_here(
    tx: &mut Transaction,
    community_id: Uuid,
    filter: &FeedFilter,
    kinds: &[&'static dyn feeds::CommunityFeedKind],
) -> Result<Vec<FeedItem>, FeedError> {
    let limit = usize::try_from(filter.limit)
        .unwrap_or(usize::MAX)
        .saturating_add(1);
    let mut rows = Vec::new();
    for kind in kinds {
        let listed = kind
            .list_in_community_before(tx, community_id, filter.before, limit)
            .await
            .map_err(FeedError::Kind)?;
        rows.extend(listed.into_iter().map(|row| (kind.kind(), row)));
    }
    let mut user_ids: Vec<Uuid> = rows.iter().map(|(_, row)| row.user_id).collect();
    user_ids.sort();
    user_ids.dedup();
    let users = users::list_by_ids(tx, &user_ids).await?;
    Ok(rows
        .into_iter()
        .map(|(kind, row)| FeedItem {
            kind: kind.to_string(),
            id: row.id,
            at: row.at,
            community_id,
            user: users.iter().find(|user| user.id == row.user_id).cloned(),
            about: row.about,
            fields: row.fields,
            grouped: Vec::new(),
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use async_trait::async_trait;
    use chrono::{DateTime, Duration, Utc};
    use serde_json::{Value, json};

    use super::*;
    use crate::app::communities::{self, CommunityNew};
    use crate::app::{feeds_viewed, memberships};
    use crate::data::app_events::Event;
    use crate::database::with_each_database;
    use crate::deployment::now;
    use crate::helpers::json;
    use crate::helpers::search::Before;
    use crate::services::web_server::{InProcess, OnlineRequests, WebServer};
    use crate::sync::test_notes::{self, Note};
    use crate::sync::tests::{device_of, user_with_token};
    use crate::sync::{self, SyncError};

    /// The server in this process with the feed route a device reads, as
    /// the web server answers it.
    struct ServerWithFeedRoute(Deployment);

    #[async_trait]
    impl OnlineRequests for ServerWithFeedRoute {
        async fn push(
            &self,
            token: &str,
            request: sync::PushRequest,
        ) -> Result<sync::PushResponse, SyncError> {
            OnlineRequests::push(&self.0, token, request).await
        }

        async fn get(&self, token: &str, path: &str) -> Result<Value, SyncError> {
            let server = &self.0;
            let user = users::get_by_token(server, token)
                .await
                .map_err(|_| SyncError::Unauthorized)?;
            let malformed = |error: String| SyncError::Malformed(error);
            let (path, query) = path.split_once('?').unwrap_or((path, ""));
            let parts: Vec<&str> = path.trim_start_matches('/').split('/').collect();
            let ["api", "communities", community_id, "feed"] = parts.as_slice() else {
                return Err(SyncError::Transport(format!("no route {path}")));
            };
            let community_id =
                Uuid::parse_str(community_id).map_err(|error| malformed(error.to_string()))?;
            let mut filter = FeedFilter::default();
            let mut before_at = None;
            let mut before_id = None;
            for pair in query.split('&').filter(|pair| !pair.is_empty()) {
                let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
                match name {
                    "limit" => filter.limit = value.parse().map_err(|_| malformed(pair.into()))?,
                    "kinds" => filter.kinds = value.split(',').map(str::to_string).collect(),
                    "before_at" => {
                        let at = DateTime::parse_from_rfc3339(value)
                            .map_err(|error| malformed(error.to_string()))?;
                        before_at = Some(at.with_timezone(&Utc));
                    }
                    "before_id" => {
                        let id =
                            Uuid::parse_str(value).map_err(|error| malformed(error.to_string()))?;
                        before_id = Some(id);
                    }
                    _ => return Err(malformed(pair.into())),
                }
            }
            filter.before = before_at.zip(before_id).map(|(at, id)| Before { at, id });
            let page = get(server, &user, community_id, &filter)
                .await
                .map_err(|error| SyncError::Refused(error.to_string()))?;
            serde_json::to_value(page).map_err(|error| malformed(error.to_string()))
        }
    }

    /// A community of alice's with bob in it.
    async fn community_of(server: &Deployment, alice: &User, bob: &User) -> Uuid {
        let community = communities::create(server, alice, &CommunityNew::public_open("Garden"))
            .await
            .expect("a community");
        memberships::create(server, bob, community.id)
            .await
            .expect("joined");
        community.id
    }

    /// A note of the user's in the community, made at the time.
    async fn note_at(
        server: &Deployment,
        user: &User,
        community_id: Uuid,
        body: &str,
        at: DateTime<Utc>,
    ) -> Note {
        let event = Event::create(
            test_notes::TABLE,
            Uuid::now_v7(),
            json::object_fields(json!({ "body": body, "community_id": community_id })),
            at,
        );
        let answer = test_notes::apply_event(server, user, &event)
            .await
            .expect("answered");
        serde_json::from_value(answer.server.expect("its row").row).expect("a note")
    }

    fn bodies(page: &FeedPage) -> Vec<String> {
        page.rows
            .iter()
            .filter_map(|row| row.about.as_ref().and_then(|about| about.label.clone()))
            .collect()
    }

    async fn every_page(
        deployment: &Deployment,
        user: &User,
        community_id: Uuid,
        limit: u32,
    ) -> Vec<FeedItem> {
        let mut filter = FeedFilter {
            limit,
            ..FeedFilter::default()
        };
        let mut rows = Vec::new();
        loop {
            let page = get(deployment, user, community_id, &filter)
                .await
                .expect("a page");
            assert!(page.rows.len() <= usize::try_from(limit).expect("small"));
            rows.extend(page.rows);
            match page.next {
                Some(next) => filter.before = Some(next),
                None => return rows,
            }
        }
    }

    #[tokio::test]
    async fn communities_feed_get_lists_newest_first_with_who_did_it_for_a_member_alone() {
        with_each_database(|database| async move {
            let server = Deployment::new(database, Role::Server);
            let (alice, _) = user_with_token(&server, "alice@example.com").await;
            let (bob, _) = user_with_token(&server, "bob@example.com").await;
            let (carol, _) = user_with_token(&server, "carol@example.com").await;
            let community_id = community_of(&server, &alice, &bob).await;
            let start = now() - Duration::hours(1);
            note_at(&server, &alice, community_id, "first", start).await;
            note_at(
                &server,
                &bob,
                community_id,
                "online: second",
                start + Duration::minutes(1),
            )
            .await;
            let third = note_at(
                &server,
                &alice,
                community_id,
                "third",
                start + Duration::minutes(2),
            )
            .await;
            test_notes::create(&server, &alice, "nowhere", None)
                .await
                .expect("a note in no community");

            let page = get(&server, &bob, community_id, &FeedFilter::default())
                .await
                .expect("the feed");
            assert_eq!(bodies(&page), vec!["third", "online: second", "first"]);
            let kinds: Vec<&str> = page.rows.iter().map(|row| row.kind.as_str()).collect();
            assert_eq!(kinds, vec!["note", "online_note", "note"]);
            let who: Vec<_> = page
                .rows
                .iter()
                .map(|row| row.user.as_ref().map(|user| user.id))
                .collect();
            assert_eq!(who, vec![Some(alice.id), Some(bob.id), Some(alice.id)]);
            assert_eq!(page.rows[0].id, third.id);
            assert_eq!(page.next, None);
            assert_eq!(page.viewed_until, None, "never viewed");

            let only_online = FeedFilter {
                kinds: vec!["online_note".to_string()],
                ..FeedFilter::default()
            };
            let page = get(&server, &bob, community_id, &only_online)
                .await
                .expect("one kind");
            assert_eq!(bodies(&page), vec!["online: second"]);

            test_notes::delete(&server, &alice, third.id)
                .await
                .expect("deleted");
            let page = get(&server, &bob, community_id, &FeedFilter::default())
                .await
                .expect("the feed");
            assert_eq!(bodies(&page), vec!["online: second", "first"]);

            let seen = page.rows[0].at;
            feeds_viewed::update(&server, &bob, Feed::Community, Some(community_id), seen)
                .await
                .expect("viewed");
            let page = get(&server, &bob, community_id, &FeedFilter::default())
                .await
                .expect("the feed");
            assert_eq!(page.viewed_until, Some(seen));

            let error = get(&server, &carol, community_id, &FeedFilter::default())
                .await
                .expect_err("carol is not a member");
            assert!(matches!(error, FeedError::NotAMember { .. }));
            let unknown = FeedFilter {
                kinds: vec!["poem".to_string()],
                ..FeedFilter::default()
            };
            let error = get(&server, &bob, community_id, &unknown)
                .await
                .expect_err("no such kind");
            assert!(matches!(error, FeedError::Invalid(_)));
        })
        .await;
    }

    #[tokio::test]
    async fn communities_feed_get_pages_across_kinds_and_equal_times_without_a_gap_or_a_repeat() {
        with_each_database(|database| async move {
            let server = Deployment::new(database, Role::Server);
            let (alice, _) = user_with_token(&server, "alice@example.com").await;
            let (bob, _) = user_with_token(&server, "bob@example.com").await;
            let community_id = community_of(&server, &alice, &bob).await;
            let moment = now() - Duration::hours(1);
            for body in ["a", "online: b", "c", "online: d", "e"] {
                note_at(&server, &alice, community_id, body, moment).await;
            }
            note_at(
                &server,
                &bob,
                community_id,
                "earlier",
                moment - Duration::minutes(1),
            )
            .await;
            note_at(
                &server,
                &bob,
                community_id,
                "online: later",
                moment + Duration::minutes(1),
            )
            .await;

            let everything = get(&server, &alice, community_id, &FeedFilter::default())
                .await
                .expect("the feed");
            assert_eq!(everything.rows.len(), 7);
            let ids: Vec<Uuid> = everything.rows[1..6].iter().map(|row| row.id).collect();
            assert!(
                ids.windows(2).all(|pair| pair[0] > pair[1]),
                "the id breaks the tie"
            );
            for limit in [1, 2, 3, 7] {
                assert_eq!(
                    every_page(&server, &alice, community_id, limit).await,
                    everything.rows,
                    "pages of {limit}"
                );
            }
        })
        .await;
    }

    #[tokio::test]
    async fn communities_feed_get_on_a_device_reads_online_kinds_from_the_server_and_the_rest_offline()
     {
        with_each_database(|database| async move {
            let server = Deployment::new(database, Role::Server);
            let (alice, _) = user_with_token(&server, "alice@example.com").await;
            let (bob, bob_token) = user_with_token(&server, "bob@example.com").await;
            let community_id = community_of(&server, &alice, &bob).await;
            let start = now() - Duration::hours(1);
            for (minute, body) in ["a", "online: b", "c", "online: d", "e"].iter().enumerate() {
                let at = start + Duration::minutes(i64::try_from(minute).expect("small"));
                note_at(&server, &alice, community_id, body, at).await;
            }
            let device = device_of(&bob, &bob_token)
                .await
                .with_web_server(WebServer::new(ServerWithFeedRoute(server.clone())));
            sync::run(&device, &InProcess { server: &server })
                .await
                .expect("a sync");

            let on_server = get(&server, &bob, community_id, &FeedFilter::default())
                .await
                .expect("the feed");
            let on_device = get(&device, &bob, community_id, &FeedFilter::default())
                .await
                .expect("the feed");
            assert_eq!(on_device, on_server, "the online kind from the server");
            for limit in [1, 2] {
                assert_eq!(
                    every_page(&device, &bob, community_id, limit).await,
                    on_server.rows,
                    "pages of {limit} that mix both"
                );
            }

            sync::set_offline(&device, true)
                .await
                .expect("working offline");
            let offline = get(&device, &bob, community_id, &FeedFilter::default())
                .await
                .expect("the rest");
            assert_eq!(bodies(&offline), vec!["e", "c", "a"]);
        })
        .await;
    }
}
