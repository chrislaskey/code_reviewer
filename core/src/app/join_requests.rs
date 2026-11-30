//! Join requests: a person asks to join a public community whose join
//! policy is `request`, and one of its admins approves or declines, see
//! `docs/design/communities-visibility-and-joining.md`. The person sees
//! that they asked, and may cancel.
//!
//! Only the server holds requests, as it does invites: approving one
//! makes a membership for someone else, which no device event can, so
//! the server makes it, see `memberships::may_join`. A device asks the
//! server's API, see `on_device`. Every request is kept, with who
//! answered it and when, or when its person cancelled it.

use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

use crate::app::memberships::{self, MembershipError};
use crate::app::users::{self, UserError};
use crate::data::app_communities::{self, JOIN_POLICY_REQUEST};
use crate::data::app_join_requests::{self, JoinRequest};
use crate::data::app_users::User;
use crate::data::app_users_communities::Membership;
use crate::data::trial_users;
use crate::database::Transaction;
use crate::deployment::{Deployment, Role, now};
use crate::limits::{self, LimitReached};
use crate::permissions;

/// A request as an admin sees it: with who asked.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JoinRequestWithUser {
    pub request: JoinRequest,
    pub user: User,
}

#[derive(Debug, Error)]
pub enum JoinRequestError {
    /// No request waiting by that id for this person.
    #[error("This request was not found, or it was answered")]
    NotFound,
    #[error("community {id} not found")]
    CommunityNotFound { id: Uuid },
    #[error("This community takes no requests to join")]
    NotByRequest,
    #[error("You are a member already")]
    AlreadyAMember,
    #[error("Only an admin of the community can do this")]
    PermissionMissing,
    #[error(transparent)]
    LimitReached(#[from] LimitReached),
    #[error(transparent)]
    Membership(#[from] MembershipError),
    #[error(transparent)]
    User(#[from] UserError),
    /// The device could not ask the server.
    #[error(transparent)]
    Server(#[from] crate::sync::SyncError),
    /// The remote backend failed, or answered what this error has no
    /// variant for.
    #[cfg(feature = "remote-backend")]
    #[error(transparent)]
    Backend(#[from] crate::services::backend::BackendError),
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
}

/// Asks to join the community, one the user sees whose join policy is
/// `request`. Asking again answers the request already waiting. A new
/// request counts against `core/limits.toml`, cancelled ones included.
pub async fn create(
    deployment: &Deployment,
    user: &User,
    community_id: Uuid,
) -> Result<JoinRequest, JoinRequestError> {
    #[cfg(feature = "remote-backend")]
    if let Some(backend) = &deployment.remote_backend {
        let request = serde_json::json!({ "actor_id": user.id, "community_id": community_id });
        return Ok(backend.call("join_requests/create", &request).await?);
    }
    let mut tx = deployment.begin().await?;
    let community = app_communities::get(&mut tx, user.id, community_id)
        .await?
        .ok_or(JoinRequestError::CommunityNotFound { id: community_id })?;
    // A trial user and anyone else are never in one community
    if trial_users::join_is_walled_off(&mut tx, user.id, community_id).await? {
        return Err(JoinRequestError::CommunityNotFound { id: community_id });
    }
    if memberships::get_live_in(&mut tx, user.id, community_id)
        .await?
        .is_some()
    {
        return Err(JoinRequestError::AlreadyAMember);
    }
    if community.join_policy != JOIN_POLICY_REQUEST {
        return Err(JoinRequestError::NotByRequest);
    }
    if let Some(waiting) =
        app_join_requests::get_waiting_of_user_and_community(&mut tx, user.id, community_id).await?
    {
        return Ok(waiting);
    }
    let now = now();
    let per_community = limits::action("join_requests_per_user_and_community");
    let to_community = app_join_requests::count_of_user_and_community_since(
        &mut tx,
        user.id,
        community_id,
        per_community.since(now),
    )
    .await?;
    per_community.check(to_community, Some(user.id))?;
    let per_user = limits::action("join_requests_per_user");
    let to_any =
        app_join_requests::count_of_user_since(&mut tx, user.id, per_user.since(now)).await?;
    per_user.check(to_any, Some(user.id))?;
    let request = JoinRequest {
        id: Uuid::now_v7(),
        community_id,
        user_id: user.id,
        approved_by_id: None,
        approved_at: None,
        declined_by_id: None,
        declined_at: None,
        cancelled_at: None,
        inserted_at: now,
        updated_at: now,
    };
    app_join_requests::create(&mut tx, &request).await?;
    tx.commit().await?;
    Ok(request)
}

/// The user's requests waiting, oldest first.
pub async fn list(
    deployment: &Deployment,
    user: &User,
) -> Result<Vec<JoinRequest>, JoinRequestError> {
    #[cfg(feature = "remote-backend")]
    if let Some(backend) = &deployment.remote_backend {
        let request = serde_json::json!({ "actor_id": user.id });
        return Ok(backend.call("join_requests/list", &request).await?);
    }
    let mut tx = deployment.begin().await?;
    let requests = app_join_requests::list_waiting_of_user(&mut tx, user.id).await?;
    tx.commit().await?;
    Ok(requests)
}

/// Cancels one of the user's requests waiting.
pub async fn cancel(
    deployment: &Deployment,
    user: &User,
    id: Uuid,
) -> Result<(), JoinRequestError> {
    #[cfg(feature = "remote-backend")]
    if let Some(backend) = &deployment.remote_backend {
        let request = serde_json::json!({ "actor_id": user.id, "id": id });
        return backend
            .call::<_, serde_json::Value>("join_requests/cancel", &request)
            .await
            .map(|_| ())
            .map_err(JoinRequestError::from);
    }
    let mut tx = deployment.begin().await?;
    let request = get_waiting(&mut tx, id).await?;
    if request.user_id != user.id {
        return Err(JoinRequestError::NotFound);
    }
    app_join_requests::update_cancelled(&mut tx, id, now()).await?;
    tx.commit().await?;
    Ok(())
}

/// The community's requests waiting, each with who asked, for one of its
/// admins, oldest first.
pub async fn list_of_community(
    deployment: &Deployment,
    user: &User,
    community_id: Uuid,
) -> Result<Vec<JoinRequestWithUser>, JoinRequestError> {
    #[cfg(feature = "remote-backend")]
    if let Some(backend) = &deployment.remote_backend {
        let request = serde_json::json!({ "actor_id": user.id, "community_id": community_id });
        return Ok(backend
            .call("join_requests/list_of_community", &request)
            .await?);
    }
    let mut tx = deployment.begin().await?;
    check_permission(
        &mut tx,
        user,
        community_id,
        "app:join_requests:list:community",
    )
    .await?;
    let requests = app_join_requests::list_waiting_of_community(&mut tx, community_id).await?;
    let mut listed = Vec::new();
    for request in requests {
        if let Some(asker) = users::get_in(&mut tx, request.user_id).await? {
            listed.push(JoinRequestWithUser {
                request,
                user: asker,
            });
        }
    }
    tx.commit().await?;
    Ok(listed)
}

/// Approves a request waiting, as an admin of its community: its person
/// joins. Their live membership.
pub async fn approve(
    deployment: &Deployment,
    user: &User,
    id: Uuid,
) -> Result<Membership, JoinRequestError> {
    #[cfg(feature = "remote-backend")]
    if let Some(backend) = &deployment.remote_backend {
        let request = serde_json::json!({ "actor_id": user.id, "id": id });
        return Ok(backend.call("join_requests/approve", &request).await?);
    }
    let mut tx = deployment.begin().await?;
    let request = get_waiting(&mut tx, id).await?;
    check_permission(
        &mut tx,
        user,
        request.community_id,
        "app:join_requests:update:community",
    )
    .await?;
    let asker = users::get_in(&mut tx, request.user_id)
        .await?
        .ok_or(JoinRequestError::NotFound)?;
    app_join_requests::update_approved_by(&mut tx, id, user.id, now()).await?;
    let membership =
        memberships::create_in(&mut tx, Role::Server, &asker, request.community_id).await?;
    app_join_requests::update_approved(&mut tx, id, now()).await?;
    tx.commit().await?;
    Ok(membership)
}

/// Declines a request waiting, as an admin of its community.
pub async fn decline(
    deployment: &Deployment,
    user: &User,
    id: Uuid,
) -> Result<(), JoinRequestError> {
    #[cfg(feature = "remote-backend")]
    if let Some(backend) = &deployment.remote_backend {
        let request = serde_json::json!({ "actor_id": user.id, "id": id });
        return backend
            .call::<_, serde_json::Value>("join_requests/decline", &request)
            .await
            .map(|_| ())
            .map_err(JoinRequestError::from);
    }
    let mut tx = deployment.begin().await?;
    let request = get_waiting(&mut tx, id).await?;
    check_permission(
        &mut tx,
        user,
        request.community_id,
        "app:join_requests:update:community",
    )
    .await?;
    app_join_requests::update_declined(&mut tx, id, user.id, now()).await?;
    tx.commit().await?;
    Ok(())
}

/// The request by its id, if it is waiting.
async fn get_waiting(tx: &mut Transaction, id: Uuid) -> Result<JoinRequest, JoinRequestError> {
    match app_join_requests::get(tx, id).await? {
        Some(request)
            if request.approved_at.is_none()
                && request.declined_at.is_none()
                && request.cancelled_at.is_none() =>
        {
            Ok(request)
        }
        _ => Err(JoinRequestError::NotFound),
    }
}

/// Refuses unless the user's role in the community holds the permission.
async fn check_permission(
    tx: &mut Transaction,
    user: &User,
    community_id: Uuid,
    permission: &str,
) -> Result<(), JoinRequestError> {
    let access = permissions::of_user_in(tx, user).await?;
    if !permissions::enabled(&access, community_id, permission) {
        return Err(JoinRequestError::PermissionMissing);
    }
    Ok(())
}

/// The requests asked of the server by the user signed in on this
/// device, which holds none.
#[cfg(feature = "sync-http")]
pub mod on_device {
    use reqwest::Method;
    use serde::de::DeserializeOwned;
    use serde_json::Value;
    use uuid::Uuid;

    use super::{JoinRequestError, JoinRequestWithUser};
    use crate::data::app_join_requests::JoinRequest;
    use crate::data::app_users_communities::Membership;
    use crate::deployment::Deployment;
    use crate::services::web_server::Http;

    async fn ask<Answer: DeserializeOwned>(
        deployment: &Deployment,
        server: &Http,
        method: Method,
        path: &str,
    ) -> Result<Answer, JoinRequestError> {
        let (_user, token) = crate::app::users::signed_in_with_token(deployment).await?;
        let answer = server.json(method, &token, path, None).await?;
        serde_json::from_value(answer)
            .map_err(|error| crate::sync::SyncError::Malformed(error.to_string()).into())
    }

    /// `join_requests::create`, on the server.
    pub async fn create(
        deployment: &Deployment,
        server: &Http,
        community_id: Uuid,
    ) -> Result<JoinRequest, JoinRequestError> {
        let path = format!("/api/communities/{community_id}/join-requests");
        ask(deployment, server, Method::POST, &path).await
    }

    /// `join_requests::list`, on the server.
    pub async fn list(
        deployment: &Deployment,
        server: &Http,
    ) -> Result<Vec<JoinRequest>, JoinRequestError> {
        ask(deployment, server, Method::GET, "/api/join-requests").await
    }

    /// `join_requests::cancel`, on the server.
    pub async fn cancel(
        deployment: &Deployment,
        server: &Http,
        id: Uuid,
    ) -> Result<(), JoinRequestError> {
        let path = format!("/api/join-requests/{id}");
        let _: Value = ask(deployment, server, Method::DELETE, &path).await?;
        Ok(())
    }

    /// `join_requests::list_of_community`, on the server.
    pub async fn list_of_community(
        deployment: &Deployment,
        server: &Http,
        community_id: Uuid,
    ) -> Result<Vec<JoinRequestWithUser>, JoinRequestError> {
        let path = format!("/api/communities/{community_id}/join-requests");
        ask(deployment, server, Method::GET, &path).await
    }

    /// `join_requests::approve`, on the server.
    pub async fn approve(
        deployment: &Deployment,
        server: &Http,
        id: Uuid,
    ) -> Result<Membership, JoinRequestError> {
        let path = format!("/api/join-requests/{id}/approve");
        ask(deployment, server, Method::POST, &path).await
    }

    /// `join_requests::decline`, on the server.
    pub async fn decline(
        deployment: &Deployment,
        server: &Http,
        id: Uuid,
    ) -> Result<(), JoinRequestError> {
        let path = format!("/api/join-requests/{id}/decline");
        let _: Value = ask(deployment, server, Method::POST, &path).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::communities::{self, CommunityNew};
    use crate::data::app_communities::Community;
    use crate::database::with_each_database;

    fn server(database: crate::database::Database) -> Deployment {
        Deployment::new(database, Role::Server)
    }

    async fn user(deployment: &Deployment, email: &str) -> User {
        users::create(deployment, email, email.split('@').next().unwrap_or(email))
            .await
            .expect("a user")
    }

    async fn asking(deployment: &Deployment, admin: &User) -> Community {
        let new = CommunityNew {
            join_policy: crate::data::app_communities::JOIN_POLICY_REQUEST.to_string(),
            ..CommunityNew::public_open("Asking")
        };
        communities::create(deployment, admin, &new)
            .await
            .expect("a community")
    }

    #[tokio::test]
    async fn join_requests_approve_makes_its_person_a_member_once() {
        with_each_database(|database| async move {
            let deployment = server(database);
            let alice = user(&deployment, "alice@example.com").await;
            let bob = user(&deployment, "bob@example.com").await;
            let community = asking(&deployment, &alice).await;

            let asked = create(&deployment, &bob, community.id)
                .await
                .expect("asked");
            let again = create(&deployment, &bob, community.id)
                .await
                .expect("asked again");
            assert_eq!(again.id, asked.id, "one waiting at most");
            assert_eq!(
                list(&deployment, &bob).await.expect("listed"),
                std::slice::from_ref(&asked)
            );
            let waiting = list_of_community(&deployment, &alice, community.id)
                .await
                .expect("listed");
            assert_eq!(waiting.len(), 1);
            assert_eq!(waiting[0].user.id, bob.id);

            let membership = approve(&deployment, &alice, asked.id)
                .await
                .expect("approved");
            assert_eq!(membership.user_id, bob.id);
            assert_eq!(membership.community_id, community.id);
            assert!(list(&deployment, &bob).await.expect("listed").is_empty());
            let mut tx = deployment.begin().await.expect("transaction");
            let kept = app_join_requests::get(&mut tx, asked.id)
                .await
                .expect("read")
                .expect("kept");
            tx.commit().await.expect("commit");
            assert_eq!(kept.approved_by_id, Some(alice.id));
            assert!(kept.approved_at.is_some());

            let error = create(&deployment, &bob, community.id)
                .await
                .expect_err("a member");
            assert!(matches!(error, JoinRequestError::AlreadyAMember));
            let error = approve(&deployment, &alice, asked.id)
                .await
                .expect_err("answered");
            assert!(matches!(error, JoinRequestError::NotFound));
            memberships::delete(&deployment, &bob, community.id)
                .await
                .expect("left");
            let error = memberships::create(&deployment, &bob, community.id)
                .await
                .expect_err("asks again");
            assert!(matches!(error, MembershipError::JoinNotOpen));
        })
        .await;
    }

    #[tokio::test]
    async fn join_requests_are_answered_by_admins_and_cancelled_by_their_person() {
        with_each_database(|database| async move {
            let deployment = server(database);
            let alice = user(&deployment, "alice@example.com").await;
            let bob = user(&deployment, "bob@example.com").await;
            let carol = user(&deployment, "carol@example.com").await;
            let community = asking(&deployment, &alice).await;
            let bobs = create(&deployment, &bob, community.id)
                .await
                .expect("asked");
            approve(&deployment, &alice, bobs.id)
                .await
                .expect("approved");
            let carols = create(&deployment, &carol, community.id)
                .await
                .expect("asked");

            let error = list_of_community(&deployment, &bob, community.id)
                .await
                .expect_err("a member");
            assert!(matches!(error, JoinRequestError::PermissionMissing));
            let error = approve(&deployment, &bob, carols.id)
                .await
                .expect_err("a member");
            assert!(matches!(error, JoinRequestError::PermissionMissing));
            let error = cancel(&deployment, &bob, carols.id)
                .await
                .expect_err("not his");
            assert!(matches!(error, JoinRequestError::NotFound));

            decline(&deployment, &alice, carols.id)
                .await
                .expect("declined");
            assert!(list(&deployment, &carol).await.expect("listed").is_empty());
            let again = create(&deployment, &carol, community.id)
                .await
                .expect("asked again");
            cancel(&deployment, &carol, again.id)
                .await
                .expect("cancelled");
            assert!(
                list_of_community(&deployment, &alice, community.id)
                    .await
                    .expect("listed")
                    .is_empty()
            );
        })
        .await;
    }

    #[tokio::test]
    async fn join_requests_create_needs_a_community_taking_requests() {
        with_each_database(|database| async move {
            let deployment = server(database);
            let alice = user(&deployment, "alice@example.com").await;
            let bob = user(&deployment, "bob@example.com").await;
            let open = communities::create(&deployment, &alice, &CommunityNew::public_open("Open"))
                .await
                .expect("a community");
            let hidden =
                communities::create(&deployment, &alice, &CommunityNew::private_invite("Hidden"))
                    .await
                    .expect("a community");

            let error = create(&deployment, &bob, open.id).await.expect_err("open");
            assert!(matches!(error, JoinRequestError::NotByRequest));
            let error = create(&deployment, &bob, hidden.id)
                .await
                .expect_err("private");
            assert!(matches!(error, JoinRequestError::CommunityNotFound { .. }));
        })
        .await;
    }

    #[tokio::test]
    async fn join_requests_create_refuses_past_the_limits_of_the_community_and_the_user() {
        with_each_database(|database| async move {
            let deployment = server(database);
            let alice = user(&deployment, "alice@example.com").await;
            let bob = user(&deployment, "bob@example.com").await;
            let community = asking(&deployment, &alice).await;

            let per_community = limits::action("join_requests_per_user_and_community").max;
            let per_user = limits::action("join_requests_per_user").max;
            for _ in 0..per_community {
                let asked = create(&deployment, &bob, community.id)
                    .await
                    .expect("within the community's limit");
                cancel(&deployment, &bob, asked.id)
                    .await
                    .expect("cancelled");
            }
            let error = create(&deployment, &bob, community.id)
                .await
                .expect_err("past the community's limit");
            assert!(
                matches!(error, JoinRequestError::LimitReached(_)),
                "{error:?}"
            );

            for _ in per_community..per_user {
                let other = asking(&deployment, &alice).await;
                create(&deployment, &bob, other.id)
                    .await
                    .expect("within the user's limit");
            }
            let last = asking(&deployment, &alice).await;
            let error = create(&deployment, &bob, last.id)
                .await
                .expect_err("past the user's limit");
            assert!(
                matches!(error, JoinRequestError::LimitReached(_)),
                "{error:?}"
            );
        })
        .await;
    }
}
