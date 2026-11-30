//! Limits on how often an action may happen, so nobody floods another
//! person, such as with invites. A limit counts the rows the action
//! already keeps over a time window, so it holds across restarts and
//! servers. The app's limits are listed in `app::limits`, for an app to
//! tune; see `docs/design/limits.md`.

use chrono::{DateTime, Duration, Utc};
use thiserror::Error;
use uuid::Uuid;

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
    pub name: &'static str,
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
        Err(LimitReached { name: self.name })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TWO_A_DAY: Limit = Limit {
        name: "two_a_day",
        max: 2,
        window: Duration::days(1),
    };

    #[test]
    fn limits_check_refuses_at_the_max() {
        assert_eq!(TWO_A_DAY.check(0, None), Ok(()));
        assert_eq!(TWO_A_DAY.check(1, None), Ok(()));
        assert_eq!(
            TWO_A_DAY.check(2, None),
            Err(LimitReached { name: "two_a_day" })
        );
        let now = Utc::now();
        assert_eq!(TWO_A_DAY.since(now), now - Duration::days(1));
    }
}
