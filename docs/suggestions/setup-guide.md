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

- **Open Settings only when refused**: the Notifications step shows
  it always; telling refused from not asked would show it only then.
- **Notifications on the desktop**: the example step shows only on an
  iPhone, since only an iPhone is notified today. Waits for the desktop
  to be notified.
- **An app step's own errors**: `SetupGuideError::Step` takes a boxed
  error, so a step that reads the database maps its error by hand. A
  `From` for the common ones would save that. Or the app's `steps`
  returns a boxed error, as a recurring job does, and `?` works on any
  error. Deferred 2026-12-05.
- **Skip all in one call**: it stores each step on its own today.

Found while building Arc's phone sign-in step, 2026-12-05:

- **A check for the phone sign-in step**: done once a phone has signed
  in to this Mac's server, rather than when Next is pressed. See
  `docs/plans/phone-sign-in-qr-code.md`.
