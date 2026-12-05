<!-- An example step, notifications (core/src/app/setup_guide/notifications_step.rs),
     on an iPhone: asks the person's permission, then gives the server
     this phone's push token, and asks for the guide again, so the step
     shows as done once allowed. Open Settings is always there, for
     someone who turned notifications off, whom iOS no longer asks. -->
<script>
  import { t } from "ttag";
  import { accountsPushTokensUpdate, notificationsSettingsOpen } from "../../lib/core/index.js";
  import { errorMessageOf } from "../../lib/error_message.js";
  import { Button, ErrorMessage, Heading, Text } from "../../lib/components/index.js";

  /** @type {{ step: import("../../lib/core/tauri-commands.js").SetupGuideStep, moment: string, onchange: () => Promise<void> }} */
  let { step, onchange } = $props();
  let error = $state("");
  let asking = $state(false);

  async function allow() {
    asking = true;
    error = "";
    try {
      await accountsPushTokensUpdate();
    } catch (problem) {
      error = errorMessageOf(problem);
    } finally {
      asking = false;
    }
    await onchange();
  }

  async function settingsOpen() {
    error = "";
    try {
      await notificationsSettingsOpen();
    } catch (problem) {
      error = errorMessageOf(problem);
    }
  }
</script>

<Heading level={1}>{t`Notifications`}</Heading>
<Text>{t`Get notified of what happens in your communities, even when the app is closed.`}</Text>
{#if step.status === "done"}
  <Text tone="muted">{t`Notifications are on.`}</Text>
{:else}
  <div><Button variant="primary" onclick={allow} disabled={asking}>{t`Allow notifications`}</Button></div>
{/if}
<Text tone="muted" size="sm">{t`If you turned them off before, turn them on in Settings.`}</Text>
<div><Button onclick={settingsOpen}>{t`Open Settings`}</Button></div>
<ErrorMessage message={error} />
