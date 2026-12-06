<!-- The new session page: creates a git worktree of a repository and a tmux
     or Rex session named with the app's prefix in it, with a port of its own
     in PORT and a command typed in, and goes to the session's page. Rex is offered when it's installed.
     The repository is picked from those in the directories listed in
     Settings, or typed as a custom path, from ~ when none are listed; the
     server adds a custom path's repository to the list. -->
<script>
  import { jt, t } from "ttag";
  import { Link, Page, TranslatedParts } from "../lib/components/index.js";
  import { navigateToUrl } from "../lib/router.js";
  import { sessionsDirectoriesEditUrl, sessionsShowUrl } from "../lib/routes.js";
  import { onMount } from "svelte";
  import Button from "../lib/components/Button.svelte";
  import Header from "../lib/arc/components/Header.svelte";
  import InfoPopover from "../lib/arc/components/InfoPopover.svelte";
  import SegmentedControl from "../lib/arc/components/SegmentedControl.svelte";
  import {
    sessionsCreate,
    sessionsDefaultPortGet,
    sessionsDirectoriesGet,
    sessionsSettingsGet,
  } from "../lib/core/index.js";
  import { log } from "../lib/arc/log.svelte.js";
  import LogList from "../lib/arc/LogList.svelte";
  import StillWaves from "../lib/arc/components/StillWaves.svelte";
  import TopBackgroundPattern from "../lib/arc/components/TopBackgroundPattern.svelte";

  // The select's value for typing a path instead of picking a repository.
  const CUSTOM_PATH = "";

  let newSession = $state({ kind: "rex", name: "", repository: "~", baseBranch: "", command: "claude", port: "" });
  /** @type {{path: string, label: string}[]} */
  let repositories = $state([]);
  let repositoryChoice = $state(CUSTOM_PATH);
  let creating = $state(false);
  let prefix = $state("");
  let rexInstalled = $state(false);

  const KIND_OPTIONS = [
    { value: "rex", label: "rex" },
    { value: "tmux", label: "tmux" },
  ];

  async function submit(event) {
    event.preventDefault();
    const name = newSession.name.trim();
    creating = true;
    try {
      const sessionName = await sessionsCreate({
        kind: newSession.kind,
        name,
        repository: repositoryChoice === CUSTOM_PATH ? newSession.repository : repositoryChoice,
        base_branch: newSession.baseBranch,
        command: newSession.command,
        port: Number(newSession.port),
      });
      navigateToUrl(sessionsShowUrl(sessionName));
    } catch (error) {
      log(t`Creating ${name} failed: ${error}`);
      creating = false;
    }
  }

  onMount(() => {
    sessionsSettingsGet()
      .then((detected) => {
        prefix = detected.settings.session_name_prefix;
        rexInstalled = detected.rex_installed;
        if (newSession.baseBranch === "") newSession.baseBranch = detected.settings.main_branch;
      })
      .catch((error) => log(t`Detecting the settings failed: ${error}`));
    sessionsDirectoriesGet()
      .then((found) => {
        repositories = found.repositories;
        if (repositories.length > 0 && repositoryChoice === CUSTOM_PATH) repositoryChoice = repositories[0].path;
      })
      .catch((error) => log(t`Listing the repositories failed: ${error}`));
    sessionsDefaultPortGet()
      .then((port) => {
        if (newSession.port === "") newSession.port = String(port);
      })
      .catch((error) => log(t`Finding a free port failed: ${error}`));
  });
</script>

<!-- untranslated: code -->
{#snippet worktreeDirectory()}<code>.worktrees/{prefix}-&lt;name&gt;</code>{/snippet}
<!-- untranslated: code -->
{#snippet homeTilde()}<code>~</code>{/snippet}
{#snippet repositoryDirectoriesLink()}<Link href={sessionsDirectoriesEditUrl()}>{t`repository directories`}</Link>{/snippet}
<!-- untranslated: code -->
{#snippet portVariable()}<code>PORT</code>{/snippet}

<StillWaves rippleOnLoad />

<TopBackgroundPattern />

<Page wide class="with-waves">
  <Header>
    {t`New session`}
    {#snippet subtitle()}
      {t`Creates a git worktree of a repository and a tmux or Rex session, both named ${prefix}-…, running your shell in the worktree with a command typed in, then shows its page here.`}
    {/snippet}
  </Header>

  <form class="raised-panel new-session" onsubmit={submit}>
    {#if rexInstalled}
      <div class="field">
        <span class="field-label">
          <span>{t`Runs in`}</span>
          <InfoPopover title={t`What the session runs in`}>
            {t`tmux runs the session in your terminal app. Rex runs it as a session in the Rex app, its tab labeled with the port. Both show here side by side, with the agent's chat.`}
          </InfoPopover>
        </span>
        <SegmentedControl size="medium" value={newSession.kind} options={KIND_OPTIONS} onchange={(kind) => (newSession.kind = kind)} />
      </div>
    {/if}
    <div class="field">
      <span class="field-label">
        <label for="new-session-name">{t`Name`}</label>
        <InfoPopover title={t`What the name sets`}>
          <TranslatedParts
            parts={jt`The worktree goes in the repository's ${worktreeDirectory} directory, on a new branch of that name from the base branch, or on the existing branch. The prefix tells the sessions list which tmux sessions and worktrees were made here.`}
          />
        </InfoPopover>
      </span>
      <span class="prefixed-input">
        <span class="prefix" title={t`Sessions started here are named with this prefix`}>{prefix}-</span>
        <input
          id="new-session-name"
          bind:value={newSession.name}
          required
          spellcheck="false"
          placeholder={t`fix-login`}
        />
      </span>
    </div>
    <div class="field directory-field">
      <span class="field-label">
        <label for={repositories.length > 0 ? "new-session-repository-choice" : "new-session-repository"}>{t`Repository`}</label>
        <InfoPopover title={t`What the repository is`}>
          <TranslatedParts
            parts={jt`The repository to make the worktree of, from the ${repositoryDirectoriesLink} in Settings. Add a repository there, or a folder of them such as ~/code. A custom path is added there too. A leading ${homeTilde} is your home directory.`}
          />
        </InfoPopover>
      </span>
      {#if repositories.length > 0}
        <select id="new-session-repository-choice" bind:value={repositoryChoice}>
          {#each repositories as repository (repository.path)}
            <option value={repository.path} title={repository.path}>{repository.label}</option>
          {/each}
          <option value={CUSTOM_PATH}>{t`Custom path…`}</option>
        </select>
      {/if}
      {#if repositories.length === 0 || repositoryChoice === CUSTOM_PATH}
        <input
          id="new-session-repository"
          bind:value={newSession.repository}
          required
          spellcheck="false"
          aria-label={t`Repository path`}
        />
        <span class="field-hint">
          <TranslatedParts parts={jt`It's added to the ${repositoryDirectoriesLink}, to pick next time.`} />
        </span>
      {/if}
    </div>
    <div class="field">
      <span class="field-label">
        <label for="new-session-base-branch">{t`Base branch`}</label>
        <InfoPopover title={t`What the base branch is`}>
          {t`The branch a new worktree branch starts from. It's not used when a branch with the session's name already exists.`}
        </InfoPopover>
      </span>
      <!-- untranslated: a branch name -->
      <input
        id="new-session-base-branch"
        bind:value={newSession.baseBranch}
        required
        spellcheck="false"
        placeholder="main"
      />
    </div>
    <div class="field">
      <span class="field-label">
        <label for="new-session-command">{t`Command`}</label>
        <InfoPopover title={t`What the command does`} class="dropdown-end">
          {t`The command typed into the shell. Leave it empty for a shell at a prompt.`}
        </InfoPopover>
      </span>
      <input id="new-session-command" bind:value={newSession.command} spellcheck="false" />
    </div>
    <div class="field port-field">
      <span class="field-label">
        <label for="new-session-port">{t`Port`}</label>
        <InfoPopover title={t`What the port is for`} class="dropdown-end">
          <TranslatedParts
            parts={jt`Set in the session's ${portVariable} variable, for the servers started in the worktree to listen on, so each session's app runs on a port of its own. The suggested one is the lowest from 4001 up that no session started here holds.`}
          />
        </InfoPopover>
      </span>
      <input
        id="new-session-port"
        bind:value={newSession.port}
        type="number"
        min="1024"
        max="65535"
        required
        placeholder={t`Finding…`}
      />
    </div>
    <Button variant="primary" type="submit" disabled={creating}>{creating ? t`Creating…` : t`Create and open`}</Button>
  </form>

  <LogList />
</Page>
