//! Arc's required step on a desktop that runs its own server: the
//! person makes the server's first account, with an email and a password
//! they can log in with again, see `app::first_account`. The device's
//! answer to `first_account` says whether the server has an account:
//! `Granted` when it has, `NotAsked` when it has none, and not applicable
//! where the app runs no server, so the step is left out there.

use crate::setup_guide::{Check, Context, DeviceFact, Scope, StepDefinition};

pub const KEY: &str = "first_account";

pub fn step(context: &Context) -> Option<StepDefinition> {
    let check = match context.device.get(KEY) {
        DeviceFact::Granted => Check::Done,
        DeviceFact::Denied | DeviceFact::NotAsked => Check::NotDone,
        DeviceFact::NotApplicable => return None,
    };
    Some(StepDefinition {
        key: KEY,
        required: true,
        scope: Scope::Device,
        check,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::setup_guide::{DeviceFacts, Moment, Platform, Progress};

    fn context(fact: Option<DeviceFact>) -> Context {
        let mut device = DeviceFacts::default();
        if let Some(fact) = fact {
            device.0.insert(KEY.to_string(), fact);
        }
        Context {
            moment: Moment::AppOpened,
            platform: Platform::Desktop,
            deployment: None,
            user: None,
            community_id: None,
            progress: Progress::default(),
            device,
        }
    }

    #[test]
    fn setup_guide_first_account_step_is_required_until_the_server_has_an_account() {
        let none = step(&context(Some(DeviceFact::NotAsked))).expect("a step");
        assert!(none.required);
        assert_eq!(none.check, Check::NotDone);
        let some = step(&context(Some(DeviceFact::Granted))).expect("a step");
        assert_eq!(some.check, Check::Done);
        assert_eq!(step(&context(None)), None, "no server, no step");
    }
}
