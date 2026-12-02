//! The personal feed: what others do with what the user made, newest
//! first, in the communities the user is a live member of, see
//! `docs/design/feeds.md`. Each kind of item is a resource's,
//! `feeds::personal_kinds`, read where it is, as a community's feed's
//! are.

#[cfg(feature = "remote-backend")]
use serde_json::json;

use crate::app::feeds::{self, FeedError, FeedFilter, FeedPage, FeedUnseen};
use crate::data::app_feeds_viewed::{self, Feed};
use crate::data::app_users::User;
use crate::deployment::Deployment;

/// The path of the personal feed's route, which a device asks.
const PATH: &str = "/api/users/current/feed";

/// A page of the user's personal feed.
pub async fn get(
    deployment: &Deployment,
    user: &User,
    filter: &FeedFilter,
) -> Result<FeedPage, FeedError> {
    let kinds = feeds::personal_kinds();
    feeds::checked_filter(filter, &kinds)?;
    #[cfg(feature = "remote-backend")]
    if let Some(backend) = &deployment.remote_backend {
        let request = json!({ "user_id": user.id, "filter": filter });
        return Ok(backend.call("personal_feed/get", &request).await?);
    }
    let grouped_kinds = feeds::grouped_names(&kinds);
    let (here, from_server) = feeds::split(kinds, filter, deployment.role);
    let limit = feeds::limit_with_one_more(filter);
    let mut tx = deployment.begin().await?;
    let mut rows = Vec::new();
    for kind in here {
        let listed = kind
            .list_of_user_before(&mut tx, user.id, filter.before, limit)
            .await
            .map_err(FeedError::Kind)?;
        rows.extend(listed.into_iter().map(|row| (kind.kind(), row)));
    }
    let rows = feeds::items_with_users_and_communities(&mut tx, rows).await?;
    let viewed =
        app_feeds_viewed::get_by_user_and_feed(&mut tx, user.id, Feed::Personal, None).await?;
    tx.commit().await?;
    feeds::page(
        deployment,
        rows,
        PATH,
        from_server,
        filter,
        &grouped_kinds,
        viewed.map(|viewed| viewed.viewed_until),
    )
    .await
}

/// How many of the newest items of the user's personal feed they have
/// not seen.
pub async fn unseen_count(deployment: &Deployment, user: &User) -> Result<FeedUnseen, FeedError> {
    let page = get(deployment, user, &feeds::unseen_filter()).await?;
    Ok(feeds::unseen(&page))
}

#[cfg(test)]
mod tests {
    use chrono::Duration;
    use uuid::Uuid;

    use super::*;
    use crate::app::communities::{self, CommunityNew};
    use crate::app::feeds::FeedItem;
    use crate::app::feeds::test_support::{ServerWithFeedRoutes, note_at};
    use crate::app::{feeds_viewed, memberships};
    use crate::database::with_each_database;
    use crate::deployment::{Role, now};
    use crate::services::web_server::{InProcess, WebServer};
    use crate::sync;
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

    fn bodies(rows: &[FeedItem]) -> Vec<String> {
        rows.iter()
            .filter_map(|row| row.about.as_ref().and_then(|about| about.label.clone()))
            .collect()
    }

    async fn every_page(deployment: &Deployment, user: &User, limit: u32) -> Vec<FeedItem> {
        let mut filter = FeedFilter {
            limit,
            ..FeedFilter::default()
        };
        let mut rows = Vec::new();
        loop {
            let page = get(deployment, user, &filter).await.expect("a page");
            rows.extend(page.rows);
            match page.next {
                Some(next) => filter.before = Some(next),
                None => return rows,
            }
        }
    }

    #[tokio::test]
    async fn personal_feed_get_lists_what_others_did_newest_first_with_the_marker() {
        with_each_database(|database| async move {
            let server = Deployment::new(database, Role::Server);
            let (alice, _) = user_with_token(&server, "alice@example.com").await;
            let (bob, _) = user_with_token(&server, "bob@example.com").await;
            let (carol, _) = user_with_token(&server, "carol@example.com").await;
            let community_id = community_of(&server, &alice, &bob).await;
            let elsewhere =
                communities::create(&server, &carol, &CommunityNew::public_open("Away"))
                    .await
                    .expect("a community alice is not in");
            let start = now() - Duration::hours(1);
            note_at(&server, &bob, community_id, "first", start).await;
            note_at(&server, &alice, community_id, "her own", start).await;
            note_at(&server, &carol, elsewhere.id, "not hers to see", start).await;
            note_at(
                &server,
                &bob,
                community_id,
                "online: second",
                start + Duration::minutes(1),
            )
            .await;

            let page = get(&server, &alice, &FeedFilter::default())
                .await
                .expect("the feed");
            assert_eq!(bodies(&page.rows), vec!["online: second", "first"]);
            assert!(page.rows.iter().all(|row| row.community_id == community_id));
            assert!(
                page.rows
                    .iter()
                    .all(|row| row.community_name.as_deref() == Some("Garden")),
                "each names where it happened"
            );
            assert_eq!(page.viewed_until, None);
            for limit in [1, 2] {
                assert_eq!(every_page(&server, &alice, limit).await, page.rows);
            }

            let seen = page.rows[0].at;
            feeds_viewed::update(&server, &alice, Feed::Personal, None, seen)
                .await
                .expect("viewed");
            let page = get(&server, &alice, &FeedFilter::default())
                .await
                .expect("the feed");
            assert_eq!(page.viewed_until, Some(seen));
        })
        .await;
    }

    #[tokio::test]
    async fn personal_feed_get_on_a_device_reads_online_kinds_from_the_server_and_the_rest_offline()
    {
        with_each_database(|database| async move {
            let server = Deployment::new(database, Role::Server);
            let (alice, alice_token) = user_with_token(&server, "alice@example.com").await;
            let (bob, _) = user_with_token(&server, "bob@example.com").await;
            let community_id = community_of(&server, &alice, &bob).await;
            let start = now() - Duration::hours(1);
            for (minute, body) in ["a", "online: b", "c"].iter().enumerate() {
                let at = start + Duration::minutes(i64::try_from(minute).expect("small"));
                note_at(&server, &bob, community_id, body, at).await;
            }
            let device = device_of(&alice, &alice_token)
                .await
                .with_web_server(WebServer::new(ServerWithFeedRoutes(server.clone())));
            sync::run(&device, &InProcess { server: &server })
                .await
                .expect("a sync");

            let on_server = get(&server, &alice, &FeedFilter::default())
                .await
                .expect("the feed");
            let on_device = get(&device, &alice, &FeedFilter::default())
                .await
                .expect("the feed");
            assert_eq!(on_device, on_server);
            assert_eq!(every_page(&device, &alice, 1).await, on_server.rows);

            sync::set_offline(&device, true)
                .await
                .expect("working offline");
            let offline = get(&device, &alice, &FeedFilter::default())
                .await
                .expect("the rest");
            assert_eq!(bodies(&offline.rows), vec!["c", "a"]);
        })
        .await;
    }

    #[tokio::test]
    async fn personal_feed_unseen_count_is_the_items_after_the_marker() {
        with_each_database(|database| async move {
            let server = Deployment::new(database, Role::Server);
            let (alice, _) = user_with_token(&server, "alice@example.com").await;
            let (bob, _) = user_with_token(&server, "bob@example.com").await;
            let community_id = community_of(&server, &alice, &bob).await;
            let start = now() - Duration::hours(1);
            let first = note_at(&server, &bob, community_id, "first", start).await;
            note_at(
                &server,
                &bob,
                community_id,
                "second",
                start + Duration::minutes(1),
            )
            .await;
            let count = || async { unseen_count(&server, &alice).await.expect("a count").count };
            assert_eq!(count().await, 0, "never viewed");
            feeds_viewed::update(&server, &alice, Feed::Personal, None, first.inserted_at)
                .await
                .expect("viewed the first");
            assert_eq!(count().await, 1);
        })
        .await;
    }
}
