<!-- A feed's items, newest first, a page at a time with Load more: each
     as who did what, when, in which community on the personal feed, and
     a link to what it is about, whose page switches to its community. The items the
     person had not seen when they opened it are marked New while they look,
     and showing the first page moves the feed's marker to its newest item.
     Working offline, it says the items kept on the server alone are
     missing. See docs/design/feeds.md. -->
<script>
  import { t } from "ttag";
  import { feedsViewedUpdate } from "../core/index.js";
  import { currentConnection } from "../current_connection.svelte.js";
  import { errorMessageOf } from "../error_message.js";
  import { dateTimeFormat } from "../formats.js";
  import { loaded } from "../loaded.svelte.js";
  import { feedsAboutUrl, feedsItemSentence } from "./feeds_kinds.js";
  import { feedsUnseenLoad } from "./feeds_unseen.svelte.js";
  import { currentServerHasSingleCommunity } from "../current_server.svelte.js";
  import { Avatar, Badge, Button, ErrorMessage, Link, Text } from "../components/index.js";

  /**
   * @typedef {import("./feeds_kinds.js").FeedItem} FeedItem
   * @typedef {{at: string, id: string}} FeedBefore
   * @typedef {{rows: FeedItem[], viewed_until: string | null, next: FeedBefore | null}} FeedPage
   */

  /** @type {{ load: (filter: {before?: FeedBefore | null}) => Promise<FeedPage>, feed: "community" | "personal", communityId?: string | null }} */
  let { load, feed, communityId = null } = $props();

  const first = loaded(() => load({}), { reloadOnSync: true });
  /** The pages after the first, loaded with Load more. */
  let more = $state(/** @type {FeedItem[]} */ ([]));
  let next = $state(/** @type {FeedBefore | null} */ (null));
  /** The items not yet seen when the feed opened, kept marked while it is shown. */
  let unseenIds = $state(/** @type {Set<string>} */ (new Set()));
  let opened = false;
  let error = $state("");
  let busy = $state(false);

  let rows = $derived([...(first.value?.rows ?? []), ...more]);

  $effect(() => {
    const page = first.value;
    if (!page) return;
    more = [];
    next = page.next;
    if (!opened) {
      opened = true;
      unseenIds = new Set(page.rows.filter((row) => row.unseen).map((row) => row.id));
    }
    viewed(page);
  });

  /** @param {FeedPage} page */
  async function viewed(page) {
    const newest = page.rows[0];
    // Nothing newer than the marker: nothing to write
    if (!newest || (page.viewed_until !== null && !newest.unseen)) return;
    try {
      await feedsViewedUpdate(feed, communityId, newest.at);
      await feedsUnseenLoad();
    } catch (problem) {
      error = errorMessageOf(problem);
    }
  }

  async function loadMore() {
    if (!next) return;
    busy = true;
    try {
      const page = await load({ before: next });
      more = [...more, ...page.rows];
      next = page.next;
      error = "";
    } catch (problem) {
      error = errorMessageOf(problem);
    } finally {
      busy = false;
    }
  }
</script>

<ErrorMessage message={error || first.error} />
{#if !currentConnection.value.online}
  <Text tone="muted">{t`Working offline: the items kept on the server alone show again once you are back online.`}</Text>
{/if}
{#if first.value && rows.length === 0}
  <Text tone="muted">{t`Nothing here yet.`}</Text>
{/if}
<ul class="flex flex-col gap-4">
  {#each rows as item (item.id)}
    {@const href = feedsAboutUrl(item.about)}
    <li class="flex items-start gap-3">
      {#if item.user}
        <Avatar user={item.user} />
      {/if}
      <div class="flex min-w-0 flex-col gap-1">
        <Text class="break-words">{feedsItemSentence(item)}</Text>
        <div class="flex flex-wrap items-center gap-2">
          <Text tone="muted" size="sm" as="span">{dateTimeFormat(item.at)}</Text>
          {#if feed === "personal" && item.community_name && !currentServerHasSingleCommunity()}
            {@const communityName = item.community_name}
            <Text tone="muted" size="sm" as="span">· {t`in ${communityName}`}</Text>
          {/if}
          {#if unseenIds.has(item.id)}
            <Badge tone="primary">{t`New`}</Badge>
          {/if}
          {#if href}
            <Link {href} size="sm">{t`Open`}</Link>
          {/if}
        </div>
      </div>
    </li>
  {/each}
</ul>
{#if next}
  <Button size="sm" onclick={loadMore} disabled={busy}>{t`Load more`}</Button>
{/if}
