# The desktop app runs the web server: options

Status: option A chosen. Steps 1 to 7 are built (2026-12-04); step 7's
checks on a signed DMG and a clean Mac account are left to do by hand.
Written 2026-12-04, decisions the same day, see "Decisions".

## The ask

In development, Arc runs as two processes. `bin/dev web` starts the web
server (`app_web`, `axum/`), and `bin/dev macos` starts the desktop app
(`app_tauri`, `tauri/`), which signs in to it like any other client. That
stays as it is.

A production desktop release should change one thing. The desktop app
starts the web server and owns it:

- The app is open: the server runs.
- The app quits: the server stops.
- While it runs, other clients still reach it: the phone over the
  tailnet, a browser for the sign-in page, and local tools.

## Where we are today

What the code does now, and what it was shaped for:

- **Two processes, on purpose.** The migration plan
  (`docs/plans/starter-pack-migration.md`, "Direction, decided
  2026-11-23") chose a server that runs alone. The desktop app "no
  longer starts it, and connects to it like the phone". A Mac, or later
  a headless Linux box, can run it with no desktop app. launchd was put
  off ("Not now").
- **Before the migration, the desktop app did start it.** Decision 25
  (`docs/decisions.md`) had `server::start(config)` return a handle to
  shut it down. The desktop called it at launch. Then it reached the
  server over localhost HTTP, like the phone, "even in the same
  process". That shape was chosen so the server could move out later.
  This ask is the same shape, one level up.
- **The desktop already talks HTTP to the server.** Every host command
  (`tauri/src/app/sessions.rs`, `reviews.rs`, `traces.rs`) goes through
  `app_core::app::sessions::online` and the device's transport. The
  desktop's sync and sign-in also go to the server. So the desktop does
  not need the server in its own process. It only needs it running on a
  known address.
- **The server is configured from the environment.** `axum/src/main.rs`
  reads `HOST`, `PORT`, `DATABASE_URL`, `SERVER_SETTINGS`, the APNs key
  and more, see `axum/src/config.rs`. All of it is read in `main`, and
  `main` ends in `axum::serve(...)` with no way to stop it.
- **Some defaults are paths fixed at compile time.** They point at the
  build machine's checkout:
  - `axum/src/config.rs`: `svelte_dist()` and `svelte_ops_dist()` fall
    back to `CARGO_MANIFEST_DIR/../svelte/dist` when `SVELTE_DIST` and
    `SVELTE_OPS_DIST` are unset. The Dockerfile sets both, so production
    is fine.
  - `axum/src/config/database.rs`: a relative `sqlite:` path is joined to
    `CARGO_MANIFEST_DIR`. An absolute one replaces it, which is what
    `fly.toml` uses (`sqlite:/data/app.db`).
  - `core/src/app/sessions/host.rs` (Arc's own): `DATA_DIRECTORY` (the
    bells) is `concat!(env!("CARGO_MANIFEST_DIR"), "/../axum/data")`,
    with no override. This one is broken in any release build.
  So the template's paths can already be overridden, but only through
  the environment, which an app started from Finder doesn't have.
- **The release DMG points the app at a remote server.** `bin/build
  macos` writes `syncServerUrl` from `SYNC_SERVER_URL` or `SERVER_URL`
  in `fly.toml`.
- **The `host` feature stays out of the app today.** `core/Cargo.toml`
  says "never in the Tauri app". That rule keeps tmux, git and
  tree-sitter out of the phone build. A desktop build that runs the
  server must turn it on, for macOS only.
- **The two feature sets already compile together.** `cargo test
  --workspace` builds `app_core` once, with features unified across the
  members. So `host`, `postgres` and `sync-http` already build together
  in one `app_core`.

## What any option must solve

These hold whichever option is picked.

1. **Config without the environment.** A Finder-launched app gets almost
   no environment. Setting variables from the app is no fix:
   `std::env::set_var` is `unsafe` in edition 2024, and racy once threads
   run. The server needs its settings as a value, a `ServerConfig`. A
   settings file and the environment become the ways to build that value,
   see decision 9.
2. **Runtime paths, not compile-time ones.** The three paths above must
   come from the config. For the desktop they live under the app's data
   folder, for example `~/Library/Application Support/com.chrislaskey.arc/server/`.
   A debug build then lands in `.../com.chrislaskey.arc/dev/server/`
   for free, through `tauri/src/dev_directories.rs`.
3. **The pages on disk, or embedded.** The server serves `svelte/dist`
   (and `dist-ops`, and `dist/public`) from files. Tauri embeds the
   webview's copy of `svelte/dist` in its binary, so the server cannot
   read it. There are two ways out. One is to ship the pages as Tauri
   `bundle.resources` and point `SVELTE_DIST` at the app's Resources
   folder. The other is to embed them in the server's binary
   (`rust-embed` or `include_dir`) behind a feature. Resources is less
   code. Since "the web is for signing in", the sign-in page at least
   must be served.
4. **A port that does not clash with dev.** `bin/dev` takes 4000 (and
   4010 when that is busy). An installed release and a dev checkout run
   on the same Mac, so the release needs a fixed port of its own: 4821,
   see "Decisions". It must be fixed because the phone's saved server URL
   includes it.
5. **One instance.** Two copies of the app would fight over the port and
   the SQLite file. `tauri-plugin-single-instance` focuses the running
   one instead.
6. **When the app counts as closed.** Tauri quits when the last window
   closes. A Mac app usually keeps running in the Dock. The second fits a
   server better: close the window, and the phone keeps working until you
   quit. That means handling `RunEvent::ExitRequested` and
   `prevent_exit()` when the window closes. Either is fine, but it should
   be a decision.
7. **Graceful shutdown.** On quit: stop accepting connections, let
   requests finish, close the SQLite pool so its WAL is checkpointed, and
   give up after a timeout. The notifications long poll waits up to 25
   seconds (`NOTIFICATIONS_WAIT`), so the timeout must not wait for it,
   about 3 seconds is enough. The tmux sessions and the agents in them are
   their own processes and survive the quit, as they do today when
   `app_web` stops. That is what we want.
8. **The first account.** Today an account is made by hand with
   `app_web accounts users create <email>`, then the desktop signs in
   through the browser. A packaged app has no terminal step. Choices:
   - a first-run page on the desktop that creates the owner account and
     password, then signs the desktop in;
   - the desktop asks its own server, in process, for a token for the
     owner, with no browser round trip;
   - keep it manual (a documented `Arc.app/Contents/MacOS/...` command).
   This is a product decision, put off to its own effort, see
   "Decisions".
9. **Reaching it from the phone.** The plan chose `tailscale serve`
   (option B) in front of `127.0.0.1:<port>`. With `--bg`, `serve` is
   Tailscale's setting and outlives the app. While the app is closed the
   phone gets a 502, which is the "server stopped" we want. Decided: the
   app turns `serve` on at start when the `tailscale` command is installed
   and Tailscale is up, and off at quit, see "Decisions".
10. **Logs.** `app_web` sets up `tracing_subscriber` to stdout. In the app,
    stdout goes nowhere, so the server's logs go to a file in Tauri's log
    folder.
11. **Not on phones, not in the App Store build.** The iOS build must not
    link the server. The Mac App Store build is sandboxed, and a sandboxed
    app cannot start tmux, agents and terminal apps as the user. Running
    the server is for the Developer ID DMG only.
12. **The GUI `PATH`.** Already handled for tmux
    (`detect_tmux_path` asks the login shell). Every tool the server
    starts (git, agents, `rex`, `tailscale`) must get the same treatment.
    Today this only matters when the server is started from Finder, which
    no one does yet.

## The options

### A. In process: the desktop app calls `app_web::start`

`app_web` becomes a library with a thin binary. Its `main` reads the
environment into a `ServerConfig` and calls
`app_web::start(config) -> RunningServer`. The desktop build, behind a
Cargo feature, depends on `app_web`. In `setup` it builds a
`ServerConfig` (data folder, port, pages from Resources) and starts the
server on Tauri's Tokio runtime. On `RunEvent::Exit` it calls
`running.shutdown(timeout)`. The desktop's commands keep reaching the
server over `http://127.0.0.1:<port>`, as they do today.

```rust
// axum/src/lib.rs (sketch)
pub struct ServerConfig { pub host: IpAddr, pub port: u16, pub database_url: String,
    pub data_directory: PathBuf, pub svelte_dist: PathBuf, /* ...the rest of config:: */ }

impl ServerConfig {
    /// What `main` does today: every setting from the environment.
    pub fn from_environment() -> Result<ServerConfig, String> { ... }
}

pub struct RunningServer { address: SocketAddr, stop: CancellationToken, served: JoinHandle<...> }

pub async fn start(config: ServerConfig) -> Result<RunningServer, String> {
    // open the deployment, spawn jobs and server tasks with `stop`,
    // bind, then `axum::serve(...).with_graceful_shutdown(stop.cancelled())`
}
```

```toml
# tauri/Cargo.toml (sketch)
[features]
server = ["dep:app_web"]

[target.'cfg(not(any(target_os = "ios", target_os = "android")))'.dependencies]
app_web = { path = "../axum", optional = true }
```

Pros:

- **The lifecycle is tied by the OS.** One process. Quit, crash or
  force-quit, the server goes with it. No orphan holds the port.
- **One binary to sign and notarize.** Nothing to add to the bundle but
  the pages.
- **The decision 25 shape.** The desktop still talks HTTP to its server,
  like the phone. So there is one code path for desktop commands in dev
  and release, and the server can still leave later.
- **The `app_web` binary stays.** Dev, a headless Mac and Linux keep
  running it alone. The migration plan's "two processes" still holds
  wherever no desktop app is involved.
- **Errors at start are the app's to show.** A busy port or a database
  that won't open comes back as a `Result` in `setup`, so the app can
  show a dialog.

Cons:

- **A panic takes the app down.** The workspace's release profile sets
  `panic = "abort"`, and the profile cannot be set per package. A panic in
  a handler or a dependency kills the window too. AGENTS.md already bans
  `unwrap`/`expect` in production code, so this is about dependencies. A
  `catch_unwind` layer would need `panic = "unwind"` for the whole
  workspace, which grows the phone build.
- **`app_web` must become a library.** `main.rs`, `config.rs` and
  `config/*` are framework files, so this is a template change (see
  "Template or Arc" below).
- **A bigger desktop binary.** It gains `host` (tree-sitter grammars,
  rayon), `postgres`, Stripe, App Store and APNs. Some of it can be left
  out of the desktop's `app_web` with features. In absolute terms it is a
  few MB.
- **Two `app_core` roles in one process.** The device side (one SQLite per
  account, `Role::Device`) and the server side (`Role::Server`) live in
  the same process. They share nothing but the binary, since each has its
  own `Deployment`. Any global in `app_core` would be a surprise, so this
  needs one check.
- **Logging setup.** Tauri uses `log`, the server uses `tracing`. One
  subscriber for both, writing to a file, takes a small bridge
  (`tracing-log`).

### B. A sidecar: the desktop app spawns the `app_web` binary

The DMG carries `app_web` as a Tauri `externalBin`
(`binaries/app_web-aarch64-apple-darwin`). At launch the app spawns it
through `tauri-plugin-shell` with its settings as environment variables.
It waits for the port, then goes on. On exit it kills the child.

Pros:

- **No server refactor.** The binary is the one dev runs, configured by
  the environment as now. Only the compile-time paths must be fixed
  (needed by every option).
- **A crash stays on its side.** A server panic leaves the window up, and
  the app can restart it.
- **Moving to launchd later is small.** It is already a separate binary.

Cons:

- **Orphans.** Tauri kills the child on a clean exit. On a crash or
  force-quit (`kill -9`, Activity Monitor) the child keeps running and
  holds the port and the database. The next launch then fails to bind or
  talks to a stale server. Mitigations, all of them code of our own: the
  server exits when its stdin closes, or watches its parent's pid, or the
  app kills a stale server named in a pid file. This is the main cost.
- **Two signed, notarized binaries.** Tauri signs `externalBin` with the
  hardened runtime. That works, but it adds a target-triple build step to
  `bin/build`.
- **`app_core` twice on disk.** About double the size of the shared code.
- **A start handshake.** The app polls the port, or reads "listening on"
  from the child's stdout, before its first command. It needs a timeout
  and a dialog for when the server does not come up.
- **Secrets in the environment.** The APNs key reaches the child as an
  environment variable, readable by the same user's `ps -E`. That is
  acceptable on a one-person Mac, but it is weaker than a value in memory.
- **Logs** come from the child's stdout and must be piped to a file.

### C. A launchd agent the app registers

The app ships `app_web` and a LaunchAgent plist inside its bundle and
registers it with `SMAppService.agent(plistName:)` (macOS 13+). launchd
runs it, restarts it if it crashes, and can start it at login.

This does not meet the ask as written. launchd's lifecycle is the login,
not the app. The app could register at launch and unregister at quit,
but then a crash leaves it registered and running. That brings back
B's orphan problem through a more complex API.

It does meet a likely next ask: "keep the server up for my phone when
the app is closed". Keep it for then. A and B both lead there. With B
it is a plist away; with A it is the `app_web` binary plus the plist,
and the desktop connecting to the running server instead of starting
one. `docs/suggestions/remote_access.md` already lists this.

### D. In process without a port for the desktop

Like A, but the desktop's commands call the router in process
(`tower::ServiceExt::oneshot`) or `app_core` directly, and only the phone
uses the port.

Decision 25 turned this down, and its reason still holds. The port must
exist for the phone anyway. The desktop's commands are already written
against HTTP, and two code paths (direct in release, HTTP in dev) would
mean bugs that show in only one of them. The only gain is not making a
localhost round trip, which costs microseconds. Not recommended.

### Side by side

| | A. In process | B. Sidecar | C. launchd | D. In process, no port |
| --- | --- | --- | --- | --- |
| Stops when the app stops | always, even on a crash | on a clean exit; needs code for crashes | no, by design | always |
| Reachable by the phone | yes | yes | yes, even with the app closed | yes |
| Server code changes | `app_web` as a library, `ServerConfig` | paths only | paths only | A, plus a second path for desktop commands |
| Binaries to sign | one | two | two, plus a plist | one |
| A server panic | quits the app | the app can restart it | launchd restarts it | quits the app |
| Bundle size | one copy of `app_core` | two | two | one |
| Same code path as dev | yes (HTTP) | yes (HTTP, same binary) | yes | no |
| Leads to "runs with the app closed" | add C later | add C later | is it | add C later |

## Recommendation

**Option A: the desktop app starts `app_web` in process, behind a
desktop-only Cargo feature, and keeps reaching it over localhost HTTP.**

- It meets the lifecycle rule in the strongest way: the OS enforces it.
  The sidecar needs extra code for the crash case, and that code is
  where bugs would hide.
- It returns to the shape decision 25 built and validated, with a library
  where decision 25 had a `server/` crate.
- Its main cost, making `app_web` a library with a `ServerConfig`, is
  work worth doing anyway. It lets tests start a real server, it removes
  the compile-time paths, and it is a step toward launchd (C) later.
- The panic risk is real but small given the no-`unwrap` rule. If it
  bites, the fallback is B, and the same `ServerConfig` work makes that
  switch easy: `start(config)` behind a tiny `main`.

## Decisions (2026-12-04)

1. **Option A**, as recommended.
2. **Closing the window keeps the server up.** The app stays in the Dock
   with the server running. Quit (⌘Q) stops both.
3. **Port 4821** on `127.0.0.1`. It is the default in the desktop's
   settings file, see decision 9, so a person can change it there. A
   settings page comes later.
4. **`tailscale serve` is the app's.** At start, when the `tailscale`
   command is found (on the login shell's `PATH`, or in the macOS app's
   bundle, as decision 25 found it) and `tailscale status` says it is up,
   the app runs `tailscale serve --bg --https=<port> http://127.0.0.1:<port>`.
   That gives the phone `https://<mac>.<tailnet>.ts.net:<port>`, the same
   form `bin/dev` uses. At quit it runs
   `tailscale serve --https=<port> off`. Tailscale missing or down is not
   an error: the server runs on localhost alone and the log says why. A
   setting to turn this off comes later.
5. **The first account waits for its own effort**, in a later session.
   Until then the owner account is made by hand with the bundled binary's
   command line, as with `app_web` today.
6. **The desktop feature is Arc's only.** Few apps will run their server
   inside the desktop app, so the starter pack gets none of it. The
   starter pack does get `app_web` as a library with a settings file,
   neutral changes every app can use, see "The starter pack change".
7. **Developer ID DMG only.** Not the App Store build, not iOS.
8. **Where things live.** Server data in `<app data>/server/` (`app.db`,
   the bells); a debug build uses `<app data>/dev/server/`. The pages
   ship as the bundle's Resources.
9. **A settings file, with environment variables as overrides, from the
   start.** The server reads a TOML file, then environment variables win
   over it. This is in the starter pack, so every app gets it. Arc's
   desktop reads its own file and **no** environment variables, see
   "Settings: a file, then the environment".
10. **The `app_web` binary has no default settings path** (2026-12-04,
    in review). It reads a file only through `--config` or
    `APP_WEB_CONFIG`, so `bin/dev` (environment only) and a release
    never share one, and Docker and Fly run as before. A file for a
    container is opt-in: set `APP_WEB_CONFIG`, and `COPY --chmod=600`
    one that holds a secret.
11. **Only Arc's desktop writes a settings file** when it is missing:
    `port = 4821`, every other key commented out. It never copies
    environment variables into it, which would freeze a tmux session's
    `PORT` or write secrets to disk. The writer is Arc's own, since few
    apps run their server in a desktop app (decision 6).
12. **Values only the caller knows go through `Settings::set`**, which
    wins over the file and the environment, so they are read and checked
    like any other setting. `ServerConfig`'s fields and the `config`
    module stay private.

## Settings: a file, then the environment

Decided 2026-12-04 (decision 9).

### The order

Each source fills in what the ones before it left; the last one wins.

| Where | Order |
| --- | --- |
| `app_web` binary: dev, Fly, a headless Mac or Linux | the defaults, then the file (when one is given), then environment variables |
| Arc's desktop app | the defaults, then `<app data>/server.toml`, then the values only the app knows (the data folder, the pages in Resources). No environment variables |

**Why the desktop skips the environment.** Arc sets `PORT` in every
session's tmux environment. A release Arc.app opened from one of those
terminals (`open -a Arc`) would otherwise move its server to that
session's port. A `DATABASE_URL` from a dev shell would point it at the
dev database. In Finder there are no variables, so the bug would only
show when launched from a terminal. Skipping them keeps one behaviour.

**Why the binary keeps them.** Fly secrets arrive only as environment
variables, and `bin/dev` sets `PORT` per worktree. Both keep working
unchanged, so no app has to change anything.

### The file

- **TOML, flat, one key per environment variable, its name in lower
  case.** `PORT` is `port`, `STRIPE_SECRET_KEY` is
  `stripe_secret_key`. One rule, nothing to look up, and the README's
  list of variables is also the list of keys. The values are the same
  strings the variables take. `server_settings` can also be a TOML table,
  turned into the same JSON document.

  ```toml
  port = 4821
  database_url = "sqlite:/Users/me/Library/Application Support/com.chrislaskey.arc/server/app.db"
  server_name = "studio-mac"

  [server_settings]
  accounts_sign_up = false
  ```

- **An unknown key stops the server at start**, as an unknown
  `SERVER_SETTINGS` key does today. A misspelled key is never silently
  ignored.
- **Where the binary finds it:** `app_web --config <path>`, or the
  `APP_WEB_CONFIG` variable. There is no default path. A path relative to
  the current folder would be fragile, since a program started by
  launchd or Finder runs from `/`. With neither given, the binary reads
  no file and behaves exactly as today.
- **Where the desktop finds it:** `<app data>/server.toml`. A debug build
  uses `<app data>/dev/server.toml`, through `dev_directories`. On first
  start the app writes it with `port = 4821`, so the setting is visible
  and easy to change.
- **Secrets may be in the file**, for a headless Mac that has no Fly
  secrets. The server refuses a file that other users can read (any
  group or other permission bits) when it holds a secret key. It never
  goes in the repository. Secrets stay wrapped in `secrecy`.
- **Which keys:** every setting `axum/src/config.rs` and
  `axum/src/config/*` read. That is `HOST`, `PORT`, `DATABASE_URL`,
  `SVELTE_DIST`, `SVELTE_OPS_DIST`, `SERVER_URL`, `SERVER_NAME`,
  `SERVER_DISPLAY_NAME`, `SERVER_SETTINGS`, `LISTED_SERVERS`,
  `TRIAL_USERS_MAX`, `TRUST_PROXY_HEADERS`, `BACKEND`, `BACKEND_URL`,
  `BACKEND_SERVICE_TOKEN`, `MAILER`, `MAIL_FROM`, `RESEND_API_KEY`,
  `STRIPE_SECRET_KEY`, `STRIPE_TAX`, `STRIPE_WEBHOOK_SECRET`, and the
  `STORAGE_*`, `APPLE_PUSH_*` and App Store names those modules read by
  helper. The process's own `HOME`, `PATH`, `SHELL` and `USER` are not
  settings and stay environment-only.
- **The relative `sqlite:` path** keeps its meaning from today, relative
  to the `axum/` crate, for dev. A file for a release uses an absolute
  path, as `fly.toml` does.

### How the code reads it

Today each `config` function calls `env::var("NAME")`. It becomes
`settings.get("NAME")` on a `Settings` value that knows its sources.
`get` looks in the environment (when that source is on), then the file.
The functions keep their names, defaults and error messages, so the diff
in each `config` module is small. `ServerConfig::from_settings(&settings)`
calls them, as `main` does today.

**Decided 2026-12-04: our own.** The user was happy with either and
asked for the best fit. The options were:

- `figment` does layered settings (defaults, TOML, environment). It
  handles the flat names with `Env::raw().only(&[...])`. But it would
  replace each `config` function's own parsing and messages, or sit
  beside them.
- Our own: about 60 lines with `toml` (already a dependency) and `serde`.
  A `Settings` holding the file's keys as strings and a switch for the
  environment, with `get(name)`. The rest of the code stays as it is.

Our own, because the flat one-key-per-variable rule leaves `figment`
little to do. Each `config` function keeps its own parsing and error
messages, and the change adds no new dependency.

## Arc only: the framework files it touches

The desktop feature stays in Arc (decision 6), and each framework file
it changes is a `[[divergence]]` in `framework.toml`, with its reason.
The aim is to change none:

- **New files are Arc's own.** The Tauri module that starts the server,
  writes `server.toml` and runs `tailscale serve` is not in
  `framework.toml`, so it needs no divergence.
- **`axum/src/lib.rs`, `main.rs`, `config.rs` and `config/*`** come
  from the starter pack change below, so Arc changes none of them.
- **`axum/src/jobs.rs` and `axum/src/server_tasks.rs`** (framework)
  stop with `shutdown`, from the starter pack change.
- **`bin/build`** (framework) gained `--macos-config=FILE`, a
  `[[divergence]]` (step 7): the Tauri CLI reads `build.features` only
  from a config file passed to it. The desktop's server address comes
  from its running server, not from `syncServerUrl` (step 6).
- **`core/src/app/sessions/host.rs`** (Arc's): its `DATA_DIRECTORY` comes
  from the server's config. No divergence.
- **`tauri/src/lib.rs` and `tauri/Cargo.toml`** are not framework files.
  **`tauri/src/server_urls.rs`** is, and has a `[[divergence]]` (step 6).

## The starter pack change: `app_web` as a library, with a settings file

Agreed 2026-12-04: this part goes to the template. The desktop feature
stays in Arc (decision 6).

**Why.** The template's paths are not broken, see "Where we are today":
each can be overridden through the environment. What Arc lacks is a way
to hand the server its settings **as a value**, and to stop it. Today
every setting is read from the environment inside `main`, and `main`
ends in `axum::serve` with no handle to stop it. Arc's desktop app cannot
set the environment (`set_var` is `unsafe` in edition 2024) and needs to
stop the server at quit. A library with a thin binary gives both. The
settings file (decision 9) gives every app a way to configure a server
that has no Fly secrets, such as a headless Mac. Neither changes anything
for an app that runs `app_web` as today.

**What changes in `starter_pack`:**

1. **`axum/src/settings.rs`, new**: `Settings`, the sources, see
   "Settings: a file, then the environment".
   - `Settings::from_environment()`: the environment alone, today's
     behaviour.
   - `Settings::from_file_and_environment(path)`: the file, then the
     environment over it.
   - `Settings::from_file(path)`: the file alone, for an app that must not
     read the environment, as Arc's desktop.
   - `get(name) -> Option<String>`. The known keys are listed once, and
     an unknown key in the file is an error naming it.
   - The file's permission check when it holds a secret.
2. **`axum/src/config.rs` and `config/*`**: each `env::var(NAME)` becomes
   `settings.get(NAME)`, with names, defaults and messages unchanged.
3. **`axum/src/lib.rs`, new.** It holds the module tree that `main.rs`
   holds today (`mod accounts; ...`, and `#[cfg(test)] mod tests`), and:
   - `pub struct ServerConfig`: every setting `main` reads today. That is
     host, port, `DATABASE_URL`, `svelte_dist`, `svelte_ops_dist`, the
     server URL, server settings and description, listed servers, trial
     users max, trust proxy headers, and the opened backend, mailer,
     buckets, Stripe, App Store and push settings.
   - `ServerConfig::from_settings(&Settings) -> Result<ServerConfig, String>`:
     what `main` does today, the same `config::*` functions in the same
     order.
   - Private fields. A caller sets the values only it knows on the
     `Settings` first, with `Settings::set` (decision 12).
   - `pub async fn start(config: ServerConfig) -> Result<RunningServer, String>`:
     the rest of today's `main`. It opens the deployment, starts the rate
     limit cleanup, `jobs::spawn` and `server_tasks::spawn`, builds
     `AppState`, binds, and spawns `axum::serve(...)` with
     `.with_graceful_shutdown(...)`.
   - `pub struct RunningServer` with `address() -> SocketAddr` (the real
     port when the config asked for 0) and
     `shutdown(timeout: Duration)`. Shutdown stops accepting, waits up to
     `timeout` for open requests, stops the jobs and server tasks (a
     `JoinSet` that `jobs::spawn` and `server_tasks::spawn` spawn into),
     then closes the database. Long polls such as the sync stream must
     not hold it past the timeout.
   - `pub async fn run_command(config, arguments)`: today's command line
     branch (`jobs run`, `accounts users create`, ...), so `main` stays
     thin.
4. **`axum/src/main.rs`** shrinks to:
   - set up `tracing_subscriber` (a library never sets the global
     subscriber);
   - take `--config <path>` from the arguments, or `APP_WEB_CONFIG`;
   - build `Settings` from the file and the environment, or the
     environment alone, then `ServerConfig::from_settings`;
   - with other arguments, `run_command`, so `app_web --config x.toml
     accounts users create me@example.com` works on a headless Mac;
   - else `start`, wait for Ctrl-C or `SIGTERM`, then `shutdown`. A gain
     for every app: Fly's stop signal now ends requests cleanly instead
     of cutting them off.
5. **`framework.toml`**: list `axum/src/lib.rs` and
   `axum/src/settings.rs` as framework.
6. **Docs:**
   - The README's settings: the file, its one rule for key names, and the
     order.
   - An `app_web.example.toml` with every key commented out.
   - `axum/src/main.rs`'s module comment.
7. **Tests:**
   - `settings`: a file alone; the environment over the file; the
     environment off; an unknown key; a secret in a file others can read.
     Tests pass the environment as a map and never call `set_var`.
   - `start`: port 0 and a temp SQLite file, a `GET
     /api/servers/current` over real HTTP, `shutdown`, then the port is
     free.
8. **Not in it:** Tauri, `tailscale`, Arc's sessions folder, and the
   desktop's settings file writer (decision 11).
9. **The template's steps** (AGENTS.md, "Changing the template itself"):
   - Add an entry at the top of `FRAMEWORK_CHANGELOG.md`, since this
     gives apps something new. Under **What an app does**: nothing is
     required, and environment variables work as before. An app with a
     `[[divergence]]` on `axum/src/main.rs` or a `config` module moves its
     change or drops it. A headless server may use `--config`. Tests can
     use `app_web::start`.
   - Run `cargo run -p framework_check -- lock` last, then the checks of
     section 2.
   - Commit it alone. Ask the user before pushing to the template's
     `main`.
10. **Then in Arc:** run `bin/framework update`, do the changelog steps,
    and run the checks. The merge commit stays local and is not pushed.

## Steps

Each step is small and leaves dev working.

1. **Starter pack: `app_web` as a library, with a settings file**, as the
   section above says, with our own `Settings` (no `figment`). It may be
   two template commits: the library split, then
   the file. Then `bin/framework update` in Arc.
2. **Arc's sessions folder from the config.** `DATA_DIRECTORY` in
   `core/src/app/sessions/host.rs` becomes a path the server is given,
   with today's value as the dev default. The bell files move with it.
   Done: the folder is the one of the server's SQLite file, which
   `DATABASE_URL` names (`host::data_directory`), read on the bells'
   first use, so no framework file changes. A server on PostgreSQL keeps
   `axum/data/`.
3. **The desktop starts it.** Add a `server` feature in `app_tauri`,
   desktop targets only. In `setup`:
   - write `<app data>/server.toml` with `port = 4821` when it is missing;
   - build `Settings::from_file`, `set` the values only the app knows
     (`DATABASE_URL` under `<app data>/server/`, `SVELTE_DIST` and
     `SVELTE_OPS_DIST` in Resources), then `ServerConfig::from_settings`;
   - start the server, and `manage` the handle.
   On exit: shut down with a timeout of about 3 seconds. Add the
   single-instance plugin, and log to a file. A server that fails to
   start (a busy port, a bad file) shows a dialog with the message.
   Done: `tauri/src/web_server.rs`. The pages are read from
   `<Resources>/pages/dist` when the bundle has them, else the checkout's.
   `SERVER_URL` is `http://localhost:<port>` unless the file names one.
   The log is `server.log` in the app's log folder. The workspace's
   clippy does not build the feature: check it with
   `cargo clippy -p app_tauri --all-targets --features server`.
4. **The window closes, the app stays.** On the main window's close,
   hide it instead of quitting, and show it again from the Dock icon
   (`RunEvent::Reopen`). ⌘Q quits.
   Done, with the `server` feature alone; without it, closing the window
   still quits. Quitting was checked live. Closing the window and the
   Dock icon are on step 7's list, since a test can't click them without
   the Accessibility permission.
5. **`tailscale serve`.** Find the command, check it is up, turn `serve`
   on at start and off at quit, on the configured port, as decision 4
   says. Done: `tauri/src/web_server/tailscale.rs`, checked live. It turns
   serve on in the background after the server starts, and off again at
   once when the app quit meanwhile.
6. **The desktop's own server address.** In the `server` build,
   `server_urls::sync_server_url` answers
   `http://127.0.0.1:<the running server's port>`, so a changed port in
   `server.toml` needs no rebuild. Done, checked live with port 4822.
   `tauri/src/server_urls.rs` turned out to be a framework file, so it
   has a `[[divergence]]`: three lines that ask `web_server::url` first.
   When the server did not start, the default is the build's, as before.
7. **The release build.** An Arc script runs `bin/build macos` with the
   `server` feature and ships the pages as Resources. Check the DMG on a
   clean Mac account: start, close the window, quit, force-quit,
   relaunch, change the port in `server.toml`, and reach it from the
   phone.
   Done: `bin/build desktop` adds `tauri/tauri.server.conf.json` to the
   `macos` build, and `bin/build desktop-only` builds the app alone
   (`bin/build` and `bin/lib/release.sh` have a `[[divergence]]`). The Tauri CLI takes
   `build.features` only from a config file it is given, not from
   `TAURI_CONFIG`, so `bin/build` gained `--macos-config=FILE`, a
   `[[divergence]]` worth sending to the template. The pages ship as
   `Resources/pages/dist` and `pages/dist-ops`. The bundled binary is the
   Tauri app, which takes no commands, so the first account is made from
   a checkout for now (README, "Arc's DMG with its own server"). An
   unsigned release `Arc.app` built with this config was checked under a
   temporary `HOME`: it serves the pages and the API on 4821, keeps its
   files in Application Support and its log in `~/Library/Logs`, turns
   `tailscale serve` on and off, and after a force-quit the port is free
   at once and a relaunch works. `tailscale serve` stays on after a
   force-quit until the next start and quit. Still to
   do by hand, on a clean Mac account with a signed DMG: start, close the
   window, click the Dock icon, quit, force-quit, relaunch, change the
   port, and reach it from the phone.

Later, apart from this:

- the first account (decision 5), in its own session;
- turning `tailscale serve` off, as a key in the desktop's file or a
  setting of its own;
- a settings page showing the server's address and the tailnet's;
- launchd (option C) for "keep it running when the app is closed",
  which would start `app_web --config <app data>/server.toml`.
