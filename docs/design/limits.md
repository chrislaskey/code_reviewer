# Limits

**Status: step 1 built 2026-11-30.** See "Build order".

Limits on how often an action may happen, so that nobody floods
another person. The common floods are invites mailed to an address
over and over, and join requests asked, cancelled and asked again, each
of which reaches a community's admins. Push notifications and in-app
notifications will add more. The limits are high: they stop a flood,
never everyday use.

## Two kinds of limit

- **Request floods**, in `axum/src/rate_limits.rs`: in-memory buckets
  from `governor`, per client IP and per address, for the accounts
  routes and the server lookup. They guard against guessing (passwords,
  codes, server names) and cheap bursts. They are lost on a restart,
  which is fine for these.
- **Action limits**, in `core/src/limits.rs`: how many times a person
  did an action in a window, counted from the rows the action keeps.
  They hold across restarts and servers, and they leave a record of who
  did what, for staff to look at. They are checked in core, inside the
  action's transaction, so every caller gets them: the API, a Tauri
  command asking the server, and a remote backend, which answers
  `429 limit_reached`.

## Decisions

- **A limit counts rows that are kept anyway.** Invites and join
  requests are never deleted, and each row says who made it and when.
  So "how many invites did this person send today" is one count, and no
  new table is needed. An action whose rows are deleted or replaced
  needs a log of its own to count.
- **The limits are listed in one seam file**, `core/src/app/limits.rs`,
  each a `limits::Limit`: a name, a maximum and a window. An app tunes
  them there.
- **A refusal is 429**, "This was done too many times recently. Try
  again later." The log has a warning with the limit's name and who
  reached it.
- **Every new row counts.** Asking again while a request is waiting
  answers that request and counts nothing. A cancelled request still
  counts, so asking and cancelling in a loop stops at the limit.

## The limits

| Limit | Counts | Default |
| --- | --- | --- |
| `INVITES_PER_INVITER` | invites a person sent | 50 a day |
| `INVITES_PER_EMAIL` | invites to one email, from anyone | 5 a day |
| `JOIN_REQUESTS_PER_USER_AND_COMMUNITY` | a person's requests to one community | 3 a day |
| `JOIN_REQUESTS_PER_USER` | a person's requests to any community | 20 a day |

## Adding a limit

1. In the table's `data` module, add a count since a time, such as
   `app_invites::count_created_by_since`. Add an index for the column
   it filters on if it has none.
2. Add the `Limit` to `core/src/app/limits.rs`.
3. In the action, inside its transaction, before it writes: count since
   `limit.since(now)`, then `limit.check(count, Some(user.id))?`. Give
   the action's error a `LimitReached(#[from] LimitReached)` variant,
   which the API answers as 429.

## Build order

1. **Invites and join requests.** Built 2026-11-30.
2. **Notifications.** One place that every email goes through, with a
   log of what was sent to whom, caused by whom, and the limits on it.
