<!-- The requests waiting to join the community, for its admins: who
     asked, with Approve and Decline when the admin may answer. Nothing
     is drawn while there are none. `onapprove` runs once someone joined. -->
<script>
  import { t } from "ttag";
  import { joinRequestsApprove, joinRequestsDecline, joinRequestsListOfCommunity } from "../../lib/core/index.js";
  import { errorMessageOf } from "../../lib/error_message.js";
  import { loaded } from "../../lib/loaded.svelte.js";
  import { Avatar, Button, ErrorMessage, Heading, Panel } from "../../lib/components/index.js";

  /** @type {{ communityId: string, answerable: boolean, onapprove: () => void }} */
  let { communityId, answerable, onapprove } = $props();

  const requests = loaded(() => joinRequestsListOfCommunity(communityId), { reloadOnSync: true });
  let error = $state("");
  let busy = $state(false);

  /**
   * @param {() => Promise<unknown>} answer
   * @param {boolean} approved
   */
  async function respond(answer, approved) {
    busy = true;
    error = "";
    try {
      await answer();
      await requests.reload();
      if (approved) onapprove();
    } catch (problem) {
      error = errorMessageOf(problem);
    } finally {
      busy = false;
    }
  }
</script>

{#if requests.value?.length}
  <section class="flex flex-col gap-3" data-join-requests>
    <Heading level={2}>{t`Requests to join`}</Heading>
    <ErrorMessage message={error} />
    <ul class="flex flex-col gap-3">
      {#each requests.value as { request, user } (request.id)}
        <Panel as="li" layout="row" class="justify-between gap-4">
          <span class="flex items-center gap-3">
            <Avatar {user} />
            {user.name}
          </span>
          {#if answerable}
            <span class="flex gap-2">
              <Button size="sm" variant="primary" onclick={() => respond(() => joinRequestsApprove(request.id), true)} disabled={busy}>
                {t`Approve`}
              </Button>
              <Button size="sm" variant="ghost" onclick={() => respond(() => joinRequestsDecline(request.id), false)} disabled={busy}>
                {t`Decline`}
              </Button>
            </span>
          {/if}
        </Panel>
      {/each}
    </ul>
  </section>
{/if}
