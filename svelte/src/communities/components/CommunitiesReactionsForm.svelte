<!-- The emojis a community's members react with, for its Edit page: every
     one, or only those an admin picks. Its files are given as reactions
     from each file's page. See docs/design/reactions.md. -->
<script>
  import { untrack } from "svelte";
  import { t } from "ttag";
  import { communitiesSettingsUpdate } from "../../lib/core/index.js";
  import { errorMessageOf } from "../../lib/error_message.js";
  import ReactionsPicker from "../../lib/reactions/ReactionsPicker.svelte";
  import { Button, Checkbox, ErrorMessage, Heading, Text } from "../../lib/components/index.js";

  /** @type {{community: Record<string, any>, disabled?: boolean}} */
  let { community, disabled = false } = $props();
  // The form starts from the settings the page loaded, then keeps its own
  let settings = $state(untrack(() => community.settings));
  const listed = /** @type {string[] | null} */ (untrack(() => settings.reactions_emojis ?? null));
  let everyEmoji = $state(listed === null);
  let chosen = $state(listed ?? []);
  let error = $state("");
  let saved = $state(false);
  let busy = $state(false);

  /** @param {import("../../lib/reactions/reactions.js").ReactionVisual} visual */
  function add({ emoji }) {
    if (emoji && !chosen.includes(emoji)) chosen = [...chosen, emoji];
    saved = false;
  }

  /** @param {string} emoji */
  function remove(emoji) {
    chosen = chosen.filter((kept) => kept !== emoji);
    saved = false;
  }

  async function save() {
    busy = true;
    error = "";
    try {
      const updated = await communitiesSettingsUpdate(community.id, {
        ...settings,
        reactions_emojis: everyEmoji ? null : chosen,
      });
      settings = updated.settings;
      saved = true;
    } catch (problem) {
      error = errorMessageOf(problem);
    } finally {
      busy = false;
    }
  }
</script>

<section class="flex flex-col gap-3">
  <Heading>{t`Reactions`}</Heading>
  <Checkbox bind:checked={everyEmoji} {disabled} onchange={() => (saved = false)}>
    {t`Members react with every emoji`}
  </Checkbox>
  {#if !everyEmoji}
    {#if chosen.length}
      <div class="flex flex-wrap gap-1" role="group" aria-label={t`Emojis members react with`}>
        {#each chosen as emoji (emoji)}
          <Button variant="ghost" size="sm" aria-label={t`Remove ${emoji}`} {disabled} onclick={() => remove(emoji)}>
            <span class="text-xl leading-none">{emoji}</span>
          </Button>
        {/each}
      </div>
    {:else}
      <Text tone="muted" size="sm">{t`Pick the emojis members react with.`}</Text>
    {/if}
    <ReactionsPicker onpick={add} />
  {/if}
  <Text tone="muted" size="sm">{t`Add a file as a reaction from its page.`}</Text>
  <ErrorMessage message={error} />
  <div class="flex items-center gap-2">
    <Button variant="primary" size="sm" disabled={disabled || busy} onclick={save}>{t`Save reactions`}</Button>
    {#if saved}<Text as="span" tone="muted" size="sm">{t`Saved.`}</Text>{/if}
  </div>
</section>
