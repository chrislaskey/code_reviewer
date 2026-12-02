<!-- A post's comments in `communityId`, the current community, on its
     page: each with who wrote it, Delete where the person may, and a
     field to write one there; none for a post in none of the person's. Comments are online, so in the app
     they need a connection, see docs/design/sync-modes.md. -->
<script>
  import { t } from "ttag";
  import { dateTimeFormat } from "../../lib/formats.js";
  import { commentsCreate, commentsDelete, commentsList } from "../../lib/core/index.js";
  import { loaded } from "../../lib/loaded.svelte.js";
  import { errorMessageOf } from "../../lib/error_message.js";
  import { permits } from "../../lib/permitted_ids.js";
  import { writableNow } from "../../lib/sync_modes.svelte.js";
  import { Button, ErrorMessage, Heading, Panel, Text, Textarea } from "../../lib/components/index.js";

  /** @type {{ postId: string, communityId?: string }} */
  let { postId, communityId } = $props();

  const shown = loaded(
    async () => (communityId ? commentsList(postId, communityId) : { rows: [], permitted_ids: {} }),
    { table: "app_comments" },
  );
  $effect(() => {
    if (communityId) shown.reload();
  });
  let text = $state("");
  let busy = $state(false);
  let error = $state("");
  const writable = $derived(writableNow("app_comments"));

  /** @param {SubmitEvent} event */
  async function create(event) {
    event.preventDefault();
    busy = true;
    try {
      if (!communityId) return;
      await commentsCreate(postId, communityId, text);
      text = "";
      error = "";
      await shown.reload();
    } catch (problem) {
      error = errorMessageOf(problem);
    } finally {
      busy = false;
    }
  }

  /** @param {string} id */
  async function remove(id) {
    if (!confirm(t`Delete this comment?`)) return;
    try {
      await commentsDelete(id);
      error = "";
      await shown.reload();
    } catch (problem) {
      error = errorMessageOf(problem);
    }
  }
</script>

<section class="flex flex-col gap-3">
  <Heading>{t`Comments`}</Heading>
  {#if shown.needsConnection}
    <Text tone="muted">{t`Comments need a connection.`}</Text>
  {:else}
    <ErrorMessage message={error || shown.error} />
    {#each shown.value?.rows ?? [] as { comment, owner } (comment.id)}
      <Panel as="article">
        <Text tone="muted">{owner.name} · {dateTimeFormat(comment.inserted_at)}</Text>
        <Text class="whitespace-pre-wrap">{comment.body}</Text>
        {#if permits(shown.value?.permitted_ids, "delete", comment.id)}
          <div>
            <Button size="sm" variant="ghost" disabled={!writable} onclick={() => remove(comment.id)}>{t`Delete`}</Button>
          </div>
        {/if}
      </Panel>
    {:else}
      {#if shown.value}
        <Text tone="muted">{t`No comments yet.`}</Text>
      {/if}
    {/each}
    <form onsubmit={create} class="flex flex-col gap-3">
      <Textarea bind:value={text} rows="2" aria-label={t`Add a comment`} placeholder={t`Add a comment`} maxlength="2000" />
      <div>
        <Button variant="primary" type="submit" disabled={busy || !writable || !communityId}>{t`Comment`}</Button>
      </div>
    </form>
  {/if}
</section>
