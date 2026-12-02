# Feeds

A feed shows what is changing, newest first. The template has two,
and a third waits for friendships:

- **A community's feed**: what its members do there.
- **The personal feed**: what people do with what the user made. Named for whose it is, so what it holds may change without a rename.
- **The friends feed**, later: what the user's friends do.

A person picks one at a time. No feed blends the others in. Each one
also tracks what its person has already seen, on every device at once.

Where each is reached: the community's feed from its community's page
(`/communities/:id`), and below the header of the home page, as a
default most apps change or remove; the personal feed from an icon in
the app's header, between the sync status and the person.

## Decisions

- **Separate feeds, never blended.** The apps built on the template aim
  for value to the person, not endless engagement. A blended feed is
  also the expensive kind: it copies each item into every follower's
  feed, or ranks many sources together. Each feed here is a few queries
  over rows the database already has.
- **A feed holds posts, files, reactions and comments.** An app adds
  its own resource to a feed as one more query, see "An app's own
  resource".
- **One query per type, merged in Rust.** Each type answers its newest
  rows before a cursor, up to a page. Rust merges them by time and keeps
  one page. So each type fetches a bit more than it needs, and no query
  spans every type.
- **Not the person's own index.** Everything a person made is on its
  resource's index page, and everything public on the community's
  pages. So the personal feed is other people's actions on what the
  person made. It is close to notifications.
- **What the person has seen is a marker per feed**, `app_feeds_viewed`,
  synced to the person's own devices: seen on one, seen on all.
- **Two devices never conflict over a marker.** The later value is kept.
  A marker only moves forward, so nothing the person chose is lost.
- **No new rows per item.** A feed is read from the resources' own
  tables. Nothing is written when someone posts, except the post.

## A feed item

`app::feeds::FeedItem`, one per row shown, serialized with a `kind`:

| Kind | From | Shown as |
| --- | --- | --- |
| `post` | `app_posts`, by its community row | a post written in the community |
| `file` | `app_files`, by its community row | a file put in the community |
| `reaction` | `app_posts_reactions`, `app_files_reactions` | reactions given to one post or file |
| `comment` | `app_comments` | a comment on a post |

Each item has its `kind`, its `at` time, its `id`, the person who
acted, its community, what it is `about` (`{kind, id, label}`: the post
or file, enough to draw a line and link to it), and the `fields` its
kind adds: a file's `content_type`, a reaction's `emoji` or
`reaction_file_id`, a comment's `body`.

**The framework names no example.** `app::feeds` holds the item, the
filter, the page and the merge, and the trait a kind implements,
`CommunityFeedKind`: its name, whether it is `online`, and its newest
rows in a community before a cursor. Each kind above is implemented in
its example's module (`posts_communities::CommunityFeed` and the others)
and listed in the seam `core/src/app/feeds_kinds.rs`. So an app that
deletes an example deletes its kind with it. The framework's own tests
use the test notes, as the sync's do, see `examples-delete.md`.

**Reactions are grouped.** Several reactions on one post in a row
become one item: "Ana and 3 others reacted to …". The grouping is a
pure function in Rust, `feeds::grouped`, run on the merged page: a
kind says it groups, `CommunityFeedKind::grouped`, and a run of its
items about the same thing becomes the newest one, with the others in
its `grouped`. A device ungroups the items it asks the server for
before it merges them. A run cut by a page's end is grouped on each
page. The pages only draw.

Deleted rows are never items. Neither is a row whose post or file has
left the community, since every read already skips it.

## The sort key

A feed is ordered by `inserted_at`, then `id`, newest first. The cursor
of the next page is the last item's `(at, id)`.

`inserted_at` is the time the person made the row, the device's clock
when they were offline, see `offline-sync.md`. So a post written
offline on Monday and pushed on Friday lands on Monday, in its place in
the feed. That is right for the order. For what is new, see "What is
unseen".

## The marker

`app_feeds_viewed`, an `app_` table in `own` mode, owned by its user,
`Owner::User { column: "user_id" }`, as `accounts_preferences` is:

| Column | Meaning |
| --- | --- |
| `id` | UUIDv7 |
| `user_id` | the person, `ON DELETE CASCADE` |
| `feed` | `community`, `personal`, later `friends` |
| `community_id` | the community of a `community` feed, else empty; a plain id with no foreign key |
| `viewed_until` | the `at` of the newest item the person was shown |

With the sync columns of every synced table.

Indexes, partial, since an empty column is never equal to another in a
unique index on either database:

- Unique `(user_id, feed, community_id) WHERE community_id IS NOT NULL`.
- Unique `(user_id, feed) WHERE community_id IS NULL`.
- `global_sync_version`, for the pull.

**Why a column per feed's resource, not `resource_type` and
`resource_id`**: the column says what it holds, and each feed checks
its own. Only one feed has a resource behind it. A future feed with one
adds its own column, as reactions add a table per resource rather than
one polymorphic table, see `reactions.md`.

**`community_id` has no foreign key**, as a reaction's `file_id` has
none. A device prunes a private community it left, and keeps its
marker. A new device may pull a marker before its community, which is
not a parent of the marker. So the marker outlives its community: a
small row, never shown once the community is gone.

Leaving a community keeps its marker. Rejoining picks up where it was.
An account's delete deletes its markers, as it does its preferences.

### Writing it

- **`viewed_until` is an item's time, never the device's clock now.** A
  clock that is wrong cannot hide items, and the marker compares
  directly with the feed.
- **Written only when it moves forward**, when the feed shows an item
  newer than the marker. Showing the same items again writes nothing.
- **An update carries `viewed_until`.** The server applies the later
  value of the row's and the event's, and answers `applied`, never
  `conflict`. A device does the same.
- **Two devices creating the same marker offline** are merged as a
  membership is, see `offline-sync.md`: the server reads the create as
  "viewed until at least this", applies it to the row it holds for the
  feed, and answers that row. A device's row under another id goes.

## What is unseen

An item is unseen when its `at` is after the feed's marker. A feed
with no marker shows nothing as unseen, so a person's first look is
not a wall of new items. The first view writes the marker.

The count is capped: it reads the feed's newest page of
`feeds::UNSEEN_LIMIT`, 10, and counts the items on it after the marker,
a group as one, as the feed shows them. A badge shows "9+" at 10. One
count per feed, no total of all feeds.

**The page writes the marker as it shows the feed**: the `at` of the
newest item on its first page, through `feeds_viewed::update`, which
writes nothing when that is not later than the marker.

**A late row is not flagged.** A post written offline on Monday and
pushed on Friday is older than a marker written on Wednesday. It shows
in its place but not as new. Flagging it needs the time each row reached
the server, a column of its own on every synced table. That is left for
later, see `docs/suggestions/feeds.md`.

## The two feeds

### A community's feed

Every member's posts, files, reactions and comments in the community,
the user's own included. Rows come from the community rows of posts and
files, and from the `community_id` of reactions and comments.

### The personal feed

Other people's reactions and comments on the user's posts and on the
files they created, in every community the user is a live member of,
while the post or file is in it. The user's own reactions and
comments are not in it. An app adds more, such as a reply to a comment.

It is the one page that crosses communities, by design: it is about
the user. So each item names its community, `community_name`, and its
link opens the post or file in that community, switching to it.

## Where it runs

A feed reads where its data is, as a search does, see `search.md`:

- **On the web**, every query runs on the server.
- **In the app**, posts, files and reactions are read from the device,
  since they sync. Comments are `online`, so they are read from the
  server, the feed's own route with `kinds=comment`, when the device is
  online.
- **Offline**, the feed shows everything else and says comments need a
  connection, through `readableNow`. It does not fail.

A remote backend answers the same routes. Until it does, it answers
501, as for any route it has not built, see `backend-seam.md`.

## Routes, commands and pages

**A feed is a view of its resource**, so it sits under it, as a
singular resource with no id: a community's feed under the community,
the personal feed under the current user.

| Core | Route | Command |
| --- | --- | --- |
| `communities_feed::get(deployment, user, community_id, &FeedFilter)` | `GET /api/communities/:id/feed` | `communities_feed_get` |
| `personal_feed::get(deployment, user, &FeedFilter)` | `GET /api/users/current/feed` | `personal_feed_get` |
| `communities_feed::unseen_count(deployment, user, community_id)` | `GET /api/communities/:id/feed/unseen` | `communities_feed_unseen_count` |
| `personal_feed::unseen_count(deployment, user)` | `GET /api/users/current/feed/unseen` | `personal_feed_unseen_count` |
| `feeds_viewed::update(deployment, user, feed, community_id, viewed_until)` | `PUT /api/communities/:id/feed/viewed`, `PUT /api/users/current/feed/viewed`; on a device an event, pushed | `feeds_viewed_update` |

The shared parts are `core/src/app/feeds.rs`: `FeedItem`, the merge,
the cursor and the grouping of reactions.
`communities_feed.rs` and `personal_feed.rs` hold each feed's queries.
The route handlers and commands sit at the same paths in `axum/` and
`tauri/`.

`FeedFilter` holds the cursor, `before: Option<(at, id)>`, the `kinds`
to read, and `limit`. An answer is `{rows, viewed_until, next}`: the
page, the marker it was read against, and the cursor of the next page.

Pages, one per URL:

- `/communities/:id/feed`,
  `svelte/src/communities/feed/CommunitiesFeedShowPage.svelte`.
- `/users/current/feed`,
  `svelte/src/users/current/feed/UsersCurrentFeedShowPage.svelte`.

Both share `svelte/src/lib/feeds/FeedsList.svelte`, shared across
folders, and a switch between the feeds, `FeedsSwitch.svelte` beside
it, labeled Community and Personal. They load with `loaded()`, `{ reloadOnSync: true }`, and load more
with a button.

**Later feeds follow the same rule.** The friends feed is a view of the
user's friends, `/users/current/friends/feed`. A blended feed, if an
app ever wants one, is a view of nothing in particular. It would be the
one feed at the top level, `/feed`, built from the same item queries,
so the routes above never move.

## An app's own resource

An app adds its resource to a feed with a `CommunityFeedKind` of its
own, listed in `core/src/app/feeds_kinds.rs`, a seam as
`synced_tables.rs` is. Its reactions join the grouping as posts' do.

## Build steps

Each step is its own iteration, tested on SQLite and PostgreSQL.

1. **The marker.** `app_feeds_viewed`, its data module, its events with
   the later value kept and a create merged into the row the server
   holds, listed in `synced_tables.rs`. Tests: two devices, both
   orders; two creates; a marker moving back is ignored. **Done,
   2026-12-01**: `core/src/app/feeds_viewed.rs`, with `get` and
   `update`; no route or command yet, they come with the pages.
2. **The community feed.** `FeedItem`, the four queries, the merge and
   the cursor, on the device and on the server. Comments from the
   server in the app. Tests: paging across types with equal times;
   deleted rows and rows that left the community are skipped. **Done,
   2026-12-01**: `communities_feed::get` and `GET
   /api/communities/:id/feed`, the route a device reads comments
   through; no Tauri command yet, it comes with the pages.
3. **The grouping of reactions**, a pure function, with tests. **Done,
   2026-12-01.**
4. **The personal feed**, its queries on the same merge. **Done,
   2026-12-01**: `personal_feed::get` and `GET /api/users/current/feed`.
   Its kinds are `PersonalFeedKind`s, listed in
   `feeds_kinds::personal_list`: others' reactions to the user's posts
   and to the files they created, and others' comments on their posts.
   Each kind and each feed share `FeedKind`: a name, `online`, `grouped`.
5. **Unseen counts** and the marker written as a feed is shown. **Done,
   2026-12-01**: `unseen_count` of each feed and the four routes above;
   the commands and the pages' part come with the pages.
6. **The pages**: the two feeds, the switch, the counts.
   **Done, 2026-12-01**: the commands, `lib/core`, the two pages,
   `lib/feeds/FeedsList.svelte` and `FeedsSwitch.svelte`, the counts in
   `lib/feeds/feeds_unseen.svelte.js`, and the personal feed's icon in
   the header (`lib/layouts/FeedsMenu.svelte`) with its count; the
   community's feed is a link on its community's page and the list on the
   home page. How
   each kind reads and where it links is the seam
   `svelte/src/lib/feeds/feeds_kinds.js`, with `FEEDS_ENABLED`, false
   for an app with no kinds, which hides the icon and the link. An item says whether it is
   `unseen`, worked out in Rust. A server with a single community keeps
   its community's feed page.
7. **The Elixir backend**: the two routes, or 501 until then. **Done,
   2026-12-01**: 501, the operations named in `backend-protocol.md`.
   The sample rejects a pushed `app_feeds_viewed` event as
   `unknown_table` until it serves the table.
