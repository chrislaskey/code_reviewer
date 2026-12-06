//! Arc's skippable step on a desktop that runs its own server: the person
//! lists the directories new sessions' repositories are picked from, see
//! `sessions::directories`. The device's answer to `repository_directories`
//! says whether any is listed: `Granted` when one is, `NotAsked` when none
//! is, and not applicable where the app runs no server. For someone signed
//! in, since the sessions answer only a signed-in device.

use crate::setup_guide::{Check, Context, DeviceFact, Scope, StepDefinition};

pub const KEY: &str = "repository_directories";

pub fn step(context: &Context) -> Option<StepDefinition> {
    let check = match context.device.get(KEY) {
        DeviceFact::Granted => Check::Done,
        DeviceFact::Denied | DeviceFact::NotAsked => Check::NotDone,
        DeviceFact::NotApplicable => return None,
    };
    context.user.as_ref()?;
    Some(StepDefinition {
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

    fn context(fact: Option<DeviceFact>, signed_in: bool) -> Context {
        let mut device = DeviceFacts::default();
        if let Some(fact) = fact {
            device.0.insert(KEY.to_string(), fact);
        }
        let now = chrono::Utc::now();
        Context {
            moment: Moment::AppOpened,
            platform: Platform::Desktop,
            deployment: None,
            user: signed_in.then(|| CurrentUser {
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
                kind: Kind::Full,
            }),
            community_id: None,
            progress: Progress::default(),
            device,
        }
    }

    #[test]
    fn setup_guide_repository_directories_step_is_skippable_until_one_is_listed() {
        let none = step(&context(Some(DeviceFact::NotAsked), true)).expect("a step");
        assert!(!none.required);
        assert_eq!(none.check, Check::NotDone);
        let listed = step(&context(Some(DeviceFact::Granted), true)).expect("a step");
        assert_eq!(listed.check, Check::Done);
        assert_eq!(step(&context(None, true)), None, "no server, no step");
        assert_eq!(
            step(&context(Some(DeviceFact::NotAsked), false)),
            None,
            "nobody signed in"
        );
    }
}
