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

Found while building it, 2026-12-05:

- **Pages the `app_opened` check passes by**, such as the unsubscribe
  page and the page back to the app, which a person reaches from an
  email or a browser. Today the guide opens first, then returns there.
- **"Open Settings" on a refused permission**: a Tauri command that
  opens the system's settings for the app, for a step whose
  permission was turned off.
- **Notifications on the desktop**: the example step shows only on an
  iPhone, since only an iPhone is notified today.
- **An app step's own errors**: `SetupGuideError::Step` takes a boxed
  error, so a step that reads the database maps its error by hand. A
  `From` for the common ones would save that.
- **Skip all in one call**: it stores each step on its own today.
- **A framework test of `get` with steps of its own**: the template's
  tests of `get` go through the app's example steps, so an app that
  replaces them keeps only its own.
