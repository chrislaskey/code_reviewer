<!-- One step of the setup guide, at /setup/:step: the step's own
     component (steps/index.js), the dots, and the buttons. The required
     steps come first; Next waits on a required step until its check
     passes, marks a step with nothing to check as done, and skips a
     skippable one not done. Once only skippable steps are left, Skip all
     ends the guide. Close shows once no required step is pending, or
     when opened from the settings page. The keys: Enter is Next, Escape
     is Close, the arrows are Back and Next. See
     docs/design/setup-guide.md. -->
<script>
  import { t } from "ttag";
  import { setupGuideGet, setupGuideStepsUpdate } from "../lib/core/index.js";
  import { errorMessageOf } from "../lib/error_message.js";
  import { loaded } from "../lib/loaded.svelte.js";
  import { setupGuideRequiredForget } from "../lib/setup_guide.js";
  import { navigateToUrl, pathParams } from "../lib/router.js";
  import { setupIndexUrl, setupShowUrl } from "../lib/routes.js";
  import { Button, ErrorMessage, Page } from "../lib/components/index.js";
  import SetupGuideDots from "./components/SetupGuideDots.svelte";
  import { SETUP_STEPS } from "./steps/index.js";
  import { setupQueryRead } from "./setup_query.js";

  /** @typedef {import("../lib/core/tauri-commands.js").SetupGuideStep} SetupGuideStep */

  const { from, returnTo, moment } = setupQueryRead();
  const key = pathParams().step;
  const fromSettings = from === "settings_page";
  const guide = loaded(() => setupGuideGet(moment));
  let error = $state("");
  let busy = $state(false);

  let steps = $derived(guide.value?.steps ?? []);
  let index = $derived(steps.findIndex((step) => step.key === key));
  let step = $derived(steps[index]);
  let StepComponent = $derived(step && SETUP_STEPS[step.key]);
  let requiredPending = $derived(steps.some((step) => step.required && step.status === "pending"));
  let following = $derived(steps.slice(index + 1));
  let next = $derived(fromSettings ? following[0] : following.find((step) => step.status === "pending"));
  let pendingFromHere = $derived(steps.slice(index).filter((step) => step.status === "pending"));
  let nextBlocked = $derived(Boolean(step?.required && step.checked && step.status === "pending"));
  let closeShown = $derived(fromSettings || !requiredPending);
  let skipShown = $derived(Boolean(step && !step.required && step.status === "pending"));
  let skipAllShown = $derived(!requiredPending && pendingFromHere.length > 1);

  // A step not in the guide, or past a required step not done, opens the
  // guide's first step to show instead
  $effect(() => {
    if (!guide.value) return;
    const firstRequiredPending = steps.findIndex((step) => step.required && step.status === "pending");
    if (index === -1 || (firstRequiredPending !== -1 && firstRequiredPending < index)) {
      navigateToUrl(setupIndexUrl({ from, returnTo }), { replace: true });
    }
  });

  /** @param {SetupGuideStep} step @param {"done" | "skipped"} status */
  function mark(step, status) {
    setupGuideRequiredForget();
    return setupGuideStepsUpdate(step.key, step.scope, status);
  }

  /** After a step's action, such as asking for a permission. */
  function changed() {
    setupGuideRequiredForget();
    return guide.reload();
  }

  /** What Next does to a step still pending: done when it has nothing to check, else skipped. @param {SetupGuideStep} step */
  function markPassed(step) {
    if (step.status !== "pending") return Promise.resolve(null);
    return mark(step, step.checked ? "skipped" : "done");
  }

  /** @param {() => Promise<unknown>} action */
  async function run(action) {
    if (busy) return;
    busy = true;
    error = "";
    try {
      await action();
    } catch (problem) {
      error = errorMessageOf(problem);
    } finally {
      busy = false;
    }
  }

  function goTo(/** @type {SetupGuideStep | undefined} */ target) {
    if (target) return navigateToUrl(setupShowUrl(target.key, { from, returnTo }));
    return navigateToUrl(returnTo, { replace: true });
  }

  function back() {
    if (index > 0) run(() => goTo(steps[index - 1]));
  }

  function forward() {
    if (!step || nextBlocked) return;
    const passed = step;
    run(async () => {
      await markPassed(passed);
      await goTo(next);
    });
  }

  function skip() {
    if (!step) return;
    const skipped = step;
    run(async () => {
      await mark(skipped, "skipped");
      await goTo(next);
    });
  }

  function skipAll() {
    run(async () => {
      for (const pending of pendingFromHere) await mark(pending, "skipped");
      await goTo(undefined);
    });
  }

  function close() {
    if (closeShown) run(() => goTo(undefined));
  }

  /** @param {KeyboardEvent} event */
  function onkeydown(event) {
    const target = /** @type {HTMLElement} */ (event.target);
    if (target.closest("input, textarea, select, button, a, [contenteditable]")) return;
    if (event.key === "Enter" || event.key === "ArrowRight") forward();
    else if (event.key === "ArrowLeft") back();
    else if (event.key === "Escape") close();
  }
</script>

<svelte:window {onkeydown} />

<Page>
  <div class="flex min-h-8 justify-end">
    {#if guide.value && closeShown}
      <Button variant="ghost" size="sm" onclick={close}>{t`Close`}</Button>
    {/if}
  </div>
  <ErrorMessage message={guide.error} />
  {#if step}
    <div class="flex grow flex-col gap-4">
      {#if StepComponent}
        <StepComponent {step} {moment} onchange={changed} />
      {:else}
        <ErrorMessage message={t`This step has no page: ${key}`} />
      {/if}
    </div>
    <ErrorMessage message={error} />
    <SetupGuideDots {steps} {index} />
    <div class="flex flex-wrap items-center gap-2">
      {#if index > 0}
        <Button variant="ghost" onclick={back} disabled={busy}>{t`Back`}</Button>
      {/if}
      <span class="grow"></span>
      {#if skipAllShown}
        <Button variant="ghost" onclick={skipAll} disabled={busy}>{t`Skip all`}</Button>
      {/if}
      {#if skipShown}
        <Button variant="ghost" onclick={skip} disabled={busy}>{t`Skip`}</Button>
      {/if}
      <Button variant="primary" onclick={forward} disabled={busy || nextBlocked}>
        {next ? t`Next` : t`Finish`}
      </Button>
    </div>
  {/if}
</Page>
