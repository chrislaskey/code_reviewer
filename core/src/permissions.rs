//! Who may do what: the roles of `core/permissions.toml` and the
//! permissions each holds, see `docs/design/permissions.md`. A check is
//! `permissions::enabled(&access, "app:communities:update")`, with the
//! person's `Access` loaded once where the check runs. Nothing is
//! implied: a role holds exactly the permissions its line lists.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

use serde::Deserialize;
use uuid::Uuid;

use crate::data::app_users::User;
use crate::data::app_users_communities;
use crate::database::Transaction;

/// The roles, as `core/permissions.toml` lists them.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Roles {
    community_roles: BTreeMap<String, Vec<String>>,
}

static ROLES: LazyLock<Roles> = LazyLock::new(|| {
    // The file is part of the build, and a test reads it, so it parses
    toml::from_str(include_str!("../permissions.toml")).expect("core/permissions.toml parses")
});

/// What a person holds where a check runs: the permissions of their
/// role in the community.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Access {
    permissions: BTreeSet<&'static str>,
}

/// The access of the user in the community: their membership's role,
/// or nothing when they are not a live member.
pub(crate) async fn in_community(
    tx: &mut Transaction,
    user: &User,
    community_id: Uuid,
) -> Result<Access, sqlx::Error> {
    let membership = app_users_communities::get(tx, user.id, community_id).await?;
    Ok(membership
        .map(|membership| of_community_role(&membership.role))
        .unwrap_or_default())
}

/// The access a community role gives; nothing for a role the file does
/// not list.
pub fn of_community_role(role: &str) -> Access {
    let permissions = ROLES
        .community_roles
        .get(role)
        .map(|permissions| permissions.iter().map(String::as_str).collect())
        .unwrap_or_default();
    Access { permissions }
}

/// Whether the access holds the permission. A permission the file does
/// not list is a typo: it fails in debug builds and tests.
pub fn enabled(access: &Access, permission: &str) -> bool {
    debug_assert!(
        known(permission),
        "{permission} is in no role of core/permissions.toml"
    );
    access.permissions.contains(permission)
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
        assert!(enabled(
            &of_community_role(ROLE_ADMIN),
            "app:communities:update"
        ));
        assert!(!enabled(
            &of_community_role(ROLE_MEMBER),
            "app:communities:update"
        ));
        assert!(!enabled(
            &of_community_role("owner"),
            "app:communities:update"
        ));
    }

    /// Every permission written in the code is one some role holds, so a
    /// typo fails here and never answers no in silence.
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
                if !known(&permission) {
                    unknown.push(format!("{permission} in {}", path.display()));
                }
            }
        }
        assert!(written > 0, "the code's permissions are found");
        assert!(
            unknown.is_empty(),
            "not in core/permissions.toml: {unknown:?}"
        );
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
