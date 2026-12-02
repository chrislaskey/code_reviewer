//! What a person may do because of what they bought: the grants of
//! `core/entitlements.toml` and the features and limits each gives, see
//! `docs/design/entitlements.md`. A person holds the grant of their kind
//! and the grants of their products, and a check is
//! `entitlements::enabled(&entitlements, feature)`, on or off, or
//! `entitlements::limit(&entitlements, limit)`, a number. Nothing is
//! implied: a grant gives exactly what its section lists.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::accounts::product_grants::Grant;
use crate::accounts::user_product_grants::{self, UserProductGrantError};
use crate::app::users::Kind;
use crate::data::accounts_users_product_grants::UserProductGrant;
use crate::data::app_users::User;
use crate::deployment::{Deployment, Role, now};

/// The grants, as `core/entitlements.toml` lists them.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Grants {
    #[serde(default)]
    device_grace_hours: u32,
    grants: BTreeMap<String, GrantGives>,
}

/// What one grant gives.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct GrantGives {
    features: Vec<String>,
    limits: BTreeMap<String, u64>,
}

static GRANTS: LazyLock<Grants> = LazyLock::new(|| {
    // The file is part of the build, and a test reads it, so it parses
    toml::from_str(include_str!("../entitlements.toml")).expect("core/entitlements.toml parses")
});

/// What a person holds: every feature of their grants, and for each
/// limit the highest of their grants. The pages read it as
/// `{features: [...], limits: {...}}`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Entitlements {
    features: BTreeSet<&'static str>,
    limits: BTreeMap<&'static str, u64>,
}

/// The word the API, the commands and a rejected event carry for a
/// `NeedsEntitlement`.
pub const NEEDS_ENTITLEMENT: &str = "needs_entitlement";

/// A refusal for want of an entitlement. It names the feature or the
/// limit, so a page offers what gives it in place of hiding the action.
#[derive(Clone, Copy, Debug, Error, PartialEq, Eq)]
#[error("This needs a plan or a product that gives it")]
pub struct NeedsEntitlement {
    pub entitlement: &'static str,
}

/// The entitlements of a user of the kind holding the products' grants.
pub fn of_grants(kind: Kind, grants: &[Grant]) -> Entitlements {
    held_by_grants(&GRANTS, kind, grants)
}

/// The entitlements of the user, of the kind, from their product grants:
/// the server's, or on a device the copy synced to it.
pub async fn of_user(
    deployment: &Deployment,
    user: &User,
    kind: Kind,
) -> Result<Entitlements, UserProductGrantError> {
    let rows = user_product_grants::list(deployment, user).await?;
    let grace = Duration::hours(i64::from(GRANTS.device_grace_hours));
    let grants = held(&rows, deployment.role, now(), grace);
    Ok(of_grants(kind, &grants))
}

/// The grants the rows give. The server's rows follow the stores, so
/// each is held. A device's copy may be old, so it trusts a grant only
/// until its end and the grace after it, `device_grace_hours`: a renewal
/// reaches it with its next sync.
fn held(rows: &[UserProductGrant], role: Role, now: DateTime<Utc>, grace: Duration) -> Vec<Grant> {
    rows.iter()
        .filter(|row| row.deleted_at.is_none())
        .filter(|row| {
            role == Role::Server || row.ends_at.is_none_or(|ends_at| ends_at + grace > now)
        })
        .filter_map(|row| Grant::from_key(&row.product_grant))
        .collect()
}

/// Whether the entitlements hold the feature. A feature the file does
/// not list is a typo: it fails in debug builds and tests.
pub fn enabled(entitlements: &Entitlements, feature: &str) -> bool {
    debug_assert!(
        known_in(&GRANTS, feature),
        "{feature} is in no grant of core/entitlements.toml"
    );
    entitlements.features.contains(feature)
}

/// The entitlements' limit. A limit the file does not list is a typo: it
/// fails in debug builds and tests.
pub fn limit(entitlements: &Entitlements, limit: &str) -> u64 {
    debug_assert!(
        known_in(&GRANTS, limit),
        "{limit} is in no grant of core/entitlements.toml"
    );
    entitlements.limits.get(limit).copied().unwrap_or(0)
}

/// `enabled`, or the refusal that names the feature.
pub fn check_enabled(
    entitlements: &Entitlements,
    feature: &'static str,
) -> Result<(), NeedsEntitlement> {
    refused_unless(enabled(entitlements, feature), feature)
}

/// Whether one more fits under the limit, with `count` held now, or the
/// refusal that names the limit. What is held over a limit stays: only
/// one more is refused.
pub fn check_under_limit(
    entitlements: &Entitlements,
    limit_name: &'static str,
    count: u64,
) -> Result<(), NeedsEntitlement> {
    refused_unless(count < limit(entitlements, limit_name), limit_name)
}

fn refused_unless(allowed: bool, entitlement: &'static str) -> Result<(), NeedsEntitlement> {
    if allowed {
        Ok(())
    } else {
        Err(NeedsEntitlement { entitlement })
    }
}

/// Whether any grant of the file gives the feature or the limit.
pub fn known(entitlement: &str) -> bool {
    known_in(&GRANTS, entitlement)
}

/// The section of the kind's grant.
fn kind_key(kind: Kind) -> &'static str {
    match kind {
        Kind::Local => "local",
        Kind::Trial => "trial",
        Kind::Full => "free",
    }
}

fn held_by_grants(file: &'static Grants, kind: Kind, grants: &[Grant]) -> Entitlements {
    let keys = std::iter::once(kind_key(kind)).chain(grants.iter().map(|grant| grant.key()));
    let mut entitlements = Entitlements::default();
    for gives in keys.filter_map(|key| file.grants.get(key)) {
        entitlements
            .features
            .extend(gives.features.iter().map(String::as_str));
        for (limit, value) in &gives.limits {
            let held = entitlements.limits.entry(limit.as_str()).or_insert(0);
            *held = (*held).max(*value);
        }
    }
    entitlements
}

fn known_in(file: &Grants, entitlement: &str) -> bool {
    file.grants.values().any(|gives| {
        gives.features.iter().any(|feature| feature == entitlement)
            || gives.limits.contains_key(entitlement)
    })
}

/// What the file must hold beyond parsing: a section for each kind and
/// each `Grant`, no other, and every limit in each kind's grant.
#[cfg(test)]
fn problems(file: &Grants) -> Vec<String> {
    let kinds = [Kind::Local, Kind::Trial, Kind::Full].map(kind_key);
    let expected: BTreeSet<&str> = kinds
        .into_iter()
        .chain(Grant::ALL.map(Grant::key))
        .collect();
    let mut found = Vec::new();
    for key in &expected {
        if !file.grants.contains_key(*key) {
            found.push(format!("no [grants.{key}]"));
        }
    }
    for key in file.grants.keys() {
        if !expected.contains(key.as_str()) {
            found.push(format!("[grants.{key}] is no kind and no Grant"));
        }
    }
    let limits: BTreeSet<&String> = file
        .grants
        .values()
        .flat_map(|gives| gives.limits.keys())
        .collect();
    for key in kinds {
        let Some(gives) = file.grants.get(key) else {
            continue;
        };
        for limit in &limits {
            if !gives.limits.contains_key(*limit) {
                found.push(format!("[grants.{key}] has no {limit}"));
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(text: &str) -> &'static Grants {
        Box::leak(Box::new(
            toml::from_str(text).expect("the test's file parses"),
        ))
    }

    const EXAMPLE: &str = r#"
        [grants.local]
        features = []
        limits = { "example:communities:max" = 1 }
        [grants.trial]
        features = []
        limits = { "example:communities:max" = 3 }
        [grants.free]
        features = []
        limits = { "example:communities:max" = 3 }
        [grants.single_user_subscription]
        features = ["example:posts:scheduled", "example:tickets:priority"]
        limits = { "example:communities:max" = 50 }
        [grants.license]
        features = ["example:posts:scheduled"]
        limits = { "example:communities:max" = 2 }
        [grants.credits]
        features = []
        limits = {}
    "#;

    #[test]
    fn entitlements_the_file_parses_and_has_each_kind_and_grant() {
        assert_eq!(problems(&GRANTS), Vec::<String>::new());
        assert_eq!(problems(parsed(EXAMPLE)), Vec::<String>::new());
    }

    #[test]
    fn entitlements_a_file_missing_a_grant_or_a_kinds_limit_has_problems() {
        let file = parsed(
            r#"
            [grants.local]
            features = []
            limits = {}
            [grants.free]
            features = []
            limits = { "example:communities:max" = 3 }
            [grants.pro]
            features = []
            limits = {}
            "#,
        );
        let found = problems(file);
        assert!(found.contains(&"no [grants.trial]".to_string()));
        assert!(found.contains(&"no [grants.license]".to_string()));
        assert!(found.contains(&"[grants.pro] is no kind and no Grant".to_string()));
        assert!(found.contains(&"[grants.local] has no example:communities:max".to_string()));
    }

    #[test]
    fn entitlements_a_person_holds_the_union_of_their_kind_and_their_grants() {
        let file = parsed(EXAMPLE);
        let free = held_by_grants(file, Kind::Full, &[]);
        assert!(free.features.is_empty());
        assert_eq!(free.limits.get("example:communities:max"), Some(&3));

        let local = held_by_grants(file, Kind::Local, &[]);
        assert_eq!(local.limits.get("example:communities:max"), Some(&1));

        let subscribed = held_by_grants(file, Kind::Full, &[Grant::SingleUserSubscription]);
        assert!(subscribed.features.contains("example:tickets:priority"));
        assert_eq!(subscribed.limits.get("example:communities:max"), Some(&50));

        let licensed = held_by_grants(file, Kind::Full, &[Grant::License]);
        assert!(licensed.features.contains("example:posts:scheduled"));
        assert!(!licensed.features.contains("example:tickets:priority"));
        assert_eq!(
            licensed.limits.get("example:communities:max"),
            Some(&3),
            "the highest limit, not the grant's own"
        );

        let both = held_by_grants(
            file,
            Kind::Full,
            &[Grant::License, Grant::SingleUserSubscription],
        );
        assert_eq!(both.features.len(), 2, "a feature two grants give is one");
        assert_eq!(both.limits.get("example:communities:max"), Some(&50));
    }

    #[test]
    fn entitlements_the_pages_read_features_and_limits() {
        let held = held_by_grants(parsed(EXAMPLE), Kind::Full, &[Grant::License]);
        assert_eq!(
            serde_json::to_value(&held).expect("serialized"),
            serde_json::json!({
                "features": ["example:posts:scheduled"],
                "limits": { "example:communities:max": 3 },
            })
        );
    }

    #[test]
    fn entitlements_a_device_trusts_a_grant_until_its_end_and_the_grace() {
        let now = now();
        let row = |key: &str, ends_at: Option<DateTime<Utc>>| UserProductGrant {
            id: uuid::Uuid::now_v7(),
            user_id: uuid::Uuid::now_v7(),
            product_grant: key.to_string(),
            ends_at,
            inserted_at: now,
            updated_at: now,
            version: 1,
            global_sync_version: None,
            deleted_at: None,
            deleted_by_id: None,
        };
        let ended = now - Duration::hours(2);
        let rows = [
            row("single_user_subscription", Some(ended)),
            row("license", None),
            row("renamed_since", None),
        ];
        assert_eq!(
            held(&rows, Role::Device, now, Duration::zero()),
            [Grant::License]
        );
        assert_eq!(
            held(&rows, Role::Device, now, Duration::hours(3)),
            [Grant::SingleUserSubscription, Grant::License]
        );
        assert_eq!(
            held(&rows, Role::Server, now, Duration::zero()),
            [Grant::SingleUserSubscription, Grant::License],
            "the server follows the stores"
        );
        assert_eq!(GRANTS.device_grace_hours, 0, "none unless an app sets one");
    }

    #[test]
    fn entitlements_known_strings_are_the_files() {
        let file = parsed(EXAMPLE);
        assert!(known_in(file, "example:posts:scheduled"));
        assert!(known_in(file, "example:communities:max"));
        assert!(!known_in(file, "example:posts:schedule"));
    }

    #[test]
    fn entitlements_no_string_is_both_an_entitlement_and_a_permission() {
        let both: Vec<&str> = GRANTS
            .grants
            .values()
            .flat_map(|gives| {
                gives
                    .features
                    .iter()
                    .chain(gives.limits.keys())
                    .map(String::as_str)
            })
            .filter(|entitlement| crate::permissions::known(entitlement))
            .collect();
        assert!(both.is_empty(), "in both files: {both:?}");
    }
}
