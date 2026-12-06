# Sessions: left out of the MVP

Ideas and template features not in the rewrite. None are planned.

- A settings form to correct the detected shell, terminal app and tmux path,
  as the Starter Pack's tmux example had, and to change the prefix of the
  sessions the app creates (`cr`) and the
  branch Complete merges into (`main`), all constants in `sessions.rs` now. The app detects them once per run;
  restarting it detects again.
- The per-pane rows the template showed: each window and pane with its
  state (at a prompt, running, exited), its processes and the git status of
  its directory. The list shows one Claude Code status per session now.
- A list of every running Claude Code session, in tmux or not, as the
  template had under the tmux list. Only those in the app's sessions show.
- Showing every Claude Code session in a tmux session with several (only the
  most recently updated one shows), and the git branch of its directory.
- Start a session from a review: open Claude Code in the reviewed repository.
- Kill a tmux session from the list without touching its worktree (both
  Complete choices remove the worktree).
- Rebase a session's branch on the main branch from the list, for when
  Merge into main refuses because the main branch moved on.
- Choose which commit or branch the new worktree's branch starts from; it is
  the repository's current HEAD now.
- Remember the command a session was created with, so Continue can type it
  again instead of the agent's plain resume command.
- Remember a session's port with its worktree (in the repository's git
  config, say), so Continue starts it on the same port as before instead of
  the lowest free one, and bookmarks keep working. A Port field on Continue
  would do too.
- Make the port on a session card a link that opens
  `http://localhost:<port>` in the browser (needs the opener plugin).
- A slot number next to `PORT` for repositories with several servers, each
  reserving a block of ports, instead of spreading them by a thousand from
  `PORT`.
- Check that a session's port is free on the Mac, not only among the app's
  sessions, since another app may hold it.
- Look deeper than the first level of the watched directories for
  repositories, or follow `git worktree list` from any one repository.
- Choose the directory with a folder picker instead of typing the path.
- A searchable list of repositories on the new session page, in place of
  the plain select, once the repository directories hold many.
- Watch the repository of a session made from a custom path, so its
  worktree can be merged and closed from the list too.
- More Review choices on a card: one commit of the branch, or the changes
  since the last review. The links are made in `ReviewMenu.svelte` through
  `routes.js`, so a choice is one more `reviewShowUrl` call.
- The other direction: a session from a review (start or continue the
  worktree of the repository being reviewed), through `sessionsIndexUrl`
  or a `sessionNewUrl({ repository })` with the form filled in.
- Show Cursor's tool results and reply times, which its JSONL transcript
  leaves out, from its chat database (`~/.cursor/chats/…/store.db`). Its
  `blobs` table holds the tool results as JSON (`{"role":"tool", …}` with
  `toolCallId` and `toolName`), but the replies and the chat's order are in
  binary blobs reached from `meta`'s `latestRootBlobId`.
- On a session's page, read only the new lines of the transcript on each
  refresh instead of all of it, and keep the scroll at the bottom while
  the agent writes, as a chat app does.
- Codex: tell busy from idle by the rollout's last turn events
  (`task_started` without a `task_complete`) instead of recent writes, if
  Codex writes them, so a long command reads as busy, and show when it
  waits for an approval.
- Codex: when the process has no rollout open, find the newest rollout
  whose `session_meta` `cwd` is the pane's directory.
- Show a subagent's messages (Claude Code's sidechains) folded under the
  tool call that started it.
- Artifacts for other projects (`artifacts/README.md`): sessions in
  repositories other than this app's write to their own main checkout,
  which nothing serves. They could write to this app's
  `artifacts/<project>/<worktree>/` instead, with `bin/artifacts` (or the
  app) telling them where, and the cleanup on Merge and Close already
  names the project.
- Switching a session's model: `/model <name>` sent as a prompt works in
  both Claude Code and Codex (tested through the same tmux paste). A model
  picker on the session page could send it. Claude Code saves the choice as
  the default for new sessions; Codex keeps it for that session only.
- Tapping a session's push notification on the phone opens its page. The
  push carries `session_name`, but the app doesn't listen for taps yet
  (`tauri-plugin-notifications` reports them to JavaScript through its own
  npm package), so a tap only opens the app.
- Turning a phone's push off without unpairing: its bells can be turned off,
  but the token stays until the device is revoked or Apple rejects it.
