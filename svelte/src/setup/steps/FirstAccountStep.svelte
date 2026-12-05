<!-- Arc's required step on a desktop that runs its own server
     (core/src/app/setup_guide/first_account_step.rs): the person makes the
     server's first account with an email and a password, which they use to
     log in again, and the device is signed in to it. The email is not
     mailed unless the server has mail turned on. -->
<script>
  import { t } from "ttag";
  import { firstAccountCreate } from "../../lib/core/index.js";
  import { errorMessageOf } from "../../lib/error_message.js";
  import { Button, ErrorMessage, Heading, Input, Text } from "../../lib/components/index.js";

  /** @type {{ step: import("../../lib/core/tauri-commands.js").SetupGuideStep, moment: string, onchange: () => Promise<void> }} */
  let { step, onchange } = $props();
  let email = $state("");
  let password = $state("");
  let passwordAgain = $state("");
  let error = $state("");
  let busy = $state(false);

  /** @param {SubmitEvent} event */
  async function create(event) {
    event.preventDefault();
    busy = true;
    error = "";
    try {
      await firstAccountCreate(email, password, passwordAgain);
      password = "";
      passwordAgain = "";
    } catch (problem) {
      error = errorMessageOf(problem);
    } finally {
      busy = false;
    }
    if (!error) await onchange();
  }
</script>

<Heading level={1}>{t`Create your account`}</Heading>
{#if step.status === "done"}
  <Text tone="muted">{t`Your account is ready.`}</Text>
{:else}
  <Text>{t`This is the first account on this computer's server. Use the email and password to log in again if you are ever logged out.`}</Text>
  <form onsubmit={create} class="flex flex-col gap-3">
    <Input
      bind:value={email}
      type="email"
      autocomplete="email"
      aria-label={t`Email`}
      placeholder={t`Email`}
      required
    />
    <Input
      bind:value={password}
      type="password"
      autocomplete="new-password"
      minlength="12"
      aria-label={t`Password`}
      placeholder={t`Password, 12 characters or more`}
      required
    />
    <Input
      bind:value={passwordAgain}
      type="password"
      autocomplete="new-password"
      minlength="12"
      aria-label={t`Password again`}
      placeholder={t`Password again`}
      required
    />
    <Text tone="muted" size="sm">{t`We don't email you unless you turn on mail for the server.`}</Text>
    <ErrorMessage message={error} />
    <div><Button variant="primary" type="submit" disabled={busy}>{t`Create account`}</Button></div>
  </form>
{/if}
