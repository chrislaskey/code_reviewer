<!-- One reaction drawn: an emoji, an image, or a file icon when it has
     neither or its image doesn't load -->
<script>
  import { Icon } from "../components/index.js";

  /** @type {{visual: import("./reactions.js").ReactionVisual, small?: boolean}} */
  let { visual, small = false } = $props();
  let imageFailed = $state(false);
</script>

<span class={["inline-flex shrink-0 items-center justify-center leading-none", small ? "size-5 text-base" : "size-8 text-2xl"]} aria-hidden="true">
  {#if visual.emoji}
    {visual.emoji}
  {:else if visual.imageUrl && !imageFailed}
    <img src={visual.imageUrl} alt="" class="size-full rounded-sm object-contain" onerror={() => (imageFailed = true)} />
  {:else}
    <Icon name="hero-document" class={small ? "size-4" : "size-6"} />
  {/if}
</span>
