<!-- A tmux session's or Rex terminal's status bar: its name and
     repository, the agent's status, and the Open, Review, Trace and Git
     menus (the Git menu for a Rex terminal only in a worktree), which move to a second line of smaller
     buttons on small windows. On a session's page.
     `actions` comes from createSessionActions (session_actions.js). -->
<script>
  import { t } from "ttag";
  import { reviewsShowUrl, tracesShowUrl } from "../lib/routes.js";
  import AgentBadge from "./AgentBadge.svelte";
  import Badge from "./Badge.svelte";
  import ChangesMenu from "./ChangesMenu.svelte";
  import { sessionTitle } from "./formatting.js";
  import GitMenu from "./GitMenu.svelte";
  import OpenMenu from "./OpenMenu.svelte";
  import RepositoryName from "./RepositoryName.svelte";

  let { session, mainBranch, actions } = $props();

  const ACTION_BUTTON_CLASS = "btn btn-ghost max-sm:btn-sm";

  let rex = $derived(Boolean(session.rex));
  let attached = $derived(session.attached_clients > 0);
</script>

<div class="session-header">
  <span class="session-title">
    <span class="name">{sessionTitle(session)}</span>
    <RepositoryName path={session.directory ?? ""} git={session.git} />
  </span>
  {#if session.agent}
    <AgentBadge session={session.agent} />
  {:else}
    <Badge text={t`no agent`} title={t`No agent is running in the session`} />
  {/if}
  {#if !rex && !attached}
    <Badge text={t`detached`} title={t`No terminal window is attached to the session, so Open starts a new one`} />
  {/if}
  <div class="session-actions">
    <OpenMenu
      name={session.name}
      port={session.port}
      {rex}
      onOpen={actions.showInTerminalApp}
      onOpenInBrowser={actions.openInBrowser}
      onOpenArtifacts={actions.openArtifactsInBrowser}
      onCopy={actions.copyText}
      class={ACTION_BUTTON_CLASS}
    />
    {#if session.directory}
      <ChangesMenu label={t`Review`} title={t`Open the changes in Reviews`} directory={session.directory} git={session.git} {mainBranch} urlFor={reviewsShowUrl} class={ACTION_BUTTON_CLASS} />
      <ChangesMenu label={t`Trace`} title={t`Trace a test through the changes in Traces`} directory={session.directory} git={session.git} {mainBranch} urlFor={tracesShowUrl} class={ACTION_BUTTON_CLASS} />
    {/if}
    {#if !rex || session.in_worktree}<GitMenu name={session.name} git={session.git} {mainBranch} onCommit={actions.commit} onRebase={actions.rebase} onMerge={actions.merge} onClose={actions.close} class={ACTION_BUTTON_CLASS} />{/if}
  </div>
</div>
