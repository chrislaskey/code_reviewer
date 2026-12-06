//! The app's setup guide, see `setup_guide`: the steps it has and when
//! it opens. A step is a `StepDefinition`, listed by `steps` in order;
//! `setup_guide::get` gives each its status and puts the required ones
//! first. Arc's steps are `first_account_step`,
//! `repository_directories_step` and `phone_sign_in_step`, on a desktop
//! that runs its own server;
//! with no steps the guide never opens. The template's
//! example steps, `welcome_step` and `notifications_step`, are kept but
//! not listed.

pub mod first_account_step;
pub mod notifications_step;
pub mod phone_sign_in_step;
pub mod repository_directories_step;
pub mod welcome_step;

use crate::setup_guide::{
    Context, Moment, Platform, SetupGuideError, Step, StepDefinition, any_pending,
};

/// The steps that apply in this context, in order.
pub async fn steps(context: &Context) -> Result<Vec<StepDefinition>, SetupGuideError> {
    if context.platform == Platform::Web {
        return Ok(vec![]);
    }
    Ok([
        first_account_step::step(context),
        repository_directories_step::step(context),
        phone_sign_in_step::step(context),
    ]
    .into_iter()
    .flatten()
    .collect())
}

/// Whether the guide opens at the context's moment; at the settings
/// page, whether it links to the guide. It opens when the app starts or
/// someone signs in while a step is pending, a new one too.
pub fn shown(context: &Context, steps: &[Step]) -> bool {
    match context.moment {
        Moment::AppOpened | Moment::SignedIn => any_pending(steps),
        Moment::SettingsPage => !steps.is_empty(),
        Moment::RequiredCheck => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::setup_guide::{self, DeviceFact, DeviceFacts, Progress};

    fn context(moment: Moment, platform: Platform, server_has_account: bool) -> Context {
        let mut device = DeviceFacts::default();
        let fact = match server_has_account {
            true => DeviceFact::Granted,
            false => DeviceFact::NotAsked,
        };
        device.0.insert(first_account_step::KEY.to_string(), fact);
        Context {
            moment,
            platform,
            deployment: None,
            user: None,
            community_id: None,
            progress: Progress::default(),
            device,
        }
    }

    #[tokio::test]
    async fn setup_guide_has_only_the_first_account_step_and_never_opens_on_the_web() {
        let guide = setup_guide::get(&context(Moment::AppOpened, Platform::Desktop, false))
            .await
            .expect("the guide");
        assert!(guide.shown);
        let keys: Vec<_> = guide.steps.iter().map(|step| step.key).collect();
        assert_eq!(keys, [first_account_step::KEY]);

        let guide = setup_guide::get(&context(Moment::AppOpened, Platform::Desktop, true))
            .await
            .expect("the guide");
        assert!(!guide.shown, "done once the server has an account");

        for moment in [Moment::AppOpened, Moment::SettingsPage] {
            let guide = setup_guide::get(&context(moment, Platform::Web, false))
                .await
                .expect("the guide");
            assert!(!guide.shown);
            assert!(guide.steps.is_empty());
        }
    }
}
