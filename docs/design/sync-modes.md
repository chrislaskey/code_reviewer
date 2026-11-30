# Sync modes

What a device holds, what a person can change on it without a network,
and how a change that needs the network is made. It builds on
`offline-sync.md`, which holds how rows sync once they are on a device.

Today what a user may see and what their device holds are the same
thing: `visible_to!` decides both. That works for small communities. It
does not work for a large public community, or for data no device needs
to keep, such as comments. This design keeps one write path, the
event, and adds two declarations per resource: its mode, and who owns
its rows.

## Decisions

- **Every app write is an event.** A post, a file rename and a comment
  are all an `Event` sent through one core function. The server decides
  how to apply it. There is no second write path on any client.
- **The server records every event**, for synced and online tables
  both, as `events::record` does today. A retry of an event gets its
  first answer back.
- **Each resource has a mode**: `offline`, `own` or `online`, see
  below.
- **Each resource declares who owns its rows**: a user, its
  communities, or nobody.
- **A person changes offline only the rows they own.** Every other
  write needs the network. It is sent at once and never queued.
- **An online write writes nothing locally first.** The device sends
  the event, and writes only the server's answer.
- **Grants are general; membership is the only one built.** Backfill
  and prune are keyed by the grant, so another kind of grant, such as a
  friendship, is an extension.
- **Everything a mode syncs, syncs in full.** Large public communities,
  with their window and friendships, are later work, see
  `docs/suggestions/sync-modes.md`.
- **Permissions are later work.** Ownership is the only permission
  this design uses. Roles, and admins changing others' rows, come with
  the permissions pass.

## Modes

| Mode | On the device | Example |
| --- | --- | --- |
| `offline` | every row the user may see | posts, files, reactions, memberships |
| `own` | the user's own rows only | preferences, user roles |
| `online` | nothing | comments |

A resource in `offline` or `own` mode is a synced table, listed in
`core/src/app/synced_tables.rs`. A resource in `online` mode is an app
table that is not listed there. So the rule "only `app_` tables sync"
in `multi-app.md` becomes "only the tables in `synced_tables.rs` sync".

An online table keeps `version`, so an edit made from a stale copy
comes back as a conflict, as a post's would. It has none of the other
sync columns.

## Who owns a row

| Owner | Rows the user owns | Example |
| --- | --- | --- |
| a user | rows whose owner column is the user | posts, memberships, `app_users` (`id`), preferences |
| a parent | rows whose parent the user owns | a post's rows in communities, by `post_id` |
| its communities | rows in a community the user is a live member of | files, a file's rows in communities |
| nobody | none | communities |

Each table declares it as `EventTable::owner`, `Owner::User { column }`,
`Owner::Parent { column }`, `Owner::Communities` or `Owner::Nobody`.
Two tables are in `own` mode: a device holds its person's rows alone.
Preferences are owned by their user, so a device changes them offline.
User roles are owned by nobody: only the server's command line writes
them, and a change a device pushes is refused. A role
taken is a soft delete, so it leaves the devices at their next pull.

A resource owned by its communities is owned by every live member of
them, so on a device the user owns every row they hold. A file stays
what `files-communities.md` says: any live member renames it, puts it
in another community they are in, or takes it out of one. It can do all
of that offline.

A community is owned by nobody. Renaming or deleting one needs the
network. Joining and leaving are changes to the user's own membership,
and work offline.

## The rule

Every action follows from the mode and whether the user owns the row:

| | `offline` | `own` | `online` |
| --- | --- | --- | --- |
| Create | offline | offline | online |
| Change or delete an owned row | offline | offline | online |
| Change or delete another row | online | online | online |
| Read owned rows | offline | offline | online |
| Read other rows | offline | online | online |

Whether the user may make a change at all is decided by the server and
the table's rules, as today. The rule above only decides when.

## Writes

Every app write in core builds an `Event`, as `posts::update` does. A
write the rule says is offline goes through its table's `apply_in`,
which applies it and queues it on a device, as it always has. A write
the rule says is online asks `sync::online_writes::applies_here` first:

- **On the server, and on a local user's device**, it is applied here,
  through the same `apply_in`. A local user has no server, so the
  device decides for them, and their rows move as creates if they sign
  up, see `accounts-local-and-trial-users.md`.
- **On any other device**, it is sent now, `online_writes::send`, and
  never queued.

The answer's row is written on the device when its table syncs, and
returned to the page either way. Renaming and deleting a community are
the online writes of the synced tables, as nobody owns a community.

The tables split along the same line. Every app table implements
`EventTable` (`core/src/sync/event_table.rs`): its name, mode and owner,
and applying an event, with its validation and who may change what. A
synced table adds `SyncedTable`: the pull, backfill, prune and foreign
keys. A push answers an event through the `EventTable` of its table,
whichever list holds it, `core/src/app/synced_tables.rs` or
`core/src/app/online_tables.rs`.

### An online write, step by step

1. **Build the event** from the local row, with its `version`.
2. **Sync first** what waits. A Tauri command for an online write runs
   a sync when the device has pending events, `sync::run_when_pending`,
   so the server holds what the write is about, such as a community
   made offline.
3. **Refuse a row still pending.** If the row has an event the sync did
   not push, the write fails with "waits for this device's changes to
   sync first", and nothing is sent.
4. **Send the event** to the device's `Deployment::web_server`, as a
   push of one. Working offline, or with no server, fails at once, and
   nothing has changed.
5. **The server applies it** through the same `apply_in` a queued event
   goes through, and records it.
6. **Apply the answer.** `applied` brings the server's row, which a
   synced table writes in a short local transaction, as a pull's row is
   written. A rejection or a conflict goes back to the page, while the
   person is still on the form, with the server's row written all the
   same. A conflict is never kept for later.

No transaction is held across the network call. An answer that is lost
is safe to ask for again, since the server answers a repeated event
with its first answer, `events::record`. Other devices get the row, and
what the server changed with it, from their next pull.

The device's `Deployment` carries its web server, `WebServer`, once an
account is active, so a core function takes no transport of its own. A
test's device reaches a server in the same process the same way. A
remote backend answers an online write through its push, as it answers
a queued one, see `backend-protocol.md`.

## Reads

A synced resource is read from the device's database, as today. An
online resource is read from the server, on every deployment. A
device's read of one needs the network: `sync::online_reads::get` asks
the web server at the API path the browser reads, such as
`/api/posts/:id/comments`, with the device's token. The device's
`WebServer` sends both, an online write's push and an online read's
GET.

A local user has no server, so no online resource. Their pages show
that it needs an account, `AccountsNeeded`. A delete of an online row
removes it, and the purge removes the events of missing rows for the
online tables as for the synced ones.

## Audience and grants

What a user may read is decided by grants, which are rows that sync. A
membership is the only one built: it grants the posts and files of its
community.

Each kind of grant brings its own backfill and prune, as a membership
does today. Gaining a grant backfills what it grants. Losing one
prunes it. `app_sync_backfills` and `POST /api/sync/backfill` are
keyed by the grant, `sync::grants::Grant`, rather than by a community:
on the wire `{"kind": "membership", "community_id"}`.

A new kind of grant is then a table and its backfill and prune, with
no change to the sync. A friendship is the one in view: mutual, with a
request and an accept, granting the friend's friends-only posts. A
friends-only post would be in no community, so a community's feed
stays the posts in it. Friendships come with large public communities,
see `docs/suggestions/sync-modes.md`.

## Pages

- **`currentConnection.value.online`** (`svelte/src/lib/current_connection.svelte.js`)
  is a shared `$state` module, like `currentUser`. In the app it is
  online unless the person works offline or the last sync could not
  reach the server: each sync's `synced` event carries `online`. On the
  web it is always online.
- **The modes and owners** are read from Rust once, `syncModesList()`,
  the Tauri command `sync_modes_list`, so the pages hold no copy of
  them. The web asks for none: it holds nothing, and is always online.
- **`writableNow(table, row)`** (`svelte/src/lib/sync_modes.svelte.js`)
  answers whether the person can change the row now, or with no row,
  create one. It applies "The rule".
- **`readableNow(table, row)`** answers whether they can read it now.
- **`loaded(load, { table })`** does not load while the table cannot
  be read, says so in `needsConnection`, and loads once the connection
  is back.

A page shows an action it cannot run now as disabled, with words
saying it needs a connection, before the person starts. A form for an
online action is disabled when it opens offline. If the connection
drops while it is being filled in, the form keeps what was typed and
shows the error, to try again. A section that cannot load offline, such
as a post's comments, shows that it needs a connection, not an error.

Ownership is read on the page from the owner's column, `row.user_id`
for a post, against `currentUser.value.id`. Every row the device holds
of a resource owned by its communities is owned.

## Build order

Each step is its own iteration, tested on SQLite and PostgreSQL.

1. **Modes and owners declared.** Split `SyncedTable` into its event
   half and its sync half. Each table declares its mode and owner.
   Nothing syncs differently yet.
2. **One write function.** Every app write in core goes through it.
   Online writes are sent at once and answered as above. Renaming and
   deleting a community become online.
3. **The pages' helpers.** `currentConnection`, the modes at startup,
   `writableNow` and `readableNow`, and "Needs a connection" in
   `loaded()`. Every page's actions use them.
4. **An online resource.** Comments, an online table that is not
   synced, with its routes and pages. Built as part of the posts
   example, so an app that deletes posts deletes comments too.
5. **Grants.** Backfill and prune keyed by the grant, with membership
   the only kind. A new kind is a variant of `Grant`, with its scan in
   `sync::backfill`, and what writes it to `app_sync_backfills`.
