//! An example step: a welcome, with nothing to check, so it is done once
//! the person presses Next. Skippable, and the device's, so it shows
//! once on a device, before anyone signs in.

use crate::setup_guide::{Check, Context, Scope, StepDefinition};

pub const KEY: &str = "welcome";

pub fn step(_context: &Context) -> Option<StepDefinition> {
    Some(StepDefinition {
        key: KEY,
        required: false,
        scope: Scope::Device,
        check: Check::Unchecked,
    })
}
