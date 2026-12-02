<!-- The switch between the feeds, one at a time: the current community's
     and the person's own, each with how many of its items they have not
     seen. `current` is the feed shown. -->
<script>
  import { t } from "ttag";
  import { currentCommunity } from "../current_community.svelte.js";
  import { communitiesFeedShowUrl, usersCurrentFeedShowUrl } from "../routes.js";
  import { feedsUnseen, feedsUnseenLabel } from "./feeds_unseen.svelte.js";
  import { Badge, Button } from "../components/index.js";

  /** @type {{ current: "community" | "personal", communityId?: string | null }} */
  let { current, communityId = null } = $props();

  /** The community feed's link: the community shown, else the current one. */
  let communityFeedId = $derived(communityId ?? currentCommunity.value?.id ?? null);
  /** The count is the current community's, so it shows on its feed alone. */
  let communityCount = $derived(
    communityFeedId === currentCommunity.value?.id ? feedsUnseenLabel(feedsUnseen.value.community) : "",
  );
</script>

<nav class="flex flex-wrap gap-2" aria-label={t`Feeds`}>
  {#if communityFeedId}
    <Button
      size="sm"
      variant={current === "community" ? "primary" : "ghost"}
      href={communitiesFeedShowUrl(communityFeedId)}
      aria-current={current === "community" ? "page" : undefined}
    >
      {t`Community`}
      {#if communityCount}
        <Badge>{communityCount}</Badge>
      {/if}
    </Button>
  {/if}
  <Button
    size="sm"
    variant={current === "personal" ? "primary" : "ghost"}
    href={usersCurrentFeedShowUrl()}
    aria-current={current === "personal" ? "page" : undefined}
  >
    {t`Personal`}
    {#if feedsUnseenLabel(feedsUnseen.value.personal)}
      <Badge>{feedsUnseenLabel(feedsUnseen.value.personal)}</Badge>
    {/if}
  </Button>
</nav>
