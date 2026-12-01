//! The kinds of item the app's feeds read, see `app::feeds`: a resource
//! the app adds to a community's feed is listed here, as a synced table
//! is in `synced_tables`. See `docs/design/feeds.md`.

use crate::app::feeds::{CommunityFeedKind, PersonalFeedKind};
use crate::app::{
    comments, files_communities, files_reactions, posts_communities, posts_reactions,
};

/// Every kind a community's feed reads, in no order.
pub fn community_list() -> &'static [&'static dyn CommunityFeedKind] {
    &[
        &posts_communities::CommunityFeed,
        &files_communities::CommunityFeed,
        &posts_reactions::CommunityFeed,
        &files_reactions::CommunityFeed,
        &comments::CommunityFeed,
    ]
}

/// Every kind the personal feed reads, in no order.
pub fn personal_list() -> &'static [&'static dyn PersonalFeedKind] {
    &[
        &posts_reactions::PersonalFeed,
        &files_reactions::PersonalFeed,
        &comments::PersonalFeed,
    ]
}
