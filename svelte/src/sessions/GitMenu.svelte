<script>
  import { msgid, ngettext, t } from "ttag";
  import ChoiceMenu from "../lib/arc/components/ChoiceMenu.svelte";
  import MenuChoice from "../lib/arc/components/MenuChoice.svelte";
  import { ConfirmDialog, Label, Select, Text, Textarea } from "../lib/components/index.js";

  let { name, git, mainBranch, onCommit, onRebase, onMerge, onClose, class: class_ = undefined } = $props();

  const CHANGES = [
    ["conflicted", t`Conflicted`],
    ["unstaged", t`Unstaged`],
    ["untracked", t`Untracked`],
    ["staged", t`Staged`],
  ];

  /** `3 unstaged changes`, for the most important kind of change. */
  function changeCount(key, count) {
    if (key === "conflicted") return ngettext(msgid`${count} conflicted file`, `${count} conflicted files`, count);
    if (key === "unstaged") return ngettext(msgid`${count} unstaged change`, `${count} unstaged changes`, count);
    if (key === "untracked") return ngettext(msgid`${count} untracked file`, `${count} untracked files`, count);
    if (key === "staged") return ngettext(msgid`${count} staged change`, `${count} staged changes`, count);
    return null;
  }

  let dirty = $derived(git?.dirty ?? false);
  let summary = $derived.by(() => {
    if (!git) return t`no git status`;
    return changeCount(git.most_important_change, git[git.most_important_change]) ?? t`no changes`;
  });
  let branch = $derived.by(() => {
    if (git?.branch) return git.branch;
    const commit = git?.commit;
    return commit ? t`detached at ${commit}` : name;
  });
  let baseBranch = $derived(git?.base_branch && git.base_branch !== mainBranch ? git.base_branch : null);
  let mergeBranch = $derived(baseBranch ?? mainBranch);

  /** Confirms merging into `target`, then removing the worktree and branch. */
  function mergePending(target) {
    return {
      title: t`Merge ${branch} into ${target}?`,
      body: t`This fast-forwards ${target} with ${branch}, then removes the worktree, deletes the branch and closes the session.`,
      confirmLabel: t`Merge into ${target}`,
      run: () => onMerge(name, target),
    };
  }

  /** Confirms rebasing the branch onto `target`, which keeps the session. */
  function rebasePending(target) {
    return {
      title: t`Rebase ${branch} onto ${target}?`,
      body: t`This replays the commits of ${branch} on top of the latest ${target}. If they conflict, the rebase is aborted and nothing changes.`,
      confirmLabel: t`Rebase onto ${target}`,
      run: () => onRebase(name, target),
    };
  }

  const HISTORY_OPTIONS = [
    ["none", t`None`],
    ["prompts", t`Prompts`],
    ["prompts_and_replies", t`Prompts and replies`],
    ["full", t`Full history`],
  ];

  let committing = $state(false);

  /** @param {FormData} values */
  function commit(values) {
    committing = false;
    onCommit(name, String(values.get("message")), String(values.get("history")));
  }

  /** The action waiting for confirmation: `{ title, body, confirmLabel, run }`. */
  let pending = $state(null);

  function confirmThenRun() {
    const { run } = pending;
    pending = null;
    run();
  }
</script>

<ChoiceMenu label={t`Git`} title={t`Git: ${summary}`} class={class_}>
  {#snippet children({ close })}
    {#if dirty}
      <li class="menu-title whitespace-normal font-normal text-base-content/70">
        <p class="git-summary">{summary}</p>
        <dl class="git-details">
          <dt>{t`Branch`}</dt>
          <dd>{branch}</dd>
          {#if git.upstream}
            <dt>{t`Upstream`}</dt>
            <dd>{git.upstream}</dd>
            <dt>{t`Commits`}</dt>
            <dd>{t`${git.ahead} ahead, ${git.behind} behind`}</dd>
          {/if}
          {#each CHANGES as [key, label] (key)}
            <dt class={{ [`git-${key}`]: git[key] > 0 }}>{label}</dt>
            <dd>{git[key]}</dd>
          {/each}
        </dl>
        <p class="git-hint">
          {t`Commit or remove the changes before turning it into a branch or merging it into ${mergeBranch}.`}
        </p>
      </li>
      <MenuChoice
        label={t`Commit`}
        explanation={t`Commits every change in the worktree with a message you write, without asking the agent. It can save the session's history in the history folder first.`}
        onclick={() => {
          close();
          committing = true;
        }}
      />
    {:else}
      <MenuChoice
        label={t`Turn into branch`}
        explanation={t`Removes the worktree and closes the session but keeps the branch ${branch}, to check out, merge or delete later from the main checkout.`}
        onclick={() => {
          close();
          pending = {
            title: t`Turn ${branch} into a branch?`,
            body: t`This removes the worktree and closes the session. The branch ${branch} is kept.`,
            confirmLabel: t`Turn into branch`,
            run: () => onClose(name),
          };
        }}
      />
      {#if baseBranch}
        <MenuChoice
          label={t`Merge into ${baseBranch}`}
          explanation={t`Fast-forwards ${baseBranch}, the branch ${branch} was created from, with ${branch}, then removes the worktree, deletes the branch and closes the session. The work lives on in ${baseBranch}.`}
          onclick={() => {
            close();
            pending = mergePending(baseBranch);
          }}
        />
      {/if}
      <MenuChoice
        label={t`Merge into ${mainBranch}`}
        explanation={baseBranch
          ? t`Fast-forwards ${mainBranch} with ${branch}, which brings ${baseBranch}'s commits too, then removes the worktree, deletes the branch and closes the session. The work lives on in ${mainBranch}.`
          : t`Fast-forwards ${mainBranch} with ${branch}, then removes the worktree, deletes the branch and closes the session. The work lives on in ${mainBranch}.`}
        onclick={() => {
          close();
          pending = mergePending(mainBranch);
        }}
      />
      {#if baseBranch}
        <MenuChoice
          label={t`Rebase onto ${baseBranch}`}
          explanation={t`Replays the commits of ${branch} on top of the latest ${baseBranch}, the branch it was created from, so it can fast-forward it. Keeps the session. A conflict aborts the rebase and leaves the worktree as it was.`}
          onclick={() => {
            close();
            pending = rebasePending(baseBranch);
          }}
        />
      {/if}
      <MenuChoice
        label={t`Rebase onto ${mainBranch}`}
        explanation={t`Replays the commits of ${branch} on top of the latest ${mainBranch}, so it can fast-forward it. Keeps the session. A conflict aborts the rebase and leaves the worktree as it was.`}
        onclick={() => {
          close();
          pending = rebasePending(mainBranch);
        }}
      />
    {/if}
  {/snippet}
</ChoiceMenu>

{#if committing}
  <ConfirmDialog
    title={t`Commit the changes of ${branch}?`}
    confirmLabel={t`Commit`}
    onconfirm={commit}
    oncancel={() => (committing = false)}
  >
    <Text>{t`This commits every change in the worktree: ${summary}.`}</Text>
    <Label text={t`Commit message`}>
      <Textarea name="message" required rows="3" />
    </Label>
    <Label text={t`Save the session's history`}>
      <Select name="history" value="none">
        {#each HISTORY_OPTIONS as [value, label] (value)}
          <option {value}>{label}</option>
        {/each}
      </Select>
    </Label>
    <Text>{t`History goes in history/<date>-${branch}/ and is committed with the changes. Full history also copies the agent's own transcript file.`}</Text>
  </ConfirmDialog>
{/if}

{#if pending}
  <ConfirmDialog
    title={pending.title}
    confirmLabel={pending.confirmLabel}
    onconfirm={confirmThenRun}
    oncancel={() => (pending = null)}
  >
    <Text>{pending.body}</Text>
  </ConfirmDialog>
{/if}
