# Entitlements

**Status: agreed in discussion 2026-11-30. Steps 1 to 3 built 2026-11-30.**
See "Build order".

What a person may do because of what they bought. This builds on
`purchasing.md`, which copies what a user has from Stripe and the phone
stores, and on `permissions.md`, which says who may do what. Until now
nothing used a purchase to allow or refuse anything.

## Decisions

- **A fifth kind of check.** Entitlements stand beside the four kinds of
  `permissions.md`: user permissions, community settings, feature flags
  and server settings. They are not folded into roles. A refusal says
  which check said no, and a page treats them differently: a missing
  permission hides the action, a missing entitlement shows it with a way
  to buy what it needs.
- **Features and limits.** A feature is on or off: `app:posts:scheduled`.
  A limit is a number: `app:communities:max`. Both are strings of the
  same shape as permissions, `<app>:<resource>:<name>`, and never the
  same string as a permission.
- **Grants are defined in code.** One file, `core/entitlements.toml`,
  maps each grant to its features and limits. A grant comes from a
  product the user bought, `accounts::product_grants::Grant`, or from the kind
  of user they are. Rust and core_elixir both read the file. An app
  edits it, so it is a seam.
- **Every user holds a grant for their kind.** `local`, `trial` and
  `free`, the last for a full user. Most apps give all three the same
  entitlements; they are three so an app can tell them apart.
- **Not hierarchical.** A person holds the union of their grants: every
  feature any of them lists, and for each limit the highest any of them
  gives. Nothing is implied: `free` does not include `local`, and a plan
  does not include `free`. A full user with a plan holds both.
- **A limit always has a value.** Each of the three kinds' grants lists
  every limit any grant names, which a test checks. A product's grant
  lists only what it raises.
- **Stripe's own Entitlements API is not used.** What a product unlocks
  is decided by our code, as `purchasing.md` says, and the phone stores
  have nothing like it.
- **The server checks at arrival.** An event is checked against what the
  person holds when it reaches the server, never when it was written. A
  device sets the time an event was written, so that time cannot be
  trusted. Someone whose plan ends while offline comes back online
  before its end, or their changes after it are refused. The refusal is
  an ordinary rejected event, never a silent drop.
- **Over a limit, nothing new.** When a plan ends and the person is over
  a limit, what they have stays, and creating more is refused.

## The file

```toml
# core/entitlements.toml
[grants.local]
features = []
limits = { "app:communities:max" = 3 }

[grants.trial]
features = []
limits = { "app:communities:max" = 3 }

[grants.free]
features = []
limits = { "app:communities:max" = 3 }

[grants.single_user_subscription]
features = ["app:posts:scheduled", "support:tickets:priority"]
limits = { "app:communities:max" = 50 }

[grants.license]
features = ["app:posts:scheduled"]
limits = {}

[grants.credits]
features = []
limits = {}
```

The example's strings are made up. The template's grants are
placeholders, as the products are, and list nothing until a feature
needs one. A section names a grant: `local`, `trial`, `free`, or a
`Grant` in snake case. A test checks that every `Grant` and every kind
has a section, and that no other section exists.

## The checks

```rust
// core/src/entitlements.rs
pub struct Entitlements { features, limits }

entitlements::of_grants(Kind::Full, &[Grant::SingleUserSubscription]) -> Entitlements
entitlements::enabled(&entitlements, "app:posts:scheduled") -> bool
entitlements::limit(&entitlements, "app:communities:max") -> u64
```

`of_grants` is a pure function over the file. Where the grants come
from is the caller's: the server reads them from its copy of the stores,
step 2.

A call site that needs several kinds still combines them with `&&`:

```rust
settings.scheduling
    && permissions::enabled(&access, community.id, "app:posts:create")
    && entitlements::enabled(&entitlements, "app:posts:scheduled")
```

A limit is checked when something is created, against a count:

```rust
let max = entitlements::limit(&entitlements, "app:communities:max");
if communities::count_administered(tx, user.id).await? >= max {
    return Err(CommunityError::NeedsEntitlement("app:communities:max"));
}
```

On a device, the count comes from synced rows, so the device checks it
offline. The server checks again at arrival.

### Typos

As with permissions, a typo fails a test and never answers no in
silence. `entitlements::enabled` and `entitlements::limit` panic in
debug builds and tests on a string the file does not hold. The typo
test of `permissions.md` reads every quoted `app:…`, `ops:…`,
`support:…` and `forum:…` string of three or four words. Each must be a
permission or an entitlement.

## What a person holds

Built in step 2. The database holds the grants of what a person
bought, never the entitlements themselves, as it holds roles and not
permissions. One row per grant, `accounts_users_product_grants
(user_id, product_grant, ends_at)`, such as `single_user_subscription`.
A grant is what can end, so the row is where `ends_at` belongs: when a
plan giving 50 communities ends, the person is back to their kind's 3.

- **Synced in `own` mode**, to its user's devices alone, as
  `accounts_users_roles` is. Only the server writes it. A page's event
  for it is refused, `set_from_the_stores`.
- **`ends_at`** is a plan's `current_period_end`, or none for a one-time
  purchase. A grant held twice ends with the later.
- **Recomputed in one place.** `accounts::user_product_grants::recompute_in(tx,
  user_id)` reads the user's subscriptions that give a plan and their
  purchases not refunded, and diffs the rows against them, with inserts,
  updates and soft deletes. It runs in the transaction of every write of
  a subscription or a purchase, and of every refund. The webhooks, the
  return page, the reconcile jobs and the phone stores all write through
  those four functions. Sign-up and a local user's merge need nothing: a
  new account has bought nothing.
- **What the rows give.** `entitlements::of_user(deployment, user, kind)`
  reads the rows and answers `of_grants`. The server holds every live
  row, since its rows follow the stores' status. A device trusts a row
  only until its `ends_at`, since its copy may be old: a renewal reaches
  it with its next sync. An app that wants a grace period for a renewal
  not yet synced sets `device_grace_hours` in `core/entitlements.toml`,
  none by default.
- **The other apps read it.** Support, the forum and ops are on the same
  server, after `accounts` in the order of `multi-app.md`, so they call
  `entitlements::of_user`. Each names its own strings in the file
  (`support:tickets:priority`) and never a product's name. To show the
  purchases themselves, such as to support staff, they read
  `plans::current` and `purchases::list`.

A local user has no account and no rows: the device answers their
entitlements from the file alone, `of_grants(Kind::Local, &[])`. A
remote backend sells nothing yet, so its users hold their kind's grant.

## Pages and refusals

Built in step 3.

- **`currentUser.value.entitlements`** is `{features, limits}`, from
  `GET /api/users/current` and `current_user_get`. A page checks
  `currentUser.value.entitlements.features.includes("app:posts:scheduled")`
  or reads `limits["app:communities:max"]`. In the app, the current user
  is asked again after each sync, so a grant the server changed shows at
  once.
- **A refusal names what it wants.** `entitlements::check_enabled` and
  `check_under_limit` answer `NeedsEntitlement { entitlement }`. A
  resource's error wraps it, and the API answers it as 403 with
  `"code": "needs_entitlement"` and `"entitlement"`, as the commands do.
  A page reads it with `entitlementNeededOf(problem)`, from
  `svelte/src/lib/error_message.js`. It then shows a link to the
  products in place of hiding the action.
- **A refused event** answers `Answer::rejected(event.id,
  entitlements::NEEDS_ENTITLEMENT, server_row)`, checked in `apply_in`
  on the server at arrival.

## Later

Not planned yet. Each waits for an app that needs it:

- **Credits**, a balance that goes down. A ledger with online writes,
  not an entitlement.
- **Entitlements of a community** or another resource, given by a
  user's purchase. Either derived, such as a community whose admin has a
  plan, or assigned, such as a boost a person puts on a community. They
  would be a field of the row the server writes, beside the settings the
  admins write, so an admin cannot turn on what nobody paid for. A
  webhook in `accounts` would have to change an `app_` row. That calls
  for a seam the app implements, since `accounts` never calls `app`.
- **Warning before an end.** The device knows `ends_at` and could say,
  before it, that changes made offline after it will not sync.

## Build order

Each step is small, and each mirrors the change in core_elixir.

1. **The file and the checks.** Built 2026-11-30. `core/entitlements.toml`
   with the three kinds' grants and the products' grants, all
   empty; `core/src/entitlements.rs` with `Entitlements`, `of_grants`,
   `enabled` and `limit`; `Grant` moves to `accounts::product_grants`, a
   seam a device builds too, with `Grant::ALL` and `Grant::key`; the typo test
   covers both files; `Core.Entitlements` in core_elixir. No schema
   change, and nothing calls it yet.
2. **What a person holds.** Built 2026-11-30.
   `accounts_users_product_grants`, synced in `own` mode, removed with
   the account and by the purge; `accounts::user_product_grants` with
   `recompute_in`, called by each write of a subscription or a purchase;
   `entitlements::of_user`; `Grant::from_key`.
3. **Pages and refusals.** Built 2026-11-30.
   `currentUser.value.entitlements`, asked again after each sync in the
   app; `NeedsEntitlement`, `check_enabled` and `check_under_limit`; the
   API's and the commands' `code` and `entitlement`;
   `entitlementNeededOf`. No page uses them yet: the first gated feature
   does.
