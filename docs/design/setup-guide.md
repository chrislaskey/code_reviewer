# Setup guide

**Status: built, 2026-12-05.** Every decision below is settled, each
with its date. The six phases were committed one by one; what each
built, and where the code differs from the plan's first sketch, is
under "Phases". Where the code and this doc differ in a name, the code
is right. Ideas left out are in `docs/suggestions/setup-guide.md`. The build follows the
phases at the end. Each phase ends with its checks passing and a commit
the user makes.

## The request, as written

> Let's build a setup guide together next. From a product perspective, most applications, especially desktop apps and occasionally mobile apps, will have a multi-step guide (aka "wizard") that walks the user through the multiple steps of setting up the application. We want to build the foundations for this inside the starter pack template that other applications will use, but we'll need to make sure that we build it in a very flexible way. So users and other apps. can build very complex flows as needed or even skip using it altogether. From a product perspective, I think it's important that we're able to Check if we should redirect the user into the setup guide at different lifecycle phases in the application. For example, most applications will show the setup guide after the user has gone through the account creation in in sign in steps. So we should have a check there. But some applications may actually use the setup guide itself to do some things before users are created. And in some rare cases the setup guide might actually help create a user record. So in that case we also need to check when the application is started for whether the setup guide should be shown. I was thinking in starter pack we could add some checks at these lifecycle points that could work like hooks. Individual apps could then choose to either use them or not. I think these hooks should call the same function and just pass in context About where they are in the life cycle of the app, and then information like the current user, current community, etc. Then applications that want to use this can define their own logic for that function to determine if the user should see the setup guide or not. Starter Pack can provide some helper functions that they could use to determine that, but it wouldn't provide the full logic because each application that logic is going to look a little bit different.
>
> From a UX perspective, the guide should follow common practices in the industry. It should show a screen with dots showing where they are in the process the current step that they're on should be an elongated horizontally stretched dot, so it looks a little bit longer compared to the other circular dots for the other steps.
>
> From a code layout standpoint, in the past I've had some really good success where applications can create individual steps in the same directory. And then we have some dynamic code logic that determines which steps should be shown in which order, oftentimes implemented just as a simple list of steps. We don't have to implement it as a formal state machine, but oftentimes it's simpler to have that dynamic data that's returned function like a state machine, showing the current status of each step, whether it's skippable or required. Users can navigate through the steps with just forward and back buttons as needed. From a best practices standpoint, required steps should always come first. That way, when the user reaches a point where the only thing remaining are skippable steps, they will be allowed to skip either a single step or skip all the remaining steps.
>
> Users should be able to open the setup guide again from the settings page. That's something we can add. there There. It'll be a little tricky only because the settings page is showed for both logged out users and logged in users and depending on the application. Implementation The link might be shown when they're logged out or logged in or only shown when they're logged in. So maybe on the settings page we reuse that same function about whether there's something to show for the guide. And we'd use that to determine when it's rendered on the settings page. That way it never gets out of sync because all lifecycle hooks including the settings page link call the same singular function and pass in current context. When calling that function, we'll obviously pass in all the data around current user, current community, etc. We can also pass in a simple string label that says which life cycle hook it is - "before_login", "after_login", "settings_page_link", etc.
>
> Open questions include how this should be done from a RESTful URL standpoint. Should this work like a modal using a single route and then query params to determine which step the user is currently on. Should it use paths for every step, kind of like a traditional show flow rather than query params? Should it use a different mechanism like local storage to store what step are on? And just use a single path? Or should it use an entirely different solution not described here? Another open question is about where we store metadata about progress and and history of the setup guide. We would want to capture information about if steps were explicitly skipped so we don't show them again. Much of the status should be derivable from the the actual application code using database lookups, but we still have a need for some metadata specific to the setup guide itself. Should that be stored In a device database, should that be stored in a local storage? Should that be stored online and synced (likely not, since setup guides are typically per-device / medium).
>
> Most of the time the setup guide is going to be used for actual setup. Meaning on desktop apps, asking for permissions, setting up users, ensuring that dependent libraries are installed in the system, etc. Similar on mobile, mostly around permissions, etc. While some of these pages may have some steps that are lighter weight and overlap with traditional onboarding or "getting started" guides, This is not meant to be the only solution for those orientation style guides that help users understand how to use the app. Typically those will be built as separate solutions that would be done later in the life cycle after something like this because those type of orientation things typically work a little bit better with actual application running using in app highlighting etc in JavaScript rather than a dedicated wizard multi-step screen like this will be. Which means I think the primary use case for this will be desktop and mobile. I don't want to rule out web, but I think it'll be more rare that we use it in web. And I don't want to conflate user orientation with the setup guide some apps may end up implementing both, some apps may end up using just one of these, some apps may use none of these.
>
> Alright, let's create a planning documentation that captures this prompt at the top, as well as analysis, requirements breakdown, and then the traditional product scoping deep dive, exploring different ideas, open questions, potential solutions, pros, cons, recommendations, etc. We'll be building this and coming back to it over time. […]

## What it is, and what it is not

The setup guide is a full-screen flow of steps. It gets the app ready to
use on this device: permissions, an account, dependencies, a first
choice the app cannot work without. It is mostly for the desktop and
phone apps. The web may use it too, but rarely.

It is **not** an orientation tour. A tour shows a person around the
running app, highlighting parts of real pages. That is a separate
feature, built later, if ever (`docs/suggestions/setup-guide.md`). An
app may have both, one, or neither. The two share no code and no
storage, so one never shapes the other.

The template gives the machinery: the step list, the page, the dots,
the buttons, stored progress, the hooks. The app decides which steps
exist and when the guide shows. When the app does not use it, the
template's default never shows the guide, and nothing else changes.

## How the template works today, where it matters

- **Starting the app.** `svelte/src/main.js` mounts the router. On
  every page, the router's `beforeLoad` (`svelte/src/lib/router.js`)
  redirects to sign-in, the accounts page, or Home. Pages in
  `OPEN_PATHS` (Home, Settings, the account pages) skip the "who is
  signed in" check.
- **After a sign-in.** Every way in ends at `pageAfterSignInUrl()` in
  `svelte/src/lib/pages.js`: sign-in, sign-up, trial, a local user
  (Skip), and switching accounts on the device when no last page is
  kept. That function is a seam, which every app may edit.
- **The settings page.** `/settings` (`SettingsIndexPage.svelte`)
  shows to everyone. It shows the account section only when
  `currentUser.value` is set.
- **Who is signed in.** `currentUser.value` has `kind`: `full`, `local`,
  or `trial`. `current_community.svelte.js` holds the community.
- **Device storage.** The app has two SQLite stores:
  - `device.db` (`tauri/src/device_accounts.rs`, migrations in
    `tauri/migrations/device/`). It lists the accounts on the device,
    exists before any account, and belongs to the device.
  - Each account's own `app.db`, with `device_settings`
    (`core/src/data/device_settings/`). These are one key and value per
    setting, per account, per device, and never synced. Examples are
    `last_visited_page` and `current_community_id`.
  - The web has neither, only the server's database and the browser's
    `localStorage`.
- **Native code** (permissions, the file system, other programs) lives
  in `tauri/src/`. Logic shared by every platform lives in `core/`.
  The pages stay a thin layer over both (AGENTS.md).

## Requirements

Taken from the request, then broken down. **M** is must, **S** is
should, **L** is later.

### Deciding when it shows
1. **M** One function decides. Every hook calls it with the moment
   it is called at and the current context.
2. **M** Moments, at least:
   - app opened, before anyone is signed in;
   - signed in, after sign-in, sign-up, a local user, a trial, or an
     account switch;
   - the settings page, deciding whether its link shows.
3. **M** The context holds the moment, the platform (desktop, phone,
   web), the current user (or none) with their kind, the current
   community (or none), the steps' statuses, and the stored progress.
4. **M** The app writes the decision. The template gives helpers, such
   as "any required step pending" or "never finished", and a default
   that never shows.
5. **M** An app that never uses the guide changes nothing and pays
   nothing beyond one cheap call per hook.

### Steps
6. **M** Each step is a file of its own, in one folder, for the page.
   One list says which steps exist and in what order.
7. **M** The list is computed each time: which steps apply now, each
   one's status (pending, done, skipped), and whether it is required
   or skippable.
8. **M** Required steps come before skippable ones, always.
9. **M** A step's "done" comes from the app's real state where it can:
   a permission granted, a user existing, a program installed. Only
   what cannot be derived is stored.
10. **M** A step can run an action (ask for a permission, create the
    local user, install something) and then have its status checked
    again.
11. **S** A step can apply only on some platforms or for some users,
    such as "only desktop" or "only when signed in".
12. **S** A step can create the user. When the context changes partway
    through, as when a user now exists, the steps after it see the new
    context.

### Moving through it
13. **M** Back and Next. Next is disabled on a required step until it
    is done.
14. **M** Skip on a skippable step. **Skip all** once only skippable
    steps remain.
15. **M** A skipped step is stored, and the guide does not bring it up
    again on its own. It still shows when the guide is opened from the
    settings page.
16. **M** The guide ends by going where the person was headed: Home,
    or the page they were going to.
17. **S** It can be opened again from Settings, showing every step,
    done ones included, so a person can redo one (grant a permission
    they once refused).

### Look
18. **M** Industry-standard layout. Dots for the steps, and the
    current one is a pill, wider than the round dots. Done and
    upcoming dots look different.
19. **M** Every word goes through ttag. Pages use the core components.
20. **S** Full screen, without the app's nav, tabs or account menu.
21. **S** Accessible: the dots read as "Step 2 of 5", keys work, and
    motion follows the animations setting (`AnimationsToggle.svelte`).

### Progress and history
22. **M** Store what cannot be derived: steps skipped, steps marked
    done that have nothing to check, and when the guide was finished.
23. **S** Store when each step changed, for the app's logic, such as
    "show again 30 days after a skip". No analytics.
24. **M** Not synced. Progress belongs to the device, or to the account
    on the device.

## The decision function

### Settled 2026-12-05: where it runs

**A. In Rust (`core`), called from a Tauri command and an Axum
route.** The page asks `setupGuideGet(moment)` and gets back
`{shown, steps}`.

- **Pro:** It follows AGENTS.md: logic in Rust, the pages thin. Tested
  with `cargo test`. Reads the database directly, so "has the user
  made a community" is a query and not an extra request.
- **Pro:** One call gives the decision and the step list, so the hook
  and the page never disagree.
- **Con:** Device facts like OS permissions are native. Core has to
  ask the Tauri layer for them (see "Device checks" below).

**B. In JavaScript, in a seam module (`svelte/src/lib/setup_guide.js`).**

- **Pro:** The permission APIs some plugins expose in JS are close at
  hand.
- **Con:** Against the "thin JS" rule. Untested. Database facts need
  extra calls.

**Settled 2026-12-05: A.** Core owns the step list and the decision.
JS maps a step's key to its component and draws it.

### Shape (built in phase 1)

The framework, `core/src/setup_guide.rs`, has the types, called
through the module (`setup_guide::Moment`):

- `Moment`: `AppOpened`, `SignedIn`, `SettingsPage`, `RequiredCheck`.
- `Platform`: `Desktop`, `Phone`, `Web`.
- `Context`: the moment, the platform, the signed-in account's
  `Deployment` (none before anyone signs in on a device), the
  `CurrentUser` (the `User` and their `Kind`), the community's id, the
  stored `Progress`, and the `DeviceFacts`.
- `StepDefinition`: a step as the app lists it, with its `key`,
  `required`, `scope` (`Device` or `Account`), and `check`. The check
  is `Done`, `NotDone`, or `Unchecked` when there is nothing to check.
- `Step`: the same with a `status`, `Pending`, `Done` or `Skipped`.
- `SetupGuide`: the answer, `{shown, steps, required_pending}`.

The app gives each step's check. The framework gives each step its
status, in `Step::of`, by these rules:

- A check of `Done` is done, whatever was stored.
- An `Unchecked` step is done when it was stored as done.
- Otherwise, a skippable step stored as skipped is skipped.
- Otherwise, it is pending.

A check wins over what was stored, so a permission taken back makes its
step pending again. A required step is never skipped.

`setup_guide::get(&context)` is the one function every caller uses. It
asks the app for its steps and hands them to `SetupGuide::of`, which
gives each its status, puts the required ones first, asks the app's
`shown`, and fills `required_pending`. The framework's tests call
`SetupGuide::of` with steps of their own, so they hold whatever steps
an app lists.

The helpers:

- `ordered(steps)`: required first, each group in its own order.
- `required_pending(&steps)`, `any_required_pending(&steps)` and
  `any_pending(&steps)`.
- `next_pending(&steps, after)`: the first pending step after a key.
- `skipped_before(&progress, key, scope, time)`: for an app that offers
  a skipped step again after a while.

The app's seam, `core/src/app/setup_guide.rs`:

```rust
/// The steps that apply in this context, in order.
pub async fn steps(context: &Context) -> Result<Vec<StepDefinition>, SetupGuideError>;
/// Whether the guide opens at the context's moment.
pub fn shown(context: &Context, steps: &[Step]) -> bool;
```

The template's default has no steps, and `shown` returns false. A step
that does not apply in a context is left out of the list.

Here is how the user's examples come out:

- *"Most apps show it after sign-in"*:
  `context.moment == SignedIn && any_required_pending(steps)`.
- *"Before users exist"*: `context.moment == AppOpened &&
  context.user.is_none() && any_pending(steps)`.
- *"The guide creates the user"*: the account step is required, with a
  check of `Done` when `context.user.is_some()`. Its component shows
  the existing sign-in or Skip buttons.
- *Settings link only when signed in*:
  `context.moment == SettingsPage && context.user.is_some() &&
  !steps.is_empty()`.

### Settled 2026-12-05: the moment names

The request suggested `before_login`, `after_login`,
`settings_page_link`. The template says "sign in", not "log in", and
names things by what they are, so the moments are:

- `app_opened`: once per launch, at the first page.
- `signed_in`: after any way in, including a switch.
- `settings_page`: whether Settings shows the link.

Possible later ones (`docs/suggestions/setup-guide.md`):

- `app_resumed`: brought back to the front, for a permission revoked
  in the OS.
- `app_updated`: the first launch of a new version.

### Settled 2026-12-05: native answers (device facts)

**The problem.** Some steps are done or not because of something only
the operating system knows:

- "Notifications allowed": macOS or iOS knows; the database does not.
- "git installed": only a look at the computer's programs tells.

The decision function runs in `core`, which has no native code. That
code lives in `tauri/src/`. So core cannot ask the OS itself, and
something has to bring it the answers.

**Chosen: Tauri asks first, then hands core the answers as plain
data.**

1. The app lists its native questions in one Tauri file, a seam,
   `tauri/src/app/setup_guide_facts.rs`. Each entry is a name and the
   native function that answers it:

   ```rust
   ("notifications", notifications::permission_status),
   ("git_installed", programs::git_installed),
   ```

2. The Tauri command `setup_guide_get` runs every entry, collects
   the answers into `DeviceFacts`, a map from name to `Granted`,
   `Denied`, `NotAsked` or `NotApplicable`, and calls core with it.
3. A step in core reads the map:

   ```rust
   let done = context.device.get("notifications") == Granted;
   ```

4. On the web, Axum passes an empty map. Every name reads as
   `NotApplicable`, so a step that needs one can return `None` and not
   show.
5. Asking the OS (the "Allow notifications" button) is a Tauri command
   the step's component calls, then `onchange()` asks for the guide
   again, so the answer is fresh.

Why this way: core stays plain Rust with no native code. A core test
builds a map by hand (`{"notifications": Denied}`) and checks the
step, with no Mac or phone needed. Adding a question is one line in
the app's seam, not an edit to a framework file.

The other way considered: core calls back into Tauri through a trait
when a step needs an answer. That asks only the questions a step
reaches, but makes tests build a fake trait object and adds a moving
part. The checks are cheap, so asking all of them each time costs
nothing that matters.

## Steps on the page

```
svelte/src/setup/
  SetupShowPage.svelte      # the frame: dots, buttons, the step
  components/SetupGuideDots.svelte
  steps/index.js                 # seam: key -> component
  steps/WelcomeStep.svelte       # example
  steps/NotificationsStep.svelte # example
```

A step component gets `{ step, moment, onchange }`:

- `step` is its key, scope, status, whether it is required, and
  whether it has a check.
- `moment` is what the guide was opened at. The user is
  `currentUser.value`, and the platform is
  `document.documentElement.dataset.app`, as on every page.
- `onchange()` asks core for the guide again after the step's action.

A step without a check to derive "done" from (a welcome screen) is
marked done when the person presses Next. That is a stored progress
row.

The frame decides the buttons from the list core returns. The step
never decides navigation, so "required first" and "Skip all" stay in
one place.

## URLs

### Settled 2026-12-05: a path per step, under `/setup`

The user chose option A, at `/setup` rather than `/setup-guide`. The
code keeps the resource's full name, `setup_guide` in Rust and
`setupGuide` in JS; only the path and its page folder are short:
`svelte/src/setup/`, `SetupIndexPage` for `/setup` and `SetupShowPage`
for `/setup/:step`.

The options weighed:

| Option | Pro | Con |
|---|---|---|
| **A. A path per step**: `/setup/:step` | It is a page per URL, as the template's pages are (AGENTS.md "Pages"). The OS back gesture, a reload and the browser's back all work. Settings can link to one step. The router already reads `:id` paths. | The person can type a URL past a required step, so the page must check (it redirects to the first required pending step). |
| **B. One path and a query**: `/setup?step=…` | Back and reload work as in A. It reads like a modal's state. | Not the template's pattern for a page. The step is the main thing the page shows, so it belongs in the path. |
| **C. One path, step in `localStorage`** | No URLs to design. | Back and reload break. No link to a step. A second store that can disagree with Rust. |
| **D. A modal over the current page** | The page behind it stays. | Setup runs before there is a page worth showing. A modal fights the nav, the phone's safe areas, and "one page per URL". It is hard to make full screen. |
| **E. No step in the URL**: the page always shows the first pending step | Simplest. | Back cannot move to a done step. Settings cannot reopen a done step. |

Chosen, A:

- `/setup` redirects to the first pending step, or the first
  step when opened from Settings.
- `/setup/:step` shows that step.
- A query carries `return_to` (where to go when finished) and
  `from=settings` (show every step and allow Close).

Moving between steps pushes history, so the OS back gesture works.
Finishing replaces the history entry, so Back from Home does not
re-enter the guide.

### Settled 2026-12-05: the layout without the nav

The router has a single layout (`AppLayout`).

`AppLayout` drops its nav, tabs and menus for
paths under `/setup`. A router with several layouts would be a
larger change. The pages already style around the window chrome by
`data-app` (`styles.css`).

## Stored progress

What is stored, per step:

- `skipped_at`, or `done_at` for a step marked done with nothing to
  check;
- `updated_at`.

For the whole guide:

- nothing more for now; see "New steps in an update".

### Settled 2026-12-05: where it is stored

`device.db`, option A, approved by the user, as an **additive**
migration: a new file in `tauri/migrations/device/`, such as
`20261205000000_device_setup_guide_steps_create.sql`. The existing
migrations are not changed.

The options weighed:

| Option | Pro | Con |
|---|---|---|
| **A. `device.db`, one table** with a nullable `account_id`. Null is for device-wide steps (permissions, dependencies), and an account's id is for steps of that account on this device. | Exists before any user, so `app_opened` and "the guide creates the user" work. Device facts belong to the device. One place. Survives account switches and removal. | Desktop and phone only. It is a schema change to `device.db` (ask first). It belongs to the Tauri crate, so core needs it passed in, or a small trait. |
| **B. Each account's `device_settings`**, a `setup_guide` key with JSON | No migration. Already per device, per account. Read and written by core. | No account exists before the first user, and a local user is made by Skip. A permission granted once would be asked again per account. |
| **C. `localStorage`** | Works on web and app alike. No schema. | Rust cannot read it, so the decision moves toward JS. The webview may clear it. Easy to fall out of step with the real state. |
| **D. A synced or online table** | Follows the person. | Wrong for this: a permission on one Mac says nothing about another device. The request already leans against it. |
| **E. A server table per user, not synced**, for the web | Rust can read it. Survives a browser clear. | Only matters for the rare web guide. Another table. |

Chosen, A for the apps, in two parts:

- Each step declares a `scope`: `device` or `account`.
- The table is `setup_guide_steps (account_id NULL, step, status,
  updated_at)`.

The web starts with **no stored progress**. Steps there are derived
only, and Skip lasts for the page's session. When an app needs more,
add E (`docs/suggestions/setup-guide.md`).

### Settled 2026-12-05: new steps in an update

Any new step shows by default, required or skippable. A step is
pending until it is done or skipped, and a step added in an update has
no progress row, so it is pending. The template's example `shown`
opens the guide when **any** step is pending, so a new step reopens
the guide on the next `app_opened`. No version number, and no
`finished_at` is needed for this.

What follows from it: **Next past a skippable step that is not done
counts as a skip.** Otherwise a person who pressed Next through an
optional step, then Finish, would see the guide again at every launch.
Finish on the last step does the same for that step. Only Close leaves
pending steps pending, and Close is shown only when no required step
is pending, so it reopens next time by design. An app that wants
otherwise writes its own `shown`.

## The page

### Layout, following common practice

The reference points are the macOS and iOS Setup Assistant, app
installers, and onboarding flows like 1Password, Raycast and Docker
Desktop.

- Full screen, with the content centered and at most about 32rem
  wide.
- The step's title (`Heading` level 1), its text, and its action
  (a `Button`, such as "Allow notifications").
- The dots go above the buttons. Done steps are a filled dot, the
  current one is a filled **pill** (about 3× as wide), and upcoming
  ones are muted dots. The width changes with a short transition,
  turned off with the animations setting.
  `aria-label="Step 2 of 5"`, with the dots not focusable.
- Buttons along the bottom:
  - **Back** on the left, hidden on the first step.
  - **Skip** (a ghost button) on a skippable step.
  - **Skip all**, once the rest are all skippable.
  - **Next** on the right, primary, disabled on a pending required
    step. It is **Finish** on the last step.
  - Back and Next move one step at a time, done steps included. Opening
    the guide lands on the first pending step (`SetupIndexPage`), so a
    fresh run starts where work is left. Next once went to the next
    pending step, so after Back it closed the guide or jumped over a
    done step (fixed 2026-12-05).
- **Close** (top corner) only when no required step is pending, or
  when opened from Settings.
- Keys: Enter is Next when enabled. Esc is Close when shown. Left and
  right arrows move Back and Next, except in an input.
- The phone respects the safe areas. Buttons sit at the bottom, within
  reach of a thumb.

### Settled 2026-12-05: the dots are not clickable

Not at first. Back covers it. A clickable done
dot is a later idea.

### New components

`SetupGuideDots` is page-owned (`setup/components/`), not a core
atom, because one page uses it. AGENTS.md asks before adding an atom,
and this isn't one.

## Hooks, where each lives

- **`app_opened`**: in the router's `beforeLoad`, once per launch,
  before the `OPEN_PATHS` check. Skip it for `/setup/*`, the
  quick picker window, and the sign-in sheet (`app_scheme`). When
  `shown` is true, redirect to `/setup?return_to=<path>`.
  Memoize the answer for the launch. This costs one call on the first
  page.
- **`signed_in`**: `pageAfterSignInUrl()` becomes async, asks with
  `signed_in`, and returns the guide's URL with `return_to=<the page
  it would have returned>`. Every way in already goes through it. The
  account switch's `last_visited_page` route goes through it as well.
- **`settings_page`**: `SettingsIndexPage` asks with `settings_page`.
  When `shown` is true, it shows a "Setup guide" link to
  `/setup?from=settings`.

Because all three ask the same function, the link and the redirects
cannot disagree.

### Settled 2026-12-05: the guide does not block every page

The hooks redirect at their three moments, and nowhere else. Inside
the guide, Close is hidden while required steps are pending. Most apps
on the template never need more. An app where a step must be finished
detects it on its own pages and redirects into the guide, using the
check below.

### Settled 2026-12-05: a standard check for required steps

The user asked for a standard way for an app to ask "are the
required steps done?", so each app that enforces setup does it the
same way. The options:

**A boolean**, `required_done() -> bool`.
- **Pro:** The simplest to call.
- **Con:** An app that wants to send the person to the missing step,
  or say which one is missing, has to ask again for the list.

**A list of the required steps still pending**,
`required_pending() -> Vec<Step>`.
- **Pro:** It answers both questions. Empty means done. The first
  entry is where to redirect (`/setup/<key>`), and the keys say what
  is missing.
- **Con:** None worth naming; `is_empty()` is the boolean.

**Where it comes from.** Two ways:

1. **A separate function, route and command** that computes only the
   required steps.
2. **A field on the one answer.** `setup_guide_get` already computes
   every step with its status, so its answer gains
   `required_pending: ["notifications", …]`.

**Chosen: the list, as a field on the one answer, plus a helper in
each layer.**

- In core, a pure helper `setup_guide::required_pending(&steps)`.
  Core code that must refuse work until a step is done (rare) calls
  the app's `steps()` and this helper directly.
- `SetupGuide` gains `required_pending: Vec<&'static str>`, filled by
  the framework, not the app, so it cannot disagree with the steps.
- In the pages, `svelte/src/lib/setup_guide.js` has
  `setupGuideRequiredPending()`, which calls `setupGuideGet` with a
  moment of its own, `required_check`, and returns the list, and
  `setupGuideRequiredUrl(returnTo)`, the URL of the first one, or null.
  A page that enforces setup does:

  ```js
  const url = await setupGuideRequiredUrl(currentPathname());
  if (url) await navigateToUrl(url);
  ```

Why a moment of its own: `steps()` sees why it was asked, so an app
can tell a check from a guide about to open. The answer's `shown` is
ignored for this moment.

Why no new route or command: one way in for every question keeps the
redirects, the Settings link and this check from disagreeing. That
is the request's own rule for the hooks.

Cost: each call runs the native checks. They are cheap, but a page
that checks on every load should not be slow. The answer is kept
for the launch and cleared when the guide changes something
(a step's `onchange`, Skip, Finish).

An app that does want a gate on every page can call the same helper
from its own layout or pages. A switch in the template for that is a
later idea (`docs/suggestions/setup-guide.md`).

## Template or example

### Settled 2026-12-05: what the template ships

The machinery as **framework**, the two seams
(`core/src/app/setup_guide.rs`, `svelte/src/setup/steps/index.js`,
and `tauri/src/app/setup_guide_facts.rs`) as **seams**, and two **example** steps:

- Welcome: skippable, no check.
- Notifications: skippable, a real OS permission check, since push
  notifications exist already.

The example seam shows the guide at `app_opened` on desktop and phone
when it was never finished, so the template demonstrates it working.
An app deletes the examples or sets `shown` to false. The other choice
was to ship with no steps, which makes it invisible and untestable in
the template.

## Risks and edge cases

- **Redirect loops.** The guide's own paths must never trigger a hook.
  When the decision call fails, the hook goes on to the page (the
  failure shows as a flash message). It never redirects on an error.
- **A required step that cannot be done**, such as a permission
  refused for good on iOS. The step must offer "Open Settings", and
  the app decides whether it is truly required. The template's
  helpers should make "required unless refused" easy to write.
- **Context changes mid-guide** (a step creates the local user). The
  frame reloads the guide after each `onchange`. Progress stored with
  no account is still read with `account_id` null.
- **Several windows** (the quick picker). Only the main window runs the
  hooks.
- **The web trial user** (deleted after two days). Only derived status
  applies, so nothing is left behind.
- **Translations**: step titles live in the components, through ttag,
  not in Rust.

## Phases

1. **Core**: `setup_guide.rs` with its types and helpers
   (`required_pending` included), the app seam
   with no steps, and `DeviceFacts` as a plain map. Tests for the
   ordering and helpers. **Built 2026-12-05.**
2. **Progress**: the `device.db` table (approved, additive), the Tauri
   commands, and the Axum route (derived only). The functions go in
   `svelte/src/lib/core/` both ways. **Built 2026-12-05.**
   - The table is `device_setup_guide_steps` (a new migration,
     `20261205000000`), read and written by
     `tauri/src/device_accounts/setup_guide_steps.rs`. An account's
     rows name its device account id and go when it is removed.
   - The Tauri commands, `tauri/src/setup_guide.rs`:
     `setup_guide_get(moment)` and
     `setup_guide_steps_update(key, scope, status)`. The page sends the
     step's scope from the guide it was given. The native questions'
     seam is `tauri/src/app/setup_guide_facts.rs`, empty for now.
   - The web route, `GET /api/setup-guide?moment=…&done=…&skipped=…`
     (`axum/src/setup_guide.rs`), needs no sign-in. The web stores
     nothing: `http-api.js` keeps the page's marks until a reload and
     sends them as the two comma-separated lists.
   - The pages call `setupGuideGet(moment)` and
     `setupGuideStepsUpdate(key, scope, status)`.
3. **Page**: `/setup` and `/setup/:step`,
   `SetupGuideDots`, the buttons, the step list, and `AppLayout`
   without the nav on those paths. **Built 2026-12-05.**
   - `SetupIndexPage` opens the first pending step (the first step from
     Settings), or goes straight to `return_to` when there are none.
   - `SetupShowPage` draws the step's component from
     `svelte/src/setup/steps/index.js` (`SETUP_STEPS`, a seam, empty
     for now), the dots and the buttons. A step key not in the guide,
     or one past a required pending step, goes back to `/setup`.
   - The query's `from` carries the moment the guide was opened at
     (`app_opened`, `signed_in`, `settings_page`), so the page asks the
     guide at the same moment as the hook did. Without it, the page asks
     at `required_check`. `return_to` must be one of the app's paths,
     else Home.
   - Each `Step` also carries `checked`, whether it has a check of its
     own. Next marks a pending step without one as done, and a
     skippable one with one as skipped.
   - `navigateToUrl` takes `{replace}`, used when the guide ends and
     when `/setup` opens a step.
   - The router treats `/setup` paths as open to anyone and never keeps
     one as an account's last visited page. `AppLayout` draws them in
     `.setup-layout`, with no header or navigation.
4. **Hooks**: `app_opened` in the router, `signed_in` in
   `pageAfterSignInUrl`, the Settings link. **Built 2026-12-05.**
   - `app_opened`: the router asks once a launch, on the first page
     that is not a `/setup` page and not in the iPhone's sign-in sheet.
     A failure shows as a flash message, and the page opens.
   - Pages reached from an email or a browser are passed by, and the
     router asks on the next page instead (settled 2026-12-05): the
     template's, the unsubscribe page and the page back to the app, in
     `router.js`; the app's in `APP_PAGES_SETUP_GUIDE_PASSED`, in
     `pages.js`.
   - `signed_in`: `pageAfterSignInUrl()` stays a plain seam. The
     account pages pass what it returns through
     `setupGuideUrlAt("signed_in", url)` in
     `svelte/src/lib/setup_guide.js`, after a sign-in, a sign-up, a
     trial, Skip (a local user), a move's answer, and a switch of
     accounts (with its last visited page). On an error it returns the
     URL it was given.
   - `settings_page`: Settings links to `/setup?from=settings_page`
     when the guide's `shown` is true.
   - `required_check`: `setupGuideRequiredPending()` and
     `setupGuideRequiredUrl(returnTo)` in the same module. The answer
     is kept until the guide marks a step or a step's action runs.
5. **Examples**: Welcome and Notifications, with the native check
   and action. **Built 2026-12-05.**
   - `core/src/app/setup_guide.rs` lists `welcome` and `notifications`
     (`core/src/app/setup_guide/welcome_step.rs` and
     `notifications_step.rs`, named apart from any framework module so
     the framework check can tell an example's name), on the desktop and the phone, none
     on the web. The guide opens at `app_opened` and `signed_in` while
     any step is pending. Settings links to it while it has steps.
   - Welcome: skippable, the device's, nothing to check.
   - Notifications: skippable, the device's, for someone signed up
     (a full user), since the phone's push token goes to their account.
     Its check is the device's `notifications` answer, which only an
     iPhone gives (`tauri/src/app/setup_guide_facts.rs`, from the
     notifications plugin's permission state). It is left out wherever
     there is no answer, the desktop included, since only an iPhone is
     notified today (`docs/design/notifications.md`). Its button is the
     existing `accountsPushTokensUpdate()`.
   - Open Settings is always on the Notifications step (settled
     2026-12-05), for someone who turned notifications off, whom iOS
     no longer asks. The page does not tell refused from not asked.
     It calls `notificationsSettingsOpen()`, the
     `notifications_settings_open` command
     (`tauri/src/notifications_settings.rs`): this app's page in an
     iPhone's Settings (`app-settings:`), or the Notifications pane of
     a Mac's System Settings.
   - The pages are `svelte/src/setup/steps/WelcomeStep.svelte` and
     `NotificationsStep.svelte`, listed in `steps/index.js`.
6. **Close-out**: this doc becomes the built design, and the
   `FRAMEWORK_CHANGELOG.md` entry, `framework.toml` sorting, README
   and the lock are updated. **Built 2026-12-05.** The README's
   "Setup guide", and the changelog's "A setup guide".
