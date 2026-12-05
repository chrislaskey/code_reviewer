# Artifacts

Files made while working, such as screenshots, page previews and notes, to
look at from a browser, a phone's included. They are kept in the main
checkout, whichever worktree made them, so the app run from the main
checkout sees every worktree's:

    artifacts/<project>/<worktree>/<file>

`<project>` is the main checkout's folder name, `<worktree>` the worktree's
(the same as its session's), or `main` for work in the main checkout
itself. `bin/artifacts` prints the folder for the current checkout,
creating it. Everything here but this README, `index.html` and
`.gitignore` is ignored by git, so artifacts are never committed.

The web server serves them at `/artifacts/`, wherever it runs, the
installed app's too. It shows the artifacts of its own repository and of
every repository in the folders it watches for sessions (`~/code`), each
from its own main checkout: `/artifacts/` lists every project and worktree,
`/artifacts/<project>/` and `/artifacts/<project>/<worktree>/` the files
below them, newest first. Under `bin/dev` the Svelte dev server sends
`/artifacts/` to it too, and a phone reaches it at the tailnet address
`bin/dev` prints. Each is sent sandboxed, so an artifact's scripts can't
act as the signed-in pages.

Images pasted into a session's prompt are saved with its artifacts, in
`prompt-images/`. A repository whose `artifacts/` has no `.gitignore` gets
one that ignores everything.

A worktree's artifacts are deleted with it: by the app's Merge and Close,
and by `bin/worktree merge` and `close`.
