//! What a product gives, by its price's lookup key: `Grant`, which the
//! catalog sells by, `products`, and which entitlements are given by, see
//! `docs/design/entitlements.md`. A device holds no catalog but works out
//! entitlements, so this builds without the `stripe` feature. An app
//! renames and inserts its own grants here, each with its section in
//! `core/entitlements.toml`.

use serde::{Deserialize, Serialize};

/// What a price gives the user who pays it, by its lookup key. No
/// feature needs one yet: these are placeholders, for a fork to rename.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Grant {
    /// `single_user_monthly`, `single_user_yearly`
    SingleUserSubscription,
    /// `license`
    License,
    /// `credits`
    Credits,
}

/// A plan is paid every month or year; a one-time product once.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProductKind {
    Plan,
    OneTime,
}

impl Grant {
    pub const ALL: [Grant; 3] = [
        Grant::SingleUserSubscription,
        Grant::License,
        Grant::Credits,
    ];

    /// Its name in `core/entitlements.toml`, as it is serialized.
    pub fn key(self) -> &'static str {
        match self {
            Grant::SingleUserSubscription => "single_user_subscription",
            Grant::License => "license",
            Grant::Credits => "credits",
        }
    }

    /// The grant with the key, `Grant::key`; none for a key the code no
    /// longer knows.
    pub fn from_key(key: &str) -> Option<Grant> {
        Grant::ALL.into_iter().find(|grant| grant.key() == key)
    }

    pub fn from_lookup_key(lookup_key: &str) -> Option<Grant> {
        match lookup_key {
            "single_user_monthly" | "single_user_yearly" => Some(Grant::SingleUserSubscription),
            "license" => Some(Grant::License),
            "credits" => Some(Grant::Credits),
            _ => None,
        }
    }

    pub fn kind(self) -> ProductKind {
        match self {
            Grant::SingleUserSubscription => ProductKind::Plan,
            Grant::License | Grant::Credits => ProductKind::OneTime,
        }
    }

    /// Whether a one-time product can be bought again by someone who
    /// has it. Once, unless the grant says otherwise.
    pub fn is_repeatable(self) -> bool {
        matches!(self, Grant::Credits)
    }

    /// Days a plan is free before its first payment, Stripe's trial.
    pub fn free_days(self) -> Option<u32> {
        None
    }
}
