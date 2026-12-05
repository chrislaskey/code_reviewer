//! The application: what the web server (`../axum`) and the Tauri desktop
//! and mobile app (`../tauri`) both run, organized as the project owner's
//! Elixir applications are, see `docs/design/code-organization.md`:
//!
//! - `data`: each table's schema and low-level context, its baseline
//!   validation and its reads and writes, borrowing the caller's
//!   transaction. Only a context issues SQL, through private adapters.
//! - `services`: clients for the services the application talks to.
//! - `helpers`: generic functions any module may call.
//! - `app`, `accounts`, `ops`: each app's high-level contexts, the
//!   functions the server and the app both call, `posts::list`, which take
//!   the `Deployment`, own the transaction and check the acting user.
//! - `database`, `deployment`: the connection, its migrations, and the
//!   role a deployment plays; `device_settings`: a device's settings
//!   brought up to date; `servers`: what a server says it is, for
//!   a device signing in to another server, see
//!   `docs/design/multi-server.md`.
//! - `feature_flags`: new code on for some people first, from the
//!   server's settings.
//! - `permissions`: who may do what, the roles of `permissions.toml`,
//!   see `docs/design/permissions.md`; `entitlements`: what a person
//!   may do because of what they bought, the grants of
//!   `entitlements.toml`, see `docs/design/entitlements.md`.
//! - `jobs`, `server_tasks`: what the server runs by itself, recurring
//!   jobs and the tasks it runs while it is up, see `docs/design/jobs.md`.
//! - `setup_guide`: the steps that get the app ready on a device, and
//!   when they open, see `docs/design/setup-guide.md`.
//! - `updates`: what the server tells a signed-in client at once, that
//!   something it shows changed, see `docs/design/updates.md`.
//!
//! Synced writes are events so devices and the server converge. Bulk
//! maintenance exceptions are documented in
//! `docs/design/low-level-contexts.md`.

pub mod accounts;
pub mod app;
pub mod data;
pub mod database;
pub mod deployment;
pub mod device_settings;
pub mod entitlements;
pub mod feature_flags;
pub mod helpers;
pub mod jobs;
pub mod limits;
pub mod notifications;
pub mod ops;
pub mod permissions;
pub mod server_tasks;
pub mod servers;
pub mod services;
pub mod setup_guide;
pub mod sync;
pub mod updates;
pub mod version;
