<!-- A resource's reactions: a face with none, else the two most given and
     the total. It opens a sheet, a bottom sheet on a phone, with the
     reactions given, quick reactions, a picker and who reacted. The
     picker shows `customList`'s reactions beside the emojis, every one or
     only those of `emojis`. A pick of a
     reaction the person gave already takes it back, `ontakeback`; any
     other is `onpick`. See docs/design/reactions.md -->
<script>
  import { tick } from "svelte";
  import { msgid, ngettext, t } from "ttag";
  import { Button, Dialog, Heading, Icon, Text } from "../components/index.js";
  import { dateTimeFormat } from "../formats.js";
  import { reactionsKey } from "./reactions.js";
  import ReactionsPicker from "./ReactionsPicker.svelte";
  import ReactionsVisual from "./ReactionsVisual.svelte";

  /** @typedef {import("./reactions.js").ReactionVisual} ReactionVisual */
  /**
   * @type {{
   *   counts?: import("./reactions.js").ReactionCounted[],
   *   rows?: import("./reactions.js").Reaction[],
   *   customList?: import("./reactions.js").ReactionsCustomList,
   *   emojis?: string[] | null,
   *   onpick?: (visual: ReactionVisual) => void,
   *   ontakeback?: (id: string) => void,
   *   disabled?: boolean,
   * }}
   */
  let {
    counts = [], rows = [], customList, emojis = null, onpick = () => {}, ontakeback = () => {}, disabled = false,
  } = $props();

  /** @type {HTMLDialogElement | undefined} */
  let sheet = $state();
  let open = $state(false);
  let picking = $state(false);
  /** @type {number | undefined} */
  let swipeStart;

  let quickReactions = $derived(emojis
    ? emojis.slice(0, 4).map((emoji) => ({ emoji, label: emoji }))
    : [
      { emoji: "❤️", label: t`Heart` },
      { emoji: "🔥", label: t`Fire` },
      { emoji: "🙌", label: t`Raised hands` },
      { emoji: "😂", label: t`Laugh` },
    ]);

  let total = $derived(counts.reduce((sum, counted) => sum + counted.count, 0));
  let mostGiven = $derived(counts.slice(0, 2));

  function close() {
    open = false;
    picking = false;
    swipeStart = undefined;
  }

  /** @param {ReactionVisual} visual */
  function pick(visual) {
    const mine = counts.find((counted) => reactionsKey(counted.visual) === reactionsKey(visual))?.mine;
    if (mine) ontakeback(mine);
    else onpick(visual);
    sheet?.close();
  }

  /** @param {PointerEvent & {currentTarget: HTMLButtonElement}} event */
  function startSwipe(event) {
    swipeStart = event.clientY;
    event.currentTarget.setPointerCapture(event.pointerId);
  }

  /** @param {PointerEvent} event */
  function finishSwipe(event) {
    if (swipeStart !== undefined && event.clientY - swipeStart > 45) sheet?.close();
    swipeStart = undefined;
  }

  async function openSheet() {
    open = true;
    await tick();
    sheet?.showModal();
  }

  async function openPicker() {
    picking = true;
    await tick();
    const back = sheet?.querySelector("[data-picker-back]");
    if (back instanceof HTMLElement) back.focus();
  }

  async function closePicker() {
    picking = false;
    await tick();
    const picker = sheet?.querySelector("[data-reaction-picker]");
    if (picker instanceof HTMLElement) picker.focus();
  }
</script>

<Button
  variant="ghost"
  class="min-w-11 gap-0.5 px-2 text-base-content/75 !border-transparent !bg-transparent !shadow-none"
  aria-label={total ? ngettext(msgid`${total} reaction`, `${total} reactions`, total) : t`Reactions`}
  title={t`Reactions`}
  aria-haspopup="dialog"
  {disabled}
  onclick={openSheet}
>
  {#if mostGiven.length}
    {#each mostGiven as { visual } (reactionsKey(visual))}
      <ReactionsVisual {visual} small />
    {/each}
    <Text as="span" class="ml-1 text-xs">{total}</Text>
  {:else}
    <Icon name="hero-face-smile" class="size-5" />
  {/if}
</Button>

<Dialog
  bind:element={sheet}
  placement="bottom-on-mobile"
  label={picking ? t`Pick a reaction` : t`Reactions`}
  closeOnBackdrop
  onclose={close}
  class="max-h-[min(85dvh,42rem)] gap-2 pb-[max(1rem,env(safe-area-inset-bottom))] text-start max-sm:max-h-[85dvh] max-sm:px-4 max-sm:pt-1"
>
  {#if open}
    <Button
      variant="ghost"
      size="xs"
      class="w-full touch-none sm:hidden !border-transparent !bg-transparent !shadow-none"
      aria-label={t`Dismiss reaction sheet`}
      onclick={() => sheet?.close()}
      onpointerdown={startSwipe}
      onpointerup={finishSwipe}
      onpointercancel={() => (swipeStart = undefined)}
    >
      <span class="h-1 w-9 rounded-full bg-base-content/25" aria-hidden="true"></span>
    </Button>
    <div class="flex items-center gap-1">
      {#if picking}
        <Button variant="ghost" class="btn-square" data-picker-back aria-label={t`Back to reactions`} onclick={closePicker}>
          <Icon name="hero-chevron-left" class="size-5" />
        </Button>
      {/if}
      <Heading class="grow">{picking ? t`Pick a reaction` : t`Reactions`}</Heading>
      <Button variant="ghost" class="btn-square" aria-label={t`Close reactions`} onclick={() => sheet?.close()}>
        <Icon name="hero-x-mark" class="size-5" />
      </Button>
    </div>
    {#if picking}
      <ReactionsPicker {customList} {emojis} onpick={pick} />
    {:else}
      {#if counts.length}
        <div class="flex flex-wrap gap-1" aria-label={t`Reactions given`} role="group">
          {#each counts as counted (reactionsKey(counted.visual))}
            {@const count = counted.count}
            {@const label = counted.visual.label}
            <Button
              variant={counted.mine ? "primary" : "ghost"}
              size="sm"
              class="gap-1"
              aria-pressed={Boolean(counted.mine)}
              aria-label={ngettext(msgid`${label}, given ${count} time`, `${label}, given ${count} times`, count)}
              onclick={() => pick(counted.visual)}
            >
              <ReactionsVisual visual={counted.visual} small />
              <span>{count}</span>
            </Button>
          {/each}
        </div>
      {/if}
      <div class="flex flex-wrap gap-1">
        <Button
          variant="ghost"
          class="btn-square"
          data-reaction-picker
          aria-label={t`Open reaction picker`}
          title={t`Open reaction picker`}
          onclick={openPicker}
        >
          <Icon name="lucide-smile-plus" class="size-5" />
        </Button>
        {#each quickReactions as visual (visual.emoji)}
          <Button
            variant="ghost"
            class="btn-square !border-transparent !bg-transparent !shadow-none"
            aria-label={visual.label}
            title={visual.label}
            onclick={() => pick(visual)}
          >
            <ReactionsVisual {visual} />
          </Button>
        {/each}
      </div>
      {#if rows.length}
        <ol class="divide-y divide-base-300" aria-label={t`Reaction history`}>
          {#each rows as reaction (reaction.id)}
            <li class="flex items-center gap-2 py-2">
              <ReactionsVisual visual={reaction.visual} small />
              <span class="sr-only">{reaction.visual.label}</span>
              <Text as="span" size="sm" class="min-w-0 grow wrap-anywhere">{reaction.name}</Text>
              <Text as="span" tone="muted" class="text-xs">{dateTimeFormat(reaction.insertedAt)}</Text>
            </li>
          {/each}
        </ol>
      {:else if !counts.length}
        <Text tone="muted" size="sm">{t`No reactions yet.`}</Text>
      {/if}
    {/if}
  {/if}
</Dialog>
