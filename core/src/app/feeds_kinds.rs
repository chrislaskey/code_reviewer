//! The kinds of item the app's feeds read, see `app::feeds`: a resource
//! the app adds to a community's feed is listed here, as a synced table
//! is in `synced_tables`. See `docs/design/feeds.md`.

use crate::app::feeds::{CommunityFeedKind, PersonalFeedKind};

/// Every kind a community's feed reads, in no order.
pub fn community_list() -> &'static [&'static dyn CommunityFeedKind] {
    &[]
}

/// Every kind the personal feed reads, in no order.
pub fn personal_list() -> &'static [&'static dyn PersonalFeedKind] {
    &[]
}
