<!-- The setup guide, at /setup: opens its first pending step, or its
     first step when opened from the settings page, or where the guide
     ends when it has no steps. See docs/design/setup-guide.md. -->
<script>
  import { setupGuideGet } from "../lib/core/index.js";
  import { loaded } from "../lib/loaded.svelte.js";
  import { navigateToUrl } from "../lib/router.js";
  import { setupShowUrl } from "../lib/routes.js";
  import { ErrorMessage, Page } from "../lib/components/index.js";
  import { setupQueryRead } from "./setup_query.js";

  const { from, returnTo, moment } = setupQueryRead();
  const guide = loaded(() => setupGuideGet(moment));

  $effect(() => {
    if (!guide.value) return;
    const steps = guide.value.steps;
    const first = from === "settings_page" ? steps[0] : (steps.find((step) => step.status === "pending") ?? steps[0]);
    navigateToUrl(first ? setupShowUrl(first.key, { from, returnTo }) : returnTo, { replace: true });
  });
</script>

<Page>
  <ErrorMessage message={guide.error} />
</Page>
