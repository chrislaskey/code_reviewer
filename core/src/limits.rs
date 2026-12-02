//! Limits on how often an action may happen, so nobody floods another
//! person, such as with invites. A limit counts the rows the action
//! already keeps over a time window, so it holds across restarts and
//! servers. The limits are in `core/limits.toml`, for an app to tune:
//! the actions', checked by the action, and the notifications', checked
//! by `notifications`. See `docs/design/limits.md`.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use chrono::{DateTime, Duration, Utc};
use serde::Deserialize;
use thiserror::Error;
use uuid::Uuid;

/// The limits, as `core/limits.toml` lists them.
#[derive(Debug, Deserialize)]
struct LimitsFile {
    actions: BTreeMap<String, ActionLimit>,
    notifications: Vec<NotificationLimit>,
}

#[derive(Debug, Deserialize)]
struct ActionLimit {
    max: i64,
    window_minutes: i64,
}

/// A limit on the notifications of some kinds, see `core/limits.toml`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct NotificationLimit {
    pub name: String,
    /// The channel it counts: `email`, the default, or `push`.
    #[serde(default = "email")]
    pub channel: String,
    /// The kinds it counts, `mails::INVITE` and the rest; every kind
    /// when empty.
    #[serde(default)]
    pub kinds: Vec<String>,
    pub per: Per,
    pub max: i64,
    pub window_minutes: i64,
    pub when_reached: WhenReached,
}

/// Whose notifications a limit counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Per {
    /// Those to the same address.
    Recipient,
    /// Those the same person caused.
    Actor,
    /// Every one the server sent.
    Server,
}

/// What happens to a notification past its limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WhenReached {
    /// The notification is refused, and the action that sent it.
    Refuse,
    /// The action goes on, and the email is not sent.
    Suppress,
}

/// The channel a limit counts when it names none.
fn email() -> String {
    crate::notifications::CHANNEL_EMAIL.to_string()
}

impl NotificationLimit {
    /// Whether it counts notifications of the channel and the kind.
    pub fn counts(&self, channel: &str, kind: &str) -> bool {
        self.channel == channel
            && (self.kinds.is_empty() || self.kinds.iter().any(|counted| counted == kind))
    }

    /// The start of the window that ends at `now`.
    pub fn since(&self, now: DateTime<Utc>) -> DateTime<Utc> {
        now - Duration::minutes(self.window_minutes)
    }
}

static FILE: LazyLock<LimitsFile> = LazyLock::new(|| {
    // A test parses the file; a build with a broken one never ships
    toml::from_str(include_str!("../limits.toml")).expect("core/limits.toml parses")
});

/// At most `max` times in `window`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limit {
    /// What the log names it when it is reached.
    pub name: &'static str,
    pub max: i64,
    pub window: Duration,
}

/// The action was refused: its limit was reached.
#[derive(Clone, Debug, Error, PartialEq, Eq)]
#[error("This was done too many times recently. Try again later.")]
pub struct LimitReached {
    pub name: String,
}

/// The action's limit in `core/limits.toml`. One the file does not
/// list allows nothing, and logs an error, so a typo fails plainly.
pub fn action(name: &'static str) -> Limit {
    match FILE.actions.get(name) {
        Some(limit) => Limit {
            name,
            max: limit.max,
            window: Duration::minutes(limit.window_minutes),
        },
        None => {
            tracing::error!("{name} is not an action in core/limits.toml");
            Limit {
                name,
                max: 0,
                window: Duration::zero(),
            }
        }
    }
}

/// The notifications' limits in `core/limits.toml`, in its order.
pub fn notifications() -> &'static [NotificationLimit] {
    &FILE.notifications
}

impl Limit {
    /// The start of the window that ends at `now`.
    pub fn since(&self, now: DateTime<Utc>) -> DateTime<Utc> {
        now - self.window
    }

    /// Lets one more through when the window holds fewer than `max`,
    /// `count`; else refuses it, and logs the limit and who reached it.
    pub fn check(&self, count: i64, actor_id: Option<Uuid>) -> Result<(), LimitReached> {
        if count < self.max {
            return Ok(());
        }
        tracing::warn!(limit = self.name, actor_id = ?actor_id, "limit reached");
        Err(LimitReached {
            name: self.name.to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_the_file_parses_and_its_actions_are_found() {
        assert!(!notifications().is_empty());
        let invites = action("invites_per_inviter");
        assert!(invites.max > 0);
        assert_eq!(invites.window, Duration::days(1));
        let typo = action("invites_per_typo");
        assert_eq!(typo.max, 0, "a name the file lacks allows nothing");
        assert!(typo.check(0, None).is_err());
    }

    #[test]
    fn limits_check_refuses_at_the_max() {
        let two_a_day = Limit {
            name: "two_a_day",
            max: 2,
            window: Duration::days(1),
        };
        assert_eq!(two_a_day.check(0, None), Ok(()));
        assert_eq!(two_a_day.check(1, None), Ok(()));
        assert_eq!(
            two_a_day.check(2, None),
            Err(LimitReached {
                name: "two_a_day".to_string()
            })
        );
        let now = Utc::now();
        assert_eq!(two_a_day.since(now), now - Duration::days(1));
    }

    #[test]
    fn limits_a_notification_limit_without_kinds_counts_every_kind_of_its_channel() {
        let every: NotificationLimit = toml::from_str(
            r#"
            name = "per_server"
            per = "server"
            max = 1
            window_minutes = 60
            when_reached = "refuse"
            "#,
        )
        .expect("parses");
        assert!(every.counts("email", "invite") && every.counts("email", "sign_in_code"));
        assert!(!every.counts("push", "comment"), "emails by default");
        let invites = NotificationLimit {
            kinds: vec!["invite".to_string()],
            ..every.clone()
        };
        assert!(invites.counts("email", "invite") && !invites.counts("email", "sign_in_code"));
        let pushes = NotificationLimit {
            channel: "push".to_string(),
            ..every
        };
        assert!(pushes.counts("push", "comment") && !pushes.counts("email", "invite"));
    }
}
