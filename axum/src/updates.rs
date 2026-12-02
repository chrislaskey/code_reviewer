//! The stream of updates, `app_core::updates`: server-sent events to a
//! signed-in client, each a line of JSON telling it what to read again,
//! see `docs/design/updates.md`. A comment every `KEEP_ALIVE` keeps
//! proxies from closing it. Its token is checked again every
//! `TOKEN_CHECK`, so a token that ended anywhere, an expiry or the
//! command line, ends the stream; the routes that end a token here
//! close the user's streams at once.

use std::convert::Infallible;
use std::time::Duration;

use axum::extract::State;
use axum::response::sse::{Event, KeepAlive, Sse};
use futures_util::stream::{self, Stream};
use tokio::time::{Instant, MissedTickBehavior};

use app_core::app::users;
use app_core::deployment::Deployment;
use app_core::updates::{self, Updates};

use crate::user_auth::{CurrentToken, CurrentUser};

/// How often an idle stream sends a comment.
const KEEP_ALIVE: Duration = Duration::from_secs(20);
/// How often a stream checks its token is still good.
const TOKEN_CHECK: Duration = Duration::from_secs(60);

/// What a stream holds between its events.
struct Open {
    stream: updates::Stream,
    deployment: Deployment,
    token: String,
    token_check: tokio::time::Interval,
}

/// `GET /api/users/current/updates`: the user's updates, as they come,
/// until the stream or the user's token is closed.
pub async fn get(
    State(updates): State<Updates>,
    State(deployment): State<Deployment>,
    CurrentUser(user): CurrentUser,
    CurrentToken(token): CurrentToken,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let mut token_check = tokio::time::interval_at(Instant::now() + TOKEN_CHECK, TOKEN_CHECK);
    token_check.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let open = Open {
        stream: updates.open(user.id),
        deployment,
        token,
        token_check,
    };
    let events = stream::unfold(open, |mut open| async move {
        let event = next_event(&mut open).await?;
        Some((Ok(event), open))
    });
    Sse::new(events).keep_alive(KeepAlive::new().interval(KEEP_ALIVE))
}

/// The next update as an event; none once the stream is closed or its
/// token no longer stands for its user.
async fn next_event(open: &mut Open) -> Option<Event> {
    loop {
        tokio::select! {
            update = open.stream.next() => {
                let update = update?;
                match Event::default().json_data(update) {
                    Ok(event) => return Some(event),
                    Err(error) => tracing::warn!("an update not sent: {error}"),
                }
            }
            _ = open.token_check.tick() => {
                let user = users::get_by_token(&open.deployment, &open.token).await.ok()?;
                if user.id != open.stream.user_id() {
                    return None;
                }
            }
        }
    }
}
