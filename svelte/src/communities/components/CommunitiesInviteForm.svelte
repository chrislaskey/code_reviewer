<!-- An admin's invite to the community: an email, which the server mails
     a link to join with. Says who it went to once sent. -->
<script>
  import { t } from "ttag";
  import { invitesCreate } from "../../lib/core/index.js";
  import { errorMessageOf } from "../../lib/error_message.js";
  import { Button, ErrorMessage, Heading, Input, Label, Text } from "../../lib/components/index.js";

  /** @type {{ communityId: string }} */
  let { communityId } = $props();

  let email = $state("");
  let sentTo = $state("");
  let error = $state("");
  let busy = $state(false);

  /** @param {SubmitEvent} event */
  async function invite(event) {
    event.preventDefault();
    busy = true;
    error = "";
    sentTo = "";
    try {
      const created = await invitesCreate(communityId, email);
      sentTo = created.email;
      email = "";
    } catch (problem) {
      error = errorMessageOf(problem);
    } finally {
      busy = false;
    }
  }
</script>

<section class="flex flex-col gap-3" data-invite-form>
  <Heading level={2}>{t`Invite someone`}</Heading>
  <form onsubmit={invite} class="flex flex-wrap items-end gap-2">
    <Label text={t`Email`} class="grow">
      <Input type="email" bind:value={email} required disabled={busy} />
    </Label>
    <Button variant="primary" type="submit" disabled={busy || !email.trim()}>{t`Send invite`}</Button>
  </form>
  <ErrorMessage message={error} />
  {#if sentTo}
    <Text tone="muted">{t`Invite sent to ${sentTo}. The link works for seven days.`}</Text>
  {/if}
</section>
