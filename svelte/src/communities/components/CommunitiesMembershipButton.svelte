<!-- Join or Leave, for the community, by whether the person is a member.
     Where the community takes requests, Ask to join, or Cancel request
     once asked; where it takes invites only, nothing. `onchange` runs
     once the membership or the request changed. -->
<script>
  import { t } from "ttag";
  import {
    joinRequestsCancel,
    joinRequestsCreate,
    membershipsCreate,
    membershipsDelete,
  } from "../../lib/core/index.js";
  import { errorMessageOf } from "../../lib/error_message.js";
  import { currentCommunity, currentCommunityLoad } from "../../lib/current_community.svelte.js";
  import { Button } from "../../lib/components/index.js";

  /**
   * @typedef {Object} Props
   * @property {string} communityId
   * @property {string} joinPolicy the community's: `open`, `request` or `invite`
   * @property {object | null} membership the person's, when they are in it
   * @property {{id: string} | null} [joinRequest] the person's request waiting, when they asked
   * @property {() => void} onchange
   * @property {(error: string) => void} onerror
   */

  /** @type {Props} */
  let { communityId, joinPolicy, membership, joinRequest = null, onchange, onerror } = $props();

  let busy = $state(false);

  /** @param {() => Promise<unknown>} change */
  async function run(change) {
    busy = true;
    try {
      await change();
      onchange();
    } catch (problem) {
      onerror(errorMessageOf(problem));
    } finally {
      busy = false;
    }
  }

  function toggleMembership() {
    return run(async () => {
      await (membership ? membershipsDelete(communityId) : membershipsCreate(communityId));
      currentCommunityLoad().catch(() => (currentCommunity.value = null));
    });
  }
</script>

{#if membership || joinPolicy === "open"}
  <Button size="sm" variant={membership ? "ghost" : "default"} onclick={toggleMembership} disabled={busy}>
    {membership ? t`Leave` : t`Join`}
  </Button>
{:else if joinPolicy === "request" && joinRequest}
  <Button size="sm" variant="ghost" onclick={() => run(() => joinRequestsCancel(joinRequest.id))} disabled={busy}>
    {t`Cancel request`}
  </Button>
{:else if joinPolicy === "request"}
  <Button size="sm" onclick={() => run(() => joinRequestsCreate(communityId))} disabled={busy}>
    {t`Ask to join`}
  </Button>
{/if}
