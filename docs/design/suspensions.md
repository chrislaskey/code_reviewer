# Suspensions

**Status: agreed in discussion 2026-11-30. All five steps built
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
| `source` | `staff`, or `server` when the server suspends on its own; the same words as `app_events.source` |
| `created_by_id` | the staff member; none from the command line or the server |
| `inserted_at` | when; the moment their content was deleted at |
| `ended_at`, `ended_by_id`, `end_notes` | when it was lifted, by whom, why |
| `account_deleted_at`, `account_deleted_by_id` | when staff deleted the account and blocked the email, and who |

## The shared delete

`user_content::delete_in(tx, user, at, source)`, used by an account
delete and by a suspension, in one transaction:

1. Each table's `delete_of_user(tx, role, user, at, source)`, children
   first: posts, while the person's memberships still let them write.
2. Each community whose only live member is the user is deleted at
   `at`, which takes its memberships, posts' community rows, files'
   community rows and files with it, as a community delete does.
3. Each other live membership is left at `at`, which takes their posts'
   rows, comments and reactions in it.

`user_content::revive_in(tx, user, at, source)` undoes it in reverse:
each community deleted at `at` with the user's membership comes back,
with its memberships and files; then each membership left at `at`, with
the role it had and the rows that left with it; then each table's
`revive_of_user` revives the rows deleted at `at`.

`delete_of_user` and `revive_of_user` are hooks of `EventTable`. An
app's table of content owned by a person implements both. Content
written in a community under a membership, as comments and reactions
are, implements `delete_with_membership` and `revive_with_membership`
instead, also hooks of `EventTable`, so an online table takes part: it
goes and comes back with the membership, recorded by the membership's
events.

## Every write is an event

Each delete and revive above is an event, applied as a person's is and
kept in `app_events`, so the log shows every change to a row, whoever
made it. The rows a parent's event takes along, such as a post's
community rows when a membership is left, have no events of their own,
as for any delete of a parent.

`app_events.user_id` is the person whose content it is. Three columns
say who acted and why:

| Column | Holds |
| --- | --- |
| `source` | `user`, the person themselves; `staff`; or `server`, the server on its own |
| `source_id` | the staff member, when one acted; empty otherwise |
| `source_reason` | `account_delete`, `suspension` or `suspension_end`; empty for a person's own edit |

| Case | `source` | `source_id` | `source_reason` |
| --- | --- | --- | --- |
| A person's own edit | `user` | | |
| They delete their own account | `user` | | `account_delete` |
| Account deleted from the command line | `staff` | | `account_delete` |
| Suspended or lifted from the ops page | `staff` | the staff member | `suspension`, `suspension_end` |
| Suspended or lifted from the command line | `staff` | | `suspension`, `suspension_end` |
| Suspended by the server on its own, later | `server` | | `suspension` |

The source never comes from the wire: a pushed event is always `user`,
so a device cannot claim to be staff. An event's `made_at` is the
suspension's moment, so it and `user_id` find the suspension row, with
its reason and notes.

**What the source changes.** Each table's apply runs the checks of what
the person may do only for `user`: permissions, being the owner,
`last_admin`, seeing a comment's post, and a trial's write limit. The
checks of the row itself, its fields and their values, run for every
source. A membership revived by `staff` or `server` keeps the role it
had; a person rejoining gets the role a join gets.

So an account delete by the person runs their checks: it refuses a last
admin before it starts, and deletes their posts and comments while
their memberships still let them. Should a check still refuse, the
delete fails plainly rather than half done.

An account delete then does what only it does: renames the user
"Deleted user", removes their picture, preferences, roles and grants,
frees the email, ends a Stripe plan.

## Deleting the account and blocking the email

The final decision, when staff decide a suspended person stays out:
`suspensions::delete_account_and_block_email`.

- **Only for a suspended account.** It deletes the account as any
  delete by staff does, its events `staff` and `account_delete`. Their
  content went with the suspension already, and the purge removes it.
- **The suspension stays live**, with `account_deleted_at` and
  `account_deleted_by_id` set. A live suspension blocks its email, so
  the email cannot get an account again until the suspension ends.
- **A plain delete refuses a suspended account**, `accounts users
  delete`, so the email is never freed by accident.
- **The block covers the mailbox**: the email lowercased, with any
  `+tag` taken off, on both sides. So `alice+2@example.com` is blocked
  with `alice@example.com`, while she is suspended too. Other ways to
  write one address, such as Gmail's dots, are not caught.
- **Where it is checked**: every place an account gets an email, on the
  server: a sign-up, `accounts::sign_in`; a trial signing up,
  `sign_in_from_trial`; and the command line's `accounts users create`.
  Sync never makes an account; a device's local user signs up through
  `sign_in`.
- **What the blocked person sees**: a sign-up is answered as when the
  server takes no sign-ups, with the mail that the email has no account,
  so nobody learns it is blocked. A trial signing up with it is mailed
  nothing. The command line says it is blocked.
- **Unblocking is ending the suspension**, from the ops page or
  `accounts users unsuspend`. Nothing comes back: the account stays
  deleted, and the email may sign up as a new account.
- **A remote backend** answers 501 for every suspension call, so it has
  no suspensions and blocks nothing.

## Names

| Layer | Names |
| --- | --- |
| Core | `accounts::user_content::{delete_in, revive_in}`, each with the `EventSource`; `accounts::suspensions::{create, end, list, delete_account_and_block_email}`, each with an actor, none from the command line; `suspensions::email_blocked_in` |
| Data | `data::accounts_suspensions` |
| Command line | `app_web accounts users suspend <email> <reason> [<notes>]`, `app_web accounts users unsuspend <email> [<notes>]`, `app_web accounts users delete_and_block <email>`, `app_web accounts suspensions list [<email>]` |
| API | `GET /api/ops/suspensions?email=`, `POST /api/ops/suspensions`, `POST /api/ops/suspensions/end`, `POST /api/ops/suspensions/delete-account-and-block-email`, each by email; `GET /api/ops/notifications?recipient=` |
| Permissions | `ops:suspensions:list:all`, `ops:suspensions:create:all`, `ops:suspensions:update:all` (ending one, and deleting the account and blocking the email), `ops:notifications:list:all` |
| Pages | `/ops/suspensions`, `/ops/suspensions/new`, `/ops/notifications`: `OpsSuspensionsIndexPage`, `OpsSuspensionsNewPage`, `OpsNotificationsIndexPage` |
| Remote backend | `accounts/suspensions/*` and `notifications/list`, answered 501 by the sample |
| Columns | `accounts_suspensions.account_deleted_at`, `account_deleted_by_id` |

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
4. **Every write an event.** The shared delete and revive as events,
   with `source`, `source_id` and `source_reason` on `app_events`.
   Built 2026-11-30.
5. **Deleting the account and blocking the email.** The final
   decision, checked wherever an account gets an email, with an ops
   button and a command. Built 2026-11-30.

## Left out

- Suspending automatically. `source` is there for it.
- Telling the person why, by email or on the page.
- Catching other ways to write one address, such as Gmail's dots, or
  new addresses of the same person: reports and the list of addresses
  never to mail of `limits.md` step 4.
