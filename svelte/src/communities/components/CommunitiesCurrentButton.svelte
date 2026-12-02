<!-- For a member of the community: a badge when it is their current
     community, else a button that makes it the current one. -->
<script>
  import { t } from "ttag";
  import { currentCommunityUpdate } from "../../lib/core/index.js";
  import { errorMessageOf } from "../../lib/error_message.js";
  import { currentCommunity, currentCommunityLoad } from "../../lib/current_community.svelte.js";
  import { Badge, Button } from "../../lib/components/index.js";

  /**
   * @typedef {Object} Props
   * @property {string} communityId one the person is a member of
   * @property {(error: string) => void} onerror
   */

  /** @type {Props} */
  let { communityId, onerror } = $props();

  let busy = $state(false);

  async function switchTo() {
    busy = true;
    try {
      await currentCommunityUpdate(communityId);
      await currentCommunityLoad();
    } catch (problem) {
      onerror(errorMessageOf(problem));
    } finally {
      busy = false;
    }
  }
</script>

{#if currentCommunity.value?.id === communityId}
  <Badge tone="primary">{t`Current community`}</Badge>
{:else}
  <Button size="sm" onclick={switchTo} disabled={busy}>{t`Switch to`}</Button>
{/if}
