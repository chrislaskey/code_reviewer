<!-- The current community above the communities index, a row to its page,
     drawn as "Continue as guest" is on Log in. Not drawn when the person
     is in no community. -->
<script>
  import { t } from "ttag";
  import { currentCommunity } from "../../lib/current_community.svelte.js";
  import { communitiesShowUrl } from "../../lib/routes.js";
  import { Icon } from "../../lib/components/index.js";
</script>

{#if currentCommunity.value}
  <a
    href={communitiesShowUrl(currentCommunity.value.id)}
    class="rounded-box bg-primary/10 text-primary flex w-full items-center justify-between gap-3 px-4 py-3"
    data-current-community
  >
    <span>
      <span class="block font-semibold">{currentCommunity.value.name}</span>
      <span class="muted block text-sm">{t`Your current community`}</span>
    </span>
    <Icon name="hero-chevron-right" />
  </a>
{/if}
