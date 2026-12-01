//! The kinds of notification the app sends, see `notifications`: a
//! resource whose changes are for someone is listed here, as a synced
//! table is in `synced_tables`; and how each item of the personal feed
//! reads in the email digest. See `docs/design/notifications.md`.

use crate::app::feeds::FeedItem;
use crate::app::{comments, files_reactions, posts_reactions};
use crate::helpers::translations::t;
use crate::notifications::NotificationKind;

/// The most characters of what an item is about that a line shows.
const ABOUT_LENGTH_MAX: usize = 60;

/// Every kind, in no order.
pub fn list() -> &'static [&'static dyn NotificationKind] {
    &[
        &posts_reactions::PersonalFeed,
        &files_reactions::PersonalFeed,
        &comments::PersonalFeed,
    ]
}

/// The digest's line for an item of the personal feed, in the language:
/// who did what, about what. An item's kind the app adds reads as the
/// last line here until it gets its own.
pub fn digest_line(locale: &str, item: &FeedItem) -> String {
    let name = match &item.user {
        Some(user) => user.name.clone(),
        None => t!(locale, "Someone"),
    };
    let about = shortened(item.about.as_ref().and_then(|about| about.label.as_deref()));
    let others = item.grouped.len().to_string();
    match (item.kind.as_str(), item.grouped.len()) {
        ("reaction", 0) => t!(
            locale,
            "{name} reacted to “{about}”",
            name = &name,
            about = &about
        ),
        ("reaction", 1) => t!(
            locale,
            "{name} and one other reacted to “{about}”",
            name = &name,
            about = &about,
        ),
        ("reaction", _) => t!(
            locale,
            "{name} and {others} others reacted to “{about}”",
            name = &name,
            others = &others,
            about = &about,
        ),
        ("comment", _) => t!(
            locale,
            "{name} commented on “{about}”",
            name = &name,
            about = &about
        ),
        _ => t!(locale, "{name}, on “{about}”", name = &name, about = &about),
    }
}

/// The label on one line, cut to `ABOUT_LENGTH_MAX` characters.
fn shortened(label: Option<&str>) -> String {
    let line = label
        .unwrap_or_default()
        .lines()
        .next()
        .unwrap_or_default()
        .trim();
    if line.chars().count() <= ABOUT_LENGTH_MAX {
        return line.to_string();
    }
    let cut: String = line.chars().take(ABOUT_LENGTH_MAX - 1).collect();
    format!("{}…", cut.trim_end())
}
