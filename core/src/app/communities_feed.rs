//! A community's feed: what its members do there, newest first, for a
//! live member of it, see `docs/design/feeds.md`. Each kind of item is
//! a resource's, `feeds::community_kinds`, read where it is: on the
//! server every kind, on a device those it holds from its database and
//! the online ones from the server, when it is online.

#[cfg(feature = "remote-backend")]
use serde_json::json;
use uuid::Uuid;

use crate::app::feeds::{self, FeedError, FeedFilter, FeedPage, FeedUnseen};
use crate::data::app_feeds_viewed::{self, Feed};
use crate::data::app_users::User;
use crate::data::app_users_communities;
use crate::deployment::Deployment;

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
        return Ok(backend.call("communities_feed/get", &request).await?);
    }
    let grouped_kinds = feeds::grouped_names(&kinds);
    let (here, from_server) = feeds::split(kinds, filter, deployment.role);
    let limit = feeds::limit_with_one_more(filter);
    let mut tx = deployment.begin().await?;
    if app_users_communities::get(&mut tx, user.id, community_id)
        .await?
        .is_none()
    {
        return Err(FeedError::NotAMember { community_id });
    }
    let mut rows = Vec::new();
    for kind in here {
        let listed = kind
            .list_in_community_before(&mut tx, community_id, filter.before, limit)
            .await
            .map_err(FeedError::Kind)?;
        rows.extend(listed.into_iter().map(|row| (kind.kind(), row)));
    }
    let rows = feeds::items_with_users_and_communities(&mut tx, rows).await?;
    let viewed = app_feeds_viewed::get_by_user_and_feed(
        &mut tx,
        user.id,
        Feed::Community,
        Some(community_id),
    )
    .await?;
    tx.commit().await?;
    feeds::page(
        deployment,
        rows,
        &format!("/api/communities/{community_id}/feed"),
        from_server,
        filter,
        &grouped_kinds,
        viewed.map(|viewed| viewed.viewed_until),
    )
    .await
}

/// How many of the community's newest items the user has not seen.
pub async fn unseen_count(
    deployment: &Deployment,
    user: &User,
    community_id: Uuid,
) -> Result<FeedUnseen, FeedError> {
    let page = get(deployment, user, community_id, &feeds::unseen_filter()).await?;
    Ok(feeds::unseen(&page))
}

#[cfg(test)]
mod tests {
    use chrono::Duration;

    use super::*;
    use crate::app::communities::{self, CommunityNew};
    use crate::app::feeds::FeedItem;
    use crate::app::feeds::test_support::{ServerWithFeedRoutes, note_at};
    use crate::app::{feeds_viewed, memberships};
    use crate::database::with_each_database;
    use crate::deployment::{Role, now};
    use crate::services::web_server::{InProcess, WebServer};
    use crate::sync;
    use crate::sync::test_notes;
    use crate::sync::tests::{device_of, user_with_token};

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
                .with_web_server(WebServer::new(ServerWithFeedRoutes(server.clone())));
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

    #[tokio::test]
    async fn communities_feed_unseen_count_is_the_items_after_the_marker_up_to_the_limit() {
        with_each_database(|database| async move {
            let server = Deployment::new(database, Role::Server);
            let (alice, _) = user_with_token(&server, "alice@example.com").await;
            let (bob, _) = user_with_token(&server, "bob@example.com").await;
            let community_id = community_of(&server, &alice, &bob).await;
            let start = now() - Duration::hours(1);
            let first = note_at(&server, &alice, community_id, "first", start).await;
            for minute in 1..=3 {
                let at = start + Duration::minutes(minute);
                note_at(&server, &alice, community_id, "newer", at).await;
            }
            let count = |deployment: Deployment, user: User| async move {
                unseen_count(&deployment, &user, community_id)
                    .await
                    .expect("a count")
                    .count
            };
            assert_eq!(count(server.clone(), bob.clone()).await, 0, "never viewed");

            feeds_viewed::update(
                &server,
                &bob,
                Feed::Community,
                Some(community_id),
                first.inserted_at,
            )
            .await
            .expect("viewed the first");
            assert_eq!(count(server.clone(), bob.clone()).await, 3);
            for minute in 4..=12 {
                let at = start + Duration::minutes(minute);
                note_at(&server, &alice, community_id, "many more", at).await;
            }
            assert_eq!(
                count(server.clone(), bob.clone()).await,
                feeds::UNSEEN_LIMIT,
                "no further than the limit"
            );
        })
        .await;
    }
}
