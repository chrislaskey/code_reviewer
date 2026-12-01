<!-- Every post the person sees, newest first, at /posts: their own, and
     those in their communities, each with its reactions -->
<script>
  import { t } from "ttag";
  import { dateTimeFormat } from "../lib/formats.js";
  import { postsList, postsReactionsDelete } from "../lib/core/index.js";
  import { errorMessageOf } from "../lib/error_message.js";
  import { loaded } from "../lib/loaded.svelte.js";
  import { currentServerHasSingleCommunity } from "../lib/current_server.svelte.js";
  import { postsNewUrl, postsShowUrl } from "../lib/routes.js";
  import { Button, ErrorMessage, Heading, Link, Page, Panel, Text } from "../lib/components/index.js";
  import ReactionsButton from "../lib/reactions/ReactionsButton.svelte";
  import { filesReactionsList } from "../files/files_reactions.js";
  import { postsReactionsCountedOf, postsReactionsGive } from "./posts_reactions.js";

  const posts = loaded(async () => {
    const listed = await postsList();
    /** @type {{reactions: any[]}[]} */
    const rows = listed.rows;
    const counted = await postsReactionsCountedOf(rows.map((row) => row.reactions));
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
            counts={posts.value?.counted[index]}
            customList={filesReactionsList}
            disabled={communities.length === 0}
            onpick={(visual) => changeReactions(() => postsReactionsGive(post.id, communities, visual))}
            ontakeback={(reactionId) => changeReactions(() => postsReactionsDelete(post.id, reactionId))}
          />
          <Link href={postsShowUrl(post.id)}>{t`Show`}</Link>
        </div>
      </Panel>
    {/each}
  </ul>
</Page>
