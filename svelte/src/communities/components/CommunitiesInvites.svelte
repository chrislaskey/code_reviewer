<!-- The invites to the person's email, above the communities index: each
     community, who invited them, and Join or Decline. Nothing is drawn
     while there are none. Only someone with an account on the server
     has invites. `onjoin` runs once they joined one. -->
<script>
  import { t } from "ttag";
  import { invitesAccept, invitesDecline, invitesList } from "../../lib/core/index.js";
  import { currentCommunity, currentCommunityLoad } from "../../lib/current_community.svelte.js";
  import { currentUser } from "../../lib/current_user.svelte.js";
  import { errorMessageOf } from "../../lib/error_message.js";
  import { loaded } from "../../lib/loaded.svelte.js";
  import { Button, ErrorMessage, Heading, Panel, Text } from "../../lib/components/index.js";

  /** @type {{ onjoin: () => void }} */
  let { onjoin } = $props();

  const invites = loaded(() => (currentUser.value?.kind === "full" ? invitesList() : Promise.resolve([])), {
    reloadOnSync: true,
  });
  let error = $state("");
  let busy = $state(false);

  /** @param {() => Promise<unknown>} answer */
  async function respond(answer) {
    busy = true;
    error = "";
    try {
      await answer();
      await invites.reload();
    } catch (problem) {
      error = errorMessageOf(problem);
    } finally {
      busy = false;
    }
  }

  /** @param {string} id */
  async function join(id) {
    await respond(() => invitesAccept(id));
    if (!error) {
      currentCommunityLoad().catch(() => (currentCommunity.value = null));
      onjoin();
    }
  }
</script>

{#if invites.value?.length}
  <section class="flex flex-col gap-3" data-invites>
    <Heading level={2}>{t`Invites`}</Heading>
    <ErrorMessage message={error} />
    <ul class="flex flex-col gap-3">
      {#each invites.value as { invite, community, created_by } (invite.id)}
        {@const inviter = created_by.name}
        <Panel as="li" layout="row" class="justify-between gap-4">
          <span>
            <span class="block font-semibold">{community.name}</span>
            <Text as="span" size="sm" tone="muted">{t`Invited by ${inviter}`}</Text>
          </span>
          <span class="flex gap-2">
            <Button size="sm" variant="primary" onclick={() => join(invite.id)} disabled={busy}>{t`Join`}</Button>
            <Button size="sm" variant="ghost" onclick={() => respond(() => invitesDecline(invite.id))} disabled={busy}>
              {t`Decline`}
            </Button>
          </span>
        </Panel>
      {/each}
    </ul>
  </section>
{/if}
