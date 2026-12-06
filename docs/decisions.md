# Decisions: rewriting the prototypes in the Starter Pack

The arc prototypes in `../existing/` were rebuilt here on the
Starter Pack template, as an MVP of two features: **Reviews** (what a change
did, from the prototypes) and **Sessions** (Claude Code sessions in tmux, from
the Starter Pack). This records each decision made along the way, the options
considered, and what was left out on purpose.

## 1. Where the code lives

**Decision:** `new/` holds the rewritten app, `existing/` holds the prototypes
untouched, as laid out before the work started. `new/` is a Cargo workspace of
two crates: `core/` (the analysis library, moved over from the prototypes
without changes to its logic) and `tauri/src-tauri/` (the desktop app). The
Starter Pack's `tauri/` directory is the base of `new/tauri/`.

Options: put the app at the repository root straight away, or keep it under
`new/` next to `existing/`. Kept the user's layout. Moving `new/` to the root
and deleting `existing/` is one `git mv` once the prototypes are no longer
needed for reference.

The Starter Pack's `phoenix/` directory was not copied. Nothing in the MVP
needs it, and it carries build output and databases.

## 2. No web server for now

**Decision:** the Axum crate and the `BackendAdapter` layer are gone. The
Rust side is the `core` crate plus Tauri commands. The frontend calls the
commands through one module, `tauri/src/lib/backend.js`, and nothing else
calls `invoke`. When a web server comes back, that file is the seam: each
function keeps its name and its request and response shapes, and sends them
over HTTP or a websocket instead.

`core` stays a separate crate rather than being folded into the Tauri crate,
because it is already a clean library with its own tests and no Tauri
dependency, and splitting it out again later would cost more than keeping it.

Decision 25 plans the server's return, for an iOS app as well as the
desktop.

## 3. Decoupling the Starter Pack from Phoenix

The Starter Pack's desktop app imports Svelte components Phoenix generates
(`$phoenix/components/*`), Phoenix's daisyUI theme and its theme script, and a
Rust crate from the Phoenix tree (`ecto_changeset`). **Decision:** copy the
four components the app uses (`Button`, `Header`, `Icon`, `ThemeToggle`), the
theme and the theme script into `tauri/src/lib/`, and drop everything else:
the websocket client, token store, offline sync, communities page, quick
search popup, the macOS bindings and their Cargo dependencies.

The theme keeps the Starter Pack's colours, daisyUI, the `phx:set-theme`
event and the `phx:theme` storage key, so when a Phoenix web UI joins the
app, the pieces line up again and the copies can go back to being imports.

## 4. Pages, one HTML entry each

**Decision:** keep the Starter Pack's one-HTML-file-per-page layout (Vite
multi-page), and name the pages by what they do:

| Page | File | Does |
| --- | --- | --- |
| Home | `src/index.html` | Links to the two features |
| New review | `src/reviews/new.html` | The form: repository, what to compare, rules, groups |
| Show review | `src/reviews/show.html?repo_path=…` | Runs the comparison and shows it |
| New trace | `src/traces/new.html` | The form: repository, what to compare (decision 20) |
| Show trace | `src/traces/show.html?repo_path=…&test_name=…` | Lists the tests and walks the calls below the picked one |
| Sessions | `src/sessions/index.html` | The tmux and Claude Code sessions |
| New session | `src/sessions/new.html` | Creates a session and opens it |
| Show session | `/sessions/<name>` (decision 23) | A session's status bar and its agent's chat history |

The review request travels from the form to the show page in the query
(at first as JSON in one parameter, since decision 14 as named parameters).
Options: a client-side router in one page, or server state. Neither exists
in the template; the query keeps every page independent and makes a review
reloadable and linkable. The form is also remembered in `localStorage`, as
in the prototype, so a new review starts from the last one.

## 5. Naming the backend commands

**Decision:** the Tauri commands take the core crate's verbs where the core
already has a function, and list/get/create/show otherwise:

| Command | Core function |
| --- | --- |
| `list_branches_and_recent_commits` | `git::list_branches_and_recent_commits` |
| `analyze_file_changes` | `AnalysisService::analyze_file_changes` |
| `get_function_diffs` | `AnalysisService::get_function_diffs` |
| `get_file_diffs` | `AnalysisService::get_file_diffs` |
| `list_tests` | `AnalysisService::list_tests` (decision 20) |
| `get_test_call_stack` | `AnalysisService::get_test_call_stack` (decision 20) |
| `get_session_settings` | `sessions::detect_settings` (cached) |
| `list_sessions` | `sessions::list_sessions` |
| `create_session` | `sessions::create_session` |
| `show_session_in_terminal_app` | `sessions::show_session_in_terminal_app` |
| `get_session` | `sessions::get_session` (decision 23) |
| `get_agent_chat_history` | `sessions::get_agent_chat_history` (decision 23) |
| `send_prompt_to_session` | `sessions::send_prompt_to_session` (decision 23) |

`analyze_file_changes` was kept over something like `get_review` because
nothing is stored: "analyze" says what happens when it is called. The
template's `tmux_example` module became `sessions`, with `get_tmux_status`
renamed to `list_sessions` and `open_tmux_session` to
`show_session_in_terminal_app`, which says it focuses or opens a window.

Only the commands the features use are exposed. The core crate's other
entry points (`analyze_changes`, `get_function_source`, `get_call_trace`)
stay in the library, tested, but have no command, no page and no UI
(`list_tests` and `get_test_call_stack` got theirs in decision 20). The
prototype's `greet` and `list_changed_files` commands were removed.

## 6. The two review views

The prototype had many renderers (chips, blocks, ledger, several code
layouts, an "outside the project" toggle). **Decision:** exactly two:

- **Node view** (`src/reviews/nodes/`, SvelteFlow): the group and file level.
  One row per group on a canvas: the files outside the group that call in as
  chips on the left, the group card listing its files in the middle, the
  files it calls out to as chips on the right, with edges between them. The
  "All changes" row at the top lists the groups. Clicking a file opens the
  Ledger view of its group; clicking a group, or a chip of a file that is
  itself changed, moves the canvas to that group. Hovering a line fades the
  chips of the other lines.
- **Ledger view** (`src/reviews/ledger/`, plain HTML): the file and function
  level. The files of one group, each as a ledger with three columns (File:
  the changed functions; Outputs: the calls they make, with calls into
  dependencies and the standard library dimmed or hidden by a toolbar
  toggle; Inputs: callers in other modules) and a Code footer. "Open all"
  and "Close all" on the toolbar open or close every ledger and code block.
- **The tree** (`src/reviews/ReviewTree.svelte`) sits beside both views, like
  the file list of a pull request: All changes, every group under it, and
  the files of the chosen group under that group. One click always means the
  same view, as in the prototype: All changes and a group show the Node view
  moved to that row (a group also lists its files); a file shows the Ledger
  view of its group scrolled to the file.

Heights on the canvas are computed from the content (`nodes/layout.js`), as
in the prototype, so nothing measures the DOM.

The prototype drew the file-level chips view on ReactFlow too. It was left
out: the Node view covers groups and files, the Ledger view covers files and
functions, and one renderer per level keeps the code small.

## 7. SvelteFlow

`@xyflow/svelte` 1.7 replaces `@xyflow/react`. The custom nodes are Svelte
components that read what to highlight and what a click does from a Svelte
context the canvas sets, so they stay presentational, as the prototype's
nodes did with a React context. The canvas pans on scroll and zooms with
⌘ and the wheel, and follows the page's theme.

## 8. The code footer

**Decision:** one layout, the prototype's default: one block per file holding
the code of every changed function, closed at first. Hovering a function in
the ledger shows only its code; a click keeps it open. Files that were not
parsed (anything but Elixir or Rust with changed functions) show their changed lines
with context, and Markdown files can switch between the rendered HTML the
backend produces and the raw lines, as before.

Syntax colours use highlight.js on the frontend, as in the prototype.

## 9. Sessions: settings detected once, not edited

The template's tmux page had a settings form (shell, terminal app, tmux
path) the user could correct, passed with every call. **Decision:** the Rust
side detects the settings once per app run (`AppState.session_settings`, a
`tokio::sync::OnceCell`) and every command uses them. The sessions page shows
what was detected, read-only. This removed a form, the per-call settings
arguments and the state the two pages would otherwise have had to share. The
form is listed in `docs/suggestions/sessions.md` for when a wrong guess
actually bites.

The template's list and create were on one page; they are now
`sessions/index.html` and `sessions/new.html`, following index/new.

## 10. Sessions: only the app's own, by name prefix

The template listed every tmux session on the user's server, window by
window and pane by pane, with the processes and git status of each pane, and
every running Claude Code session underneath. For this app the question is
narrower: which review sessions did it start, and is Claude Code busy or
idle in each. **Decision:** every session the app creates is named
`<prefix>-<name>`, with the prefix `cr` (a constant in `sessions.rs`, held
in `Settings.session_name_prefix` so the pages read it and a settings form
could edit it), and the list shows only sessions named so. The new session
form shows the prefix in front of the name.

For each listed session the Rust side finds the agent running in one of its
panes. For Claude Code that is the session whose status file in
`~/.claude/sessions` names the pane, else a `claude` process on one of the
panes' ttys, which has no status (shown as "unknown"). Failing that, a
Cursor `agent` process on one of the panes' ttys: it writes no status file,
so its status is a guess (`cursor_agent.rs`): busy when the chat database
the process has open (found with `lsof`) was written to in the last 10
seconds, else idle. Failing that, a `codex` process, read the same way (decision
26). The pages call any of them just "agent". The card shows that status, the directory of
the current pane, and the Copy and Open buttons. The pane rows, process
lists, git statuses and the separate Claude Code list were dropped (see
`docs/suggestions/sessions.md`), and with them the app's `git.rs` module.

Options considered: a tmux environment variable or a session option to mark
the app's sessions instead of the name. The name is visible in `tmux ls` and
in the terminal window title, costs one `list-sessions` call to filter, and
survives tmux restarts the same way; the others would need a second call per
session.

## 11. Sessions: a new session is a worktree

The template's form made a tmux session in any directory. A review session
here is meant to work on a branch of its own without touching the user's
checkout. **Decision:** the form takes a repository instead of a directory,
and `create_session` first adds a git worktree at
`<repository>/.worktrees/cr-<name>` (`git_worktree.rs`), on a branch named
`cr-<name>` created from the repository's current HEAD, or on the existing
branch of that name, then starts the tmux session in it. The branch, the
worktree directory and the tmux session share the one name, prefix
included, so the worktree is matched to its session by name alone and the
session name validation covers the branch name too.

`/.worktrees/` is appended to the repository's `.git/info/exclude` the first
time, when git doesn't already ignore it, so the worktrees never show as
untracked in the main checkout and nothing has to be committed. A
repository without commits is refused with a message, since there is no
HEAD to branch from. The worktree is left in place when the tmux session
ends; removing it is listed in `docs/suggestions/sessions.md`.

Options: Claude Code's own `.claude/worktrees/<name>` layout, or a sibling
directory next to the repository. `.worktrees/` keeps the app's worktrees
apart from the ones Claude Code manages (it cleans up its own), and inside
the repository where they are found again.

## 12. Sessions: worktrees outlive tmux and can be continued

After a restart the tmux sessions are gone but the worktrees remain, with
the work and Claude Code's conversation in them. **Decision:** the list
also shows the app's worktrees with no session running, under the sessions,
with a Continue button that starts a tmux session named after the worktree
in it, types `claude --continue` and opens it in the terminal app (see
decision 28 for other agents).

The worktrees are found in the repositories under watched directories: a
list the person edits in Settings, Repository directories (kept in the
server's data folder, see `sessions::directories`; empty at first, and
a custom path a session is made in is added to it),
each looked at together with its first-level subdirectories, and `git
worktree list --porcelain` run in every one that has a `.git` entry. Only
worktrees whose directory is named `cr-…` count, as with the sessions. A
worktree whose session is running shows as the session, not twice.

Options: record the worktrees the app creates in a file of its own, or scan
for worktrees with `find`. Asking git in the watched repositories needs no
state the user could lose or that could go stale, and the first-level scan
costs one `git worktree list` per repository every refresh, which is quick
for a directory of a few dozen repositories.

## 13. Sessions: finished from the list, with the git status in view

`bin/worktree` (on `main` since the rewrite) finishes a worktree from inside
it: `merge` fast-forwards `main` with the branch, removes the worktree,
deletes the branch and closes the tmux session; `close` removes the worktree,
keeps the branch and closes the session. Both refuse uncommitted changes.
**Decision:** the same two actions on every session and worktree card,
done by the Rust side (`git_worktree::
merge_worktree` and `close_worktree`, then `tmux kill-session`) with the
same refusals and the same order, git first and tmux last so a refusal
leaves the session running. The main branch is a setting
(`Settings.main_branch`, `main`) like the prefix. The command answers with a
sentence saying what was done, which the page logs.

Each card also shows the git status of its directory, as a shell prompt
does: the branch, coloured by whether the worktree is dirty, then counts of
staged, unstaged, untracked and conflicted files and how far the branch is
ahead of or behind its upstream. This brought back the `git.rs` module and
`GitStatus.svelte` dropped in decision 10, now once per session or worktree
rather than once per pane.

The two actions sit behind one Complete button with a caret, a dropdown of
"Merge into main" and "Turn into branch", each with a sentence saying what
it does, since the script's `merge` and `close` names don't say what
happens to the branch. Both choices are disabled while the status is dirty,
with the reason under them, since the Rust side would refuse.

No confirmation dialog: as with the script, nothing is lost. Merge into main
is a fast-forward and Turn into branch keeps the branch, and both refuse a
dirty worktree.

## 14. Pages link to each other by URL, through one module

The Sessions list wanted a way into Reviews: review the uncommitted changes
of a worktree, or everything its branch changed against `main`. The first
such link between the two features, and more will follow (a session from a
review, a commit from a card).
**Decision:** a page's input is its query, flat and named the way a web
server would read it (`/reviews/show.html?repo_path=…&base_ref=main&
head_ref=arc-fix&compare_from_merge_base=true`, a list as a repeated key),
and `src/lib/routes.js` is the one module that knows every page's path and
parameters: `reviewShowUrl(request)`, `reviewNewUrl(request)`,
`sessionsIndexUrl()` and so on, and `reviewRequestFromSearch(search)` for
the page reading its query. The parameter names are the core crate's request
fields, so the URL is the request. Every link in the app goes through it,
the nav strip and the home page included, and nothing else spells out a
path. The show page's `request` JSON parameter went away: a named query is
readable, hand-writable and what a web server would take unchanged, so the
same links keep working if a server joins the app. "Edit review" now links
to the new page with the request in the query, and the form starts from it
(`formFromRequest`) rather than from `localStorage`.

So the Review menu on a card is a `ChoiceMenu` of plain links: "Recent
changes" is `reviewShowUrl({ repo_path })`, "All changes" is the branch
against the main branch from the merge base. Nothing in the sessions code
knows how reviews work, and nothing in the reviews code knows about
sessions. The menu itself became shared with Complete: `ChoiceMenu` (the
button, the caret, closing) and `MenuChoice` (a label, a sentence, a link
or a button) in `src/lib/components`.

## 15. Rust files, read the same way as Elixir

Reviews of this app itself need its Rust read as Elixir is: functions by
file, calls out, callers in, tests. **Decision:** a second `LanguageAnalyzer`
on the tree-sitter-rust grammar (`core/src/analysis/rust.rs`), with the
shared index, changes, diffs and call links untouched apart from two
additions. Everything after parsing is still language independent.

What a Rust function is called: the file's module path from the Cargo
layout (`core/src/git.rs` is `core::git`, `src/lib.rs` is `crate`, a
nested `mod tests` is `core::git::tests`), plus the type for methods
(`core::git::Repo.open/1`). The arity leaves out `self`, so it is the number
of arguments a call writes. A one-function `impl` block (`impl From<A> for
B`, `impl Display for B`) is read as that function with its header; a type
with several such impls merges them into one function with several clause
ranges, as Elixir clauses are. `#[test]` functions are tests. Doc comments
and attributes directly above a function belong to it.

How calls are matched, without a type checker:

- Paths follow `use` declarations, `crate`, `super`, `self`, `Self` and the
  file's own items: `Billing::charge(x)` and `self.total()` name one module.
  `use super::*` in a test module makes an unknown `Foo` any `Foo` of the
  globbed modules. These resolve only against functions the project
  defines (`RawCallTarget::ByName`, new), so a derived or standard method
  reached through a project type (`Foo::default()`) is dropped, not shown
  as an outside call.
- A method call on any other value (`order.total()`) is matched by name
  and arity alone, and only when the project defines exactly one such
  function. Names the standard library uses everywhere (`get`, `push`,
  `len`, `iter`, ...) are never matched this way.
- Paths outside the crate (`std::fs::read_to_string`, `serde_json::from_str`)
  are calls outside the project, dimmed or hidden as Elixir dependencies
  are. A path into another workspace crate uses the package name
  (`arc_core::git`) while the index names the crate by its
  directory (`core::git`); the resolver accepts a module that ends the same
  way after the first segment when there is exactly one (the second shared
  addition).
- Arguments of macros (`assert_eq!`, `format!`, `vec!`) are parsed again as
  expressions, in place, so calls inside them are found with their lines.
- `Self::helper` or `Type::helper` passed as a value (to `map`) is a call
  with unknown arity. A bare `helper` passed as a value is not: it cannot
  be told from a variable.

Module rules accept `::` paths as well as `.` ones: `core::git` covers
`core::git::Repo`, and `core::git::run_git` or `core::git.run_git` names
the function. Function labels keep the tool's `Module.name/arity` form for
both languages. The ledger highlights function code in the file's language
instead of always Elixir.

## 16. Sessions: a port per session, in `PORT`

Most repositories reviewed here are web apps with a dev server, and two
worktrees of the same repository start it on the same port, so the second
fails or, worse, the user tests the wrong one. **Decision:** every session
gets a port of its own, set in its tmux environment as `PORT` (`tmux
new-session -e`, tmux 3.2 or later), so the shell and everything started in
the session see it. The new session form has a Port field, filled in with
the lowest port from 4001 up that none of the app's running sessions holds
(`get_default_session_port`, read back with `tmux show-environment`), which
with no gaps is 4000 + the session count + 1; the user may type another,
and a port another session holds or one below 1024 is refused. Continue
takes the default without asking. The session card shows the port.

The repository decides what to do with the number. This repository's
`bin/dev` makes Vite listen on `PORT` and points Tauri at it with
`--config`, keeping 1420 when `PORT` is unset so nothing changes outside a
session. A repository with several servers (a Phoenix app with an Axum
server, say) spreads them from `PORT`, such as `PORT` for the first and
`PORT + 1000` for the next, so consecutive session ports never meet. The
same number can tell dev databases apart (`myapp_dev_4001`).

Options considered: a small slot number (1, 2, 3) with each repository
deriving `4000 + slot * 10 + offset`, which handles several servers with
blocks of ten but makes every repository do arithmetic before a
single-server app works, and leaves the form showing a number nobody can
paste into a browser; named ports the repository declares in a file of its
own, which is the most explicit but adds a format to maintain; and dynamic
ports each server picks at start, which need no allocation but change
between runs. `PORT` works with no change for the many servers that already
read it, and the form shows the address the app will be on.

The port is not remembered with the worktree: a continued session gets the
lowest free port again, which can differ from the last run. Remembering it
is in `docs/suggestions/sessions.md`.

## 17. Left out on purpose

Each of these existed in a prototype or the template and was dropped from
the MVP. See `docs/suggestions/` for the list to bring back from.

- The Axum server, the shared React frontend and `BackendAdapter`. The
  server is planned to come back in decision 25.
- The explorations pages and the ReactFlow file-level views. The test call
  stack page came back as Traces in decision 20; its canvas version did not.
- The "Folded" choice for calls into dependencies (a "+N in dependencies and
  stdlib" line); only "Dimmed / Hidden" remain.
- Highlighting the tree item of the section on screen as the page scrolls.
- The Phoenix window, login, websocket client, offline sync and quick search.
- Editable session settings.
- Opening links from rendered Markdown in the browser (clicking one does
  nothing).

## 18. Verification

`bin/check` runs what `AGENTS.md` asks for: `cargo fmt --check`, `cargo
clippy --workspace --all-targets -D warnings`, `cargo test --workspace`,
`cargo audit`, plus `pnpm check` (svelte-check) and `pnpm build`.

## 19. What was verified

On 2026-10-27, with `bin/check` passing (fmt, clippy, 126 Rust tests,
svelte-check, Vite build, cargo audit with two allowed unmaintained-crate
warnings from Tauri's dependency tree):

- `cargo tauri dev` builds and opens the app without errors.
- The pages were driven in headless Chrome against the Vite dev server, with
  Tauri's `invoke` bridged over HTTP to the same Rust code the commands call
  (a throwaway bridge outside the repository). Checked by screenshot: the
  home page; the new review form reading the branches of a repository and
  submitting; the show page in the Node view with group cards, chips and
  edges, hover fading, a chip click scrolling to a group, light and dark;
  the Ledger view with the tree, the three columns, markers, hovering a
  function to preview its code and pinning it, and a jump link scrolling to
  another file; the sessions page listing tmux and Claude Code sessions; the
  new session form with the detected directory.
- Later the same day, after decision 10: the sessions page listing only
  `cr-` sessions (one with a shell at a prompt, created with tmux directly
  for the check) and the new session form showing the `cr-` prefix, driven
  the same way.
- After decisions 11 and 12: `git_worktree.rs` is covered by tests on
  temporary repositories (a new branch, an existing branch, a repository
  without commits, the exclude file, listing the worktrees under a watched
  directory). The sessions page was driven in headless Chrome again with a
  `cr-` worktree of a temporary repository under a watched directory,
  showing the worktree card with Continue. Creating or continuing a session
  end to end opens a terminal window, so that was left to the user.
- After decision 13: merging and closing are covered by tests on temporary
  repositories (a merge, a dirty worktree refused, a diverged branch
  refused, a clean close keeping the branch). The page was driven again
  with a temporary repository holding a clean and a dirty worktree and a
  tmux session in the clean one: the git status showed on each card, the
  choices were disabled on the dirty one, and Merge into main on the clean one
  merged, removed the worktree and closed the session through the page.
  The Complete menu was then checked the same way with a canned `invoke`
  (no Rust side), as only the page changed: both choices, the sentences,
  disabled on a dirty worktree, closing on an outside click and on Escape.
- After decision 14: the Review menu's links were followed in the same
  headless setup: the show page sent the request parsed from the flat query
  to `analyze_file_changes`, Edit review opened the form filled in from it,
  and a flat link (with repeated `group_include` parameters) against the
  real core on a test repository showed its groups and files.
- After decision 15: `bin/check` passing (154 Rust tests, the new
  ones in `core/src/analysis/rust.rs` and `core/tests/rust_analysis.rs`).
  Indexing this repository found 562 functions in 43 Rust files, 154 of
  them tests, with 968 calls resolved to project functions and 247 outside
  it, including a Tauri command's call into `core` through the package
  name. The show page was driven in headless Chrome on the worktree's own
  uncommitted changes with `invoke` bridged to the real core: the Rust files
  were parsed, the ledger listed `name/arity` functions with their outputs
  and callers across files, and the code footer showed doc comments,
  attributes and Rust syntax colours.
- Not exercised: creating a session and opening one in the terminal app
  (both would open windows on the Mac the tests ran on). The code paths are
  the Starter Pack's, unchanged apart from where the settings come from.
- After decision 16: `tmux.rs` creates a session with a variable set and
  reads it back on a private tmux server, the lowest free port and the
  port check are unit tests, and `bin/check` passes. Vite started with
  `PORT=1422` listened there. The new session form and the list were driven
  in headless Chrome with a canned `invoke`: the Port field filled in from
  `get_default_session_port`, the form sent the typed port as a number, and
  the cards showed `port 4001` and nothing for a session without one. Not
  exercised: `bin/dev` opening the Tauri window on the overridden dev URL,
  and a session created end to end with `PORT` in its environment (both
  open windows).
- After decision 20: `bin/check` passing. The trace pages were driven in
  headless Chrome with `invoke` bridged to the real core: the new form
  submitting to the show page; this repository's 154 Rust tests listed and
  one walked (101 frames, 152 with system calls shown); a two-commit Elixir
  repository where the walked test reached a modified function, shown as a
  card with its diff, with Prev and Next change stepping to it and Close
  children and Close code folding the stack; the picked test kept in the
  URL across a reload and Edit trace filling the form. The sessions page
  was driven with a canned `invoke`: both cards show Review and Trace menus
  with the renamed choices linking to the two show pages.

## 20. Traces: the test call stack, back as a feature

The prototype's spike listed the tests of a comparison and walked the calls
below one, top to bottom like a stack trace, with each project function
shown in full and marked against the base (`core/src/analysis/
test_call_stack.rs`, kept in the library with its tests since decision 5).
**Decision:** bring it back as the third feature, **Traces**, built the
same way as Reviews: a new page with the form (`src/traces/new.html`), a
show page that takes the comparison from its query (`src/traces/show.html`),
two Tauri commands named after the core functions (`list_tests`,
`get_test_call_stack`, in `trace.rs`), two functions in `backend.js`, and
`traceNewUrl`, `traceShowUrl` and `traceRequestFromSearch` in `routes.js`.
The Trace link sits next to Review in the nav, and every session and
worktree card has a Trace menu next to its Review menu with the same two
choices.

The show page lists the tests in the head on the left (by file, with a
search box, and a "LiveView tests only" switch when the repository has
any), and the picked test's stack on the right: changed functions as cards
with their diff, unchanged project functions as one-line cards, calls
outside the project as slim rows, with guide lines for the depth. The
toolbar shows or hides the system calls and the unchanged functions, opens
or closes every frame's code or children, and steps between the changed
frames. A click on a frame closes its code and the frames below it, or
opens both again. The picked test goes into the URL (`test_module`,
`test_name`, `test_arity`, the `FunctionId` fields) with
`history.replaceState`, so a reload or a bookmark lands on the same stack,
and "Edit trace" opens the form with the comparison filled in. The plain
HTML renderer was kept and the ReactFlow one left out
(`docs/suggestions/traces.md`).

Rather than copy the review pages, what both features need moved to
`src/lib/`, where the next feature finds it too:

- `comparison_form.js`: the comparison fields of a form (repository, mode,
  commit, branches), `buildComparison`, `comparisonFormFromRequest`,
  `describeComparison`, `describeRequest`, and `loadForm`/`saveForm` with
  a storage key per page. `reviews/review_form.js` builds on it, adding the
  module rules and groups.
- `components/ComparisonFields.svelte`: those fields as markup, reading the
  repository's branches and commits as the review form did.
- `components/SegmentedControl.svelte`, `components/Toolbar.svelte`,
  `components/CodeLines.svelte`, `syntax_highlight.js` and
  `change_styles.js`, moved out of `src/reviews/`.
- `code_page.css`: the layout of a page that fills the window
  (`.full-page`, was `.review-page`), the dotted background and the syntax
  colours, imported by both features' `app.css`.
- `routes.js` reads and writes the comparison parameters in one place for
  both request shapes.

On the Rust side the `run_analysis` helper (the blocking thread around the
core) moved from `review.rs` to `analysis.rs`, used by both command modules.

The sessions cards' two menus are one component, `ChangesMenu` (was
`ReviewMenu`), given the label, the title and the page function to link to
(`reviewShowUrl` or `traceShowUrl`). Its choices were renamed on the way:
"Recent changes" is now "Uncommitted changes" and "All changes" is
"Committed changes", since the old names did not say which is which.

Options considered: one show page with a view switch (Review / Trace)
instead of a feature of its own. The two take different inputs (a review
has rules and groups, a trace has a test), show different things and are
linked to separately from a session card, so separate pages keep each
page's query the request, as decision 14 wants.

## 21. Layout: a navigation gutter instead of a nav pill

The pages read as a website in a webview: a rounded nav pill across the
top, content centred under it. **Decision:** the navigation is a gutter
down the window's left edge (`AppNav.svelte`), with one square-ish tab per
page, an icon over one word: Home, Sessions, Review, Trace. The open tab is
joined to the page like a file folder's tab, and the page sits on top of the
gutter: the gutter is half a shade darker than the page, and the page's
edge with the open tab is one shape carrying the raised surfaces' ring and
shadow. The theme menu is a tile at the bottom of the gutter, whose list
opens up and to the right. Every page keeps its header (Sessions, New
review, …), set against the gutter rather than centred, and the two pages
that fill the window got a title row (Review, Trace) of the same size and
at the same top and left margins, with the comparison beside the title,
where the info bar was. The waves and the flow lines stay, starting where
the page does; the flow lines fade in from the left so the open tab meets
them softly.

The app name is gone from the chrome, and so is the title bar: the window
uses macOS's overlay title bar (`titleBarStyle: "Overlay"`, `hiddenTitle`
in `tauri.conf.json`), so the page and the gutter run to the top of the
window and the traffic lights sit in the gutter, as in Finder's or Mail's
sidebar. The native bar had been the OS's white or grey above a gutter
half a shade darker, with no edge between them, and it followed the OS
appearance rather than the app's theme. The gutter leaves 44px above its
first tab for the lights (`trafficLightPosition` puts them at 16, 16), and
the pages keep the bar's height clear above their titles (`--page-top`).
Since nothing native remains to drag the window by, the bar's strip over
the page, the room around the lights and the empty part of the gutter are
`data-tauri-drag-region`, which needs `core:window:allow-start-dragging`
in the capabilities; double-clicking them zooms the window as the title
bar did. Considered instead: ringing and shadowing the gutter's top edge
under the native bar, one CSS rule that reads the bar as part of the raised
page surface, which stays the fallback if the overlay misbehaves. The Home
tab may go later, once the home page has a purpose beyond linking to the
other three.

How the shape is drawn: the page's edge, top to bottom, bulging left around
the open tab with concave curves where they meet, is an SVG path
(`src/lib/folder_tab.js`) computed from the open tile's position and
redrawn when the gutter resizes, with a `drop-shadow` filter so one shadow
follows the whole outline, curves included. The shape is clipped at the
page's edge, so the 2px overlap that hides any seam never covers the page,
while the theme list can still open out of the gutter. Pure CSS was tried
first: a straight junction works with box shadows, and a curved one with
the inverted-corner trick, but the curve then carries no ring or shadow.

The gutter is `position: fixed`, like the waves and the pattern, and the
body leaves its width free with `padding-left`, so landing pages scroll as
before. Picked from static mockups served by the dev server for the
purpose and removed once decided (fourteen wide concepts, then icon rail,
inset sheet, unified toolbar, folder tab and title bar deep dives): the
user ruled out the inset sheet and an app mark in the rail, and chose the
curved tabs from the window edge over a straight junction and a
square-edged band. The tree beside the Review and Trace content shares the
page's background rather than a darker one, so the gutter is the only
darker surface in the window.

## 22. One document and a router: no blank window between pages

Switching pages flashed white. Each page was an HTML file of its own
(decision 4), so every link was a page load: an empty document until its
script mounted the page. **Decision:** one HTML entry, `src/index.html`,
and a client-side router, `sv-router`, set up in `src/lib/router.js`: the
path names the page, and a link swaps the page in place, with no page
load. The addresses stay paths and queries as decision 14 wants, without
the `.html`: `/`, `/sessions`, `/sessions/new`, `/reviews/new`,
`/reviews/show?repo_path=…`, `/traces/new`, `/traces/show?repo_path=…`.
`routes.js` still spells out every path and query, and now exports the
paths, which the router's table uses, so a path is named once. The pages
still read their query when they mount, and every link is still a plain
`<a href>`: the router intercepts same-origin clicks. The three places that
navigated from code (the two forms' submit, the new session's return to
the list) call `navigateToUrl` in `router.js`. A page is still reloadable
and linkable: the dev server answers every path with `index.html`, and so
does the bundled app, whose asset protocol falls back to `index.html`
(`get_asset` in tauri 2.12.5). A review has no id yet, so its page stays
`/reviews/show?…`; once reviews persist, `/reviews/:id` fits the same
table.

Chosen over SvelteKit in SPA mode (the official way, file-based routes and
layouts, but it replaces the Vite setup, moves the theme script to
`app.html` and brings the `$app` modules: an overhaul where a routing
layer was wanted) and over a hand-rolled router (a small matcher and
`pushState`; the project prefers a common library). `sv-router` is
Svelte 5 native, about 5kB, history-based by default, and pre-1.0
(0.19); its source was read before use. Hash routing was not considered:
the addresses are to stay real paths.

Two consequences. The pages are loaded lazily (`() => import(…)`), so
each page's code stays a chunk of its own, as the HTML entries were, and
`router.js` does not import the pages statically, which keeps it out of a
cycle with the pages that import `navigateToUrl`. And the router keeps the
page instance when only the query changes, so a layout around every page,
`RemountPageOnNavigation.svelte`, keys the page on the query string: a new
instance for every address, so a page reads its query once, at mount, as
before (the Review tab from a filled-in new review page gets a fresh form).
The trace page keeps its picked test in the URL with
`history.replaceState`, outside the router, so it does not remount; it
passes the router's history state through.

The stylesheets became one: `src/app.css` imports the pages' styles
(`reviews/styles.css`, `sessions/styles.css`, `lib/code_page.css`) in the
base layer, and the per-page `app.css` files are gone. No class names
collided.

The one flash left is the launch, and the window now opens in the theme's
colour. The webview's `backgroundColor` in `tauri.conf.json` is white, the
light theme's page; and the theme script keeps the page colour the
stylesheet gives the theme (under `phx:theme-background`) and paints it on
`<html>` before the stylesheet arrives, clearing it once the page has
loaded, so a dark theme opens dark.

## 23. Sessions: a session's page, with the agent's chat history

The list says whether an agent is busy, not what it is doing. **Decision:**
a page per session, `/sessions/<name>` (the full tmux name), opened from
the Open menu's "Open details". The choice shows only while a terminal is
attached and an agent runs, since that is when there is a chat to follow.
The page has the same status bar as the card: the name, badges and the
Open, Review, Trace and Git menus, all in `SessionStatusBar.svelte` with
the actions in `session_actions.js`, so both pages share one copy.
Merging or closing from the page goes back to the list, since the
session is gone. Under the bar is the chat, refreshed every 5 seconds as
the list is.

The chat is read in Rust (`claude_code_chat.rs`) from the transcript
Claude Code writes to `~/.claude/projects/<directory>/<session id>.jsonl`.
The session id comes from Claude Code's status file, which is now carried
on `AgentSession`. The file is found by its name in every project
directory, because the directory's name encoding isn't documented.
Sidechains (subagents) and bookkeeping lines are skipped. A user line is the
user's prompt only when its `origin.kind` is `human`; the other user lines
are ones Claude Code wrote (context with `isMeta`, the summary after a
compaction with `isCompactSummary`, slash commands and their output,
background task notices, interruptions) and become `claude_code` messages
with a `ChatNote` saying which kind and one line of what they hold. The All
filter shows them folded to one row; Last only and Yours only leave them
out, so a note never counts as a prompt. Each
tool call is paired with its result, and the content blocks of one
assistant message, written one per line, are joined. Text is rendered as
Markdown by the core crate's `render_markdown_html`, which drops raw HTML,
so the page can show it with `{@html}`. Tool inputs and results longer
than 20,000 characters are cut. The Rust side also counts what the chat holds
(`ChatSummary`: prompts, agent messages, tool calls by tool, failures,
when it started), shown in the info popover beside the heading. Like the status file, the transcript is
undocumented, so lines that don't parse are skipped.

Under the chat is a box to write back to the agent. Nothing is sent while
typing; Enter or Send sends it, and Shift+Enter starts a new line. The
prompt goes to the pane the agent runs in, which is now carried on
`AgentSession` as `tmux_pane_id`: from Claude Code's status file, otherwise
the pane whose tty the agent's process is on. It is pasted with `tmux
paste-buffer -p`, a bracketed paste, and Enter is sent 150 ms later. With
`send-keys -l`, each newline in a prompt would reach the agent as Enter and
send the first line alone. A prompt that fails to send stays in the box.

Cursor's `agent` chat is read by `cursor_agent_chat.rs` from the JSONL
transcript it writes to
`~/.cursor/projects/<directory>/agent-transcripts/<chat id>/<chat id>.jsonl`.
The chat id is the name of the directory of the chat database the process
has open (`~/.cursor/chats/<workspace hash>/<chat id>/store.db-wal`, found
with `lsof` as for its status), carried as `AgentSession::session_id`. Its
transcript holds less than Claude Code's: tool calls without results or
ids, and no times except the one written into each prompt's text
(`<timestamp>Thursday, Nov 5, 2026, 4:12 PM (UTC-5)</timestamp>`, parsed
with `chrono`); the prompt itself is in `<user_query>`. So `ChatHistory`
says which agent wrote it and whether it `has_tool_results`, and the page
leaves out "no result yet" and the result counts when it doesn't. The
chat database has the results, but holds the replies in a binary format
and orders the chat through a tree of hashed blobs, so it isn't read (see
`docs/suggestions/sessions.md`). The types both readers fill are in
`agent_chat.rs`. When both agents run in a session, Claude Code is the one
found, and new sessions start `claude` unless the form says otherwise.

## 24. Back and forward buttons

The router (decision 22) pushes every page onto the webview's history, but
nothing showed it. **Decision:** a browser's back and forward buttons, two
small carets at the window's top edge beside the gutter
(`NavigationHistoryButtons.svelte`), a direction with nowhere to go dimmed
rather than hidden. They are mounted once from `main.js`, outside the router,
so they outlive the pages that swap under them (`AppNav` is remounted with
each page). The history is the webview's own, a line as in a browser: going
back and then to a new page drops the pages that were ahead. Whether there
is somewhere to go comes from the Navigation API (`navigation.canGoBack`,
`canGoForward`, in `navigation_history.svelte.js`), which WebKit has had
since Safari 26.2; the buttons call `history.back()` and `history.forward()`,
which the router already follows. Considered instead: counting the entries
in JS from the router's `_routerIndex`, which would lean on the router's
internals and miss pushes made elsewhere. Without the Navigation API both
buttons stay dim, and the page links work as before.

## 25. A backend server for desktop and mobile: HTTP on localhost and the tailnet

Built as planned, apart from what "As built" at the end lists. An iOS app is to drive the same backend as the
desktop app, and the backend runs arbitrary commands on the host
(`create_session` types a command into tmux), so whatever reaches it can
run code as the user. **Decision:** the Rust side becomes an Axum server
that every client talks to over HTTP, the desktop app included. It
listens on two addresses, with the same router and the same
authentication on both:

- `127.0.0.1`, for the desktop app. Never `0.0.0.0`.
- The Mac's Tailscale address (`100.x.y.z`), for the phone. Only devices
  the tailnet's access rules allow can reach it.

Every request carries a token in `Authorization`. The desktop's token is
made at first launch and kept in a file only the user can read (`0600`,
or the Keychain); each phone gets its own when it is paired, so one can
be revoked alone. The token is what stops web pages: a page in any
browser on the Mac or on a tailnet device can send requests to either
address, but cannot know the token, and the header forces a CORS
preflight, which the server denies (it sends no CORS headers). The server
also rejects an unexpected `Host` (DNS rebinding). The tailnet listener
adds a check per connection: the peer address must be a tailnet one, and
Tailscale's local API (`whois`, the `tailscale-localapi` crate) must name
one of the user's devices. The listening address alone is not trusted to
keep other networks out.

The shape, so the server can later leave the desktop app for a background
program (launchd) without a rewrite:

- `server/`: no Tauri dependency. `router(state) -> axum::Router`, one
  start function per listener, `server::start(config)` returning a handle
  to shut it down, and the Tauri-free modules moved out of `src-tauri`
  (`sessions`, `tmux`, `git_worktree`, `terminal_app`, `process`, `git`,
  the agent modules). It owns the state `AppState` holds today.
- Routes are `POST /api/<command_name>` with a JSON body: the Tauri
  commands' names and request and response shapes, as decision 2 planned.
  Errors are a status code and `{ "error": "..." }`.
- `client/`: `BackendClient`, typed methods over `reqwest`, sharing the
  request and response types with the server.
- The desktop app calls `server::start` at launch and nothing else of the
  server: every call goes through `BackendClient` over localhost, even in
  the same process. Its Tauri commands become one-line client calls, and
  `backend.js` keeps calling `invoke`.
- The iOS app is a Tauri mobile app on the same Svelte pages, whose Rust
  side uses `BackendClient` over the tailnet. Mobile first, not a web view.
- Moving the server out later: a small binary calling `server::start`, and
  the desktop connecting to the running server instead of starting one.

The tailnet listener serves TLS (`tailscale cert`, `rustls`), though
WireGuard already encrypts the traffic, so a token never travels in plain
HTTP if the server ever runs outside Tailscale. Tests call the router
directly with `tower::ServiceExt::oneshot`, without a listener.

Considered:

- **A Unix socket for the desktop, `tailscale serve unix:<socket>` for the
  phone.** No TCP port on the Mac; `serve` gives HTTPS and identity
  headers. Dropped: once `serve` is on, port 443 of the tailnet address
  takes HTTP from browsers on tailnet devices anyway, so the phone's path
  needs the token all the same, and Windows has no Unix socket in Tokio
  (named pipes instead, which `serve` cannot target). The socket's one
  advantage, the OS checking the caller, the token file's permissions
  match: other users of the Mac cannot read it, and the user's own
  processes could open the socket too.
- **Only the tailnet listener**, the desktop connecting to its own
  `100.x` address. One listener, but the desktop app would stop working
  whenever Tailscale is off, logged out or starting.
- **The desktop calling the router in process** (`oneshot`), with no
  listener for it. Simpler now, but moving the server out would then need
  a local listener added.
- **Axum on `127.0.0.1` behind `tailscale serve`** without a token: web
  pages on the Mac could reach the backend, bypassing Tailscale, and the
  identity headers could be forged by anything local.
- **Embedding Tailscale (`tailscale-rs`)**, the server its own tailnet
  device: still a preview that refuses to run without an "unstable"
  environment variable. Worth another look later.
- **A protocol other than HTTP** (newline-delimited JSON, `tarpc`):
  browsers could not speak it, but HTTP keeps one protocol from desktop to
  a future public server, and the token covers browsers.
- **Without Tailscale:** a relay both sides connect out to, peer-to-peer
  with NAT traversal (iroh), or pairing on the same Wi-Fi. For a product
  shipped to others, where installing a VPN is friction; not needed for
  personal use.
- **A web view or PWA served by Axum** instead of an iOS app: the user
  wants the iOS app first.

A public server later would add TCP with TLS and user authentication as
another listener, with the router unchanged. It cannot run tmux and git
on the Mac, though: it would be a relay, the Mac keeping an outbound
connection to it and answering the HTTP requests passed through.

Steps, each small: create `server/` and move the Tauri-free modules into
it, with no change in behaviour; `router()` with the read-only routes
(reviews, traces, `list_sessions`) and `oneshot` tests; the localhost
listener with the token and `BackendClient`, the desktop's commands
switched to it; the remaining routes, `show_session_in_terminal_app` and
`open_session_in_browser` left off the tailnet listener since they act on
the Mac's screen; the tailnet listener with TLS, `whois` and pairing; the
iOS app.

As built (2026-11-12):

- **Crates.** `server/` holds `Backend` (`backend.rs`, one method per
  command), the two routers (`http_api.rs`: `localhost_router` with every
  route, `tailnet_router` without `show_session_in_terminal_app`,
  `open_session_in_browser` and the remote access routes, so a device can't
  pair others), the listeners and their access check (`access.rs`), and
  `start`. `client/` is `BackendClient`. The Tauri commands go through
  `BackendConnection` (`src-tauri/src/connection.rs`), the client of the
  server the app is connected to.
- **Tailscale through its command, not `tailscale-localapi`.** On macOS the
  app's local API is a TCP port with a password only the `tailscale`
  command knows how to find, so the server runs `tailscale status --json`,
  `whois --json` and `cert` (`tailscale.rs`), from `PATH` or the macOS
  app's bundle. The App Store build is sandboxed, so `cert` writes the
  certificate and key to standard output, not to files.
- **Remote access is a switch, off by default** (`remote_access.rs`,
  `remote_access.json`), on the new Remote page. While it is on, the
  tailnet listener runs on port 7443 of the Mac's Tailscale IPv4 address;
  when it can't start (Tailscale stopped, HTTPS certificates off in the
  tailnet), the page says why, and asking for the status tries again.
- **Pairing is copy and paste.** Pairing a device on the desktop's Remote
  page shows, once, a code holding the URL and a new token
  (`cr1-<base64url of JSON>`, `pairing_code.rs`); the phone's Remote page
  takes it, checks the computer accepts it, and keeps it in the app's data
  directory. `paired_devices.json` holds each device's name and a SHA-256
  of its token, never the token, and Unpair revokes it at once.
- **The tailnet listener** (`tailnet_listener.rs`) checks each connection
  before its TLS handshake: a Tailscale address, and `whois` naming a
  device of the Mac's owner (approvals kept for five minutes).
- **The client speaks TLS with `native-tls`**, Apple's on macOS and iOS,
  which trusts Tailscale's Let's Encrypt certificates.
- **iOS.** `cargo tauri ios init` generated `src-tauri/gen/apple`. On a phone
  the app starts no server; `get_app_platform` tells the pages which side
  they run on. A debug build installs and launches in the simulator.

Not verified yet: the tailnet listener end to end, since Tailscale was
stopped on the Mac it was built on; the desktop window itself (the client
tests run a real server, but the Tauri app wasn't launched); the iOS app
on a phone, which needs a signing team (`bundle > iOS > developmentTeam`).
Follow-ups are in `docs/suggestions/remote_access.md`.

## 26. Sessions: Codex as a third agent

The app found Claude Code and Cursor's `agent` in a session's panes.
**Decision:** OpenAI's Codex CLI is found the same way, as a third agent
(`AgentKind::Codex`), written before a Codex could be run here, from its
source and docs, so the guesses below are what to check first.

* **Process:** a process named `codex` on one of the panes' ttys, looked
  for after Claude Code and Cursor's `agent`. Installed with npm, Codex is
  a `node` wrapper around the native `codex` binary; the binary is found.
* **Status:** Codex writes no status file, so it is guessed as Cursor's is,
  from the writes to a file the process keeps open: its rollout,
  `~/.codex/sessions/<year>/<month>/<day>/rollout-<time>-<session id>.jsonl`
  (`$CODEX_HOME` instead of `~/.codex` when set). The helpers both use moved
  from `cursor_agent.rs` to `recent_writes.rs`.
* **Chat:** `codex_chat.rs` reads the rollout, found by the session id that
  ends its name, newest day first. Its `response_item` lines are Responses
  API items: `message` (user, assistant, and `developer` instructions shown
  as a context note), `reasoning` (its summary, as thinking),
  `function_call`, `custom_tool_call` (like `apply_patch`),
  `local_shell_call` and `web_search_call`, with outputs paired by
  `call_id`. Of `event_msg` lines only `turn_aborted` is shown, as the
  rest repeat the items; `compacted` is a compact summary note. User
  messages Codex writes itself (`<environment_context>`,
  `<user_instructions>`, AGENTS.md) are context notes. An output failed
  when its exit code, as JSON metadata or an `Exit code: N` header, isn't
  0. Older rollouts, with the items unwrapped, are read too. The agent's
  reasoning, tool calls and text up to its next text are one message.
* **Prompts** are pasted into the pane as for the other agents.

To check on a running Codex: that `ps` names it `codex`, that `lsof` shows
the rollout open (if not, the session has no status or chat), the rollout's
lines against the reader's tests, and that a pasted prompt is sent by the
Enter that follows it.

Checked against Codex 0.169.0 on 2026-11-14: the terminal UI uses a shared
local daemon, and that daemon holds the rollout open. Inspecting the CLI's
open files therefore misses its conversation. On Unix, the backend now
also reads the existing `$CODEX_HOME/app-server-control/app-server-control.sock`
(or `~/.codex/...`) with the standard WebSocket handshake, using
`tokio-tungstenite`. It never starts a daemon, resumes a thread, or sends
prompts through this connection; prompts still go through tmux.

The read client lists loaded thread IDs and reads their metadata. It uses
the sole loaded main conversation whose cwd matches the pane's worktree;
subagent sources are excluded. Multiple matches produce an explicit error
instead of selecting the latest conversation. This identifies a worktree's
conversation, not a particular terminal subscriber; concurrent main chats
in the same worktree require a future explicit thread association.

Chat history comes from `thread/turns/list` with full items, following every
page in chronological order, and status comes from `thread/read`. These
requests do not resume or subscribe to the thread. The existing five-second
refresh updates the page. The rollout reader remains for legacy history
and standalone Codex when no default daemon socket exists. Custom daemon sockets are not yet
discovered. The local protocol and default socket were verified against
the running session as well as a mock Unix-socket server. See the
[app-server protocol](https://learn.chatgpt.com/docs/app-server).

Each local API item is a separate chat message, keeping command and file
change boxes separate from the agent's written replies. The Last filter
therefore shows the final reply without preceding tool calls.


## 27. Sessions: a quick, cached list on the sessions page

The sessions page listed every session with its git status, port and the
Open, Review, Trace and Git menus, and every worktree with no session,
found afresh every 5 seconds: about 420 ms and 45 processes (37 of them
`git worktree list`, one per repository watched) for each viewer. A
session's page is where the work happens, so the list is now a way to it.
**Decision:**

* **The list** (`list_session_summaries`) has each tmux session's name,
  repository and agent status, and the worktrees with no session. Each
  session's card opens its page, which keeps all the actions. A worktree
  with no session has one action, Open new tmux session, which then opens
  the new session's page, so that page only ever shows a running session.
* **Kept in memory** (`session_summaries.rs`) in two parts: the agents
  (tmux and `ps`, kept 1 second) and the worktrees (kept 5 seconds). A part
  older than that is served while it's found again in the background, so
  the page shows at once, at most one refresh old, and viewers on the
  desktop and a phone share the refreshes. Creating, continuing, merging or
  closing a session drops both, so the next call waits for the new list.
  The list is found once at launch.
* **The page** asks every 2 seconds, and a session's page every 5, both
  only while visible.
* **Open files kept too** (`OpenFileCache` in `recent_writes.rs`): the
  chat file `lsof` finds for each Cursor or Codex process is kept by pid
  and found again only once it has gone 10 seconds unwritten and was found
  over 15 seconds ago (an agent switches files on a new chat), or is gone.
* **The More sheet** on small windows lists the sessions with their agent
  status from the same list, to switch between them.


## 28. Sessions: Continue resumes the agent that last chatted in the worktree

Continue always typed `claude --continue`, so a worktree last worked on
with Codex or Cursor's `agent` started a new Claude Code chat instead.
**Decision:** Continue (`continue_command.rs`) finds each agent's newest
chat in the worktree's directory, where each keeps them, and types the
resume command of the one written to last:

* **Claude Code:** `~/.claude/projects/<the directory, each
  non-alphanumeric as ->/*.jsonl` → `claude --continue`.
* **Cursor's `agent`:** `~/.cursor/chats/<MD5 of the directory>/<chat
  id>/` → `cursor-agent --resume <chat id>`. The transcripts under
  `~/.cursor/projects/` aren't used: they include chats the CLI can't
  resume.
* **Codex:** the rollout last written to whose `session_meta` line names
  the directory as its `cwd` → `codex resume <session id>`. Rollouts are
  opened newest first, so usually only a few are read.
* **None found:** `claude --continue`, as before.

The ids are checked to be letters, digits and `-` before they're typed.
None of these layouts is documented, so they may change; then Continue
falls back to Claude Code.

## 29. Sessions: a bell per device, notified each time the agent finishes

Planned in `docs/plans/notifications.md`. Running agents in several
sessions means checking back on each to see whether it's done.
**Decision:** a session's page has a bell. While a
device's bell is on, that device gets a system notification each time
the session's agent finishes, until the bell is turned off or the session
is merged, closed or ended. The session cards and the More sheet show a
bell icon where the asking device's bell is on; `list_session_summaries`
adds it per caller to the cached list, so the cache stays shared.

* **Bells kept in a file** (`session_notifications.json` in the data
  directory, beside `paired_devices.json`, readable only by the user):
  session name → the ids of the devices whose bell is on. Keyed by name
  rather than kept in tmux, so another way of running sessions could use
  it unchanged. Merge and Close remove the session's entry; the watcher
  removes a session missing from the list two checks in a row (the list
  can be a refresh old), so a session continued later under the same name
  starts with no bells; revoking a device removes its bells.
* **Rex terminals** have a bell too, keyed by their block ID. The
  notification's title is the label of the Rex session the terminal is in,
  since the block ID means nothing to read; two terminals in one session
  share a title. A closed terminal is missing from the list, so its bell is
  turned off like a tmux session's.
* **Per device**: the access middleware now adds the `Caller` to each
  request (`desktop` for the localhost token, the paired device's id for a
  tailnet one), and the routes act on the caller's own bell.
* **The watcher** (`finished_sessions.rs`), started with the server,
  checks every 2 seconds while any bell is on, through the sessions list's
  cache, so it shares refreshes with the pages. Finished is busy, then not
  busy: at once for Claude Code, which reports its status; after 30
  seconds of quiet for Cursor and Codex, whose status is guessed from
  writes, so a quiet tool call doesn't count. An agent exiting while busy
  counts too. A turn shorter than a check can be missed.
* **The text**: the session's name, and the first line of the agent's
  newest message with text (from `get_agent_chat_history`, read once per
  finish), else "Finished".
* **Delivery** by long poll: `wait_for_session_notifications` returns the
  caller's waiting notifications, or waits up to 25 seconds for one. The
  desktop app's Rust side loops on it and shows each with
  `tauri-plugin-notification`; a click brings the window forward and the
  pages open the session (`session_notification_clicked` event). At most
  20 are kept for a device not asking. Everything goes over HTTP, so a
  standalone server would work the same.

A phone can't long-poll while suspended, so its bell waits for push
notifications through APNs (steps 4 and 5 of the plan). In dev builds the
plugin posts as Terminal on macOS, so the notifications show under
Terminal's name and settings until the app is bundled. The bundled app asks for
persistent alerts (`NSUserNotificationAlertStyle` in `Info.plist`), which
macOS uses only until the user picks a style.

## 30. Sessions: phones get their notifications pushed through Apple

**Changed 2026-12-02:** the template's push replaced the sender, the key
files and the tokens below: `services::push`, `APPLE_PUSH_*` and
`accounts_push_tokens`, one per app sign-in, which is a bell's device. See
`docs/plans/template-update-2026-12.md`, step 5.

Planned in `docs/plans/notifications.md`, set up by
`docs/guides/apple-push-notifications.md`. A suspended iOS app can't
long-poll (decision 29), so only Apple Push Notification service reaches a
locked phone. **Decision:** the server pushes each finish to the phones
whose bell is on, through APNs' sandbox. This is the first time the server
talks to an outside service: a notification's session name and first line
pass through Apple.

* **The key stays out of the repository**: `apple_push_notifications_key.p8`
  and `apple_push_notifications.json` (key id, team id) in the data
  directory. Without them push is off and nothing else changes; broken
  ones log a warning at launch instead of stopping the server.
* **Sandbox only** (`api.sandbox.push.apple.com`, `aps-environment:
  development`): development builds installed with `bin/reinstall` get
  sandbox tokens, and the app is never released, so there's no production
  host to choose.
* **Sending** (`apple_push.rs`) is one HTTP/2 POST per phone with `reqwest`,
  signed with an ES256 token from `jsonwebtoken`, made again every 50
  minutes. The `a2` crate was the first choice, but its pinned rustls 0.22
  has open advisories that fail `cargo audit`.
* **Tokens** are kept in `apple_push_tokens.json` (device id → token),
  beside the bells rather than in `paired_devices.json`, which only remote
  access holds; revoking a device removes it. One Apple rejects as
  `Unregistered` or `BadDeviceToken` is forgotten.
* **The phone** uses `tauri-plugin-notifications` (iOS only; the desktop
  keeps `tauri-plugin-notification`, so the two never both own iOS's
  notification delegate) for its token. Turning a bell on asks iOS for the
  token, which asks the user's permission the first time, and sends it with
  `set_apple_push_token`. At launch and after pairing it's sent again
  without asking, if notifications are allowed, since it changes when the
  app is reinstalled.

## 31. Phones: no bar above the keyboard

On iOS a web view shows a bar above the keyboard with previous, next and
done buttons for moving between form fields. The app's forms are mostly a
single text box, so the bar only takes up screen. **Decision:** at launch
the iOS app replaces `inputAccessoryView` on WebKit's content view
(`WKContentView`) with one that returns none (`keyboard_accessory_bar.rs`,
with the `objc2` crate). WebKit has no public setting for the bar, so this
relies on a private class name, as Capacitor's `hideFormAccessoryBar` does.
If a later iOS renames the class, a warning is logged and the bar is back;
nothing breaks. Without the done button, the keyboard closes by tapping
outside the text box.

## 32. Phones: the web view ends above the keyboard

When the keyboard opens, iOS keeps a web view its full height, and WebKit
slides the visible part of the page above the keyboard instead. Sticky and
fixed elements are placed against the full height. So a pinned prompt
stayed where it was while the page scrolled, and what was typed in it
went out of view. The viewport setting `interactive-widget=resizes-content`
does this on Android, but iOS ignores it. **Decision:** the iOS app listens
for UIKit's keyboard frame changes and makes the main window's web view
shorter by the part the keyboard covers (`web_view_keyboard_resize.rs`), as
Capacitor's Keyboard plugin does with `resize: native`. The pages then see
a shorter window, and every sticky or fixed element stays above the
keyboard. Only public UIKit APIs are used. Safari on a phone still shows
the old behavior; following `visualViewport` in the page would fix it there.
