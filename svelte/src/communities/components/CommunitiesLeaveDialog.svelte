<!-- Asked before the person leaves a community: what leaving takes with it. -->
<script>
  import { t } from "ttag";
  import { Button, Dialog, DialogActions, Heading, Text } from "../../lib/components/index.js";
  /**
   * @typedef {Object} Props
   * @property {{name: string} | null} community the community to leave; the dialog is open while set
   * @property {boolean} [busy]
   * @property {() => void} onleave
   * @property {() => void} oncancel
   */

  /** @type {Props} */
  let { community, busy = false, onleave, oncancel } = $props();

  /** @type {HTMLDialogElement | undefined} */
  let dialog = $state();

  $effect(() => {
    if (!dialog) return;
    if (community && !dialog.open) dialog.showModal();
    if (!community && dialog.open) dialog.close();
  });
</script>

<Dialog bind:element={dialog} onclose={oncancel}>
  {#if community}
    <Heading>{t`Leave ${community.name}?`}</Heading>
    <Text>
      {t`Your reactions and comments in it are removed.`}
    </Text>
    <DialogActions>
      <Button size="sm" variant="ghost" onclick={oncancel} disabled={busy}>{t`Stay`}</Button>
      <Button size="sm" variant="danger" onclick={onleave} disabled={busy}>{t`Leave community`}</Button>
    </DialogActions>
  {/if}
</Dialog>
