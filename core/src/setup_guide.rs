//! The setup guide: the steps that get the app ready on a device, and
//! whether to open them now, see `docs/design/setup-guide.md`. The app
//! lists its steps and decides when the guide shows, in
//! `app::setup_guide`; this module gives each step its status from its
//! check and the stored progress, puts the required steps first, and
//! answers every caller the same way, `get`.
//!
//! What only the operating system knows, such as a permission, arrives
//! as `DeviceFacts`, asked by the Tauri app before it calls here. What
//! the person chose, a skip or a step with nothing to check, arrives as
//! `Progress`, stored by the device.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

use crate::app;
use crate::app::users::Kind;
use crate::data::app_users::User;
use crate::deployment::Deployment;

/// The error of an app's own step, as `get` passes it on.
pub type StepFailure = Box<dyn std::error::Error + Send + Sync>;

#[derive(Debug, Error)]
pub enum SetupGuideError {
    #[error(transparent)]
    Step(StepFailure),
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
}

/// When the guide is asked about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Moment {
    /// The app's first page since it started, before anyone may be
    /// signed in.
    AppOpened,
    /// After a sign-in, a sign-up, a local user, a trial, or a switch of
    /// accounts.
    SignedIn,
    /// The settings page, deciding whether it links to the guide.
    SettingsPage,
    /// A page asking whether the required steps are done, see
    /// `SetupGuide::required_pending`.
    RequiredCheck,
}

/// Where the pages run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Platform {
    Desktop,
    Phone,
    Web,
}

/// The person signed in, and what kind of user they are.
#[derive(Clone, Debug)]
pub struct CurrentUser {
    pub user: User,
    pub kind: Kind,
}

/// Everything the app's steps and its decision see.
#[derive(Clone, Debug)]
pub struct Context {
    pub moment: Moment,
    pub platform: Platform,
    /// The signed-in account's database; none on a device where nobody
    /// is signed in yet.
    pub deployment: Option<Deployment>,
    pub user: Option<CurrentUser>,
    pub community_id: Option<Uuid>,
    pub progress: Progress,
    pub device: DeviceFacts,
}

/// The answer to one question only the operating system can answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceFact {
    Granted,
    Denied,
    NotAsked,
    /// The question does not apply here, such as any question on the web.
    NotApplicable,
}

/// The Tauri app's answers, by the question's name. The web has none.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceFacts(pub BTreeMap<String, DeviceFact>);

impl DeviceFacts {
    /// The answer to a question, `NotApplicable` when it was not asked.
    pub fn get(&self, name: &str) -> DeviceFact {
        self.0
            .get(name)
            .copied()
            .unwrap_or(DeviceFact::NotApplicable)
    }
}

/// Whose a step's stored progress is: the device's, for every account
/// on it, such as a permission; or the signed-in account's on this
/// device.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    Device,
    Account,
}

/// What the person did with a step, as stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StoredStatus {
    /// Marked done, for a step with nothing to check.
    Done,
    Skipped,
}

/// One step's stored progress.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredStep {
    pub status: StoredStatus,
    pub updated_at: DateTime<Utc>,
}

/// The stored progress of each step, by its key, in each scope.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Progress {
    pub device: BTreeMap<String, StoredStep>,
    pub account: BTreeMap<String, StoredStep>,
}

impl Progress {
    /// A step's stored progress, if any.
    pub fn get(&self, key: &str, scope: Scope) -> Option<&StoredStep> {
        match scope {
            Scope::Device => self.device.get(key),
            Scope::Account => self.account.get(key),
        }
    }
}

/// What a step's own check says of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Check {
    Done,
    NotDone,
    /// Nothing to check, such as a welcome: the stored progress decides.
    Unchecked,
}

/// A step as the app lists it, before its status is known.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StepDefinition {
    /// Its name, in the URL and for the page's component.
    pub key: &'static str,
    pub required: bool,
    pub scope: Scope,
    pub check: Check,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepStatus {
    Pending,
    Done,
    Skipped,
}

/// A step with its status.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Step {
    pub key: &'static str,
    pub required: bool,
    pub scope: Scope,
    /// Whether it has a check of its own. Next marks one without as
    /// done, and skips a skippable one with a check not yet done.
    pub checked: bool,
    pub status: StepStatus,
}

impl Step {
    /// The step's status from its check and its stored progress. A check
    /// wins over what was stored, so a permission taken back is pending
    /// again. A required step is never skipped.
    pub fn of(definition: StepDefinition, progress: &Progress) -> Step {
        let stored = progress
            .get(definition.key, definition.scope)
            .map(|stored| stored.status);
        let skipped = !definition.required && stored == Some(StoredStatus::Skipped);
        let status = match definition.check {
            Check::Done => StepStatus::Done,
            Check::Unchecked if stored == Some(StoredStatus::Done) => StepStatus::Done,
            Check::NotDone | Check::Unchecked if skipped => StepStatus::Skipped,
            Check::NotDone | Check::Unchecked => StepStatus::Pending,
        };
        Step {
            key: definition.key,
            required: definition.required,
            scope: definition.scope,
            checked: definition.check != Check::Unchecked,
            status,
        }
    }

    pub fn is_pending(&self) -> bool {
        self.status == StepStatus::Pending
    }
}

/// The answer to every caller: whether the guide opens at this moment,
/// its steps in order, and the keys of the required steps not done.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SetupGuide {
    pub shown: bool,
    pub steps: Vec<Step>,
    pub required_pending: Vec<&'static str>,
}

/// The guide at this moment: the app's steps, each with its status, the
/// required ones first, and the app's decision whether it shows.
pub async fn get(context: &Context) -> Result<SetupGuide, SetupGuideError> {
    let definitions = app::setup_guide::steps(context).await?;
    Ok(SetupGuide::of(definitions, &context.progress, |steps| {
        app::setup_guide::shown(context, steps)
    }))
}

impl SetupGuide {
    /// The guide of the steps listed: each with its status, the
    /// required ones first, whether it shows by `shown`, and the
    /// required steps not done.
    pub fn of(
        definitions: Vec<StepDefinition>,
        progress: &Progress,
        shown: impl FnOnce(&[Step]) -> bool,
    ) -> SetupGuide {
        let steps = ordered(
            definitions
                .into_iter()
                .map(|definition| Step::of(definition, progress))
                .collect(),
        );
        let shown = shown(&steps);
        let required_pending = required_pending(&steps).map(|step| step.key).collect();
        SetupGuide {
            shown,
            steps,
            required_pending,
        }
    }
}

/// The steps with the required ones first, each group in its own order.
pub fn ordered(steps: Vec<Step>) -> Vec<Step> {
    let (required, skippable): (Vec<Step>, Vec<Step>) =
        steps.into_iter().partition(|step| step.required);
    required.into_iter().chain(skippable).collect()
}

/// The required steps not done, in order.
pub fn required_pending(steps: &[Step]) -> impl Iterator<Item = &Step> {
    steps
        .iter()
        .filter(|step| step.required && step.is_pending())
}

pub fn any_required_pending(steps: &[Step]) -> bool {
    required_pending(steps).next().is_some()
}

pub fn any_pending(steps: &[Step]) -> bool {
    steps.iter().any(Step::is_pending)
}

/// The first pending step after the one keyed `after`, or from the
/// start when `after` is none.
pub fn next_pending<'a>(steps: &'a [Step], after: Option<&str>) -> Option<&'a Step> {
    let start = match after {
        Some(key) => steps.iter().position(|step| step.key == key)? + 1,
        None => 0,
    };
    steps[start..].iter().find(|step| step.is_pending())
}

/// Whether the step was skipped before a time, for an app that offers a
/// skipped step again after a while.
pub fn skipped_before(progress: &Progress, key: &str, scope: Scope, time: DateTime<Utc>) -> bool {
    progress
        .get(key, scope)
        .is_some_and(|stored| stored.status == StoredStatus::Skipped && stored.updated_at < time)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;

    fn definition(key: &'static str, required: bool, check: Check) -> StepDefinition {
        StepDefinition {
            key,
            required,
            scope: Scope::Device,
            check,
        }
    }

    fn step(key: &'static str, required: bool, status: StepStatus) -> Step {
        Step {
            key,
            required,
            scope: Scope::Device,
            checked: true,
            status,
        }
    }

    fn stored(key: &str, status: StoredStatus, updated_at: DateTime<Utc>) -> Progress {
        let mut progress = Progress::default();
        progress
            .device
            .insert(key.to_string(), StoredStep { status, updated_at });
        progress
    }

    #[test]
    fn setup_guide_step_status_from_check_and_progress() {
        let now = Utc::now();
        let none = Progress::default();
        let done = stored("a", StoredStatus::Done, now);
        let skipped = stored("a", StoredStatus::Skipped, now);
        let cases = [
            (Check::Done, false, &none, StepStatus::Done),
            (Check::Done, false, &skipped, StepStatus::Done),
            (Check::NotDone, false, &none, StepStatus::Pending),
            (Check::NotDone, false, &done, StepStatus::Pending),
            (Check::NotDone, false, &skipped, StepStatus::Skipped),
            (Check::NotDone, true, &skipped, StepStatus::Pending),
            (Check::Unchecked, false, &none, StepStatus::Pending),
            (Check::Unchecked, true, &done, StepStatus::Done),
            (Check::Unchecked, false, &skipped, StepStatus::Skipped),
            (Check::Unchecked, true, &skipped, StepStatus::Pending),
        ];
        for (check, required, progress, status) in cases {
            let step = Step::of(definition("a", required, check), progress);
            assert_eq!(step.status, status, "{check:?} required {required}");
            assert_eq!(step.checked, check != Check::Unchecked);
        }
    }

    #[test]
    fn setup_guide_step_progress_by_scope() {
        let progress = stored("a", StoredStatus::Done, Utc::now());
        let mut account = definition("a", false, Check::Unchecked);
        account.scope = Scope::Account;
        assert_eq!(Step::of(account, &progress).status, StepStatus::Pending);
    }

    #[test]
    fn setup_guide_ordered_puts_required_first_keeping_order() {
        let steps = vec![
            step("a", false, StepStatus::Pending),
            step("b", true, StepStatus::Pending),
            step("c", false, StepStatus::Done),
            step("d", true, StepStatus::Done),
        ];
        let keys: Vec<_> = ordered(steps).iter().map(|step| step.key).collect();
        assert_eq!(keys, ["b", "d", "a", "c"]);
    }

    #[test]
    fn setup_guide_pending_helpers() {
        let steps = [
            step("a", true, StepStatus::Done),
            step("b", true, StepStatus::Pending),
            step("c", false, StepStatus::Skipped),
            step("d", false, StepStatus::Pending),
        ];
        let required: Vec<_> = required_pending(&steps).map(|step| step.key).collect();
        assert_eq!(required, ["b"]);
        assert!(any_required_pending(&steps));
        assert!(any_pending(&steps));
        assert_eq!(next_pending(&steps, None).map(|step| step.key), Some("b"));
        assert_eq!(
            next_pending(&steps, Some("b")).map(|step| step.key),
            Some("d")
        );
        assert_eq!(next_pending(&steps, Some("d")), None);
        assert_eq!(next_pending(&steps, Some("missing")), None);

        let done = [
            step("a", true, StepStatus::Done),
            step("c", false, StepStatus::Skipped),
        ];
        assert!(!any_required_pending(&done));
        assert!(!any_pending(&done));
    }

    #[test]
    fn setup_guide_skipped_before() {
        let now = Utc::now();
        let skipped = stored("a", StoredStatus::Skipped, now - Duration::days(31));
        assert!(skipped_before(
            &skipped,
            "a",
            Scope::Device,
            now - Duration::days(30)
        ));
        assert!(!skipped_before(
            &skipped,
            "a",
            Scope::Device,
            now - Duration::days(32)
        ));
        assert!(!skipped_before(&skipped, "a", Scope::Account, now));
        let done = stored("a", StoredStatus::Done, now - Duration::days(31));
        assert!(!skipped_before(&done, "a", Scope::Device, now));
    }

    #[test]
    fn setup_guide_device_facts_not_asked_are_not_applicable() {
        let mut facts = DeviceFacts::default();
        facts
            .0
            .insert("notifications".to_string(), DeviceFact::Denied);
        assert_eq!(facts.get("notifications"), DeviceFact::Denied);
        assert_eq!(facts.get("git_installed"), DeviceFact::NotApplicable);
    }

    #[test]
    fn setup_guide_of_steps_listed_orders_them_and_finds_the_required_pending() {
        let mut progress = stored("intro", StoredStatus::Done, Utc::now());
        progress.device.insert(
            "theme".to_string(),
            StoredStep {
                status: StoredStatus::Skipped,
                updated_at: Utc::now(),
            },
        );
        let definitions = vec![
            definition("intro", false, Check::Unchecked),
            definition("theme", false, Check::NotDone),
            definition("account", true, Check::NotDone),
            definition("permission", true, Check::Done),
            definition("folder", true, Check::NotDone),
            definition("tips", false, Check::NotDone),
        ];
        let guide = SetupGuide::of(definitions, &progress, |steps| {
            assert_eq!(steps.len(), 6, "shown sees every step");
            any_required_pending(steps)
        });
        let statuses: Vec<_> = guide
            .steps
            .iter()
            .map(|step| (step.key, step.status))
            .collect();
        assert_eq!(
            statuses,
            [
                ("account", StepStatus::Pending),
                ("permission", StepStatus::Done),
                ("folder", StepStatus::Pending),
                ("intro", StepStatus::Done),
                ("theme", StepStatus::Skipped),
                ("tips", StepStatus::Pending),
            ]
        );
        assert!(guide.shown);
        assert_eq!(guide.required_pending, ["account", "folder"]);

        let none = SetupGuide::of(vec![], &progress, |_| false);
        assert!(!none.shown);
        assert!(none.steps.is_empty() && none.required_pending.is_empty());
    }
}
