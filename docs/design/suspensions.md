# Suspensions

**Status: agreed in discussion 2026-11-30. All three steps built
2026-11-30.**
See "Build order".

Staff suspend a person who abuses the app, such as one flooding others
with invites. Suspending takes the person and what they made out of
every community at once, keeps a record of why, and can be undone. It
is step 3 of `limits.md`.

## Decisions

- **A table of suspensions, one row per suspension**, never a column on
  the account, so the history shows: when, why, who, and when and why
  it was lifted. `accounts_suspensions`, in the accounts app, since
  signing in checks it. Staff work on it from the ops pages and the
  command line.
- **At most one live suspension a person**: a row with no `ended_at`.
  The code checks it, as `app-code-over-database-constraints` asks.
- **The account stays.** Its email stays taken, so the person cannot
  sign up again with it. Their user row, name and picture stay.
- **What they made is soft-deleted, with the same function an account
  delete uses**, `accounts::user_content::delete_in`, at one moment: the
  suspension's. Lifting the suspension calls `user_content::revive_in`
  with that moment, which brings back exactly what was deleted then and
  nothing the person had deleted themselves. It is the same rule as
  leaving and rejoining a community, see `offline-sync.md`.
- **The 90-day purge decides by default.** It removes soft-deleted rows
  after 90 days, so a suspension not lifted by then has lost the
  person's content for good. Lifting it later gives back the account,
  with nothing in it.
- **What a person's content is**:
  - every row of theirs in each table's `delete_of_user`: posts and
    comments in the template;
  - their memberships, each left at the moment, so their posts leave
    every community. A community they were the last admin of keeps its
    other members and has no admin; nobody is promoted.
  - every community nobody else is in, soft-deleted with what is in it.
- **What stays with a community**: files shared to it. A file belongs
  to its communities, not to who uploaded it.
- **Open actions end for good.** Their invites not yet answered expire,
  and their join requests waiting are cancelled. Lifting the suspension
  does not bring them back.
- **They are signed out everywhere**: their tokens are deleted. A device
  is answered 401, as after a sign-out elsewhere, and keeps its data.
- **Signing in refuses a suspended account**, after the person proved
  who they are: once the code or the password matched. Before that the
  answer is the same as for anyone, so it tells nobody that an email is
  suspended. The refusal is 403 with `"code": "account_suspended"`.
- **Comments are soft-deleted**, as every other table is. Today a
  comment's delete removes its row, and an account delete leaves the
  person's comments on other people's posts. Both change: a delete sets
  `deleted_at`, reads skip it, and the purge removes it after 90 days.

## The table

| Column | Holds |
| --- | --- |
| `id` | |
| `user_id` | who was suspended; no foreign key, so the row outlives the account |
| `email` | their email then, so a later sign-up with it can be recognized |
| `reason` | `flooding`, `spam`, `harassment` or `other` |
| `notes` | staff's words |
| `source` | `staff` or `automatic` |
| `created_by_id` | the staff member; none when automatic |
| `inserted_at` | when; the moment their content was deleted at |
| `ended_at`, `ended_by_id`, `end_notes` | when it was lifted, by whom, why |

## The shared delete

`user_content::delete_in(tx, user, at)`, used by an account delete and
by a suspension, in one transaction:

1. Each community whose only live member is the user is soft-deleted at
   `at`, which takes its memberships, posts' community rows, files'
   community rows and files with it, as a community delete does.
2. Each other live membership is left at `at`, which takes their posts'
   rows in it. No last-admin refusal: an account delete checks that
   before it starts.
3. Each table's `delete_of_user(tx, role, user, at)`, children first:
   posts and comments.

`user_content::revive_in(tx, user, at)` undoes it in reverse: each
table's `revive_of_user(tx, role, user, at)` revives the rows deleted
at `at`; then each membership left at `at` comes back, with the role it
had and the rows that left with it; then each community deleted at `at`
with a membership of the user's, with its memberships and files.

`delete_of_user` and `revive_of_user` are hooks of `EventTable`, so an
online table such as comments takes part. An app's table of content
owned by a person implements both.

An account delete then does what only it does: renames the user
"Deleted user", removes their picture, preferences, roles and grants,
frees the email, ends a Stripe plan.

## Names

| Layer | Names |
| --- | --- |
| Core | `accounts::user_content::{delete_in, revive_in}`; `accounts::suspensions::{create, end, list}`, each with an actor, none from the command line |
| Data | `data::accounts_suspensions` |
| Command line | `app_web accounts users suspend <email> <reason> [<notes>]`, `app_web accounts users unsuspend <email> [<notes>]`, `app_web accounts suspensions list [<email>]` |
| API | `GET /api/ops/suspensions?email=`, `POST /api/ops/suspensions`, `POST /api/ops/suspensions/end`, each by email; `GET /api/ops/notifications?recipient=` |
| Permissions | `ops:suspensions:list:all`, `ops:suspensions:create:all`, `ops:suspensions:update:all`, `ops:notifications:list:all` |
| Pages | `/ops/suspensions`, `/ops/suspensions/new`, `/ops/notifications`: `OpsSuspensionsIndexPage`, `OpsSuspensionsNewPage`, `OpsNotificationsIndexPage` |
| Remote backend | `accounts/suspensions/*` and `notifications/list`, answered 501 by the sample |

## Build order

1. **One soft delete of a person's content.** `user_content`, the two
   hooks on `EventTable`, comments soft-deleted and purged, and an
   account delete through it. Fixes the comments a deleted account
   left behind. Built 2026-11-30.
2. **Suspensions.** The table, `suspensions::create` and `end`, the
   sign-in refusal, and the command line. Built 2026-11-30.
3. **Ops pages.** Suspensions listed, made and lifted, and the
   notifications log, for staff. Built 2026-11-30. The ops app has no
   client router: the server gives `ops.html` at every path under
   `/ops`, `svelte/src/ops/main.js` mounts the path's page, and a link
   loads its page whole.

## Left out

- Suspending automatically. `source` is there for it.
- Telling the person why, by email or on the page.
- Banning an email for good after a final decision, which needs the
  list of addresses never to mail of `limits.md` step 4.
