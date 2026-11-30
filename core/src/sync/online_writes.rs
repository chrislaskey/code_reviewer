//! A device's online writes: an event the server must decide, sent at
//! once rather than queued, see `docs/design/sync-modes.md`. Nothing is
//! written on the device first. The server applies the event through
//! the same `EventTable::apply_in` a pushed one goes through, and the
//! device writes the server's row from the answer, as a pull's row is
//! written. No transaction is held across the request. A retry of the
//! same event gets the server's first answer, see `events::record`.

use thiserror::Error;

use crate::app::users::{self, UserError};
use crate::data::app_events::{self, Conflicts, Event};
use crate::data::app_users::User;
use crate::deployment::{Deployment, Role};
use crate::sync::events::AnswerStatus;
use crate::sync::{self, PushRequest, SyncError, TableRow, tables};

#[derive(Debug, Error)]
pub enum OnlineWriteError {
    /// Working offline, or no server to send to.
    #[error("This needs a connection to the server")]
    NotConnected,
    /// The row has a change of the device's not yet pushed, which the
    /// server must have first.
    #[error("This waits for this device's changes to sync first")]
    WaitingToSync,
    #[error("The server refused this change: {0}")]
    Rejected(String),
    /// Someone changed a field first; the server kept their value.
    #[error("Someone else changed this first, and their change was kept")]
    Conflict(Conflicts),
    #[error(transparent)]
    User(#[from] UserError),
    #[error(transparent)]
    Sync(#[from] SyncError),
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
}

/// Whether a write that needs the server is applied here instead: on
/// the server itself, and on a local user's device, which has none.
pub async fn applies_here(deployment: &Deployment) -> Result<bool, OnlineWriteError> {
    if deployment.role == Role::Server {
        return Ok(true);
    }
    Ok(sync::status(deployment).await?.local)
}

/// Sends the user's event to the web server now, and answers the
/// server's row, written on the device when its table syncs, or none
/// when the event removed it. A conflict or a refusal is the error,
/// with the server's row written all the same.
pub async fn send(
    deployment: &Deployment,
    user: &User,
    event: Event,
) -> Result<Option<TableRow>, OnlineWriteError> {
    if sync::status(deployment).await?.offline {
        return Err(OnlineWriteError::NotConnected);
    }
    let web_server = deployment
        .web_server
        .as_ref()
        .ok_or(OnlineWriteError::NotConnected)?;
    let (_, token) = users::signed_in_with_token(deployment).await?;
    let mut tx = deployment.begin().await?;
    let pending = app_events::has_pending(&mut tx, &event.table, event.row_id).await?;
    tx.commit().await?;
    if pending {
        return Err(OnlineWriteError::WaitingToSync);
    }
    let id = event.id;
    let response = web_server
        .push(
            &token,
            PushRequest {
                events: vec![event],
            },
        )
        .await?;
    let answer = response
        .events
        .into_iter()
        .find(|answer| answer.id == id)
        .ok_or_else(|| SyncError::Malformed(format!("no answer to event {id}")))?;
    if let Some(server) = &answer.server
        && tables::get(&server.table).is_some()
    {
        let mut tx = deployment.begin().await?;
        sync::apply_row(&mut tx, user, server).await?;
        tx.commit().await?;
    }
    match (answer.status, answer.server) {
        (AnswerStatus::Applied, server) => Ok(server),
        (AnswerStatus::Conflict, _) => Err(OnlineWriteError::Conflict(answer.conflicts)),
        (AnswerStatus::Rejected, _) => Err(OnlineWriteError::Rejected(
            answer.reason.unwrap_or_else(|| "rejected".to_string()),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::communities::{self, CommunityError};
    use crate::app::{local_users, memberships, users::tests::device};
    use crate::database::with_each_database;
    use crate::services::web_server::{InProcess, WebServer};
    use crate::sync::tests::{device_of, user_with_token};

    /// Alice's device, reaching the server in this process.
    async fn online_device(server: &Deployment, alice: &User, token: &str) -> Deployment {
        device_of(alice, token)
            .await
            .with_web_server(WebServer::new(server.clone()))
    }

    async fn sync(device: &Deployment, server: &Deployment) {
        sync::run(device, &InProcess { server })
            .await
            .expect("a sync");
    }

    async fn pending(device: &Deployment) -> i64 {
        sync::status(device).await.expect("the status").pending
    }

    #[tokio::test]
    async fn online_writes_a_community_gone_private_leaves_the_devices_of_non_members() {
        with_each_database(|database| async move {
            let server = Deployment::new(database, Role::Server);
            let (alice, alice_token) = user_with_token(&server, "alice@example.com").await;
            let (bob, bob_token) = user_with_token(&server, "bob@example.com").await;
            let (carol, carol_token) = user_with_token(&server, "carol@example.com").await;
            let gardening = communities::create(
                &server,
                &alice,
                &communities::CommunityNew::public_open("Gardening"),
            )
            .await
            .expect("a community");
            memberships::create(&server, &carol, gardening.id)
                .await
                .expect("joined");
            let a = online_device(&server, &alice, &alice_token).await;
            let b = online_device(&server, &bob, &bob_token).await;
            let c = online_device(&server, &carol, &carol_token).await;
            for device in [&a, &b, &c] {
                sync(device, &server).await;
            }
            let names = |listed: Vec<communities::CommunityAndMembership>| -> Vec<String> {
                listed.into_iter().map(|row| row.community.name).collect()
            };
            assert!(
                names(communities::list_all(&b, &bob).await.expect("listed"))
                    .contains(&"Gardening".to_string())
            );

            let private = communities::CommunityUpdate {
                visibility: Some("private".to_string()),
                join_policy: Some("invite".to_string()),
                ..communities::CommunityUpdate::default()
            };
            let updated = communities::update(&a, &alice, gardening.id, &private)
                .await
                .expect("made private");
            assert_eq!(updated.visibility, "private");
            assert_eq!(
                updated.made_private_global_sync_version,
                updated.global_sync_version
            );
            sync(&b, &server).await;
            sync(&c, &server).await;
            assert!(
                !names(communities::list_all(&b, &bob).await.expect("listed"))
                    .contains(&"Gardening".to_string()),
                "gone from bob's device"
            );
            let mut tx = b.begin().await.expect("transaction");
            assert!(
                app_communities_get(&mut tx, gardening.id).await.is_none(),
                "not even its blanked row"
            );
            tx.commit().await.expect("commit");
            assert!(
                names(communities::list_all(&c, &carol).await.expect("listed"))
                    .contains(&"Gardening".to_string())
            );

            let public = communities::CommunityUpdate {
                visibility: Some("public".to_string()),
                join_policy: Some("open".to_string()),
                ..communities::CommunityUpdate::default()
            };
            communities::update(&a, &alice, gardening.id, &public)
                .await
                .expect("made public");
            sync(&b, &server).await;
            assert!(
                names(communities::list_all(&b, &bob).await.expect("listed"))
                    .contains(&"Gardening".to_string()),
                "back on bob's device"
            );
        })
        .await;
    }

    async fn app_communities_get(
        tx: &mut crate::database::Transaction,
        id: uuid::Uuid,
    ) -> Option<crate::data::app_communities::Community> {
        crate::data::app_communities::replication::get(tx, id)
            .await
            .expect("read")
    }

    #[tokio::test]
    async fn online_writes_rename_and_delete_a_community_at_once() {
        with_each_database(|database| async move {
            let server = Deployment::new(database, Role::Server);
            let (alice, alice_token) = user_with_token(&server, "alice@example.com").await;
            let (bob, _) = user_with_token(&server, "bob@example.com").await;
            let gardening = communities::create(
                &server,
                &alice,
                &communities::CommunityNew::public_open("Gardening"),
            )
            .await
            .expect("a community");
            memberships::create(&server, &bob, gardening.id)
                .await
                .expect("joined");
            let a = online_device(&server, &alice, &alice_token).await;
            sync(&a, &server).await;

            let renamed = communities::update(
                &a,
                &alice,
                gardening.id,
                &communities::CommunityUpdate::renamed("Weeding"),
            )
            .await
            .expect("renamed");
            assert_eq!(renamed.version, 2, "the server's row");
            assert_eq!(pending(&a).await, 0, "nothing queued");
            let on_device = communities::get(&a, &alice, gardening.id)
                .await
                .expect("found");
            assert_eq!(on_device.community, renamed);
            let on_server = communities::get(&server, &bob, gardening.id)
                .await
                .expect("found");
            assert_eq!(on_server.community.name, "Weeding");

            communities::delete(&a, &alice, gardening.id)
                .await
                .expect("deleted");
            assert_eq!(pending(&a).await, 0, "nothing queued");
            let error = communities::get(&server, &bob, gardening.id)
                .await
                .expect_err("gone on the server");
            assert!(matches!(error, CommunityError::NotFound { .. }));
            let error = communities::get(&a, &alice, gardening.id)
                .await
                .expect_err("gone on the device");
            assert!(matches!(error, CommunityError::NotFound { .. }));
            sync(&a, &server).await;
            assert!(
                memberships::list_mine(&a, &alice)
                    .await
                    .expect("memberships")
                    .is_empty(),
                "the memberships went with it, from the pull"
            );
        })
        .await;
    }

    #[tokio::test]
    async fn online_writes_need_a_connection() {
        with_each_database(|database| async move {
            let server = Deployment::new(database, Role::Server);
            let (alice, alice_token) = user_with_token(&server, "alice@example.com").await;
            let gardening = communities::create(
                &server,
                &alice,
                &communities::CommunityNew::public_open("Gardening"),
            )
            .await
            .expect("a community");
            let a = online_device(&server, &alice, &alice_token).await;
            sync(&a, &server).await;

            sync::set_offline(&a, true).await.expect("working offline");
            let error = communities::update(
                &a,
                &alice,
                gardening.id,
                &communities::CommunityUpdate::renamed("Weeding"),
            )
            .await
            .expect_err("offline");
            assert!(matches!(
                error,
                CommunityError::OnlineWrite(OnlineWriteError::NotConnected)
            ));

            let no_server = device_of(&alice, &alice_token).await;
            sync(&no_server, &server).await;
            let error = communities::delete(&no_server, &alice, gardening.id)
                .await
                .expect_err("no server to send to");
            assert!(matches!(
                error,
                CommunityError::OnlineWrite(OnlineWriteError::NotConnected)
            ));

            for deployment in [&a, &no_server, &server] {
                let community = communities::get(deployment, &alice, gardening.id)
                    .await
                    .expect("still there");
                assert_eq!(community.community.name, "Gardening");
            }
            assert_eq!(pending(&a).await, 0, "nothing queued");
        })
        .await;
    }

    #[tokio::test]
    async fn online_writes_wait_for_a_rows_pending_create() {
        with_each_database(|database| async move {
            let server = Deployment::new(database, Role::Server);
            let (alice, alice_token) = user_with_token(&server, "alice@example.com").await;
            let a = online_device(&server, &alice, &alice_token).await;
            let weeding = communities::create(
                &a,
                &alice,
                &communities::CommunityNew::public_open("Weeding"),
            )
            .await
            .expect("made offline");

            let error = communities::update(
                &a,
                &alice,
                weeding.id,
                &communities::CommunityUpdate::renamed("Roses"),
            )
            .await
            .expect_err("the server has no such community yet");
            assert!(matches!(
                error,
                CommunityError::OnlineWrite(OnlineWriteError::WaitingToSync)
            ));

            sync(&a, &server).await;
            let renamed = communities::update(
                &a,
                &alice,
                weeding.id,
                &communities::CommunityUpdate::renamed("Roses"),
            )
            .await
            .expect("renamed once synced");
            assert_eq!(renamed.name, "Roses");
        })
        .await;
    }

    #[tokio::test]
    async fn online_writes_answer_a_conflict_with_the_servers_row() {
        with_each_database(|database| async move {
            let server = Deployment::new(database, Role::Server);
            let (alice, alice_token) = user_with_token(&server, "alice@example.com").await;
            let (bob, _) = user_with_token(&server, "bob@example.com").await;
            let gardening = communities::create(
                &server,
                &alice,
                &communities::CommunityNew::public_open("Gardening"),
            )
            .await
            .expect("a community");
            let bobs = memberships::create(&server, &bob, gardening.id)
                .await
                .expect("joined");
            // Bob renames below, which takes an admin
            memberships::update(
                &server,
                &alice,
                bobs.id,
                crate::data::app_users_communities::ROLE_ADMIN,
            )
            .await
            .expect("made an admin");
            let a = online_device(&server, &alice, &alice_token).await;
            sync(&a, &server).await;
            communities::update(
                &server,
                &bob,
                gardening.id,
                &communities::CommunityUpdate::renamed("Bob's garden"),
            )
            .await
            .expect("renamed by bob first");

            let error = communities::update(
                &a,
                &alice,
                gardening.id,
                &communities::CommunityUpdate::renamed("Weeding"),
            )
            .await
            .expect_err("bob's name was there first");
            assert!(matches!(
                error,
                CommunityError::OnlineWrite(OnlineWriteError::Conflict(_))
            ));
            let on_device = communities::get(&a, &alice, gardening.id)
                .await
                .expect("found");
            assert_eq!(on_device.community.name, "Bob's garden", "the server's row");
            assert_eq!(pending(&a).await, 0, "no conflict kept for later");
        })
        .await;
    }

    #[tokio::test]
    async fn online_writes_apply_on_a_local_users_device() {
        let device = device().await;
        let local = local_users::create(
            &device,
            uuid::Uuid::now_v7(),
            &local_users::new_name(),
            "Alice's Laptop",
        )
        .await
        .expect("a local user");
        let weeding = communities::create(
            &device,
            &local,
            &communities::CommunityNew::public_open("Weeding"),
        )
        .await
        .expect("a community");

        let renamed = communities::update(
            &device,
            &local,
            weeding.id,
            &communities::CommunityUpdate::renamed("Roses"),
        )
        .await
        .expect("renamed with no server");
        assert_eq!(renamed.name, "Roses");
        communities::delete(&device, &local, weeding.id)
            .await
            .expect("deleted with no server");
    }
}
