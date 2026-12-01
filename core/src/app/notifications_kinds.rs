//! The kinds of notification the app sends, see `notifications`: a
//! resource whose changes are for someone is listed here, as a synced
//! table is in `synced_tables`. See `docs/design/notifications.md`.

use crate::app::{comments, files_reactions, posts_reactions};
use crate::notifications::NotificationKind;

/// Every kind, in no order.
pub fn list() -> &'static [&'static dyn NotificationKind] {
    &[
        &posts_reactions::PersonalFeed,
        &files_reactions::PersonalFeed,
        &comments::PersonalFeed,
    ]
}
