//! The email digest: what a person missed in their personal feed, at most
//! once a day, see `docs/design/notifications.md`. A recurring job,
//! `jobs::NotificationsDigest`, sends each one due. A person is due when
//! all of these hold:
//!
//! - the log has a push for them since `DIGEST_EVERY` ago, so something
//!   happened that was for them;
//! - they have an account with a confirmed email, are not suspended, and
//!   did not turn the digest off, `notifications_email`;
//! - they had no digest in `DIGEST_EVERY`;
//! - their personal feed has items after what they saw and after their
//!   last digest, the oldest at least `MIN_AGE` old. With neither, after
//!   `DIGEST_EVERY` ago.
//!
//! The digest is logged, `mails::FEED_DIGEST`, with the person's email as
//! its recipient and their id as its subject, and checked against the
//! limits as every email is. Its link to stop it, and the one-click
//! unsubscribe headers, carry a token of their own, see
//! `accounts::unsubscribes`.

use chrono::{DateTime, Duration, Utc};
use serde::Serialize;
use thiserror::Error;
use uuid::Uuid;

use crate::accounts::{preferences, unsubscribes};
use crate::app::feeds::{FeedError, FeedFilter, FeedItem};
use crate::app::{notifications_kinds, personal_feed};
use crate::data::accounts_preferences::{self, NOTIFICATIONS_EMAIL, NOTIFICATIONS_EMAIL_OFF};
use crate::data::app_feeds_viewed::{self, Feed};
use crate::data::app_notifications;
use crate::data::app_users::User;
use crate::data::{accounts_suspensions, accounts_users, app_users};
use crate::deployment::{Deployment, Mailing};
use crate::notifications::{self, CHANNEL_PUSH, Cause, NotificationError};
use crate::services::mailer::{Mail, mails};

/// The least time between two digests to one person.
pub const DIGEST_EVERY: Duration = Duration::hours(24);

/// How old the oldest item a digest lists must be: time to see it first.
pub const MIN_AGE: Duration = Duration::hours(1);

/// The most items a digest lists; past them it says there is more.
pub const ITEMS_MAX: usize = 10;

/// The path of the personal feed's page, which a digest links to.
const FEED_PATH: &str = "/users/current/feed";
/// The page that turns the digest off, see `accounts::unsubscribes`.
const UNSUBSCRIBE_PAGE_PATH: &str = "/accounts/unsubscribes/new";
/// The route a mail client posts to, to turn it off at once.
const UNSUBSCRIBE_ROUTE_PATH: &str = "/api/accounts/unsubscribes";

#[derive(Debug, Error)]
pub enum DigestError {
    #[error(transparent)]
    Feed(#[from] FeedError),
    #[error(transparent)]
    Notification(#[from] NotificationError),
    #[error(transparent)]
    AccountUser(#[from] crate::data::accounts_users::AccountUserError),
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
}

/// What a run did.
#[derive(Debug, Default, Serialize)]
pub struct DigestReport {
    /// The people something happened for, whom it asked about.
    pub considered: usize,
    pub sent: usize,
    /// Those whose digest a limit held back, or the mailer refused.
    pub not_sent: usize,
}

/// Sends each digest due as of `now`. Nothing on a server with no mailer.
pub async fn send_due(
    deployment: &Deployment,
    now: DateTime<Utc>,
) -> Result<DigestReport, DigestError> {
    let mut report = DigestReport::default();
    let Some(mailing) = &deployment.mailing else {
        return Ok(report);
    };
    let mut tx = deployment.begin().await?;
    let recipients = app_notifications::list_recipients_of_channel_since(
        &mut tx,
        CHANNEL_PUSH,
        now - DIGEST_EVERY,
    )
    .await?;
    tx.commit().await?;
    for user_id in recipients.iter().filter_map(|id| Uuid::parse_str(id).ok()) {
        report.considered += 1;
        let Some(mail) = due(deployment, mailing, user_id, now).await? else {
            continue;
        };
        match notifications::create(deployment, mail, Cause::subject(user_id)).await {
            Ok(Some(mail)) => match mailing.mailer.send(mail).await {
                Ok(()) => report.sent += 1,
                Err(_) => report.not_sent += 1,
            },
            Ok(None) | Err(NotificationError::LimitReached(_)) => report.not_sent += 1,
            Err(error) => return Err(error.into()),
        }
    }
    Ok(report)
}

/// The person's digest, when one is due.
async fn due(
    deployment: &Deployment,
    mailing: &Mailing,
    user_id: Uuid,
    now: DateTime<Utc>,
) -> Result<Option<Mail>, DigestError> {
    let mut tx = deployment.begin().await?;
    let Some(user) = app_users::get(&mut tx, user_id).await? else {
        return Ok(None);
    };
    let Some(account) = accounts_users::get(&mut tx, user_id).await? else {
        return Ok(None);
    };
    let reachable = account.confirmed_at.is_some()
        && account.trial_expires_at.is_none()
        && accounts_suspensions::get_live_of_user(&mut tx, user_id)
            .await?
            .is_none();
    let chosen = accounts_preferences::get_by_user_and_key(&mut tx, user_id, NOTIFICATIONS_EMAIL)
        .await?
        .and_then(|row| row.value.as_str().map(str::to_string));
    if !reachable || chosen.as_deref() == Some(NOTIFICATIONS_EMAIL_OFF) {
        return Ok(None);
    }
    let last_digest = app_notifications::get_latest_to_recipient_of_kind(
        &mut tx,
        &account.email,
        mails::FEED_DIGEST,
    )
    .await?
    .map(|digest| digest.inserted_at);
    if last_digest.is_some_and(|at| now - at < DIGEST_EVERY) {
        return Ok(None);
    }
    let viewed_until =
        app_feeds_viewed::get_by_user_and_feed(&mut tx, user_id, Feed::Personal, None)
            .await?
            .map(|viewed| viewed.viewed_until);
    let locale = preferences::mail_locale_in(&mut tx, Some(user_id), "en").await?;
    tx.commit().await?;

    let since = viewed_until.max(last_digest).unwrap_or(now - DIGEST_EVERY);
    let missed = missed_since(deployment, &user, since).await?;
    let oldest = missed.iter().map(|item| item.at).min();
    if oldest.is_none_or(|oldest| now - oldest < MIN_AGE) {
        return Ok(None);
    }
    let lines: Vec<String> = missed
        .iter()
        .take(ITEMS_MAX)
        .map(|item| notifications_kinds::digest_line(locale, item))
        .collect();
    let mut tx = deployment.begin().await?;
    let token = unsubscribes::token_create_in(&mut tx, user_id).await?;
    tx.commit().await?;
    let server_url = &mailing.server_url;
    let digest = mails::FeedDigest {
        lines: &lines,
        more: missed.len() > ITEMS_MAX,
        link: &format!("{server_url}{FEED_PATH}"),
        unsubscribe_link: &format!("{server_url}{UNSUBSCRIBE_PAGE_PATH}?token={token}"),
        unsubscribe_post_url: &format!("{server_url}{UNSUBSCRIBE_ROUTE_PATH}?token={token}"),
    };
    Ok(Some(mails::feed_digest(locale, &account.email, &digest)))
}

/// The newest items of the person's personal feed after the time, one
/// more than `ITEMS_MAX` at most, as the feed groups them.
async fn missed_since(
    deployment: &Deployment,
    user: &User,
    since: DateTime<Utc>,
) -> Result<Vec<FeedItem>, DigestError> {
    let filter = FeedFilter {
        limit: (ITEMS_MAX + 1) as u32,
        ..FeedFilter::default()
    };
    let page = personal_feed::get(deployment, user, &filter).await?;
    Ok(page
        .rows
        .into_iter()
        .filter(|item| item.at > since)
        .collect())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::app::{communities, feeds_viewed, memberships};
    use crate::database::with_each_database;
    use crate::deployment::{Role, now};
    use crate::notifications::changes_logger;
    use crate::services::mailer::Mailer;
    use crate::sync::test_notes;
    use crate::sync::tests::user_with_token;

    /// A server that mails to memory, with alice, bob and carol in one
    /// community, and the logger started.
    async fn server_with_members(
        database: crate::database::Database,
    ) -> (Deployment, Mailer, [User; 3], Uuid) {
        let mailer = Mailer::memory();
        let server = Deployment::new(database, Role::Server).with_mailing(Mailing {
            mailer: mailer.clone(),
            server_url: "https://example.test".to_string(),
        });
        let (alice, _) = user_with_token(&server, "alice@example.com").await;
        let (bob, _) = user_with_token(&server, "bob@example.com").await;
        let (carol, _) = user_with_token(&server, "carol@example.com").await;
        let community = communities::create(
            &server,
            &alice,
            &communities::CommunityNew::public_open("Gardening"),
        )
        .await
        .expect("a community");
        for member in [&bob, &carol] {
            memberships::create(&server, member, community.id)
                .await
                .expect("joined");
        }
        changes_logger::log_changes(&server, &crate::updates::Updates::default(), now())
            .await
            .expect("the logger started");
        (server, mailer, [alice, bob, carol], community.id)
    }

    #[tokio::test]
    async fn digests_email_what_a_person_missed_once_a_day_unless_they_chose_never() {
        with_each_database(|database| async move {
            let (server, mailer, [alice, bob, carol], community_id) =
                server_with_members(database).await;
            preferences::update(&server, &carol, NOTIFICATIONS_EMAIL, json!("off"))
                .await
                .expect("never");
            test_notes::create(&server, &bob, "Roses are up", Some(community_id))
                .await
                .expect("a note");
            changes_logger::log_changes(&server, &crate::updates::Updates::default(), now())
                .await
                .expect("logged");

            let report = send_due(&server, now()).await.expect("ran");
            assert_eq!(report.sent, 0, "too soon: time to see it first");

            let later = now() + MIN_AGE + Duration::minutes(1);
            let report = send_due(&server, later).await.expect("ran");
            assert_eq!(
                report.sent, 1,
                "alice alone: bob made it, carol chose never"
            );
            let mail = mailer.last_sent_to("alice@example.com").expect("a digest");
            assert_eq!(mail.kind, mails::FEED_DIGEST);
            assert!(mail.text.contains("Roses are up"), "{}", mail.text);
            assert!(
                mail.text
                    .contains("https://example.test/users/current/feed")
            );
            assert!(
                mail.text
                    .contains("https://example.test/accounts/unsubscribes/new?token=")
            );
            let post_url = mail.list_unsubscribe.clone().expect("one-click");
            let token = post_url.split("token=").nth(1).expect("a token");
            crate::accounts::unsubscribes::create(&server, token)
                .await
                .expect("turned off");
            crate::accounts::unsubscribes::create(&server, token)
                .await
                .expect("again, with the same link");
            let chosen = preferences::get(&server, &alice).await.expect("read");
            assert_eq!(chosen.notifications_email.as_deref(), Some("off"));
            let error = crate::accounts::unsubscribes::create(&server, "not-a-token")
                .await
                .expect_err("unknown");
            assert!(matches!(
                error,
                crate::accounts::unsubscribes::UnsubscribeError::UnknownToken
            ));
            assert!(mailer.last_sent_to("bob@example.com").is_none());
            assert!(mailer.last_sent_to("carol@example.com").is_none());

            let report = send_due(&server, later + Duration::hours(1))
                .await
                .expect("ran");
            assert_eq!(report.sent, 0, "once a day");
        })
        .await;
    }

    #[tokio::test]
    async fn digests_skip_what_the_person_already_saw() {
        with_each_database(|database| async move {
            let (server, mailer, [alice, bob, _], community_id) =
                server_with_members(database).await;
            let note = test_notes::create(&server, &bob, "Roses are up", Some(community_id))
                .await
                .expect("a note");
            changes_logger::log_changes(&server, &crate::updates::Updates::default(), now())
                .await
                .expect("logged");
            feeds_viewed::update(&server, &alice, Feed::Personal, None, note.inserted_at)
                .await
                .expect("seen");

            let later = now() + MIN_AGE + Duration::minutes(1);
            let report = send_due(&server, later).await.expect("ran");
            assert_eq!(report.considered, 2, "a note is for every other member");
            assert!(
                mailer.last_sent_to("alice@example.com").is_none(),
                "she saw it"
            );
            assert!(mailer.last_sent_to("carol@example.com").is_some());
        })
        .await;
    }
}
