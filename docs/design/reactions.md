# Reactions

A person reacts to a post, a file or an app's own resource with an
emoji or with a file of the community. A reaction is made in a
community: a post in two communities has the reactions of each. This
holds the rows, who sees them, which reactions a community allows, and
the shared pieces an app uses to add reactions to its own resource.

The control and its picker come from Emoji Status, where they are
UI-only. They are in the template at `svelte/src/lib/reactions/`, see
"Pages".

## Decisions

- **A reaction is a row in its resource's own reactions table**:
  `app_posts_reactions`, `app_files_reactions`. An app adds one for its
  own resource, `app_statuses_reactions`, without changing a template
  table. See "One table per resource" for the single polymorphic table
  this is chosen over.
- **A reaction is made in a community.** Each row has its resource and
  its community. Only a live member of the community reacts there, and
  only while the resource is in it.
- **A reaction is an emoji or a file.** Two columns, `emoji` and
  `file_id`, exactly one set, checked in Rust. A text reaction, later,
  is a third column, `text`.
- **One row per person, resource, community and reaction.** A person may
  give several different reactions to one post, one of each. Reacting
  again with the same one takes it back.
- **Taking a reaction back is a soft delete; reacting again revives the
  same row**, as a file's community row does. So two devices of one
  person giving the same reaction offline end with one row.
- **Reactions sync**, `offline` mode, owned by their user. A person
  reacts and takes it back offline. `sync-modes.md` already names
  reactions as an `offline` resource.
- **A community chooses its reactions.** By default every emoji and no
  file. Its admins may limit the emojis to a list, and add files of the
  community. See "Which reactions a community allows".
- **Changing the allowed reactions changes only new ones.** A reaction
  given before stays.
- **A reaction goes when its person leaves the community**, as their
  post's row there does: it is deleted with the membership, at the same
  moment, and rejoining revives exactly those. An account delete and a
  suspension leave every community, so they take reactions the same way.
- **The server's settings do not limit reactions.** Only a community
  does.

## One table per resource

Two shapes were weighed.

**One table per resource** (chosen): `app_posts_reactions` with
`post_id`, `app_files_reactions` with `file_id`.

- Real foreign keys. A post's purge, a community's delete and a user's
  purge take their reactions with them, `ON DELETE CASCADE`.
- One `visible_to!` per table, joining its resource's community rows.
  The sync's rule that a row comes after the rows it points at holds
  with no case per type.
- An app adds reactions to its own resource with a table of its own. No
  template table and no template list of types changes.
- The cost is a table per resource. The shared parts, the reaction
  itself, its check and its summary, are one module,
  `core/src/app/reactions.rs`, so each table's own code is its schema,
  its visibility and its resource's check.

**One polymorphic table**, `app_reactions` with `resource_type` and
`resource_id`:

- No foreign key to the resource. The purge and a community's delete
  each need a sweep per type, and a missed one leaves rows behind.
- Its `visible_to!` is a case per type, and the pull must bring along a
  parent of any type. Every app's resource would edit that template
  query.
- Summing reactions over many types at once is easier. Nothing asks for
  that yet.

## The rows

`app_posts_reactions`, with the sync columns of every synced table
(`inserted_at`, `updated_at`, `version`, `global_sync_version`,
`deleted_at`, `deleted_by_id`):

| Column | Meaning |
| --- | --- |
| `id` | UUIDv7 |
| `post_id` | the post, `ON DELETE CASCADE` |
| `community_id` | the community it was given in, `ON DELETE CASCADE` |
| `user_id` | who reacted, the owner, `ON DELETE CASCADE` |
| `users_communities_id` | their membership it was given under, `ON DELETE CASCADE` |
| `emoji` | one emoji, or empty |
| `file_id` | a file of the community, or empty; a plain id with no foreign key |

`file_id` has no foreign key, as a status's has none: a device may get
a reaction before its file, and the purge may remove a file a reaction
still names. A reaction whose file is gone shows a plain file icon.

Indexes:

- `(post_id, community_id)`, for a post's reactions.
- `users_communities_id`, for a leave and a rejoin.
- `global_sync_version`, for the pull.
- Unique `(post_id, community_id, user_id, emoji) WHERE emoji IS NOT
  NULL`, and the same with `file_id`: one row per reaction.

`app_files_reactions` is the same with `file_id` for the file reacted
to, and `reaction_file_id` for a file given as the reaction. Other
resources follow the same columns with their own id.

## Events

- **Create** carries the resource's id, `community_id`, and `emoji` or
  `file_id`. The server refuses it unless the user is a live member of
  the community, the resource is live in it, and the community allows
  the reaction. When the same person already has that reaction there,
  it answers that row, reviving it if it was taken back.
- **Delete** takes it back, a soft delete. The person's own, or anyone's
  in a community where they hold `app:posts_reactions:delete:community`.
- **No update.** Changing a reaction is taking one back and giving
  another.

A device checks the same rules before it queues a create, from what it
holds: the membership, the post's community row and the community's
settings all sync.

## What a user sees

- **`app_posts_reactions`**: the user's own rows, and every row in a
  community they are a live member of. The pull, the backfill of a
  community just joined and the prune use this rule. A device has a
  reaction only once it has the post; the pull brings the post along.
- **The reads also need the post in the community**: a live community
  row of the post there. Taking a post out of a community hides its
  reactions there, and putting it back shows them again. The rows stay
  on the device meanwhile, so nothing needs to sync again.
- **A post's owner** is a member of every community their post is in,
  so they see its reactions in all of them. No rule of their own.

## Reading reactions

Rust groups and counts; the pages only draw.

- `posts_reactions::list(deployment, post_id)` answers the rows the
  user sees, each with its person's name, newest first, for "who
  reacted".
- `posts_reactions::summary(rows, user)` is a pure function: one entry
  per reaction, `{emoji | file, count, mine}`, most given first, where
  `mine` is the id of the user's own row, for taking it back.
- A post's page sums every community the user sees it in. A
  community's feed sums that community alone.
- A post's list and get answer each post's summary beside it, so a feed
  draws counts with no request per post.

## Which reactions a community allows

Two keys of `CommunitySettings`, synced with the community, so a device
checks them offline:

| Key | Default | Meaning |
| --- | --- | --- |
| `reactions_emojis` | `null` | a list of emojis, or `null` for every emoji |
| `reactions_file_ids` | `[]` | the community's files given as reactions |

`reactions::allows(settings, emoji, file_id)` is the check of a
reaction given, on the server and on a device: an emoji compared as
it is kept, and a file by its id. The picker offers the same: the
community's files first, then its emojis, in one grid. A file in the
list that has left the community is not offered. The settings' values
are not checked when they are saved; an emoji that is not one is
never matched.

Changing them is a settings update, so it needs
`app:communities:update`, an admin, and a connection. The emojis are
chosen on the community's Edit page. A file is made a reaction from
its own page, in each of its communities the person is an admin of:
the community pages name no example, so an app may delete the files
example.

## Checking an emoji

An emoji is one grapheme that is an emoji, skin tones included. Rust
checks it with a library: `unicode-segmentation` for the grapheme and
the `emojis` crate for the list.
The picker's catalog is `emojibase-data`, as in Emoji Status.

## Permissions

`core/permissions.toml`:

- `member` and `admin`: `app:posts_reactions:delete`, their own.
- `admin`: `app:posts_reactions:delete:community`, anyone's in the
  community.

A create needs no permission, as a post's does not: any live member
reacts.

## The shared delete

An account delete and a suspension leave each of the person's
memberships, see `suspensions.md`, and a reaction goes with its
membership. So `app_posts_reactions` needs no `delete_of_user` of its
own: `delete_with_membership` and `revive_with_membership` cover a
leave, a community's delete, the shared delete and its revive.

## Pages

The control is shared, in `svelte/src/lib/reactions/`:

- **`ReactionsButton`**: a face with no reactions; with some, the two
  most given and the total. It opens a sheet, a bottom sheet on a
  phone, with quick reactions and who reacted.
- **`ReactionsPicker`**: one search and one grid, with no headings: the
  allowed files first, then the emojis.
- **`ReactionsVisual`**: one reaction drawn, an emoji, an image or a
  file icon.

The button takes `counts`, which Rust counted, and `rows`, who gave
each, newest first. A pick of a reaction the person gave already takes
it back through `ontakeback`; any other pick is `onpick`. A reaction is
given in the current community. A post's page opened from elsewhere
switches to the post's first community of the person's when the
current one is not among them, `currentCommunityUpdateToOneOf`.

A page shows the reactions of that one community, the one a reaction
is given in, not those of every community the person sees the post in.
A resource's list takes the community, `GET
/api/posts/:id/reactions?community_id=`, and Rust counts only its rows.
The posts list counts each post's reactions in each of its
communities, `ReactionCountsInCommunity`, and the page draws the one
it reacts in. Every community's reactions stay on the device; a view
of them all, for a post's author say, is a later addition.

The control calls no core function, so an app may delete the files
example. A resource's page gives it the reactions, the files to offer
as `customList`, and sends the pick, `onpick`. The files example draws
reactions for every page that has them, files given as reactions
included: `svelte/src/files/files_as_reactions.js`. `lib/reactions/`
picks the community a reaction is given in, `reactionsCommunity`.

`Dialog` gains `placement="bottom-on-mobile"` and `label`, which Emoji
Status changed for this.

## Build order

Each step is its own iteration, tested on SQLite and PostgreSQL.

1. **The control.** `ReactionsButton`, `ReactionsPicker` and
   `ReactionsVisual` from Emoji Status, with `Dialog`'s placement, on a
   post's page with no backend. Done.
2. **Post reactions.** `core/src/app/reactions.rs`, `app_posts_reactions`,
   its events, sync and visibility, and leaving with the membership.
   Done.
3. **Routes and commands**, `GET /api/posts/:id/reactions`,
   `POST /api/posts/:id/reactions`, `DELETE
   /api/posts/:id/reactions/:reaction_id`, and the post's page using
   them. Summaries in the post list. Done.
4. **Allowed reactions.** The two settings keys, their check, and their
   section of a community's settings page. Done.
5. **File reactions**, `app_files_reactions`, the second resource, which
   shows what an app copies for its own. Done.
6. **The Elixir backend**, `core_elixir`, serves the reactions tables.
   Done for `app_files_reactions`, the operations in
   `backend-protocol.md`; the sample serves no posts, so no post
   reactions either. Rust sends an emoji as it is kept, so the backend
   checks only that it is one grapheme with an emoji in it.
7. **Comments go when their person leaves**, as reactions do. History
   that matters is kept later by quoting it. A comment is written in a
   community, `community_id` and `users_communities_id`, seen by that
   community's members while the post is in it.
   `delete_with_membership` and `revive_with_membership` are hooks of
   `EventTable`, so an online table such as comments takes part. Done.
