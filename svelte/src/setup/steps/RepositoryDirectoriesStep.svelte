<!-- Arc's skippable step on a desktop that runs its own server
     (core/src/app/setup_guide/repository_directories_step.rs): the person
     lists the directories new sessions' repositories are picked from, in
     the form the settings page has, and the guide is asked for again once
     they are saved, so the step shows as done. -->
<script>
  import { t } from "ttag";
  import SessionsDirectoriesForm from "../../lib/SessionsDirectoriesForm.svelte";
  import { Heading, Text } from "../../lib/components/index.js";

  /** @type {{ step: import("../../lib/core/tauri-commands.js").SetupGuideStep, moment: string, onchange: () => Promise<void> }} */
  let { onchange } = $props();
</script>

<Heading level={1}>{t`Repository directories`}</Heading>
<Text>
  {t`List where your repositories are, for new sessions to pick from: a repository, or a folder of repositories such as ~/code. You can change them later in Settings.`}
</Text>
<SessionsDirectoriesForm onsaved={onchange} />
