# Setup guide: later ideas

Ideas left out of the first build, see `docs/design/setup-guide.md`.
Each waits for an app that needs it.

- **An orientation tour**, a separate feature: highlights on the running
  app's real pages. It shares nothing with the setup guide.
- **More moments**: `app_resumed` (the app is brought back to the front,
  so a permission revoked in the OS is caught) and `app_updated` (the
  first launch of a new version).
- **Stored progress on the web**: a server table per user, not synced,
  for an app whose web guide needs Skip to last.
- **Clickable dots**, jumping back to a done step.
- **A hard gate**: a pending required step redirects every page, not
  only the hooks.
- **A step that runs a long task** (installing a dependency), with
  progress shown and the guide kept open across a restart.
