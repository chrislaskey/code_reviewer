//! The app's limits on actions that reach other people, see `limits`.
//! Each is high, to stop a flood, never everyday use; an app tunes them
//! here.

use chrono::Duration;

use crate::limits::Limit;

/// Invites one person sends in a day, to any emails.
pub const INVITES_PER_INVITER: Limit = Limit {
    name: "invites_per_inviter",
    max: 50,
    window: Duration::days(1),
};

/// Invites one email is sent in a day, by anyone.
pub const INVITES_PER_EMAIL: Limit = Limit {
    name: "invites_per_email",
    max: 5,
    window: Duration::days(1),
};

/// Requests one person makes to join one community in a day, those
/// they cancelled included.
pub const JOIN_REQUESTS_PER_USER_AND_COMMUNITY: Limit = Limit {
    name: "join_requests_per_user_and_community",
    max: 3,
    window: Duration::days(1),
};

/// Requests one person makes to join any communities in a day.
pub const JOIN_REQUESTS_PER_USER: Limit = Limit {
    name: "join_requests_per_user",
    max: 20,
    window: Duration::days(1),
};
