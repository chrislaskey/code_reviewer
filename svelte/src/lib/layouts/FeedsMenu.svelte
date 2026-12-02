<!-- The person's own feed as an icon in the app's header (AppHeader),
     between the sync status and the person: a link to the feed, with how
     many of its items they have not seen. It also keeps the unseen counts
     of both feeds, `feedsUnseen`, asked again when the person or their
     community changes and after each sync. Shown to someone signed in. -->
<script>
  import { t } from "ttag";
  import Badge from "../components/Badge.svelte";
  import Button from "../components/Button.svelte";
  import Icon from "../components/Icon.svelte";
  import { onSynced } from "../core/index.js";
  import { currentCommunity } from "../current_community.svelte.js";
  import { currentUser } from "../current_user.svelte.js";
  import { feedsUnseen, feedsUnseenLabel, feedsUnseenLoad } from "../feeds/feeds_unseen.svelte.js";
  import { currentPathname } from "../router.js";
  import { usersCurrentFeedShowUrl } from "../routes.js";

  // Asked again when the person changes, or their community, which
  // feedsUnseenLoad reads before it waits
  $effect(() => {
    currentCommunity.value;
    if (currentUser.value) feedsUnseenLoad();
  });
  $effect(() =>
    onSynced(() => {
      if (currentUser.value) feedsUnseenLoad();
    }),
  );

  let count = $derived(feedsUnseenLabel(feedsUnseen.value.personal));
  let open = $derived(currentPathname() === usersCurrentFeedShowUrl());
</script>

<Button
  variant="ghost"
  size="sm"
  class="gap-1.5"
  href={usersCurrentFeedShowUrl()}
  aria-label={t`Your feed`}
  title={t`Your feed`}
  aria-current={open ? "page" : undefined}
>
  <Icon name="hero-newspaper" class="size-5" />
  {#if count}
    <Badge tone="primary">{count}</Badge>
  {/if}
</Button>
