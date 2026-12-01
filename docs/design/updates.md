# Updates

An update tells a signed-in client, at once, that something it shows
has changed. The client then reads it again, as it already does. The
first use is the personal feed: someone reacts to a person's post, and
the badge in their nav changes within a second.

There are three ways a person hears of something:

- **Live**, while the app or a page is open: an update on a stream.
- **Push**, while the app is closed: APNs or FCM, later.
- **Email**, when it stays unseen: a digest, later.

This design builds the first. It leaves room for the other two, which go
through `core/src/notifications.rs` with the emails already sent today.

## Decisions

- **Server-sent events (SSE), not a WebSocket.** What is needed goes one
  way, from the server. Everything a client sends is already an HTTP
  write: a push, an online write, a route. Even a chat message is one.
  SSE is plain HTTP: it goes through Fly's proxy, browsers share an
  HTTP/2 connection for it, and it is signed in as any route is, the
  cookie on the web and the bearer token in the app. Axum has it,
  `axum::response::sse`. A WebSocket pays for itself only with many
  messages from the client: collaborative editing, cursors, presence.
  An app that needs one later carries the same messages on it.
- **Hints, not data.** An update says what to look at again, never what
  changed. The client reads it the way it already does. So every read
  is still checked in core, an update shows nothing a person could not
  see, and a lost update costs nothing: after a reconnect the client
  reads everything again once. No replay, no `Last-Event-ID`.
- **The same signal on every platform.** In the app an update starts a
  sync, and the sync's `synced` event reloads the pages. On the web an
  update fires `onSynced` itself. Every page loaded with
  `{ reloadOnSync: true }` is then live on both.
- **Only what concerns one person, for now.** A community's changes
  send no update: one reaction in a large community would make every
  member read again. A community's feed is read when it is opened.
- **The server's change log says what changed.** Every write to a row
  on the server records an entry in `app_sync_changes`, see "Where the
  server notices a change".

## Names

- **An update** is a message on the stream: "read this again". It is
  one of the kinds below.
- **A notification** is the decision that a person should hear of
  something. It goes out on a channel: `live`, as an update; `push`; or
  `email`.

The two are not one to one. A `sync` update, a feed marker moved on
another device, is no notification. A notification by push or email is
no update. "Events" is not used, since it names the sync's events.

## The updates

Each is one line of JSON on the stream, with a `kind`:

| Kind | Meaning | Sent to | The client |
| --- | --- | --- | --- |
| `sync` | A row the person's devices hold changed. | The owner of a row of an `own` table: preferences, roles, grants, feed markers. | The app syncs. The web fires `onSynced`. |
| `notification` | Something happened that is for the person. | Whom a personal feed kind names: the maker of the post or file. | The same, so the feed's count is read again. |

A `notification` names its feed, `{"kind": "notification", "feed":
"personal"}`, so a later page may show more than a count. A repeat costs
a read and nothing more: the badge counts unseen items by time.

## Where the server notices a change

`app_sync_changes` holds one entry per change to a server row: its
`global_sync_version`, its table and its row id. The version is given
out under a lock held until the commit, so the log has no gaps and is in
commit order. It holds no row data.

**Online tables record their changes too.** A comment's create, update
and delete each record an entry, though the row keeps no version. The
pull never reads the log: it reads each synced table by the table's own
versions. The purge removes old entries by age, whatever their table.
So a comment's entry changes nothing for the sync. A device's cursor
skips its version, as it skips every version of rows it does not hold.

**A reader on the server reads the log**, a `ServerTask`: the entries
after the last it read, about every half second. For each:

- A row of an `own` table: a `sync` update to the user its column
  names, `SyncedTable::own_user_column`. That is the owner's column by
  default. Roles and grants, which their user does not own, name
  `user_id` themselves. A test fails for an `own` table that names none.
- A row a notification kind names someone for,
  `notifications::NotificationKind`, see `notifications.md`: the maker
  of the post or file, never the person who acted and never for a
  deleted row. A `notification` update to them, naming the kind's feed.
- Anything else: nothing.

It reads in a read-only transaction, so on SQLite it never waits for
the write lock. A change whose updates fail to read is logged and passed
over.

The reader starts from the newest entry when the server starts. It
reads only what committed, so a write rolled back sends nothing. Each
server reads the database and serves its own streams, so two servers on
one PostgreSQL need nothing more.

The log says which row changed, not how. The reader reads the row. An
edited comment tells the post's maker again, which costs one read.

## The stream

`GET /api/users/current/updates`, `CurrentUser`: the web's cookie or
the app's bearer token. An open stream:

- sends a comment every 20 seconds, so no proxy closes it;
- is one of at most `updates::STREAMS_PER_USER`, 8, the oldest closed
  past that;
- ends when its token does, see below.

Each update is one event, `data: {"kind":"sync"}`, with no event name
and no id.

The streams open are `app_core::updates::Updates`, which the web
server keeps in its `AppState`: a channel per open stream, by user. It
is the template's, not the app's `ServerState`. It also tells how many
streams a user has open, which is how a later push decides between
`live` and `push`.

**What ends a stream.** A token can end anywhere: a sign-out, an
account's delete, a suspension, from the command line, or by expiring.
So the stream checks its token again every minute, and ends when it no
longer stands for its user. The routes that end a token here, the
sign-out, the delete and the two suspensions, also close the user's
streams at once. They close all of them, not only the token's: a client
whose token still holds opens its stream again, and reads everything
once.

**A full stream drops an update.** Each stream holds a few waiting.
Past that an update is dropped, since one already waiting asks for the
same read.

## The clients

**The web**, `svelte/src/lib/core/updates.js`, behind `onSynced` in
`http-api.js`: an `EventSource` on the route. Each update fires the
`onSynced` callbacks, `{online: true}`, a burst within 300 ms as one
call. The stream is open only while someone is signed in, as
`currentUserGet` last found, which every page asks; while a callback
listens; and while the tab is shown, so an idle tab keeps no machine
awake. Opening again after a hidden tab or a lost connection fires the
callbacks once, for what was missed. The browser opens a lost connection
again by itself. A stream the server refused, a 401 or a deploy's 502,
is opened again after 5 seconds, then 30, then every 5 minutes.

**The app**, `tauri/src/updates.rs`: one task for as long as the app
runs holds the active account's stream, `Http::updates_open` in
`core/src/services/web_server.rs`, with the bearer token. Each update
calls `sync::spawn`, which already lets one sync wait at most. Opening
again after the stream ended syncs once, for what was missed.

- **Only while it may.** The stream is open while an account is active,
  signed in, online and not a local user's. Every 10 seconds the task
  checks that still holds, and closes the stream when another account
  became active or the device went offline.
- **A refused stream.** A 401 or a 410 starts a sync, which signs out or
  removes the account as it does for its own. Any failure to open is
  tried again after 1, 5, 30, then 120 seconds.
- **A silent stream is lost.** The request has no limit on its length,
  only on a silence of 70 seconds, past three keep-alives.
- **An update it does not know is passed over**, so an app older than
  its server keeps working.
- **The parser is our own**, `helpers::server_sent_events`: the server
  sends only `data:` lines and comments, and the reconnect must be the
  sync's, not a library's.

The timer's sync stays, a net under a dropped stream: every 2 minutes
while the stream is open and 30 seconds while it is not, both server
settings, see `notifications.md`.

On iOS the stream ends when the app goes to the background. Coming back
syncs, as it does today, and opens the stream again.

## A remote backend

Clients only talk to Axum, so the stream stays in Axum. A backend in
another language holds the log, so it answers the reader's question in
the protocol, `updates/list_after`, see `backend-protocol.md`. The
sample answers 501: the reader logs it once and stops, and the streams
stay open and silent.

## Later

- **Push**, when the user has no stream open: logged in
  `app_notifications` with the post or file as `subject_id`, which
  de-duplicates repeats, and checked against limits. Needs the app's
  APNs and FCM keys, see `multi-server.md`.
- **An email digest** of personal feed items still unseen after some
  hours, compared to `app_feeds_viewed`, by a recurring job.
- **A community's updates**, opted into by a table, rate-limited.
- **Waking the reader at once** after a commit on the same server, in
  place of the half-second poll.

## Build steps

Each step is its own iteration, tested on SQLite and PostgreSQL.

1. **Online tables in the change log.** A comment's writes record an
   entry. Tests: the pull ignores it, the purge removes it. **Done,
   2026-12-01.**
2. **The hub and the stream**: the route, its keep-alive, the limit of
   streams per user, the end on sign-out and delete. **Done,
   2026-12-01**: `core/src/updates.rs` and `axum/src/updates.rs`.
3. **The reader**: `sync` updates for `own` tables, and `notification`
   updates through `PersonalFeedKind`. Tests: a reaction on Bob's post
   tells Bob and not Alice; a person's own reaction tells nobody.
   **Done, 2026-12-01**: `updates::ChangesReader`, started by
   `axum/src/server_tasks.rs` unless a remote backend owns the database.
   `SyncedTable::own_user_column` names an `own` table's user, the
   owner's column by default. Whom else a row is for is a
   `NotificationKind`'s, since `notifications.md`.
4. **The web**: the `EventSource` behind `onSynced`. **Done,
   2026-12-01**: `svelte/src/lib/core/updates.js`.
5. **The app**: the parser and the task that syncs on an update.
   **Done, 2026-12-01**: `helpers::server_sent_events`,
   `Http::updates_open` and `tauri/src/updates.rs`.
6. **The Elixir backend**: 501, named in `backend-protocol.md`; the
   changelog entry. **Done, 2026-12-01**: `updates/list_after`, which
   the reader asks a remote backend.
