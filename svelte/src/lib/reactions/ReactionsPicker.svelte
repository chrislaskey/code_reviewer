<!-- A search over every reaction in one grid: those of `customList`, such
     as a community's files, then the emojis, every one or only those of
     `emojis`. A pick is answered through `onpick` -->
<script>
  import { t } from "ttag";
  import { Button, ErrorMessage, Input, Text } from "../components/index.js";
  import { onSynced } from "../core/index.js";
  import { loaded } from "../loaded.svelte.js";
  import { PagedSearch } from "../paged_search.svelte.js";
  import { translationsShown } from "../translations.js";
  import { reactionsKey } from "./reactions.js";
  import ReactionsVisual from "./ReactionsVisual.svelte";

  const EMOJIS_SHOWN_AT_ONCE = 168;

  /**
   * @type {{
   *   customList?: import("./reactions.js").ReactionsCustomList,
   *   emojis?: string[] | null,
   *   onpick?: (visual: import("./reactions.js").ReactionVisual) => void,
   * }}
   */
  let { customList, emojis = null, onpick = () => {} } = $props();
  let query = $state("");
  let shownEmojis = $state(EMOJIS_SHOWN_AT_ONCE);
  const catalog = loaded(async () => {
    const { default: catalogEmojis } = translationsShown() === "es"
      ? await import("emojibase-data/es/compact.json")
      : await import("emojibase-data/en/compact.json");
    return catalogEmojis.flatMap((emoji) => [emoji, ...(emoji.skins ?? [])]);
  });

  const custom = new PagedSearch((offset, limit) =>
    customList ? customList(query.trim(), offset, limit) : Promise.resolve({ total: 0, rows: [] }),
  );
  let emojiFilter = $derived(query.trim().toLocaleLowerCase());
  let matchingEmojis = $derived((catalog.value ?? [])
    .filter(({ unicode }) => !emojis || emojis.includes(unicode))
    .filter(({ label, tags, unicode }) =>
      !emojiFilter || `${label} ${tags?.join(" ") ?? ""} ${unicode}`.toLocaleLowerCase().includes(emojiFilter))
    .map(({ label, unicode }) => ({ emoji: unicode, label })));
  let customHasMore = $derived(custom.total !== null && custom.listed.length < custom.total);
  let shown = $derived([...custom.listed, ...(customHasMore ? [] : matchingEmojis.slice(0, shownEmojis))]);
  let hasMore = $derived(customHasMore || shownEmojis < matchingEmojis.length);

  function search() {
    shownEmojis = EMOJIS_SHOWN_AT_ONCE;
    custom.startOverAfterPause();
  }

  function showMore() {
    if (customHasMore) custom.loadMore();
    else shownEmojis += EMOJIS_SHOWN_AT_ONCE;
  }

  $effect(() => onSynced(() => custom.startOver()));
  $effect(() => () => custom.stopWaiting());
  custom.startOver();
</script>

<Input
  type="search"
  bind:value={query}
  oninput={search}
  aria-label={t`Search reactions`}
  placeholder={t`Search reactions`}
/>

<ErrorMessage message={custom.error || catalog.error} />
{#if catalog.value && custom.total === 0 && !matchingEmojis.length}
  <Text tone="muted" size="sm">{t`No matching reactions.`}</Text>
{/if}
<div class="reaction-grid">
  {#each shown as visual (reactionsKey(visual))}
    <Button
      variant="ghost"
      class="btn-square !border-transparent !bg-transparent !shadow-none"
      aria-label={visual.label}
      title={visual.label}
      onclick={() => onpick(visual)}
    >
      <ReactionsVisual {visual} />
    </Button>
  {/each}
</div>
{#if hasMore}
  <Button variant="ghost" class="self-start" onclick={showMore}>{t`Show more`}</Button>
{/if}

<style>
  .reaction-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(2.75rem, 1fr));
    justify-items: center;
  }
</style>
