<!-- Turning off the email digest from the link in it, at
     /accounts/unsubscribes/new?token=...: open to anyone, as the browser
     may not be signed in. Opening the link changes nothing, since mail
     scanners open links too; the button does. See
     docs/design/notifications.md. -->
<script>
  import { t } from "ttag";
  import { accountsUnsubscribesCreate } from "../../lib/core/index.js";
  import { errorMessageOf } from "../../lib/error_message.js";
  import { Alert, Button, ErrorMessage, Heading, Page, Text } from "../../lib/components/index.js";

  const token = new URLSearchParams(window.location.search).get("token") ?? "";
  let busy = $state(false);
  let done = $state(false);
  let error = $state("");

  async function stop() {
    busy = true;
    error = "";
    try {
      await accountsUnsubscribesCreate(token);
      done = true;
    } catch (problem) {
      error = errorMessageOf(problem);
    } finally {
      busy = false;
    }
  }
</script>

<Page>
  <Heading level={1}>{t`Stop the emails of what you missed`}</Heading>
  {#if done}
    <Alert tone="success">
      {t`Done: you will not get these emails. You can turn them on again on your profile page.`}
    </Alert>
  {:else}
    <Text>{t`You get an email at most once a day when there is something you have not seen.`}</Text>
    <ErrorMessage message={error} />
    <div>
      <Button variant="primary" onclick={stop} disabled={busy || !token}>{t`Stop these emails`}</Button>
    </div>
  {/if}
</Page>
