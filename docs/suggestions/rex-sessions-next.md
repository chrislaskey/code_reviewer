# Rex sessions: next steps

Rex sessions show beside tmux sessions on the Sessions pages, and New session
can start one. These were left out of the first version.

- **Git menu for Rex terminals outside a worktree.** The menu shows for a
  Rex terminal in one of the app's worktrees, found by its session's label,
  else by its program's directory. Merge and close end the Rex session too,
  only when its label is the worktree's name. A terminal in no worktree has no
  Git menu. Commit, rebase or merge could also work on any repository.
- **Bells for Rex sessions.** The finished-sessions watcher already sees Rex
  terminals in the list. The bell is hidden on their page because a
  notification would name the block ID, not the session label.
- **Continue a worktree in Rex.** A worktree with no session offers only
  "Open new tmux session".
- **Agent status from Rex.** Rex's `program_status` block method reports
  `working`, `blocked` or `idle` when a program sends OSC 7501. That could
  replace the guess from recent chat writes for Codex and Cursor.
- **One process list per refresh.** The tmux and Rex lookups each run `ps`
  and read Claude Code's status files on every refresh. They could share one.
- **Rex events instead of polling.** `rex events` streams changes, so the
  list could update without running the CLI every second.
- **Several agents in one Rex session.** Each terminal is titled with its
  session's label, so two agents in one session have the same title.
