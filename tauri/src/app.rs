//! The app's commands, one module per resource at the path of the core
//! module it calls, `app::posts` for `app_core::app::posts`, and named as
//! the web server's route module for the same resource.

pub mod avatars;
pub mod communities;
pub mod communities_feed;
pub mod current_community;
pub mod current_user;
pub mod feeds_viewed;
pub mod first_account;
pub mod invites;
pub mod join_requests;
pub mod last_visited_page;
pub mod local_users;
pub mod memberships;
pub mod personal_feed;
pub mod reviews;
#[cfg(desktop)]
pub mod session_notifications;
pub mod sessions;
pub mod setup_guide_facts;
pub mod traces;
