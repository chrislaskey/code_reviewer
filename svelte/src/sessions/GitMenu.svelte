<script>
  import { msgid, ngettext, t } from "ttag";
  import ChoiceMenu from "../lib/arc/components/ChoiceMenu.svelte";
  import MenuChoice from "../lib/arc/components/MenuChoice.svelte";
  import { ConfirmDialog, Text } from "../lib/components/index.js";

  let { name, git, mainBranch, onMerge, onClose, class: class_ = undefined } = $props();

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
    {/if}
  {/snippet}
</ChoiceMenu>

{#if pending}
  <ConfirmDialog
    title={pending.title}
    confirmLabel={pending.confirmLabel}
    variant="danger"
    onconfirm={confirmThenRun}
    oncancel={() => (pending = null)}
  >
    <Text>{pending.body}</Text>
  </ConfirmDialog>
{/if}
