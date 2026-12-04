<script>
  import { t } from "ttag";
  import { Button, Icon } from "../components/index.js";
  import { logEntries } from "./log.svelte.js";

  let expanded = $state(false);
</script>

<section>
  <h2 class="section-heading">
    <Button
      variant="ghost"
      size="sm"
      class="gap-1 px-0 uppercase tracking-[inherit]"
      aria-expanded={expanded}
      aria-controls="log"
      onclick={() => (expanded = !expanded)}
    >
      {t`Recent logs`}
      <Icon name={expanded ? "hero-chevron-down-micro" : "hero-chevron-right-micro"} class="size-4" />
    </Button>
  </h2>
  <ul id="log" hidden={!expanded}>
    {#each logEntries as entry (entry.id)}
      <li>
        {`${entry.time}  ${entry.message}`}
        {#if entry.data !== undefined}
          <pre>{JSON.stringify(entry.data, null, 2)}</pre>
        {/if}
      </li>
    {:else}
      <li class="log-placeholder">{t`Nothing logged yet. What the buttons on this page do shows up here.`}</li>
    {/each}
  </ul>
</section>
