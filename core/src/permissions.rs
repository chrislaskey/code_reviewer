//! Who may do what: the roles of `core/permissions.toml` and the
//! permissions each holds, see `docs/design/permissions.md`. A check is
//! `permissions::enabled(&access, community_id, "app:communities:update")`,
//! with the person's `Access` loaded once where the check runs, never
//! once per row. Nothing is implied: a role holds exactly the
//! permissions its line lists. Which rows a person may act on travels
//! beside the rows, `Listed` and `Shown`, worked out by each resource's
//! `permitted_ids`.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::data::accounts_users_roles::{self, UserRole};
use crate::data::app_users::User;
use crate::data::app_users_communities::{self, Membership};
use crate::database::Transaction;
use crate::deployment::Deployment;

/// The roles, as `core/permissions.toml` lists them.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Roles {
    community_roles: BTreeMap<String, Vec<String>>,
    user_roles: BTreeMap<String, Vec<String>>,
}

static ROLES: LazyLock<Roles> = LazyLock::new(|| {
    // The file is part of the build, and a test reads it, so it parses
    toml::from_str(include_str!("../permissions.toml")).expect("core/permissions.toml parses")
});

/// What a person holds: the permissions of their role in each community
/// they are a live member of, and of their user roles, which hold
/// outside any community.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Access {
    communities: BTreeMap<Uuid, BTreeSet<&'static str>>,
    user: BTreeSet<&'static str>,
}

/// The user's access, from their live memberships and their user roles.
pub async fn of_user(deployment: &Deployment, user: &User) -> Result<Access, sqlx::Error> {
    let mut tx = deployment.begin().await?;
    let access = of_user_in(&mut tx, user).await?;
    tx.commit().await?;
    Ok(access)
}

/// `of_user` in the caller's transaction.
pub(crate) async fn of_user_in(tx: &mut Transaction, user: &User) -> Result<Access, sqlx::Error> {
    let memberships =
        app_users_communities::list(tx, app_users_communities::Filter::User(user.id)).await?;
    let roles = accounts_users_roles::list_of_user(tx, user.id).await?;
    Ok(Access {
        user: of_user_roles(&roles).user,
        ..of_memberships(&memberships)
    })
}

/// The access the user roles give, outside any community.
pub fn of_user_roles<'a>(roles: impl IntoIterator<Item = &'a UserRole>) -> Access {
    let user = roles
        .into_iter()
        .filter_map(|held| ROLES.user_roles.get(&held.role))
        .flatten()
        .map(String::as_str)
        .collect();
    Access {
        user,
        ..Access::default()
    }
}

/// The access the live memberships give, as rows that carry the user's
/// own membership answer it, with no read.
pub fn of_memberships<'a>(memberships: impl IntoIterator<Item = &'a Membership>) -> Access {
    let communities = memberships
        .into_iter()
        .filter(|membership| membership.deleted_at.is_none())
        .map(|membership| {
            (
                membership.community_id,
                held_by_community_role(&membership.role),
            )
        })
        .collect();
    Access {
        communities,
        ..Access::default()
    }
}

/// The permissions a community role holds; none for a role the file
/// does not list.
fn held_by_community_role(role: &str) -> BTreeSet<&'static str> {
    ROLES
        .community_roles
        .get(role)
        .map(|permissions| permissions.iter().map(String::as_str).collect())
        .unwrap_or_default()
}

/// Whether the access holds the permission in the community. A
/// permission the file does not list is a typo: it fails in debug builds
/// and tests.
pub fn enabled(access: &Access, community_id: Uuid, permission: &str) -> bool {
    debug_assert!(
        known(permission),
        "{permission} is in no role of core/permissions.toml"
    );
    access
        .communities
        .get(&community_id)
        .is_some_and(|held| held.contains(permission))
}

/// Whether the access's user roles hold the permission, outside any
/// community: `ops:app:get`, or a permission of every row, `:all`.
pub fn enabled_for_user(access: &Access, permission: &str) -> bool {
    debug_assert!(
        known(permission),
        "{permission} is in no role of core/permissions.toml"
    );
    access.user.contains(permission)
}

/// The permissions the access's user roles hold, as the current user's
/// page shows them.
pub fn list_for_user(access: &Access) -> Vec<&'static str> {
    access.user.iter().copied().collect()
}

/// Whether the access holds the permission in any of the communities.
pub fn enabled_in_any(access: &Access, community_ids: &[Uuid], permission: &str) -> bool {
    community_ids
        .iter()
        .any(|community_id| enabled(access, *community_id, permission))
}

/// Whether the access holds a permission of the person's own rows for a
/// row in the communities. Roles are a community's, so a row in none is
/// the person's alone, and no role limits it.
pub fn enabled_on_own_row(access: &Access, community_ids: &[Uuid], permission: &str) -> bool {
    debug_assert!(
        known(permission),
        "{permission} is in no role of core/permissions.toml"
    );
    community_ids.is_empty() || enabled_in_any(access, community_ids, permission)
}

/// The ids of rows the person may act on, by action: `update`,
/// `delete`. An action with none is left out.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PermittedIds(BTreeMap<String, BTreeSet<Uuid>>);

impl PermittedIds {
    /// Notes that the person may take the action on the row.
    pub fn insert(&mut self, action: &str, id: Uuid) {
        self.0.entry(action.to_string()).or_default().insert(id);
    }

    /// Adds the other's ids to these, as one row's answer from two
    /// resources.
    pub fn extend(&mut self, other: PermittedIds) {
        for (action, ids) in other.0 {
            self.0.entry(action).or_default().extend(ids);
        }
    }

    /// Whether the person may take the action on the row.
    pub fn contains(&self, action: &str, id: Uuid) -> bool {
        self.0.get(action).is_some_and(|ids| ids.contains(&id))
    }
}

/// A list as a page shows it: its rows, and which the person may act on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Listed<Row> {
    pub rows: Vec<Row>,
    pub permitted_ids: PermittedIds,
}

/// A page of a search as a page shows it, see `docs/design/search.md`:
/// how many rows pass in all, the page of them, and which the person may
/// act on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListedFound<Row> {
    pub total: u64,
    pub rows: Vec<Row>,
    pub permitted_ids: PermittedIds,
}

/// One row as a page shows it, and whether the person may act on it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shown<Row> {
    pub row: Row,
    pub permitted_ids: PermittedIds,
}

/// Whether the user role is one the file lists.
pub fn user_role_exists(role: &str) -> bool {
    ROLES.user_roles.contains_key(role)
}

/// Whether the community role is one the file lists.
pub fn community_role_exists(role: &str) -> bool {
    ROLES.community_roles.contains_key(role)
}

/// Whether any role of the file holds the permission.
pub fn known(permission: &str) -> bool {
    ROLES
        .community_roles
        .values()
        .chain(ROLES.user_roles.values())
        .flatten()
        .any(|held| held == permission)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::data::app_users_communities::{ROLE_ADMIN, ROLE_MEMBER};

    #[test]
    fn permissions_the_file_parses_and_has_the_roles_the_code_names() {
        assert!(community_role_exists(ROLE_MEMBER));
        assert!(community_role_exists(ROLE_ADMIN));
        assert!(!community_role_exists("owner"));
        assert!(held_by_community_role(ROLE_ADMIN).contains("app:communities:update"));
        assert!(!held_by_community_role(ROLE_MEMBER).contains("app:communities:update"));
        assert!(held_by_community_role("owner").is_empty());
        assert!(user_role_exists("ops_staff"));
        assert!(!user_role_exists(ROLE_ADMIN), "a community role");
    }

    #[test]
    fn permissions_a_check_is_in_the_community_and_a_row_in_none_is_the_persons_own() {
        let gardening = Uuid::now_v7();
        let cooking = Uuid::now_v7();
        let access = Access {
            communities: BTreeMap::from([
                (gardening, held_by_community_role(ROLE_ADMIN)),
                (cooking, held_by_community_role(ROLE_MEMBER)),
            ]),
            ..Access::default()
        };
        let update = "app:communities:update";
        assert!(enabled(&access, gardening, update));
        assert!(!enabled(&access, cooking, update));
        assert!(!enabled(&access, Uuid::now_v7(), update), "not a member");
        assert!(enabled_in_any(&access, &[cooking, gardening], update));
        assert!(!enabled_in_any(&access, &[cooking], update));
        assert!(!enabled_in_any(&access, &[], update));
        let leave = "app:memberships:delete";
        assert!(enabled_on_own_row(&access, &[cooking], leave));
        assert!(!enabled_on_own_row(&access, &[Uuid::now_v7()], leave));
        assert!(
            enabled_on_own_row(&Access::default(), &[], leave),
            "a row in none"
        );
    }

    /// Every permission written in the code is one some role holds, or an
    /// entitlement some grant gives, so a typo fails here and never
    /// answers no in silence.
    #[test]
    fn permissions_every_permission_in_the_code_is_in_the_file() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut unknown = Vec::new();
        let mut written = 0;
        for directory in [
            "core/src",
            "axum/src",
            "tauri/src",
            "svelte/src",
            "core_elixir/lib",
        ] {
            for (path, permission) in written_permissions(&root.join(directory)) {
                written += 1;
                if directory == "core_elixir/lib" && example_deleted(&root, &permission) {
                    continue;
                }
                if !known(&permission) && !crate::entitlements::known(&permission) {
                    unknown.push(format!("{permission} in {}", path.display()));
                }
            }
        }
        assert!(written > 0, "the code's permissions are found");
        assert!(
            unknown.is_empty(),
            "not in core/permissions.toml or core/entitlements.toml: {unknown:?}"
        );
    }

    /// Whether the permission's resource has no module in `core/src/app`:
    /// an app that deleted an example and kept `core_elixir/`, which
    /// still names the example's permissions.
    fn example_deleted(root: &Path, permission: &str) -> bool {
        let resource = permission.split(':').nth(1).unwrap_or_default();
        !root.join(format!("core/src/app/{resource}.rs")).exists()
    }

    /// Each quoted `app:…`, `ops:…`, `support:…` or `forum:…` string of
    /// three or four words in the files under the directory.
    fn written_permissions(directory: &Path) -> Vec<(std::path::PathBuf, String)> {
        let mut found = Vec::new();
        let Ok(entries) = std::fs::read_dir(directory) else {
            return found;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if path.file_name().is_some_and(|name| name == "node_modules") {
                    continue;
                }
                found.extend(written_permissions(&path));
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            for quoted in text.split('"').skip(1).step_by(2) {
                if is_permission(quoted) {
                    found.push((path.clone(), quoted.to_string()));
                }
            }
        }
        found
    }

    fn is_permission(text: &str) -> bool {
        let words: Vec<&str> = text.split(':').collect();
        (3..=4).contains(&words.len())
            && ["app", "ops", "support", "forum"].contains(&words[0])
            && words.iter().all(|word| {
                !word.is_empty()
                    && word
                        .chars()
                        .all(|character| character.is_ascii_lowercase() || character == '_')
            })
    }
}
