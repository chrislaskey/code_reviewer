//! The app's setup guide, see `setup_guide`: the steps it has and when
//! it opens. A step is a `StepDefinition`, listed by `steps` in order;
//! `setup_guide::get` gives each its status and puts the required ones
//! first. With no steps, the guide never opens.

use crate::setup_guide::{Context, SetupGuideError, Step, StepDefinition};

/// The steps that apply in this context, in order.
pub async fn steps(_context: &Context) -> Result<Vec<StepDefinition>, SetupGuideError> {
    Ok(vec![])
}

/// Whether the guide opens at the context's moment; at the settings
/// page, whether it links to the guide.
pub fn shown(_context: &Context, _steps: &[Step]) -> bool {
    false
}
