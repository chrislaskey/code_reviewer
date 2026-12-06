<!-- Where a phone signs in to the server this desktop app runs: the QR
     code the phone's camera opens Arc with, the tailnet address with a
     Copy button, or why there is none. Shown only on a desktop with a
     server of its own, with `title` as its heading when given. Used by
     Settings and the setup guide's phone_sign_in step, see
     docs/plans/phone-sign-in-qr-code.md. -->
<script>
  import { t } from "ttag";
  import { onWebServerTailnetAddressChanged, webServerPhoneSignInGet } from "../../lib/core/index.js";
  import { loaded } from "../../lib/loaded.svelte.js";
  import { Button, ErrorMessage, Heading, Text } from "../../lib/components/index.js";

  /** @type {{title?: string}} */
  let { title } = $props();
  const phoneSignIn = loaded(webServerPhoneSignInGet);
  let copied = $state(false);

  let answer = $derived(phoneSignIn.value);
  let shown = $derived(Boolean(phoneSignIn.error) || (answer && !("reason" in answer && answer.reason === "no_server")));

  $effect(() => onWebServerTailnetAddressChanged(phoneSignIn.reload));

  /** @param {string} url */
  async function copy(url) {
    try {
      await navigator.clipboard.writeText(url);
      copied = true;
    } catch {
      copied = false;
    }
  }

  /** @param {import("../../lib/core/tauri-commands.js").PhoneSignInUnavailable} reason */
  function reasonText(reason) {
    if (reason === "starting") return t`Finding this Mac's address on the tailnet…`;
    if (reason === "tailscale_not_installed")
      return t`Install Tailscale on this Mac and on your phone, then reopen Arc. Your phone reaches this Mac's server through it.`;
    if (reason === "tailscale_not_up") return t`Tailscale is not connected on this Mac. Connect it, then reopen Arc.`;
    if (reason === "tailscale_serve_failed")
      return t`Tailscale could not share this Mac's server on the tailnet. Reopen Arc to try again; the server's log says why.`;
    return t`This app runs no server of its own.`;
  }
</script>

{#if shown}
  <div class="flex flex-col gap-3">
    {#if title}
      <Heading level={2}>{title}</Heading>
    {/if}
    <ErrorMessage message={phoneSignIn.error} />
    {#if answer && "url" in answer}
      <Text>{t`Scan this code with your phone's camera. It opens Arc with this Mac's server filled in, ready to sign in.`}</Text>
      <!-- The SVG is drawn by the app, from its own address -->
      <div class="w-60 rounded bg-white [&>svg]:h-auto [&>svg]:w-full" data-phone-sign-in-qr-code>
        {@html answer.qr_code_svg}
      </div>
      <div class="flex flex-wrap items-center gap-3">
        <code class="rounded bg-base-200 px-3 py-2 break-all select-all">{answer.url}</code>
        <Button size="sm" onclick={() => copy(answer.url)}>{copied ? t`Copied` : t`Copy`}</Button>
      </div>
    {:else if answer && "reason" in answer}
      <Text tone="muted">{reasonText(answer.reason)}</Text>
    {/if}
  </div>
{/if}
