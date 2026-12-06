// The app's setup guide steps: the component of each step that
// core/src/app/setup_guide.rs lists, by its key. Every app edits this
// list. A step's component gets `step`, the step with its status,
// `moment`, what the guide was opened at, and `onchange`, which asks
// for the guide again after the step's action, such as asking for a
// permission. It shows its own title and text; the guide's page draws
// the dots and the buttons around it. The template's example steps,
// WelcomeStep and NotificationsStep, are kept but not listed. See
// docs/design/setup-guide.md.
import FirstAccountStep from "./FirstAccountStep.svelte";
import PhoneSignInStep from "./PhoneSignInStep.svelte";
import RepositoryDirectoriesStep from "./RepositoryDirectoriesStep.svelte";

/** @type {Record<string, import("svelte").Component<any>>} */
export const SETUP_STEPS = {
  first_account: FirstAccountStep,
  repository_directories: RepositoryDirectoriesStep,
  phone_sign_in: PhoneSignInStep,
};
