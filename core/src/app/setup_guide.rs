//! The app's setup guide, see `setup_guide`: the steps it has and when
//! it opens. A step is a `StepDefinition`, listed by `steps` in order;
//! `setup_guide::get` gives each its status and puts the required ones
//! first. The template's two steps are examples, `welcome_step` and
//! `notifications_step`, on the desktop and the phone; an app replaces them,
//! and with no steps the guide never opens.

pub mod first_account_step;
pub mod notifications_step;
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
        welcome_step::step(context),
        notifications_step::step(context),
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
    use crate::setup_guide::{self, DeviceFacts, Progress, StepStatus};

    fn context(moment: Moment, platform: Platform) -> Context {
        Context {
            moment,
            platform,
            deployment: None,
            user: None,
            community_id: None,
            progress: Progress::default(),
            device: DeviceFacts::default(),
        }
    }

    #[tokio::test]
    async fn setup_guide_examples_open_at_start_until_done_and_never_on_the_web() {
        let guide = setup_guide::get(&context(Moment::AppOpened, Platform::Desktop))
            .await
            .expect("the guide");
        assert!(guide.shown);
        let keys: Vec<_> = guide.steps.iter().map(|step| step.key).collect();
        assert_eq!(keys, ["welcome"], "no notifications on the desktop");

        let mut done = context(Moment::AppOpened, Platform::Desktop);
        done.progress = Progress {
            device: [(
                welcome_step::KEY.to_string(),
                setup_guide::StoredStep {
                    status: setup_guide::StoredStatus::Done,
                    updated_at: chrono::Utc::now(),
                },
            )]
            .into(),
            account: Default::default(),
        };
        let guide = setup_guide::get(&done).await.expect("the guide");
        assert_eq!(guide.steps[0].status, StepStatus::Done);
        assert!(!guide.shown);
        done.moment = Moment::SettingsPage;
        assert!(setup_guide::get(&done).await.expect("the guide").shown);

        for moment in [Moment::AppOpened, Moment::SettingsPage] {
            let guide = setup_guide::get(&context(moment, Platform::Web))
                .await
                .expect("the guide");
            assert!(!guide.shown);
            assert!(guide.steps.is_empty());
        }
    }
}
