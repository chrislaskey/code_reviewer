//! The app's high-level contexts, shared by server and device deployments.
//! Their records are under `data`.

#[cfg(feature = "host")]
pub mod analysis;
pub mod avatars;
pub mod communities;
pub mod communities_feed;
pub mod community_settings;
pub mod current_community;
pub mod feeds;
pub mod feeds_kinds;
pub mod feeds_viewed;
pub mod first_account;
#[cfg(feature = "host")]
pub mod groups;
pub mod identity;
pub mod invites;
pub mod jobs;
pub mod join_requests;
pub mod last_visited_page;
pub mod local_users;
pub mod locales;
pub mod memberships;
pub mod notifications_kinds;
pub mod online_tables;
pub mod personal_feed;
pub mod reactions;
pub mod reviews;
pub mod server_settings;
pub mod server_state;
pub mod server_tasks;
pub mod sessions;
pub mod setup_guide;
pub mod synced_tables;
pub mod traces;
pub mod users;
