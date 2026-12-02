<!-- The posts in the current community, newest first, at /posts, each
     with its reactions there -->
<script>
  import { t } from "ttag";
  import { dateTimeFormat } from "../lib/formats.js";
  import { postsList, postsReactionsCreate, postsReactionsDelete } from "../lib/core/index.js";
  import { errorMessageOf } from "../lib/error_message.js";
  import { loaded } from "../lib/loaded.svelte.js";
  import { currentServerHasSingleCommunity } from "../lib/current_server.svelte.js";
  import { postsNewUrl, postsShowUrl } from "../lib/routes.js";
  import { Button, ErrorMessage, Heading, Link, Page, Panel, Text } from "../lib/components/index.js";
  import ReactionsButton from "../lib/reactions/ReactionsButton.svelte";
  import { reactionsGiven } from "../lib/reactions/reactions.js";
  import { currentCommunity, currentCommunityIdGet } from "../lib/current_community.svelte.js";
  import { filesAsReactionsCountedOf, filesAsReactionsOffered } from "../files/files_as_reactions.js";

  const posts = loaded(async () => {
    const communityId = await currentCommunityIdGet();
    if (!communityId) return { rows: [], permitted_ids: {}, counted: [] };
    const listed = await postsList(communityId);
    /** @type {{reactions: {community_id: string, counts: any[]}[]}[]} */
    const rows = listed.rows;
    const drawn = await filesAsReactionsCountedOf(rows.flatMap((row) => row.reactions.map(({ counts }) => counts)));
    let next = 0;
    // Each post's counts by community, as the page shows those of the one a reaction is given in
    const counted = rows.map((row) =>
      new Map(row.reactions.map(({ community_id }) => [community_id, drawn[next++]])));
    return { ...listed, counted };
  }, { reloadOnSync: true });
  let error = $state("");

  /** @param {() => Promise<unknown>} change */
  async function changeReactions(change) {
    try {
      await change();
      error = "";
      await posts.reload();
    } catch (problem) {
      error = errorMessageOf(problem);
    }
  }
</script>

<Page>
  <div class="flex items-center justify-between gap-4">
    <Heading level={1}>{t`Posts`}</Heading>
    <Button variant="primary" size="sm" href={postsNewUrl()}>{t`New post`}</Button>
  </div>

  <ErrorMessage message={error || posts.error} />

  {#if posts.value?.rows.length === 0}
    <Text tone="muted">{t`No posts yet.`}</Text>
  {/if}

  <ul class="flex flex-col gap-3">
    {#each posts.value?.rows ?? [] as { post, owner, communities }, index (post.id)}
      {@const reactedIn = communities.find((community) => community.id === currentCommunity.value?.id)}
      <Panel as="li">
        <Text tone="muted">
          {owner.name} · {dateTimeFormat(post.inserted_at)}
          {#if communities.length > 0 && !currentServerHasSingleCommunity()}
            {@const communityNames = communities.map((community) => community.name).join(", ")}
            · {t`in ${communityNames}`}
          {/if}
        </Text>
        <Text class="whitespace-pre-wrap">{post.body}</Text>
        <div class="flex items-center gap-2">
          <ReactionsButton
            counts={reactedIn && posts.value?.counted[index].get(reactedIn.id)}
            {...filesAsReactionsOffered(reactedIn)}
            disabled={!reactedIn}
            onpick={(visual) => reactedIn && changeReactions(() => postsReactionsCreate(post.id, reactedIn.id, reactionsGiven(visual)))}
            ontakeback={(reactionId) => changeReactions(() => postsReactionsDelete(post.id, reactionId))}
          />
          <Link href={postsShowUrl(post.id)}>{t`Show`}</Link>
        </div>
      </Panel>
    {/each}
  </ul>
</Page>
