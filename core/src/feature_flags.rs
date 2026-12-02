//! Feature flags: new code turned on for some people first, then for
//! everyone, then deleted, see "Feature flags" in
//! `docs/design/permissions.md`. They are the `feature_flags` of the
//! server's settings, so a device has the same definitions and answers
//! the same, offline too. A flag is on when any of its rules matches.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

/// Every flag by its key, named for the app whose code it turns on,
/// `app_comments_threads`.
pub type FeatureFlags = BTreeMap<String, FeatureFlag>;

/// Who one flag is on for. Any rule may be left out.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FeatureFlag {
    /// Pilot accounts.
    pub user_ids: Vec<Uuid>,
    /// Pilot communities: on for anyone working in one.
    pub community_ids: Vec<Uuid>,
    /// The share of users it is on for, 0 to 100, the same users on every
    /// device: by a hash of the key and the user's id.
    pub percent: u8,
    /// Launched: on for everyone. Deleting the flag comes next.
    pub everyone: bool,
}

/// Whether the flag is on for the user in the community they work in.
/// A key the settings do not have is off, so a device ignores a flag it
/// was not built with.
pub fn enabled(flags: &FeatureFlags, key: &str, user_id: Uuid, community_id: Option<Uuid>) -> bool {
    flags
        .get(key)
        .is_some_and(|flag| matches(flag, key, user_id, community_id))
}

/// The keys of the flags on for the user in the community, for the pages.
pub fn list_enabled(
    flags: &FeatureFlags,
    user_id: Uuid,
    community_id: Option<Uuid>,
) -> Vec<String> {
    flags
        .iter()
        .filter(|(key, flag)| matches(flag, key, user_id, community_id))
        .map(|(key, _)| key.clone())
        .collect()
}

fn matches(flag: &FeatureFlag, key: &str, user_id: Uuid, community_id: Option<Uuid>) -> bool {
    flag.everyone
        || flag.user_ids.contains(&user_id)
        || community_id.is_some_and(|id| flag.community_ids.contains(&id))
        || bucket(key, user_id) < u64::from(flag.percent)
}

/// The user's place, 0 to 99, for the flag: the same on every device,
/// and different from flag to flag, so one flag's first users are not
/// every flag's.
fn bucket(key: &str, user_id: Uuid) -> u64 {
    let digest = Sha256::digest(format!("{key}:{user_id}"));
    let mut first = [0u8; 8];
    first.copy_from_slice(&digest[..8]);
    u64::from_be_bytes(first) % 100
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn feature_flags_are_on_by_any_rule_and_off_for_an_unknown_key() {
        let alice = Uuid::now_v7();
        let bob = Uuid::now_v7();
        let gardening = Uuid::now_v7();
        let flags = FeatureFlags::from([
            (
                "pilot".to_string(),
                FeatureFlag {
                    user_ids: vec![alice],
                    community_ids: vec![gardening],
                    ..FeatureFlag::default()
                },
            ),
            (
                "launched".to_string(),
                FeatureFlag {
                    everyone: true,
                    ..FeatureFlag::default()
                },
            ),
            ("off".to_string(), FeatureFlag::default()),
        ]);
        assert!(enabled(&flags, "pilot", alice, None));
        assert!(!enabled(&flags, "pilot", bob, None));
        assert!(
            enabled(&flags, "pilot", bob, Some(gardening)),
            "in a pilot community"
        );
        assert!(enabled(&flags, "launched", bob, None));
        assert!(!enabled(&flags, "off", alice, Some(gardening)));
        assert!(!enabled(&flags, "unknown", alice, None));
        assert_eq!(list_enabled(&flags, alice, None), ["launched", "pilot"]);
    }

    #[test]
    fn feature_flags_percent_is_stable_and_keeps_who_had_it_as_it_widens() {
        let flag = |percent| {
            FeatureFlags::from([(
                "half".to_string(),
                FeatureFlag {
                    percent,
                    ..FeatureFlag::default()
                },
            )])
        };
        let users: Vec<Uuid> = (0..2_000).map(|_| Uuid::now_v7()).collect();
        let on = |flags: &FeatureFlags| {
            users
                .iter()
                .filter(|user| enabled(flags, "half", **user, None))
                .count()
        };
        assert_eq!(on(&flag(0)), 0);
        assert_eq!(on(&flag(100)), users.len());
        let half = on(&flag(50));
        assert!((800..1_200).contains(&half), "{half} of 2000");
        assert_eq!(on(&flag(50)), half, "the same users each time");
        assert!(
            users
                .iter()
                .all(|user| !enabled(&flag(50), "half", *user, None)
                    || enabled(&flag(60), "half", *user, None)),
            "widening keeps who had it"
        );
    }
}
