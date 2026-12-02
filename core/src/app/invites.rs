//! Invites: an admin of a community invites an email, and the code
//! mailed to it lets the person join, whether they sign in or sign up to
//! accept, see `docs/design/communities-visibility-and-joining.md`. An
//! invite joins any community, a private one included; the join policy
//! is for those who join by asking, see `memberships::may_join`.
//!
//! Only the server holds invites: each carries a secret, the code, kept
//! as its hash, and is mailed, as a sign-in code is. So a device asks
//! the server's API for them, see `on_device`. What an invite grants,
//! the membership, is an event as every membership is. Every invite is
//! kept, with who sent it and when it was accepted or declined, so an
//! admin can see those sent. The person sees the invites to their
//! account's email, by the code or not.

use chrono::Duration;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

use crate::accounts::preferences;
use crate::app::memberships::{self, MembershipError};
use crate::app::users::{self, UserError};
use crate::data::accounts_users::{self, AccountUserError};
use crate::data::app_communities::{self, Community};
use crate::data::app_invites::{self, AcceptedInvite, Invite};
use crate::data::app_users::User;
use crate::data::app_users_communities::Membership;
use crate::database::Transaction;
use crate::deployment::{Deployment, Role, now};
use crate::helpers::{random, sha256};
use crate::limits::{self, LimitReached};
use crate::notifications::{self, Cause, NotificationError};
use crate::permissions;
use crate::services::mailer::{MailError, Mailer, mails};

/// How long the code mailed works.
pub const EXPIRES_AFTER: Duration = Duration::days(7);

/// The page an invite's link opens, before its code.
pub const PAGE_PATH: &str = "/invites/";

/// An invite to make: the email to send it to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InviteNew {
    pub email: String,
}

/// An invite as the pages show it: with its community and who sent it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InviteShown {
    pub invite: Invite,
    pub community: Community,
    pub created_by: User,
}

#[derive(Debug, Error)]
pub enum InviteError {
    /// No invite by that code or id for this person, or it expired.
    #[error("This invite was not found, or it expired")]
    NotFound,
    #[error("community {id} not found")]
    CommunityNotFound { id: Uuid },
    #[error("Only an admin of the community can do this")]
    PermissionMissing,
    #[error("That email is a member already")]
    AlreadyAMember,
    #[error(transparent)]
    LimitReached(#[from] LimitReached),
    #[error(transparent)]
    Account(#[from] AccountUserError),
    #[error(transparent)]
    Membership(#[from] MembershipError),
    #[error(transparent)]
    User(#[from] UserError),
    #[error(transparent)]
    Mail(#[from] MailError),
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

impl From<NotificationError> for InviteError {
    fn from(error: NotificationError) -> InviteError {
        match error {
            NotificationError::LimitReached(error) => error.into(),
            #[cfg(feature = "remote-backend")]
            NotificationError::Backend(error) => error.into(),
            NotificationError::Database(error) => error.into(),
        }
    }
}

/// Invites the email to the community, as one of its admins, and mails
/// it the link with the code, in the language its account chose, else
/// the request's. An earlier invite of the email to the community stops
/// working. Each invite counts against `core/limits.toml`, the inviter's and
/// the email's, and its mail against the notifications' limits, which
/// may hold it back, see `notifications`.
pub async fn create(
    deployment: &Deployment,
    mailer: &Mailer,
    server_url: &str,
    user: &User,
    community_id: Uuid,
    new: &InviteNew,
    requested_locale: &str,
) -> Result<Invite, InviteError> {
    #[cfg(feature = "remote-backend")]
    if let Some(backend) = &deployment.remote_backend {
        let request = serde_json::json!({
            "actor_id": user.id,
            "community_id": community_id,
            "email": new.email,
        });
        return Ok(backend.call("invites/create", &request).await?);
    }
    let email = accounts_users::checked_email(&new.email)?;
    let mut tx = deployment.begin().await?;
    let community = app_communities::get(&mut tx, user.id, community_id)
        .await?
        .ok_or(InviteError::CommunityNotFound { id: community_id })?;
    let access = permissions::of_user_in(&mut tx, user).await?;
    if !permissions::enabled(&access, community_id, "app:invites:create:community") {
        return Err(InviteError::PermissionMissing);
    }
    let account = accounts_users::get_by_email(&mut tx, &email).await?;
    if let Some(account) = &account
        && memberships::get_live_in(&mut tx, account.id, community_id)
            .await?
            .is_some()
    {
        return Err(InviteError::AlreadyAMember);
    }
    let now = now();
    let per_inviter = limits::action("invites_per_inviter");
    let sent =
        app_invites::count_created_by_since(&mut tx, user.id, per_inviter.since(now)).await?;
    per_inviter.check(sent, Some(user.id))?;
    let per_email = limits::action("invites_per_email");
    let received = app_invites::count_to_email_since(&mut tx, &email, per_email.since(now)).await?;
    per_email.check(received, Some(user.id))?;
    let code = random::hex(16);
    let invite = Invite {
        id: Uuid::now_v7(),
        community_id,
        email,
        code_hash: sha256::hex(code.as_bytes()),
        created_by_id: user.id,
        accepted_by_id: None,
        expires_at: now + EXPIRES_AFTER,
        accepted_at: None,
        declined_at: None,
        inserted_at: now,
        updated_at: now,
    };
    let invite = app_invites::create(&mut tx, AcceptedInvite::new(invite)?).await?;
    let locale = preferences::mail_locale_in(
        &mut tx,
        account.as_ref().map(|account| account.id),
        requested_locale,
    )
    .await?;
    // The email fills in the sign-in a signed-out visitor is sent to
    let email_query: String =
        url::form_urlencoded::byte_serialize(invite.email.as_bytes()).collect();
    let link = format!("{server_url}{PAGE_PATH}{code}?email={email_query}");
    let mail = mails::invite(locale, &invite.email, &user.name, &community.name, &link);
    let cause = Cause {
        actor_id: Some(user.id),
        subject_id: Some(community_id),
    };
    let mail = notifications::create_in(&mut tx, mail, cause).await?;
    tx.commit().await?;
    if let Some(mail) = mail {
        mailer.send(mail).await?;
    }
    Ok(invite)
}

/// The invites to the user's email not yet answered or expired, to
/// communities they are not in, oldest first.
pub async fn list(deployment: &Deployment, user: &User) -> Result<Vec<InviteShown>, InviteError> {
    #[cfg(feature = "remote-backend")]
    if let Some(backend) = &deployment.remote_backend {
        let request = serde_json::json!({ "actor_id": user.id });
        return Ok(backend.call("invites/list", &request).await?);
    }
    let mut tx = deployment.begin().await?;
    let Some(account) = accounts_users::get(&mut tx, user.id).await? else {
        return Ok(Vec::new());
    };
    let invites = app_invites::list_pending_for_email(&mut tx, &account.email, now()).await?;
    let mut shown = Vec::new();
    for invite in invites {
        if memberships::get_live_in(&mut tx, user.id, invite.community_id)
            .await?
            .is_some()
        {
            continue;
        }
        if let Some(row) = shown_in(&mut tx, invite).await? {
            shown.push(row);
        }
    }
    tx.commit().await?;
    Ok(shown)
}

/// The invite by the code its link carries, whoever follows it.
pub async fn get_by_code(
    deployment: &Deployment,
    user: &User,
    code: &str,
) -> Result<InviteShown, InviteError> {
    #[cfg(feature = "remote-backend")]
    if let Some(backend) = &deployment.remote_backend {
        let request = serde_json::json!({ "actor_id": user.id, "code": code });
        return Ok(backend.call("invites/get_by_code", &request).await?);
    }
    let _ = user;
    let mut tx = deployment.begin().await?;
    let invite = get_pending_by_code(&mut tx, code).await?;
    let shown = shown_in(&mut tx, invite)
        .await?
        .ok_or(InviteError::NotFound)?;
    tx.commit().await?;
    Ok(shown)
}

/// Accepts the invite the code is for, whoever follows its link: the
/// user joins its community. The live membership.
pub async fn accept_by_code(
    deployment: &Deployment,
    user: &User,
    code: &str,
) -> Result<Membership, InviteError> {
    #[cfg(feature = "remote-backend")]
    if let Some(backend) = &deployment.remote_backend {
        let request = serde_json::json!({ "actor_id": user.id, "code": code });
        return Ok(backend.call("invites/accept_by_code", &request).await?);
    }
    let mut tx = deployment.begin().await?;
    let invite = get_pending_by_code(&mut tx, code).await?;
    let membership = accept_in(&mut tx, user, invite).await?;
    tx.commit().await?;
    Ok(membership)
}

/// Accepts an invite to the user's email: they join its community. The
/// live membership.
pub async fn accept(
    deployment: &Deployment,
    user: &User,
    id: Uuid,
) -> Result<Membership, InviteError> {
    #[cfg(feature = "remote-backend")]
    if let Some(backend) = &deployment.remote_backend {
        let request = serde_json::json!({ "actor_id": user.id, "id": id });
        return Ok(backend.call("invites/accept", &request).await?);
    }
    let mut tx = deployment.begin().await?;
    let invite = get_own(&mut tx, user, id).await?;
    let membership = accept_in(&mut tx, user, invite).await?;
    tx.commit().await?;
    Ok(membership)
}

/// Declines an invite to the user's email.
pub async fn decline(deployment: &Deployment, user: &User, id: Uuid) -> Result<(), InviteError> {
    #[cfg(feature = "remote-backend")]
    if let Some(backend) = &deployment.remote_backend {
        let request = serde_json::json!({ "actor_id": user.id, "id": id });
        return backend
            .call::<_, serde_json::Value>("invites/decline", &request)
            .await
            .map(|_| ())
            .map_err(InviteError::from);
    }
    let mut tx = deployment.begin().await?;
    let invite = get_own(&mut tx, user, id).await?;
    app_invites::update_declined(&mut tx, invite.id, now()).await?;
    tx.commit().await?;
    Ok(())
}

/// Marks the invite as the user's, makes them a member, which
/// `memberships::may_join` lets through, and marks it accepted.
async fn accept_in(
    tx: &mut Transaction,
    user: &User,
    invite: Invite,
) -> Result<Membership, InviteError> {
    app_invites::update_accepted_by(&mut *tx, invite.id, user.id, now()).await?;
    let membership = memberships::create_in(tx, Role::Server, user, invite.community_id).await?;
    app_invites::update_accepted(&mut *tx, invite.id, now()).await?;
    Ok(membership)
}

/// The invite by its code, unless it was answered or expired.
async fn get_pending_by_code(tx: &mut Transaction, code: &str) -> Result<Invite, InviteError> {
    let code_hash = sha256::hex(code.trim().as_bytes());
    match app_invites::get_by_code_hash(tx, &code_hash).await? {
        Some(invite) if is_pending(&invite) => Ok(invite),
        _ => Err(InviteError::NotFound),
    }
}

/// Whether the invite still works: not answered, and not expired.
fn is_pending(invite: &Invite) -> bool {
    invite.accepted_at.is_none() && invite.declined_at.is_none() && invite.expires_at > now()
}

/// The invite by its id, if it is to the user's email and still works.
async fn get_own(tx: &mut Transaction, user: &User, id: Uuid) -> Result<Invite, InviteError> {
    let account = accounts_users::get(&mut *tx, user.id)
        .await?
        .ok_or(InviteError::NotFound)?;
    match app_invites::get(tx, id).await? {
        Some(invite) if invite.email == account.email && is_pending(&invite) => Ok(invite),
        _ => Err(InviteError::NotFound),
    }
}

/// The invite with its live community and who sent it; none once the
/// community is deleted.
async fn shown_in(
    tx: &mut Transaction,
    invite: Invite,
) -> Result<Option<InviteShown>, InviteError> {
    let community = match app_communities::replication::get(&mut *tx, invite.community_id).await? {
        Some(community) if community.deleted_at.is_none() => community,
        _ => return Ok(None),
    };
    let created_by = users::get_in(tx, invite.created_by_id)
        .await?
        .ok_or(InviteError::NotFound)?;
    Ok(Some(InviteShown {
        invite,
        community,
        created_by,
    }))
}

/// The invites asked of the server by the user signed in on this device,
/// which holds none.
#[cfg(feature = "sync-http")]
pub mod on_device {
    use reqwest::Method;
    use serde::de::DeserializeOwned;
    use serde_json::{Value, json};
    use uuid::Uuid;

    use super::{InviteError, InviteNew, InviteShown};
    use crate::data::app_invites::Invite;
    use crate::data::app_users_communities::Membership;
    use crate::deployment::Deployment;
    use crate::services::web_server::Http;

    async fn ask<Answer: DeserializeOwned>(
        deployment: &Deployment,
        server: &Http,
        method: Method,
        path: &str,
        body: Option<&Value>,
    ) -> Result<Answer, InviteError> {
        let (_user, token) = crate::app::users::signed_in_with_token(deployment).await?;
        let answer = server.json(method, &token, path, body).await?;
        serde_json::from_value(answer)
            .map_err(|error| crate::sync::SyncError::Malformed(error.to_string()).into())
    }

    /// `invites::create`, on the server.
    pub async fn create(
        deployment: &Deployment,
        server: &Http,
        community_id: Uuid,
        new: &InviteNew,
    ) -> Result<Invite, InviteError> {
        let path = format!("/api/communities/{community_id}/invites");
        let body = json!(new);
        ask(deployment, server, Method::POST, &path, Some(&body)).await
    }

    /// `invites::list`, on the server.
    pub async fn list(
        deployment: &Deployment,
        server: &Http,
    ) -> Result<Vec<InviteShown>, InviteError> {
        ask(deployment, server, Method::GET, "/api/invites", None).await
    }

    /// `invites::get_by_code`, on the server.
    pub async fn get_by_code(
        deployment: &Deployment,
        server: &Http,
        code: &str,
    ) -> Result<InviteShown, InviteError> {
        let path = format!("/api/invites/codes/{code}");
        ask(deployment, server, Method::GET, &path, None).await
    }

    /// `invites::accept_by_code`, on the server.
    pub async fn accept_by_code(
        deployment: &Deployment,
        server: &Http,
        code: &str,
    ) -> Result<Membership, InviteError> {
        let path = format!("/api/invites/codes/{code}/accept");
        ask(deployment, server, Method::POST, &path, None).await
    }

    /// `invites::accept`, on the server.
    pub async fn accept(
        deployment: &Deployment,
        server: &Http,
        id: Uuid,
    ) -> Result<Membership, InviteError> {
        let path = format!("/api/invites/{id}/accept");
        ask(deployment, server, Method::POST, &path, None).await
    }

    /// `invites::decline`, on the server.
    pub async fn decline(
        deployment: &Deployment,
        server: &Http,
        id: Uuid,
    ) -> Result<(), InviteError> {
        let path = format!("/api/invites/{id}");
        let _: Value = ask(deployment, server, Method::DELETE, &path, None).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::communities::{self, CommunityError, CommunityNew};
    use crate::database::with_each_database;
    use crate::helpers::locales;

    const SERVER_URL: &str = "https://app.example";

    fn server(database: crate::database::Database) -> Deployment {
        Deployment::new(database, Role::Server)
    }

    async fn user(deployment: &Deployment, email: &str) -> User {
        users::create(deployment, email, email.split('@').next().unwrap_or(email))
            .await
            .expect("a user")
    }

    async fn invite(
        deployment: &Deployment,
        mailer: &Mailer,
        admin: &User,
        community_id: Uuid,
        email: &str,
    ) -> Result<Invite, InviteError> {
        let new = InviteNew {
            email: email.to_string(),
        };
        create(
            deployment,
            mailer,
            SERVER_URL,
            admin,
            community_id,
            &new,
            locales::DEFAULT,
        )
        .await
    }

    /// The code in the link mailed to the email last.
    fn code_mailed_to(mailer: &Mailer, email: &str) -> String {
        let mail = mailer.last_sent_to(email).expect("mailed");
        let start = mail.text.find(PAGE_PATH).expect("a link") + PAGE_PATH.len();
        mail.text[start..]
            .chars()
            .take_while(char::is_ascii_hexdigit)
            .collect()
    }

    #[tokio::test]
    async fn invites_accept_by_code_joins_a_private_community_once() {
        with_each_database(|database| async move {
            let deployment = server(database);
            let mailer = Mailer::memory();
            let alice = user(&deployment, "alice@example.com").await;
            let bob = user(&deployment, "bob@example.com").await;
            let hidden =
                communities::create(&deployment, &alice, &CommunityNew::private_invite("Hidden"))
                    .await
                    .expect("a community");

            let sent = invite(&deployment, &mailer, &alice, hidden.id, " Bob@Example.com ")
                .await
                .expect("invited");
            assert_eq!(sent.email, "bob@example.com");
            let mail = mailer.last_sent_to("bob@example.com").expect("mailed");
            assert!(mail.subject.contains("Hidden"), "{}", mail.subject);
            assert!(mail.text.contains(&format!("{SERVER_URL}{PAGE_PATH}")));
            assert!(
                mail.text.contains("?email=bob%40example.com"),
                "{}",
                mail.text
            );
            let code = code_mailed_to(&mailer, "bob@example.com");

            let shown = get_by_code(&deployment, &bob, &code).await.expect("found");
            assert_eq!(shown.community.id, hidden.id);
            assert_eq!(shown.created_by.id, alice.id);
            let membership = accept_by_code(&deployment, &bob, &code)
                .await
                .expect("joined");
            assert_eq!(membership.community_id, hidden.id);
            assert!(communities::get(&deployment, &bob, hidden.id).await.is_ok());

            let error = accept_by_code(&deployment, &bob, &code)
                .await
                .expect_err("used");
            assert!(matches!(error, InviteError::NotFound));
            let error = memberships::create(
                &deployment,
                &user(&deployment, "carol@example.com").await,
                hidden.id,
            )
            .await
            .expect_err("no invite");
            assert!(matches!(error, MembershipError::JoinNotOpen));
        })
        .await;
    }

    #[tokio::test]
    async fn invites_list_shows_those_to_the_email_to_accept_or_decline() {
        with_each_database(|database| async move {
            let deployment = server(database);
            let mailer = Mailer::memory();
            let alice = user(&deployment, "alice@example.com").await;
            let first =
                communities::create(&deployment, &alice, &CommunityNew::private_invite("First"))
                    .await
                    .expect("a community");
            let second =
                communities::create(&deployment, &alice, &CommunityNew::private_invite("Second"))
                    .await
                    .expect("a community");
            invite(&deployment, &mailer, &alice, first.id, "carol@example.com")
                .await
                .expect("invited before signing up");
            invite(&deployment, &mailer, &alice, second.id, "carol@example.com")
                .await
                .expect("invited");
            let carol = user(&deployment, "carol@example.com").await;
            let dave = user(&deployment, "dave@example.com").await;

            let listed = list(&deployment, &carol).await.expect("listed");
            let names: Vec<&str> = listed
                .iter()
                .map(|row| row.community.name.as_str())
                .collect();
            assert_eq!(names, ["First", "Second"]);
            assert!(list(&deployment, &dave).await.expect("listed").is_empty());
            let error = accept(&deployment, &dave, listed[0].invite.id)
                .await
                .expect_err("not theirs");
            assert!(matches!(error, InviteError::NotFound));

            accept(&deployment, &carol, listed[0].invite.id)
                .await
                .expect("joined");
            decline(&deployment, &carol, listed[1].invite.id)
                .await
                .expect("declined");
            assert!(list(&deployment, &carol).await.expect("listed").is_empty());
            assert!(
                communities::get(&deployment, &carol, first.id)
                    .await
                    .is_ok()
            );

            let mut tx = deployment.begin().await.expect("transaction");
            let accepted = app_invites::get(&mut tx, listed[0].invite.id)
                .await
                .expect("read")
                .expect("kept");
            assert_eq!(accepted.accepted_by_id, Some(carol.id));
            assert!(accepted.accepted_at.is_some());
            assert_eq!(accepted.created_by_id, alice.id);
            let declined = app_invites::get(&mut tx, listed[1].invite.id)
                .await
                .expect("read")
                .expect("kept");
            assert!(declined.declined_at.is_some() && declined.accepted_at.is_none());
            tx.commit().await.expect("commit");

            memberships::delete(&deployment, &carol, first.id)
                .await
                .expect("left");
            let error = memberships::create(&deployment, &carol, first.id)
                .await
                .expect_err("an accepted invite is used");
            assert!(matches!(error, MembershipError::JoinNotOpen));
            let error = communities::get(&deployment, &carol, second.id)
                .await
                .expect_err("declined");
            assert!(matches!(error, CommunityError::NotFound { .. }));
        })
        .await;
    }

    #[tokio::test]
    async fn invites_create_is_an_admins_and_replaces_the_earlier_code() {
        with_each_database(|database| async move {
            let deployment = server(database);
            let mailer = Mailer::memory();
            let alice = user(&deployment, "alice@example.com").await;
            let bob = user(&deployment, "bob@example.com").await;
            let open = communities::create(&deployment, &alice, &CommunityNew::public_open("Open"))
                .await
                .expect("a community");
            memberships::create(&deployment, &bob, open.id)
                .await
                .expect("joined");

            let error = invite(&deployment, &mailer, &bob, open.id, "carol@example.com")
                .await
                .expect_err("a member");
            assert!(matches!(error, InviteError::PermissionMissing));
            let error = invite(&deployment, &mailer, &alice, open.id, "bob@example.com")
                .await
                .expect_err("in it");
            assert!(matches!(error, InviteError::AlreadyAMember));
            let error = invite(&deployment, &mailer, &alice, open.id, "carol")
                .await
                .expect_err("no @");
            assert!(matches!(
                error,
                InviteError::Account(AccountUserError::InvalidEmail)
            ));

            invite(&deployment, &mailer, &alice, open.id, "carol@example.com")
                .await
                .expect("invited");
            let first_code = code_mailed_to(&mailer, "carol@example.com");
            invite(&deployment, &mailer, &alice, open.id, "carol@example.com")
                .await
                .expect("invited again");
            let carol = user(&deployment, "carol@example.com").await;
            let error = get_by_code(&deployment, &carol, &first_code)
                .await
                .expect_err("replaced");
            assert!(matches!(error, InviteError::NotFound));
            assert_eq!(list(&deployment, &carol).await.expect("listed").len(), 1);
        })
        .await;
    }

    #[tokio::test]
    async fn invites_create_refuses_past_the_limits_of_the_email_and_the_inviter() {
        with_each_database(|database| async move {
            let deployment = server(database);
            let mailer = Mailer::memory();
            let alice = user(&deployment, "alice@example.com").await;
            let hidden =
                communities::create(&deployment, &alice, &CommunityNew::private_invite("Hidden"))
                    .await
                    .expect("a community");

            let per_email = limits::action("invites_per_email").max;
            let per_inviter = limits::action("invites_per_inviter").max;
            for _ in 0..per_email {
                invite(&deployment, &mailer, &alice, hidden.id, "bob@example.com")
                    .await
                    .expect("within the email's limit");
            }
            let error = invite(&deployment, &mailer, &alice, hidden.id, "Bob@Example.com")
                .await
                .expect_err("past the email's limit");
            assert!(matches!(error, InviteError::LimitReached(_)), "{error:?}");
            assert_eq!(mailer.sent().len() as i64, per_email);
            let mut tx = deployment.begin().await.expect("begin");
            let to_bob = crate::data::app_notifications::Filter::Recipient("bob@example.com");
            let logged = crate::data::app_notifications::list(&mut tx, to_bob, 100)
                .await
                .expect("the log");
            tx.commit().await.expect("commit");
            assert_eq!(logged.len() as i64, per_email, "each mail logged");
            assert_eq!(logged[0].kind, mails::INVITE);
            assert_eq!(logged[0].actor_id, Some(alice.id));
            assert_eq!(logged[0].subject_id, Some(hidden.id));

            for index in per_email..per_inviter {
                let email = format!("person{index}@example.com");
                invite(&deployment, &mailer, &alice, hidden.id, &email)
                    .await
                    .expect("within the inviter's limit");
            }
            let error = invite(&deployment, &mailer, &alice, hidden.id, "carol@example.com")
                .await
                .expect_err("past the inviter's limit");
            assert!(matches!(error, InviteError::LimitReached(_)), "{error:?}");
            assert!(mailer.last_sent_to("carol@example.com").is_none());
        })
        .await;
    }
}
