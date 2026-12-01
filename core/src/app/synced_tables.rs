//! The app's synced tables, which sync, conflicts, pending changes,
//! purge and a local user's move run over, through `sync::tables`: a
//! table the app adds is listed here, see `sync::synced_table`. Three
//! accounts tables are among them, each synced to its own user's devices
//! alone, `own` mode: `accounts_preferences`, see `docs/design/locales.md`,
//! `accounts_users_roles`, see `docs/design/permissions.md`, and
//! `accounts_users_product_grants`, see `docs/design/entitlements.md`.

use crate::accounts::{preferences, user_product_grants, user_roles};
use crate::app::{
    communities, feeds_viewed, files, files_communities, files_reactions, memberships, posts,
    posts_communities, posts_reactions, users,
};
use crate::sync::synced_table::SyncedTable;

/// Every synced table, parents before the rows that point at them: the
/// order a device writes a page in, and, reversed, the order purge
/// removes rows in.
pub fn list() -> &'static [&'static dyn SyncedTable] {
    &[
        &users::Synced,
        &preferences::Synced,
        &user_roles::Synced,
        &user_product_grants::Synced,
        &communities::Synced,
        &memberships::Synced,
        &posts::Synced,
        &posts_communities::Synced,
        &posts_reactions::Synced,
        &files::Synced,
        &files_communities::Synced,
        &files_reactions::Synced,
        &feeds_viewed::Synced,
    ]
}
