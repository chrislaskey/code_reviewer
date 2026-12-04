<!-- A tmux session's or Rex terminal's page: the status bar of the sessions page, with the same
     actions, and the chat history of the agent running in it, read from the
     transcript the agent writes, Claude Code's, Cursor's or Codex's. The session is
     named in the path, `/sessions/<name>`, a Rex terminal by its block ID.
     Refreshes like the sessions page. -->
<script>
  import { msgid, ngettext, t } from "ttag";
  import NotificationBell from "./NotificationBell.svelte";
  import { Page } from "../lib/components/index.js";
  import { onMount } from "svelte";
  import Button from "../lib/components/Button.svelte";
  import Header from "../lib/arc/components/Header.svelte";
  import InfoPopover from "../lib/arc/components/InfoPopover.svelte";
  import {
    sessionsChatGet,
    sessionsGet,
    sessionsPromptImagesCreate,
    sessionsPromptsCreate,
    sessionsSettingsGet,
  } from "../lib/core/index.js";
  import { log } from "../lib/arc/log.svelte.js";
  import LogList from "../lib/arc/LogList.svelte";
  import { repeatWhileVisible } from "../lib/arc/repeat_while_visible.js";
  import { navigateToUrl } from "../lib/router.js";
  import { sessionNameFromPath, sessionsIndexUrl } from "../lib/routes.js";
  import ChoiceMenu from "../lib/arc/components/ChoiceMenu.svelte";
  import Icon from "../lib/components/Icon.svelte";
  import MenuChoice from "../lib/arc/components/MenuChoice.svelte";
  import { chatFilters, filterChatMessages } from "./chat_filters.js";
  import { chatFontSizes, loadChatFontSize, saveChatFontSize } from "./chat_font_size.js";
  import ChatMessage from "./ChatMessage.svelte";
  import ChatSummary from "./ChatSummary.svelte";
  import { contextUsagePercent, sessionTitle } from "./formatting.js";
  import GitStatus from "./GitStatus.svelte";
  import PromptForm from "./PromptForm.svelte";
  import { readFileAsBase64 } from "./prompt_images.js";
  import { createSessionActions } from "./session_actions.js";
  import SessionStatusBar from "./SessionStatusBar.svelte";
  import StillWaves from "../lib/arc/components/StillWaves.svelte";
  import TopBackgroundPattern from "../lib/arc/components/TopBackgroundPattern.svelte";

  const REFRESH_INTERVAL_MS = 5000;
  const REFRESH_RIPPLE_STRENGTH = 20;
  // Toggles for the prompt box's layout, each on or off by itself.
  const CHAT_LAYOUT_TOGGLES = [
    { value: "pinned", icon: "lucide-pin", title: t`Pin the prompt in view while the chat scrolls` },
    { value: "large", icon: "lucide-maximize-2", title: t`Make the prompt box taller` },
  ];

  const name = sessionNameFromPath(window.location.pathname);

  const rex = name?.startsWith("block:") ?? false;
  let mainBranch = $state("main");
  let session = $state();
  let sessionError = $state();
  let chat = $state();
  let chatError = $state();
  let chatFilter = $state("all");
  // `pinned` keeps the prompt in view while the chat scrolls; `large` makes it taller.
  let chatLayout = $state({ pinned: false, large: false });
  const CHAT_FILTERS = chatFilters();
  const CHAT_FONT_SIZES = chatFontSizes();
  let chatFontSize = $state(loadChatFontSize());
  let chatFontScale = $derived(CHAT_FONT_SIZES.find((size) => size.value === chatFontSize)?.scale ?? 1);
  let chatFilterLabel = $derived(CHAT_FILTERS.find((filter) => filter.value === chatFilter)?.label);
  let shownMessages = $derived(chat ? filterChatMessages(chat.messages, chatFilter) : []);
  // Newest first, each with the one shown before it in time, for "16 seconds later".
  let newestFirst = $derived(
    shownMessages.map((message, index) => ({ message, previous: shownMessages[index - 1] })).reverse(),
  );

  let title = $derived(session ? sessionTitle(session) : rex ? t`Rex terminal` : name);
  let working = $derived(session?.agent?.status === "busy");
  let promptDisabledReason = $derived(
    !session ? t`No running session to write to` : !(rex ? session.agent : session.agent?.tmux_pane_id) ? t`No agent running in the session` : "",
  );

  let waves;
  let refreshing = false;
  let lastRefreshError;

  async function refresh() {
    if (refreshing || name === null) return false;
    refreshing = true;
    try {
      session = await sessionsGet(name);
      sessionError = undefined;
    } catch (error) {
      sessionError = String(error);
    }
    try {
      chat = session?.agent ? await sessionsChatGet(name) : undefined;
      chatError = undefined;
    } catch (error) {
      chatError = String(error);
    }
    // Refreshes repeat, so only log an error once until it changes.
    const refreshError = sessionError ?? chatError;
    if (refreshError && refreshError !== lastRefreshError) log(t`Refreshing ${title} failed: ${refreshError}`);
    lastRefreshError = refreshError;
    refreshing = false;
    return !refreshError;
  }

  async function refreshFromButton(event) {
    const box = event.currentTarget.getBoundingClientRect();
    waves.ripple(REFRESH_RIPPLE_STRENGTH, box.left + box.width / 2);
    if (await refresh()) log(t`${title}: Refreshed`);
  }

  async function sendPrompt(prompt) {
    try {
      await sessionsPromptsCreate(name, { prompt });
      log(t`${title}: Sent the prompt`);
    } catch (error) {
      log(t`Sending the prompt to ${title} failed: ${error}`);
      return false;
    }
    // The agent writes the prompt to its transcript as it reads it.
    await refresh();
    return true;
  }

  async function attachImage(file) {
    try {
      const path = await sessionsPromptImagesCreate(name, { media_type: file.type, data_base64: await readFileAsBase64(file) });
      log(t`${title}: Saved the image at ${path}`);
      return path;
    } catch (error) {
      log(t`Saving the image for ${title} failed: ${error}`);
      return null;
    }
  }

  function toggleChatLayout(layout) {
    chatLayout[layout] = !chatLayout[layout];
  }

  const actions = createSessionActions({
    refresh,
    onFinished: () => navigateToUrl(sessionsIndexUrl()),
  });

  onMount(() => {
    let stopRefreshing;
    sessionsSettingsGet()
      .then((detected) => (mainBranch = detected.settings.main_branch))
      .catch((error) => log(t`Detecting the settings failed: ${error}`))
      .then(refresh)
      .then(() => (stopRefreshing = repeatWhileVisible(refresh, REFRESH_INTERVAL_MS)));
    return () => stopRefreshing?.();
  });
</script>

<svelte:window onfocus={refresh} />

{#snippet chatControls()}
  <div class="chat-controls">
    {#each CHAT_LAYOUT_TOGGLES as toggle (toggle.value)}
      <button
        type="button"
        class={["btn btn-ghost btn-sm btn-square", chatLayout[toggle.value] && "btn-active text-primary"]}
        title={toggle.title}
        aria-label={toggle.title}
        aria-pressed={chatLayout[toggle.value]}
        onclick={() => toggleChatLayout(toggle.value)}
      >
        <Icon name={toggle.icon} class="size-4" />
      </button>
    {/each}
    <ChoiceMenu title={t`The size of the chat's text`}
      class="btn btn-ghost btn-sm btn-square"
      align="start"
      caret={false}
    >
      {#snippet buttonContent()}
        <Icon name="lucide-a-large-small" class="size-4" />
      {/snippet}
      {#snippet children({ close })}
        {#each CHAT_FONT_SIZES as size (size.value)}
          <MenuChoice
            label={size.label}
            explanation={size.value === chatFontSize ? t`The current size.` : t`Makes the chat's text this size.`}
            onclick={() => {
              chatFontSize = size.value;
              saveChatFontSize(size.value);
              close();
            }}
          />
        {/each}
      {/snippet}
    </ChoiceMenu>
    <ChoiceMenu title={t`Which messages the chat shows`} class="btn btn-ghost btn-sm" align="start">
      {#snippet buttonContent()}
        <span class="max-sm:hidden">{t`Show`}</span>
        {chatFilterLabel}
      {/snippet}
      {#snippet children({ close })}
        {#each CHAT_FILTERS as filter (filter.value)}
          <MenuChoice
            label={filter.label}
            explanation={filter.explanation}
            onclick={() => {
              chatFilter = filter.value;
              close();
            }}
          />
        {/each}
      {/snippet}
    </ChoiceMenu>
  </div>
{/snippet}

<StillWaves bind:this={waves} rippleOnLoad />

<TopBackgroundPattern />

<Page wide class="with-waves">
  <Header>
    <a href={sessionsIndexUrl()} class="title-link">
      <Icon name="hero-chevron-left" class="size-5" />
      {title ?? t`No session`}
    </a>
    {#snippet subtitle()}
      {t`The session's status and actions, and the agent's chat history. Refreshes every 5 seconds.`}
    {/snippet}
    {#snippet actions()}
      {#if name !== null}<NotificationBell {name} />{/if}
    {/snippet}
  </Header>

  <section>
    {#if name === null}
      <div class="raised-panel empty muted">{t`The address names no session.`}</div>
    {:else if session}
      <div class="raised-panel" class:working>
        <SessionStatusBar {session} {mainBranch} {actions} />
      </div>
      {#if sessionError}
        <p class="hint muted">{t`${sessionError}. Showing it as it was last seen.`}</p>
      {/if}
    {:else if sessionError}
      <div class="raised-panel empty muted">{sessionError}</div>
    {:else}
      <div class="raised-panel empty muted">{t`Loading…`}</div>
    {/if}
  </section>

  <section class="mt-8">
    <div class="section-header">
      <div class="section-title">
        <h2 class="section-heading">{t`Chat`}</h2>
        {#if chat}
          {@const total = chat.messages.length}
          {@const shown = shownMessages.length}
          <span class="chat-count muted">
            {chatFilter === "all"
              ? ngettext(msgid`${total} message`, `${total} messages`, total)
              : ngettext(msgid`${shown} of ${total} message`, `${shown} of ${total} messages`, total)}
          </span>
          {#if chat.context_usage}
            <span class="chat-count muted" title={t`Context window used`}>{contextUsagePercent(chat.context_usage)}</span>
          {/if}
        {/if}
        <InfoPopover title={t`What the chat holds, and how prompts are sent`}>
          {#if chat}
            <ChatSummary {chat} />
          {:else}
            {t`Read from the transcript the agent writes as it works, once it has one.`}
          {/if}
          <p class="mt-2">
            {t`A prompt is typed into the agent's tmux pane or Rex terminal, then Enter, as if you typed it there. Nothing is sent until you press Enter or Send, and Shift+Enter starts a new line. A pasted, dropped or attached image is saved in the session's artifacts and its path put in the prompt, for the agent to read.`}
          </p>
        </InfoPopover>
      </div>
      <div class="flex items-baseline gap-2">
        <!-- Small windows have it in the status bar's Git menu above. -->
        {#if session?.git}<span class="max-sm:hidden"><GitStatus git={session.git} /></span>{/if}
        {#if name !== null}
          <Button class="btn btn-ghost" onclick={refreshFromButton}>
            <Icon name="hero-arrow-path-micro" class="size-4" />
            {t`Refresh`}
          </Button>
        {/if}
      </div>
    </div>
    {#if name !== null}
      <div class={["chat-prompt", chatLayout]}>
        <PromptForm
          draftKey={name}
          disabled={promptDisabledReason !== ""}
          disabledReason={promptDisabledReason}
          onSend={sendPrompt}
          onAttachImage={attachImage}
          onAttachmentError={(message) => log(t`${title}: ${message}`)}
          controls={chatControls}
        />
      </div>
    {/if}
    {#if chat}
      <div class="chat-history" style:zoom={chatFontScale}>
        {#each newestFirst as { message, previous } (message.id)}
          <ChatMessage
            {message}
            previousTimestamp={previous?.timestamp}
            agent={chat.agent}
            hasToolResults={chat.has_tool_results}
          />
        {/each}
      </div>
    {:else if chatError}
      <div class="raised-panel empty muted">{chatError}</div>
    {:else if !session && sessionError}
      <div class="raised-panel empty muted">{t`No chat history without a running session.`}</div>
    {:else if session && !session.agent}
      <div class="raised-panel empty muted">{t`No agent is running in the session.`}</div>
    {:else}
      <div class="raised-panel empty muted">{t`Loading…`}</div>
    {/if}
  </section>

  <LogList />
</Page>

<style>
  /* The title, a link back to the sessions; it looks like the plain title. */
  .title-link {
    display: inline-flex;
    align-items: center;
    gap: 0.25rem;
    color: inherit;
    text-decoration: none;
  }
</style>
