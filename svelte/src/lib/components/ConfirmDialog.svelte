<!-- A dialog that asks the person to confirm an action: a title, the
     children as its body, and two buttons, cancel and confirm. It is open
     while it is on the page, so a page renders it inside an `{#if}` that
     holds what is asked about.

     The body and the buttons are one form, and confirm submits it: an
     input with a `name` in the children is validated by the browser, and
     its value is in the `FormData` that `onconfirm` gets. A confirmation
     with no inputs ignores it. Escape and cancel call `oncancel`. -->
<script>
  import { t } from "ttag";
  import { Button, Dialog, DialogActions, ErrorMessage, Heading } from "./index.js";

  /**
   * @typedef {Object} Props
   * @property {string} title the question, such as "Delete Acme?"
   * @property {string} confirmLabel names what confirming does, such as "Delete community"
   * @property {string} [cancelLabel] "Cancel" when unset
   * @property {"primary" | "danger"} [variant] of the confirm button
   * @property {boolean} [busy] disables both buttons and Escape while the action runs
   * @property {string} [error] shown above the buttons
   * @property {(values: FormData) => void} onconfirm
   * @property {() => void} oncancel
   * @property {import("svelte").Snippet} [children] the body: what confirming does, and any inputs
   * @property {import("svelte").Snippet} [extraActions] more buttons, before cancel
   */

  /** @type {Props} */
  let {
    title, confirmLabel, cancelLabel, variant = "primary", busy = false, error = "",
    onconfirm, oncancel, children, extraActions,
  } = $props();

  /** @type {HTMLDialogElement | undefined} */
  let dialog = $state();

  $effect(() => {
    if (dialog && !dialog.open) dialog.showModal();
  });

  /** @param {SubmitEvent & {currentTarget: HTMLFormElement}} event */
  function submit(event) {
    event.preventDefault();
    if (!busy) onconfirm(new FormData(event.currentTarget));
  }
</script>

<Dialog bind:element={dialog} onclose={oncancel} oncancel={(event) => busy && event.preventDefault()}>
  <form class="flex flex-col gap-3" onsubmit={submit}>
    <Heading>{title}</Heading>
    {@render children?.()}
    <ErrorMessage message={error} />
    <DialogActions>
      {@render extraActions?.()}
      <Button size="sm" variant="ghost" onclick={oncancel} disabled={busy}>{cancelLabel ?? t`Cancel`}</Button>
      <Button size="sm" {variant} type="submit" disabled={busy}>{confirmLabel}</Button>
    </DialogActions>
  </form>
</Dialog>
