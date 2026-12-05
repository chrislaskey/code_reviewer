//! An example step: notifications allowed, from the device's answer to
//! `notifications`, which only an iPhone gives, see
//! `docs/design/notifications.md`. For someone signed up, since the
//! phone's push token goes to their account. Skippable.

use crate::app::users::Kind;
use crate::setup_guide::{Check, Context, DeviceFact, Scope, StepDefinition};

pub const KEY: &str = "notifications";

pub fn step(context: &Context) -> Option<StepDefinition> {
    let signed_up = context
        .user
        .as_ref()
        .is_some_and(|current| current.kind == Kind::Full);
    let check = match context.device.get(KEY) {
        DeviceFact::Granted => Check::Done,
        DeviceFact::Denied | DeviceFact::NotAsked => Check::NotDone,
        DeviceFact::NotApplicable => return None,
    };
    signed_up.then_some(StepDefinition {
        key: KEY,
        required: false,
        scope: Scope::Device,
        check,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::users::Kind;
    use crate::data::app_users::User;
    use crate::setup_guide::{CurrentUser, DeviceFacts, Moment, Platform, Progress};

    fn context(fact: Option<DeviceFact>, kind: Option<Kind>) -> Context {
        let mut device = DeviceFacts::default();
        if let Some(fact) = fact {
            device.0.insert(KEY.to_string(), fact);
        }
        let now = chrono::Utc::now();
        Context {
            moment: Moment::AppOpened,
            platform: Platform::Phone,
            deployment: None,
            user: kind.map(|kind| CurrentUser {
                user: User {
                    id: uuid::Uuid::now_v7(),
                    name: "Alice".to_string(),
                    inserted_at: now,
                    updated_at: now,
                    version: 1,
                    global_sync_version: None,
                    deleted_at: None,
                    deleted_by_id: None,
                    avatar_url: None,
                },
                kind,
            }),
            community_id: None,
            progress: Progress::default(),
            device,
        }
    }

    #[test]
    fn setup_guide_notifications_step_from_the_phone_for_someone_signed_up() {
        let full = Some(Kind::Full);
        let granted = step(&context(Some(DeviceFact::Granted), full)).expect("a step");
        assert_eq!(granted.check, Check::Done);
        let asked = step(&context(Some(DeviceFact::NotAsked), full)).expect("a step");
        assert_eq!(asked.check, Check::NotDone);
        let denied = step(&context(Some(DeviceFact::Denied), full)).expect("a step");
        assert_eq!(denied.check, Check::NotDone);
        assert_eq!(step(&context(None, full)), None, "no answer, no step");
        assert_eq!(
            step(&context(Some(DeviceFact::NotAsked), Some(Kind::Local))),
            None
        );
        assert_eq!(step(&context(Some(DeviceFact::NotAsked), None)), None);
    }
}
