# The first account in the desktop app: options

Status: option C chosen 2026-12-05, with an email in place of a
username and an explicit password, asked twice. Built: the core
function, the setup-guide step, the Tauri command and the page. Not
built: "Reset password" and "Add a person" in Settings. Written
2026-12-05.

## The ask

> The desktop app runs the web app. The problem is we need to create a
> user and log in without email support. In `bin/dev` we use CLI commands
> to create users and set passwords. For this app that isn't available.
> One thought: a form with username and password to create the first
> user. A required step if there are no other users in the database yet,
> and not enabled once there is one (first user only). Would that be
> reasonably secure and work?

Short answer: **yes, it works, and it can be secure, but how the form
reaches the server decides the security.** A form that posts to an open
HTTP route is a race anyone who can reach the port can win. A form that
calls the server inside the app, with no route, has no such race. The
rest of this doc is the options, the risks and a recommendation.

This continues decision 5 of `docs/plans/desktop-runs-web-server.md`
("The first account waits for its own effort") and its point 8, which
listed three choices in one line each. It builds on the setup guide's
hooks (`docs/design/setup-guide.md`), which already name "the guide
creates the user" as a use.

## Where we are today

What the code does now, read from the repo:

- **The server is in the app.** With the `server` feature, `app_tauri`
  starts `app_web` in `setup` (`tauri/src/web_server.rs`) on
  `127.0.0.1:4821`, with its database at `<app data>/server/app.db`, its
  settings in `server.toml`, and no environment variables.
- **The server is also on the tailnet.** While the app runs it turns on
  `tailscale serve`, so `https://<mac>.<tailnet>.ts.net:4821` reaches the
  same server. That starts at launch, before anyone has an account.
- **An account is made by the CLI only.** `app_web accounts users create
  <email>` calls `app_core::accounts::users::create(deployment, email,
  password)`: a confirmed account, its user and its first community, and
  nothing mailed. The README tells the Arc DMG's owner to run it "from a
  checkout" with `DATABASE_URL` pointing at the app's database.
- **Identity is an email.** `accounts_users` is keyed by email. The
  checker wants an `@`, no spaces, at most a set length. The password
  sign-in route (`POST /api/accounts/sign-in/password`) takes an email
  and a password. There is no username column.
- **The app signs in through the browser.** `accounts_sign_in_start`
  keeps a verifier, opens the server's sign-in page in the system
  browser, and exchanges the code the page returns for the account's
  token. A first-run person with no account has nothing to sign in with.
- **Email goes to the log** unless `MAILER=resend` is set, and Arc's
  `server.toml` sets no mailer. A sign-in code is therefore only in
  `server.log`.
- **A password-only server exists.** `accounts_sign_in_code: false` with
  `accounts_sign_up: false` turns the code routes off and leaves the
  password as the way in
  (`docs/design/accounts-sign-in.md`, "a password alone, on a private
  server"). The server refuses to start with sign-ups on and codes off.
- **The setup guide has the hook.** `app_opened` runs once per launch,
  before sign-in, with `user: none`. A required step there can block the
  app until it is done, and its "done" check can read the world, such as
  "an account exists".

I did not check Arc's current `server_settings` for the desktop (whether
sign-ups are already off), nor whether `axum/src/lib.rs` is a framework
file that would need a `[[divergence]]`. Both are in "Open questions".

## What the person is protecting

The first account on Arc's server is the **owner**, and in Arc the owner
runs code on the Mac: the host features start tmux sessions, agents and
terminals as the user who runs the app. Whoever makes the first account
can use them. So claiming the first account is close to remote code
execution on the Mac, not just "someone made a login".

That sets the bar. The danger is not the form. It is **who can reach the
code that makes the account, between the app's launch and the owner's
first submit**.

Who can reach `127.0.0.1:4821` or the tailnet address in that window:

| Who | Reaches it how |
| --- | --- |
| Any process on the Mac | Direct HTTP to `127.0.0.1:4821` |
| Other macOS users on the Mac | The same, loopback is shared |
| A web page the owner has open | A `fetch` or form post to `http://127.0.0.1:4821`. A page can send a request it cannot read the answer to. Whether it can create an account depends on the route's content-type and origin checks |
| Any device on the owner's tailnet | `https://<mac>.<tailnet>.ts.net:4821`. A tailnet is often shared with a family, a team, or a work account's other machines |
| Anyone, if the owner ever sets up Tailscale Funnel or a port forward | The internet |

The window is short on a first install, but not zero. It also **reopens**
whenever the database has no users again: a deleted account, a restored
backup, or a reset of `app.db`. A design that is safe only on day one is
not safe.

## The options

### A. An open first-user route (the idea as asked)

A form with name and password, in the setup guide. It posts to a new
route such as `POST /api/setup/first-account`. The route runs only when
no accounts exist, and answers 404 or 403 after.

Pros:

- Simple. One route, one page, one core function.
- Works from the browser and the phone as well as the app's window.
  Helps a headless `app_web` too (no terminal needed).
- Shares the sign-in flow: the page can sign the new owner in at once.

Cons:

- **It is a claim race.** The first request wins, whoever sends it. See
  the table above. On Arc the winner can run code on the Mac.
- It reopens whenever the table is empty (deleted owner, reset).
- A phone on the tailnet that sees a "set up this server" page invites
  the wrong person to finish setup.
- "No users yet" must be decided inside the same transaction as the
  insert, or two requests can both pass the check. SQLite's single
  writer makes this easy, but it must be written on purpose, with the
  count and the insert in one `BEGIN IMMEDIATE`-style transaction.
- It needs a rate limit and a CSRF defence of its own (the existing
  limits are per sign-in route).

Verdict: reasonable only on a server nobody else can reach. Arc's server
is designed to be reached from a tailnet. **Not recommended on its
own.**

### B. The open route plus a setup token

As A, but the route also needs a one-time secret that only the owner of
the Mac can see. Ways to deliver it:

1. **The app holds it.** The app makes a random token at start, gives it
   to the server as a value only the app knows (the plan's
   `Settings::set`, decision 12), and sends it with the form. A web page
   or a tailnet device never sees it.
2. **A file.** The server writes `setup-token` (mode 0600) in the data
   folder, as Jenkins writes `initialAdminPassword`. The person pastes
   it into a form in a browser. Works headless; needs a terminal or
   Finder.
3. **The log.** Printed in `server.log`, as Jupyter prints its token. The
   weakest: logs are read by more tools, and Arc's log is a shared file.
4. **A link the app opens.** The app opens
   `http://127.0.0.1:4821/setup?token=…` in the browser, the way it
   already opens the sign-in page. The token is in the URL (browser
   history, `Referer`), so it must be single use and short lived.

Pros:

- Closes the race: a stranger on the tailnet or a web page cannot guess
  a 256-bit token.
- Keeps one route, so the browser, the phone and the app can all use it.
- Variant 2 or 4 is a template feature a headless `app_web` could use
  too ("setup URL printed at first start").

Cons:

- More moving parts: token creation, expiry, single use, comparison in
  constant time, what happens on restart (a new token each start is the
  simplest).
- Variants 2 to 4 ask a person to copy something. For a Mac app that is
  worse than none.
- A route still exists. Anything wrong with it (a bug, a missing check)
  is reachable from the network.

Verdict: good, and the best choice when the form must work in a browser
or on a headless server. Variant 1 or 4 for the desktop.

### C. No route: a Tauri command that calls the server in process

The setup-guide step renders in Arc's own window. Its button calls a
Tauri command, `accounts_first_user_create`. The command runs in the
same process as the server, so it calls
`app_core::accounts::users::create` on the **server's** deployment
directly. There is no HTTP route for it, so nothing on the network can
call it. Then the command signs the device in with the existing
password flow against `127.0.0.1` (below), and the guide's next step
opens.

Why only the app's window can call it: Tauri commands are reachable only
from the app's own webview pages, by IPC, and the app grants no
capability to remote URLs. A browser, a tailnet device, another process
and a web page have no way to invoke it.

The guard stays in core, in one transaction: if any live account exists,
the function refuses.

Pros:

- **No network surface.** The race in A does not exist.
- Needs nothing the person copies or remembers.
- It is plan decision 8's second choice ("the desktop asks its own
  server, in process"), so it fits what we already chose to build.
- The same command shape later serves **recovery and extra accounts**:
  "Reset the owner's password" and "Add a person" are things only
  someone at the Mac can do. That fills a gap: there is no email to
  reset a password with, and the CLI is not available (see "What else
  this settles").
- Works while the tailnet or the browser is down.
- Matches `AGENTS.md`: pages call `svelte/src/lib/core/`, which picks
  the Tauri command in the app, so the page needs no `fetch`.

Cons:

- Desktop only. A headless `app_web` (Linux, Fly) and the phone cannot
  use it. They keep the CLI, which is fine, since they have a terminal.
- The server's `Deployment` must be reachable from `app_tauri`. Today
  `RunningServer` keeps its `Database` private. A small accessor
  (`RunningServer::deployment()`, or a function in `app_web` that runs
  `users::create`) is needed. This touches `axum/src/lib.rs`, see "Open
  questions". The existing `app_web::run_command(config, arguments)` is
  not a substitute: a password should not travel as an argument.
- One more Tauri command, with its Svelte wrapper in
  `svelte/src/lib/core/`, but the browser version of that wrapper has no
  route to call. It must show "Open Arc on your Mac to finish setup".
  Both need to be handled so the web build compiles and the page is
  honest.

Verdict: **recommended** for Arc's desktop.

### D. The app makes the owner by itself, no form

At first start the app makes an owner with a random password or none,
and signs itself in, so the person never sees a form. The password is
set later in Settings, or the owner is "the Mac" and the phone pairs
with a code shown in the app.

Pros:

- Zero first-run friction. No form to get wrong.
- Same safety as C for the claim: nothing outside the process is
  involved.

Cons:

- The person still needs a way to sign in from a browser or a phone.
  That is a password they choose, or a pairing code, which is another
  feature (see F).
- No email, no name: the owner's identity is invented (`owner@arc.local`).
  The app, the communities and people lists show it.
- "Where did my account come from?" is surprising for a first run, and
  hides a decision (password policy, name) that people expect to make.

Verdict: a reasonable second-phase polish on top of C, once pairing
exists. Not the first build.

### E. Keep the CLI, make it findable

Ship a command in the app bundle (`Arc.app/Contents/MacOS/app_web
accounts users create …`) and document it. This is decision 5's
fallback and what the README says today.

Pros: no new code, nothing new to attack. Cons: not a product. A
terminal step on first run loses most people, and the database path is
long and easy to get wrong. A forgotten password has no answer either.

Verdict: keep as a backstop and for headless servers. Not the answer for
the desktop.

### F. Other ways to prove "you are the person at this Mac"

These are not first-account options by themselves, but each could be the
**guard** on an open route (B) or an addition to C:

1. **Pair the phone and the browser with a code the app shows.** The
   owner's window shows a six-digit code or a QR. The phone enters it,
   and the server signs it in as the owner. This is how most "your
   computer runs a server" apps pair devices, and it avoids a password
   on the phone at all.
2. **Tailscale identity.** `tailscale serve` can add the caller's
   Tailscale login as headers, so the server could trust "this is the
   owner's own phone". It ties security to the tailnet's membership and
   to header trust (`TRUST_PROXY_HEADERS`, which exists). Strong when
   the tailnet is private, wrong on a shared one.
3. **A macOS check at the first form.** Touch ID or the Mac's password
   through the LocalAuthentication API, before the command runs. It
   proves presence, but the guard in C (only the app's window) already
   proves it, so this adds little for the first account. It could guard
   "reset password".
4. **Passkeys.** Needs a domain and browser support, and Tauri's webview
   handling is uneven. Later.

## Comparing them

| | Network-reachable? | Needs a copy-paste secret? | Works in a browser or phone? | Works headless? | Recovery later | Build size |
| --- | --- | --- | --- | --- | --- | --- |
| A. Open route | Yes, a race | No | Yes | Yes | None | Small |
| B1. Route + token held by the app | Yes, but needs the token | No | Only the app's window has the token, so no | No | Same as A | Medium |
| B2/B3. Route + token in a file or log | Yes, but needs the token | Yes | Yes | Yes | Same | Medium |
| B4. Route + a link the app opens | Yes, but needs the token | No | The browser it opens in | No | Same | Medium |
| C. Tauri command, in process | No | No | No (shows a note) | No | A natural fit | Medium |
| D. Automatic owner | No | No | After pairing | No | Needs F1 | Medium + F |
| E. CLI only | No | N/A | N/A | Yes | The CLI | None |

Reading it: A is the only option with an open race. C removes the
network from the first account entirely. B is the way to keep a route
and close the race, and is what a headless server needs if it ever wants
a form.

## "Username and password" and the email

The form as asked has a **username**. The server has no usernames, and
email is the identity everywhere: `accounts_users.email`, the sign-in
route, the "password changed" mail, communities and invites, and the
`checked_email` rule. Choices:

1. **Ask for an email.** Label it "Email", say it is not sent anything
   unless mail is turned on. `users::create` already takes it and marks
   it confirmed without a code. The owner gets a real address on the
   account, so that if they later set up Resend, "sign in with a code"
   and "password changed" mails work. **Recommended.**
2. **Ask for a name and make an address from it**, such as
   `chris@arc.local`. It looks like a username and needs no schema
   change. But the address is fake: the "Forgot your password" mail goes
   nowhere, a real address cannot be added without a migration of the
   email, and a person who types their email in the sign-in page on a
   phone finds nothing. Fine for a single-person server, and a wart
   after.
3. **Add a real `username` column** and let the sign-in routes take it.
   The right shape if usernames matter to the product, but it touches
   the accounts schema, the sign-in routes, sync, the CLI and the pages.
   It needs a migration, which `AGENTS.md` says to ask first, and it
   goes against the template (framework files). Not for this task.

The name the person sees (`app_users.name`) is separate and is already
taken from the email's part before the `@`, changeable on the profile.

## What else this settles

Because there is no mail, two things sit next to the first account and
should be decided with it:

- **Forgotten password.** With the sign-in code off, a forgotten
  password has no way out except the CLI. Option C gives a way: the same
  in-process command, "Reset password", from the app's window. Without
  it, a person who forgets their password on the only account is locked
  out of their own server.
- **Who else can sign up.** Arc's server should have `accounts_sign_up:
  false` once the first account exists. With sign-ups on and mail going
  to the log, a stranger on the tailnet could start sign-ups (they would
  not get a code, but would fill the table with unconfirmed rows until
  the purge). For a private server, set `accounts_sign_up: false` and
  `accounts_sign_in_code: false` in the desktop's `server.toml` defaults
  (the server requires both off together), and make further accounts
  with "Add a person", which is the same command as C, or invites.

## Recommendation

**Build option C: the setup guide's required first step creates the
account through a Tauri command that runs in the app's process, with no
route.** Add the pieces in order:

1. Core: `accounts::users::create_first` (or a flag on `create`) that
   refuses when any live account exists, in the same transaction as the
   insert. A test for two calls, a call with a deleted account, and a
   call with a suspended email.
2. `app_web`: a small public accessor so `app_tauri` can run core
   functions on the server's `Deployment`.
3. `app_tauri` (Arc's own files, under `tauri/src/app/`): the command
   `accounts_first_user_create(email, password)`. It creates the account
   on the server, then signs the device in by the existing path against
   `127.0.0.1`: make the verifier and challenge
   (`accounts::verifier_and_challenge`), sign in with the password for a
   device (`sign_in_with_password_for_device`), exchange the code
   (`sign_in_with_device_code`). No browser, no loopback listener, the
   same token and the same device account as today.
4. Svelte: a `SetupGuide` step, "Create your account", required, shown at
   `app_opened` while the server has no accounts. The step's check reads
   "an account exists", so it vanishes by itself. The form has an email,
   a password and a confirmation. The page's wrapper in
   `svelte/src/lib/core/` calls the command in the app; in a browser it
   shows "Open Arc on your Mac to finish setup".
5. The server's sign-in page, when there are no accounts, says the same
   thing instead of showing a form that cannot work.
6. `server.toml` defaults: sign-ups and codes off, as above.
7. "Reset password" and "Add a person" in Settings on the same command
   shape. These can be a second iteration. They are what make the
   no-email world livable, so do not skip them for long.

Why C and not B: with C, there is nothing to defend. B is the choice if a
form must work from a browser, a phone or a headless server. If that need
comes, build B's variant 4 as a template feature, so `app_web` prints a
setup link at first start, and keep C for the desktop.

Why not A: it fails on exactly the case Arc is built for, a server on a
tailnet that runs code on the Mac.

## What to test

- Core: `create_first` makes the account, its user and community, and
  signs in with its password. A second call is refused. A call after the
  only account is deleted works again (decide this on purpose, see
  question 3).
- Two `create_first` calls at once, on SQLite and PostgreSQL: one wins,
  the other is refused. (`with_each_database` in the core tests runs
  both.)
- The Tauri command: refuses when an account exists, and fails with a
  readable message when the server did not start (the app already shows
  a dialog for that).
- A request to the server for any route that could make an account, with
  no accounts, from a non-local origin: nothing makes one.
- The page: the step shows with no accounts, is gone with one, and the
  password mismatch and minimum length show their messages. Run
  `pnpm check` and `pnpm translations:check`.

## Open questions

1. **Email or username** (above). Recommendation: email.
2. **Is `axum/src/lib.rs` a framework file?** If it is, the accessor
   needs a `[[divergence]]` in `framework.toml`, or it goes to the
   template, since `RunningServer::deployment()` would serve any app that
   runs its server in a desktop. `AGENTS.md` says a change that would
   serve every app belongs in the template. I did not look at
   `framework.toml` for this.
3. **When the table empties again** (the owner deletes their account),
   should the first-account step come back? With C it is safe: only the
   app's window can claim it. It is also the only way back in, so
   recommended yes.
4. **Arc's `server.toml` defaults.** Are sign-ups already off? If a
   desktop's server has them on, this doc's "who else can sign up" needs a
   decision before release.
5. **Do we want the phone pairing (F1) soon?** If yes, D becomes cheap
   later and the phone never needs a password. If not, the phone signs in
   with the email and password the owner made here.
6. **Password rules.** The core has a minimum length and no
   breached-password check. Is that enough for an account that runs code
   on the Mac? A longer minimum on the first account is cheap.
7. **Where the step's "done" lives.** The guide design stores device steps
   in `device.db`. "An account exists on the server" is a fact about the
   server, not the device, so the check should read the server and not
   save a flag, so a reset database brings the step back.

## What I did not do

No code, no migration, no change to `framework.toml`, no commit. This
doc is the only change.
