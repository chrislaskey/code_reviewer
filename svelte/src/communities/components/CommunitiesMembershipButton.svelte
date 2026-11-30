<!-- Join or Leave, for the community, by whether the person is a member;
     no Join where the community takes members by invite or request.
     `onchange` runs once the membership changed. -->
<script>
  import { t } from "ttag";
  import { membershipsCreate, membershipsDelete } from "../../lib/core/index.js";
  import { errorMessageOf } from "../../lib/error_message.js";
  import { currentCommunity, currentCommunityLoad } from "../../lib/current_community.svelte.js";
  import { Button } from "../../lib/components/index.js";

  /**
   * @typedef {Object} Props
   * @property {string} communityId
   * @property {string} joinPolicy the community's: `open`, `request` or `invite`
   * @property {object | null} membership the person's, when they are in it
   * @property {() => void} onchange
   * @property {(error: string) => void} onerror
   */

  /** @type {Props} */
  let { communityId, joinPolicy, membership, onchange, onerror } = $props();

  let busy = $state(false);

  async function toggle() {
    busy = true;
    try {
      await (membership ? membershipsDelete(communityId) : membershipsCreate(communityId));
      currentCommunityLoad().catch(() => (currentCommunity.value = null));
      onchange();
    } catch (problem) {
      onerror(errorMessageOf(problem));
    } finally {
      busy = false;
    }
  }
</script>

{#if membership || joinPolicy === "open"}
  <Button size="sm" variant={membership ? "ghost" : "default"} onclick={toggle} disabled={busy}>
    {membership ? t`Leave` : t`Join`}
  </Button>
{/if}
