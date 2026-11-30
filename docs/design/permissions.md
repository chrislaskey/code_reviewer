# Permissions

**Status: agreed in discussion 2026-11-29, not built.** See "Open
questions" and "Build order".

Who may do what, and how the app decides what to show. This design
covers four kinds of setting. They answer different questions, and
different people change them at different times. It builds on
`sync-modes.md`, whose owners are the only permission the app has
today.

## Decisions

- **Four kinds, four checks.** User permissions, community settings,
  feature flags and server settings each have their own module and
  call. A call site that needs several combines them with `&&`, so the
  refusal says which one said no.
  A fifth, what a person bought, is `entitlements.md`.
- **Permissions are strings**: `<app>:<resource>:<action>`, with an
  optional `:<qualifier>`. Code uses the strings directly. Pages use
  them too, with no translation layer.
- **Roles are defined in code, assigned in the database.** One file,
  `core/permissions.toml`, maps each role to its strings. Rust and
  core_elixir both read it. A change to a role is a redeploy.
- **Flat.** Nothing is implied: not other actions, not other
  qualifiers, not other roles. Each role lists every string it holds.
  No wildcards.
- **A read permission is a filter, not a secret.** A device filters
  with the same Rust as the server. Data some members of a grant must
  not see goes in a table whose mode keeps it off their devices.
- **Rust says which rows a person may act on.** A list or a get
  answers its rows and, beside them, the ids the person may update or
  delete. A page never works out a permission itself.
- **A community always has an admin.**

## The four kinds

| Kind | Question it answers | Who sets it | Where it lives | Module |
| --- | --- | --- | --- | --- |
| User permissions | May this person do X here? | The app's author defines roles. Admins and the command line assign them. | `core/permissions.toml`. Assigned in `app_users_communities.role` and `accounts_users_roles`. | `permissions` |
| Community settings | Has this community chosen X? | The community's admins | A typed document on the community's row, synced | `app::community_settings` |
| Feature flags | Is this new code on for this person yet? | Developers, during a rollout | `feature_flags` in the server's settings | `feature_flags` |
| Server settings | Does this server offer X at all? | The server's operator | `SERVER_SETTINGS` | `servers::settings` |

A call site that needs all four reads like this:

```rust
settings.forum
    && feature_flags::enabled(&settings.feature_flags, "app_comments_threads", user, community)
    && community.settings.comments
    && permissions::enabled(&access, community.id, "app:comments:create")
```

## Permission strings

`app:posts:update` means "update my own posts". A qualifier widens the
scope:

| String | Means |
| --- | --- |
| `app:posts:update` | update my own posts |
| `app:posts:update:community` | update anyone's posts, in a community where I hold it |
| `app:posts:list:region` | list posts of my regions, looked up when checked |
| `ops:users:list:all` | list every user on the server |

The string never holds an id. A qualifier such as `region` names a
lookup, run when the permission is checked. It turns the person's
regions into ids, so one string serves everyone. Each app decides
where its lookups live. The template has none beyond `community`.

### Nothing is implied

- **Not other actions.** `app:posts:update` does not include
  `app:posts:list`.
- **Not other qualifiers.** `app:posts:update:community` does not
  include `app:posts:update`. Qualifiers do not always nest: `region`
  and `community` overlap, and neither contains the other.
- **Not other roles.** `admin` does not include `moderator`. Each role
  lists all of its strings.

A check is a union of what the role holds. A moderator holding
`app:posts:update` and `app:posts:update:community` may update a post
when either of these is true:

- The post is theirs, and they hold `app:posts:update`.
- The post is in their community, and they hold `app:posts:update:community`.

A role that holds only `app:posts:update:community` could update other
people's posts and not its own. That is odd, but it shows in the file,
and the fix is one line.

A check names the community, since a role is one community's:
`permissions::enabled(&access, community_id, permission)`. A row in
several communities, such as a post, uses `enabled_in_any` for a
qualified string. For a string of the person's own rows it uses
`enabled_on_own_row`: one of the row's communities must allow it, and a
row in none is the person's alone, which no role limits.

Not built yet: `permissions::scope(&access, "app:posts:update")` answers
the union as data. A query can take that:

```rust
enum Scope { Own, Communities(Vec<Uuid>), Regions(Vec<Uuid>), All }
// one entry per string the role holds; empty, the person holds none
```

### Typos

A typo in a string must fail a test, never answer false in silence.
`permissions::enabled` panics on a string the file does not hold, in
debug builds and tests. A test reads every literal `"app:…"`, `"ops:…"`,
`"support:…"` and `"forum:…"` string in `core/`, `axum/`, `tauri/`,
`svelte/src/` and `core_elixir/lib/`, and checks that the file holds
each one.

## Roles

There are two kinds of role, and both are mapped in one file:

- **Community roles** come with a membership:
  `app_users_communities.role`, which already exists and syncs. `member`
  is the default when someone joins. The person who creates a community
  is its `admin`.
- **User roles** belong to the person on the server, outside any
  community: ops staff, support agents and forum moderators. They live
  in `accounts_users_roles (user_id, role)`, which `accounts::user_roles`
  reads and writes. It syncs in `own` mode, to its user's devices alone,
  so a device's `Access` holds the user's roles too, and its pages show
  staff what the server lets them do. Only the command line writes it;
  a role taken is a soft delete, which reaches the devices at their next
  pull.
  Staff are the `ops_staff` role, which holds `ops:app:get`. A role is
  given from the command line: `app_web accounts users roles create
  <email> ops_staff`.

```toml
# Community roles: one per membership, app_users_communities.role
[community_roles]
member = ["app:comments:delete", "app:comments:update",
          "app:memberships:delete",
          "app:posts:delete", "app:posts:update"]
admin = ["app:comments:delete", "app:comments:delete:community",
         "app:comments:update",
         "app:communities:delete", "app:communities:update",
         "app:memberships:delete", "app:memberships:update",
         "app:memberships:update:community",
         "app:posts:delete", "app:posts:update",
         "app:posts_communities:delete:community"]

# User roles: on the server, accounts_users_roles
[user_roles]
ops_staff = ["app:posts:delete:all", "ops:app:get"]
```

A check of a user role's permission names no community:
`permissions::enabled_for_user(&access, "ops:app:get")`.

The file is TOML because people edit it by hand: it can hold comments
saying why a role holds a string, and it reads like `framework.toml`.
Rust reads it with the `toml` crate, and core_elixir with the
`toml_elixir` package, which reads TOML 1.0 and 1.1 as the crate does. An app adds its own
roles and strings to this file, so the file is a seam.

## Where the checks run

Each check runs in `apply_in`, on the server and on the device alike,
next to the owner check that is there now. Qualifiers line up with the
modes of `sync-modes.md`:

- **Own strings** guard rows the person owns. A device may write those
  offline, so the device checks the string before writing. The server
  checks it again when the event arrives.
- **Qualified strings** guard rows the person does not own. Those
  writes are already online, sent to the server at once. The server
  checks the string.

A device checks with its synced memberships and the file it was built
with. A device built with an older file may offer something the server
then refuses. That refusal is an ordinary rejected event. The server is
always the one that decides.

`Access` is what a check needs: the permissions of the user's role in
each community they are a live member of, and later their user roles
and any qualifier lookups. It is loaded once per request or command,
never once per row: `permissions::of_user`, from the user's live
memberships, or `permissions::of_memberships`, from rows that carry
the user's own membership.

### Reads

The device filters a synced table with the same Rust the server runs.
A list with `app:posts:list:region` filters by region on both. Anyone
who opens the device's database directly can still read every row the
grant synced. That is accepted. Two cases need more than a filter:

- **Data that must stay hidden from some members.** Examples are
  moderator notes, or a draft only its author may see. This goes in a
  table of its own. The table is `online`, or synced only to the people
  allowed to see it. Each table has a mode already, so this needs no
  rules per row.
- **Losing a role.** A membership that ends removes the community's rows
  from the device. A role that changes inside a community, such as
  moderator to member, removes nothing. Filtered data is hidden again
  at once. Only data covered by the first case would need removing, and
  its table's mode already handles that.

## Which rows a person may act on

A list or a get answers its rows and, beside them, the ids the person
may act on, for each action:

```json
{
  "rows": [{ "id": "…" }, { "id": "…" }],
  "permitted_ids": { "update": ["…"], "delete": ["…", "…"] }
}
```

- **Rust works the ids out** from rows it is given and `Access`. That
  takes no database read per row. For an online table, the device's
  core fetches the rows from the server, takes `rows` from its answer,
  and works the ids out itself, from its synced memberships.
- **Every case uses these lists**, the person's own rows included. A
  page has no "moderation mode" and no owner check: it shows Delete when
  the row's id is in `permitted_ids.delete`.
- **Connection stays separate.** A permitted row the person does not own
  needs the network, so the page also asks `writableNow(table, row)`,
  as it does today.
- **A page asks `permits(permitted_ids, action, id)`**, from
  `svelte/src/lib/permitted_ids.js`.
- **The cost is ids, not fields.** Only permitted ids are listed, and
  only for the actions the resource has.

Data and permissions stay separate until the last layer:

- **The low-level context** (`data/app_posts`) answers rows. It knows
  nothing about the user.
- **The app module** has two functions:
  - `posts::list` answers plain data, as today.
  - `posts::permitted_ids(&access, user, &posts)` is a pure function
    over the rows it is given. It reads nothing.

  A job, another core function or a future public API calls `list`
  alone.
- **The axum route and the Tauri command** call both and answer the
  page with `{rows, permitted_ids}`. This is the only place the two are
  combined. Core holds the shared types, `permissions::Listed` and
  `permissions::Shown`, so both answer the same shape.
- **A get** uses the same function with one row, `&[post]`, and answers
  `{row, permitted_ids}`.

## Server settings

Built 2026-11-29. `ServerSettings` is the seam
`core/src/app/server_settings.rs`, with every key at the top level.
`app::features` is gone, and `servers::settings` keeps the reading and
the version:

```json
{ "accounts_sign_up": false, "forum": true, "communities": "single" }
```

The rest of the server settings stays as `multi-server.md` describes
it.

## Community settings

A typed document of keys, `CommunitySettings` in
`core/src/app/community_settings.rs`, with each key's default, on the
community's row (`app_communities.settings`). It is read as the row is
read, and synced with it, so the pages have it as
`currentCommunity.value.settings`. Changing it is an update of the
community, `communities::update_settings` at `PUT
/api/communities/{id}/settings`, given whole, so it needs
`app:communities:update`. The server refuses a key the struct lacks; a
device reads a row leniently, so one built before a key was added still
reads it. An app adds its keys, so the struct is a seam. The template
has none yet.

A setting that affects who may do something stays a check of its own at
the call site. For example, "members may invite" becomes
`community.settings.members_invite && permissions::enabled(&access,
"app:memberships:create:community")`. A setting never changes the role
file. Choosing which role holds a string would mean custom roles, and
that is later work.

## Feature flags

Feature flags are part of the server's settings, under `feature_flags`.
They are short-lived, and each is deleted after its launch.

```json
{
  "feature_flags": {
    "app_comments_threads": {
      "user_ids": ["…"],
      "community_ids": ["…"],
      "percent": 0,
      "everyone": false
    }
  }
}
```

- **On when any rule matches**, and any rule can be left out:
  - The user is in `user_ids`.
  - The current community is in `community_ids`.
  - `hash(flag, user_id) % 100 < percent`: the same users on every
    device, a different set for each flag, and raising the percent keeps
    who had it. A percent over 100 stops the server at start.
  - `everyone` is true.
- **The usual order**: a pilot account or two, then a few communities,
  sometimes a percentage, then `everyone`. The last step is deleting the
  flag.
- **Devices get the whole definition.** Flags travel with the server's
  settings, and the device evaluates them in Rust, the same function the
  server uses. The ids in a flag are visible on devices. That is
  accepted, because flags are short-lived, and it keeps flags free of
  any evaluation per user on the server.
- **Changing a flag means restarting the server** with new
  `SERVER_SETTINGS`. That is fine for now.
- `feature_flags::enabled(&settings.feature_flags, key, user.id,
  community_id)` in Rust, in `core/src/feature_flags.rs`. An unknown key
  is off, so a device ignores a flag it was not built with.
- **The pages** read `currentFeatureFlags.value`, from
  `featureFlagsCurrentList()`: `GET /api/feature-flags/current` on the
  web, with the browser's current community, and
  `feature_flags_current_list` in the app, from the device's copy of the
  settings.

## Pages

There is one store per kind of setting. Each reloads when its own
source changes:

| Store | Holds | Reloads when |
| --- | --- | --- |
| `currentServer.value.settings` | server settings, exists today | the settings version changes |
| `currentCommunity.value.settings` | community settings | the community's row syncs, or the person switches communities |
| `currentCommunity.value.permissions` | the strings the person's role in it holds | their membership syncs, or the person switches communities |
| `currentUser.value.permissions` | the strings of their user roles | sign-in |
| `currentFeatureFlags.value` | the keys on for the user in the current community | the settings version changes, or the person switches communities |

A page checks with `currentCommunity.value.permissions.includes("app:posts:create")`,
or `currentFeatureFlags.value.includes("app_comments_threads")`. Which
rows the person may act on comes from `permitted_ids`, never from these
stores.

## The last admin

Leaving and account deletion follow the same rule:

- **Other members remain.** The page lists each community where the
  person is the only admin. They promote someone in each before they
  can leave, or before their account is deleted.
- **They are the only member.** The community is deleted with the
  account, and the page says so first.
- **A deletion nobody is asked about**, from the server's command line,
  has nobody to ask. The oldest other member is promoted. This is the
  one place the app decides without the person. A trial user's
  community is theirs alone, so their expiry never needs it.

Built 2026-11-29: `accounts::deletions::preview`, `GET
/api/accounts/deletions/preview` and `accounts_deletions_preview`,
answers both lists, and the delete page shows them first.
`deletions::create` is `DeletionError::LastAdmin`, a 409, while the
first list has any, before the code is checked, so it is not used up.

## Open questions

- **Custom roles per community** are deferred. When needed, they
  would sit beside the built-in roles of the file.

## Build order

Each step is small, and each mirrors the change in core_elixir.

1. **Server settings.** Built 2026-11-29. Flatten `features` into
   `ServerSettings`, which moves to the seam `app::server_settings`, and
   remove `app::features`. No schema change.
2. **Permissions and community roles.** Built 2026-11-29. Add
   `core/permissions.toml`, the `permissions` module and `Access`, and
   `Core.Permissions` in core_elixir. The first live member of a
   community, its creator, is its `admin`; a rejoin is a join. Check
   `app:communities:update` and `app:communities:delete` in the
   communities' `apply_in`. Add `memberships::update`, a role change,
   with `app:memberships:update` and `app:memberships:update:community`,
   at `PUT /api/memberships/{id}` and `memberships_update`; it has no
   page yet. The last admin can neither leave while others remain nor
   step down. Add the typo test.
3. **Which rows a person may act on.** Built 2026-11-29. `Access`
   covers every community of the user's. Lists and gets of posts,
   comments, communities and members answer `{rows, permitted_ids}`;
   the pages use `permits` in place of their owner checks. Posts check
   `app:posts:update` and `app:posts:delete`, comments
   `app:comments:update` and `app:comments:delete`, and an admin
   deletes anyone's comment on a post in their community,
   `app:comments:delete:community`. The community page lists its
   members, `memberships::list_of_community`, where an admin makes
   someone an admin or a member.
   Not built: `currentCommunity.value.permissions`, until a page needs
   it; and taking another's post down, step 5.
4. **User roles.** Built 2026-11-29. Add `accounts_users_roles`, which
   replaces `ops_staff` in the baseline migration, and
   `accounts::user_roles`. `Access` holds the user roles' permissions,
   `enabled_for_user`. `currentUser.value.permissions` replaces
   `is_staff`, and ops lets in `ops:app:get`. The command line is
   `accounts users roles create|delete <email> <role>`.
5. **Taking another's post down.** Built 2026-11-29. A community admin
   takes it out of their community alone,
   `app:posts_communities:delete:community`, `posts_communities::remove`
   at `DELETE /api/posts/{post_id}/communities/{community_id}`, a
   "Remove from" button on the post's page. Staff delete it everywhere,
   `app:posts:delete:all`, even one they do not see. Both are online on a
   device. A post's get answers `remove_from_community` with the ids of
   the communities. Not built: keeping the owner from putting the post
   back in that community.
6. **Feature flags.** Built 2026-11-29. Add `feature_flags` in server
   settings, read strictly, the evaluating function `feature_flags`, and
   `currentFeatureFlags`, which reloads with the settings and the
   current community. No flag uses it yet.
7. **Community settings.** Built 2026-11-29. Add
   `app_communities.settings`, in the baseline migration,
   `CommunitySettings` with no keys yet, `communities::update_settings`,
   and `currentCommunity.value.settings`. No page edits them yet: a page
   comes with the first key.
8. **The last admin on account deletion.** Built 2026-11-29. The
   person's delete waits for another admin, and its page says which
   communities need one and which go with the account. The command
   line's delete promotes the oldest member, as nobody is asked.
