<!-- The setup guide's progress: a dot per step, the current one a wider
     pill, the ones done or skipped filled and the ones to come faint.
     Read as "Step 2 of 5". The width changes smoothly unless animations
     are off. -->
<script>
  import { t } from "ttag";
  import { animationsOn } from "../../lib/animations.js";

  /** @type {{ steps: import("../../lib/core/tauri-commands.js").SetupGuideStep[], index: number }} */
  let { steps, index } = $props();

  const moving = animationsOn();
  let number = $derived(index + 1);
  let count = $derived(steps.length);
</script>

<div class="flex items-center justify-center gap-2" role="img" aria-label={t`Step ${number} of ${count}`}>
  {#each steps as step, position (step.key)}
    <span
      class={[
        "h-2 rounded-full",
        moving && "transition-[width] duration-200",
        position === index ? "w-6 bg-primary" : "w-2",
        position !== index && (step.status === "pending" ? "bg-base-content/20" : "bg-primary/60"),
      ]}
    ></span>
  {/each}
</div>
