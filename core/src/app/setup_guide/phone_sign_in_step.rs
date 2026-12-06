//! Arc's skippable step on a desktop that runs its own server: the QR
//! code a phone signs in to that server with, see
//! `docs/plans/phone-sign-in-qr-code.md`. The device's answer to
//! `phone_sign_in` is applicable only where the app runs a server. It
//! has nothing to check, so Next marks it done.

use crate::setup_guide::{Check, Context, DeviceFact, Scope, StepDefinition};

pub const KEY: &str = "phone_sign_in";

pub fn step(context: &Context) -> Option<StepDefinition> {
    if context.device.get(KEY) == DeviceFact::NotApplicable {
        return None;
    }
    Some(StepDefinition {
        key: KEY,
        required: false,
        scope: Scope::Device,
        check: Check::Unchecked,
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
    fn setup_guide_phone_sign_in_step_is_skippable_with_nothing_to_check() {
        let step_shown = step(&context(Some(DeviceFact::NotAsked))).expect("a step");
        assert!(!step_shown.required);
        assert_eq!(step_shown.scope, Scope::Device);
        assert_eq!(step_shown.check, Check::Unchecked);
        assert_eq!(step(&context(None)), None, "no server, no step");
    }
}
