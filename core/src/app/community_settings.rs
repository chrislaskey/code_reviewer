//! The keys of a community's settings: what its admins choose for it,
//! kept on its row and synced with it, see "Community settings" in
//! `docs/design/permissions.md`. Each key has the value a community has
//! when its settings leave it out. A key never changes type; a new
//! meaning is a new key. The template has none yet: every app edits this
//! list to add its own, and checks one where it applies, beside the
//! permissions, `community.settings.members_invite && ...`.

use serde::{Deserialize, Serialize};

/// A community's settings, each key with the value it has when left out.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CommunitySettings {}
