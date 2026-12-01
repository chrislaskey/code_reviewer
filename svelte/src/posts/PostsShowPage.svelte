<!-- One post, at /posts/:id, with its reactions, its Edit and Delete
     where the person may, a Remove from each community an admin may take
     another's post out of, and its comments, which a local user has none
     of -->
<script>
  import { t } from "ttag";
  import { dateTimeFormat } from "../lib/formats.js";
  import {
    postsCommunitiesDelete,
    postsDelete,
    postsGet,
    postsReactionsCreate,
    postsReactionsDelete,
    postsReactionsList,
  } from "../lib/core/index.js";
  import { loaded } from "../lib/loaded.svelte.js";
  import { currentServerHasSingleCommunity } from "../lib/current_server.svelte.js";
  import { errorMessageOf } from "../lib/error_message.js";
  import { currentUser } from "../lib/current_user.svelte.js";
  import { permits } from "../lib/permitted_ids.js";
  import { navigateToUrl, pathParams } from "../lib/router.js";
  import { postsEditUrl, postsIndexUrl } from "../lib/routes.js";
  import { Button, ErrorMessage, Heading, Link, Page, Panel, Text } from "../lib/components/index.js";
  import AccountsNeeded from "../lib/AccountsNeeded.svelte";
  import ReactionsButton from "../lib/reactions/ReactionsButton.svelte";
  import { reactionsGiven } from "../lib/reactions/reactions.js";
  import { currentCommunityOrFirst } from "../lib/current_community.svelte.js";
  import { filesAsReactionsOffered, filesAsReactionsShown } from "../files/files_as_reactions.js";
  import PostsComments from "./components/PostsComments.svelte";

  const id = pathParams().id;
  const shown = loaded(() => postsGet(id), { reloadOnSync: true });
  let writtenIn = $derived(shown.value ? currentCommunityOrFirst(shown.value.row.communities) : undefined);
  /** The community whose reactions the page shows, the one a reaction is given in. */
  let reactedInId = $derived(writtenIn?.id);
  const reactions = loaded(async () =>
    reactedInId ? filesAsReactionsShown(await postsReactionsList(id, reactedInId)) : undefined, { reloadOnSync: true });
  $effect(() => {
    if (reactedInId) reactions.reload();
  });
  let error = $state("");

  /** @param {() => Promise<unknown>} change */
  async function changeReactions(change) {
    try {
      await change();
      error = "";
      await reactions.reload();
    } catch (problem) {
      error = errorMessageOf(problem);
    }
  }

  /** @param {{id: string, name: string}} community */
  async function removeFromCommunity(community) {
    const name = community.name;
    if (!confirm(t`Remove this post from ${name}?`)) return;
    try {
      await postsCommunitiesDelete(id, community.id);
      error = "";
      await shown.reload();
    } catch (problem) {
      error = errorMessageOf(problem);
    }
  }

  async function remove() {
    if (!confirm(t`Delete this post?`)) return;
    try {
      await postsDelete(id);
      await navigateToUrl(postsIndexUrl());
    } catch (problem) {
      error = errorMessageOf(problem);
    }
  }
</script>

<Page>
  <Heading level={1}>{t`Post`}</Heading>

  <ErrorMessage message={error || shown.error || reactions.error} />
  {#if shown.value}
    {@const { post, owner, communities } = shown.value.row}
    {@const permittedIds = shown.value.permitted_ids}
    <Panel as="article">
      <Text tone="muted">
        {owner.name} · {dateTimeFormat(post.inserted_at)}
        {#if communities.length > 0 && !currentServerHasSingleCommunity()}
          {@const communityNames = communities.map((community) => community.name).join(", ")}
          · {t`in ${communityNames}`}
        {/if}
      </Text>
      <Text class="whitespace-pre-wrap">{post.body}</Text>
    </Panel>
    <div class="flex items-center gap-2">
      <ReactionsButton
        counts={reactions.value?.counts}
        rows={reactions.value?.rows}
        {...filesAsReactionsOffered(writtenIn)}
        disabled={!writtenIn}
        onpick={(visual) => writtenIn && changeReactions(() => postsReactionsCreate(post.id, writtenIn.id, reactionsGiven(visual)))}
        ontakeback={(reactionId) => changeReactions(() => postsReactionsDelete(post.id, reactionId))}
      />
      {#if permits(permittedIds, "update", post.id)}
        <Button size="sm" href={postsEditUrl(post.id)}>{t`Edit`}</Button>
      {/if}
      {#if permits(permittedIds, "delete", post.id)}
        <Button size="sm" variant="ghost" onclick={remove}>{t`Delete`}</Button>
      {/if}
      {#each communities.filter((community) => permits(permittedIds, "remove_from_community", community.id)) as community (community.id)}
        {@const name = community.name}
        <Button size="sm" variant="ghost" onclick={() => removeFromCommunity(community)}>{t`Remove from ${name}`}</Button>
      {/each}
    </div>
    {#if currentUser.value?.kind === "local"}
      <Heading>{t`Comments`}</Heading>
      <AccountsNeeded kind="local" />
    {:else}
      <PostsComments postId={post.id} communityId={writtenIn?.id} />
    {/if}
  {/if}

  <Link href={postsIndexUrl()}>{t`Back to posts`}</Link>
</Page>
