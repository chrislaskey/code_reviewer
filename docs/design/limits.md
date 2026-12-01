# Limits

**Status: steps 1 and 2 built 2026-11-30.** See "Build order".

Limits on how often an action may happen, so that nobody floods
another person. The common floods are invites mailed to an address
over and over, and join requests asked, cancelled and asked again, each
of which reaches a community's admins. Push notifications and in-app
notifications will add more. The limits are high: they stop a flood,
never everyday use.

## Three kinds of limit

- **Request floods**, in `axum/src/rate_limits.rs`: in-memory buckets
  from `governor`, per client IP, per address and per pending sign-in,
  for the accounts routes and the server lookup. They guard against
  guessing (passwords, codes, server names) and cheap bursts. They are
  lost on a restart, which is fine for these.
- **Action limits**, in `core/src/limits.rs`: how many times a person
  did an action in a window, counted from the rows the action keeps.
  They are checked in core, inside the action's transaction, so every
  caller gets them: the API, a Tauri command asking the server, and a
  remote backend, which answers `429 limit_reached`.
- **Notification limits**, in `core/src/notifications.rs`: how many
  emails went to an address, were caused by a person, or left the
  server, counted from a log every email is written to before it is
  sent. Since `notifications.md`, a limit has a `channel`, `email` by
  default, or `push`: pushes are logged there too, and a push limit
  suppresses, never refuses, so what it held waits for the digest.

The two in core hold across restarts and servers. They also leave a
record of who did what, for staff to look at.

## Decisions

- **One file of limits**, `core/limits.toml`, a seam: `[actions.*]` and
  `[[notifications]]`. An app tunes it. Rust reads it when it builds,
  and so does core_elixir.
- **An action limit counts rows that are kept anyway.** Invites and
  join requests are never deleted, and each row says who made it and
  when. So "how many invites did this person send today" is one count,
  and no new table is needed.
- **Every new row counts.** Asking again while a request is waiting
  answers that request and counts nothing. A cancelled request still
  counts, so asking and cancelling in a loop stops at the limit.
- **Every email goes through `notifications`.** It writes a row to
  `app_notifications`: the kind (`mails::INVITE` and the rest), the
  channel, the recipient, the address, and the person, `user_id`, when
  it went to an account, who caused it (`actor_id`, none when nobody
  was signed in), what it is about (`subject_id`, such as the
  community) and its outcome, `sent` or `suppressed`. A push has a
  person and no address, and a limit `per = "recipient"` counts a
  push's by its person. Then it checks
  the notification limits. The kind is part of each `Mail`, set by the
  function in `mails` that composes it.
- **The row is written in the action's transaction.** `create_in` is
  called before the commit, and answers the mail to send after it. So
  a refusal undoes the action: no sign-in token, no invite, no new
  password. `create` takes a transaction of its own, for a mail sent
  after its action committed, such as the one saying an account was
  deleted.
- **Refuse or suppress.** A notification limit says what happens past
  its max. `refuse` refuses the action, 429. `suppress` lets the action
  go on, logs the notification as suppressed, and sends nothing. Suppress
  is for floods aimed at someone else: the person acting learns nothing,
  and the recipient is not flooded. Refuse is for what a person asks for
  themselves, such as a sign-in code, where silence would leave them
  stuck.
- **A notification limit counts those sent.** Suppressed rows are not
  counted, so at most `max` go out in any window, and sending starts
  again as the old ones age out.
- **Rust sends every email.** With a remote backend, Rust asks it,
  `notifications/create`, before each one; the backend keeps the log
  and checks the limits from the same file. See `backend-protocol.md`.
- **The log keeps a row for 90 days**, `notifications::KEPT_FOR`, then
  the daily `notifications_delete` job deletes it. The ids have no
  foreign keys, so a row outlives a deleted account until then, as a
  record of who caused what.
- **A refusal is 429**, "This was done too many times recently. Try
  again later." The log has a warning with the limit's name and who
  reached it.
- **An unknown action name allows nothing.** `limits::action` answers a
  limit of 0 for a name the file lacks, and logs an error, so a typo
  fails plainly.

## The limits

| Limit | Counts | Default | Past it |
| --- | --- | --- | --- |
| `invites_per_inviter` | invites a person sent | 50 a day | refused |
| `invites_per_email` | invites to one email, from anyone | 5 a day | refused |
| `join_requests_per_user_and_community` | a person's requests to one community | 3 a day | refused |
| `join_requests_per_user` | a person's requests to any community | 20 a day | refused |
| `codes_per_address` | sign-in and delete codes, and "no account", to one address | 10 an hour | refused |
| `from_others_per_address` | invites to one address | 20 a day | suppressed |
| `per_server` | every email | 10,000 a day | refused |

## Adding a limit

An action:

1. In the table's `data` module, add a count since a time, such as
   `app_invites::count_created_by_since`. Add an index for the column
   it filters on if it has none.
2. Add `[actions.<name>]` to `core/limits.toml`.
3. In the action, inside its transaction, before it writes:
   `let limit = limits::action("<name>")`, count since
   `limit.since(now)`, then `limit.check(count, Some(user.id))?`. Give
   the action's error a `LimitReached(#[from] LimitReached)` variant,
   which the API answers as 429.

A new email:

1. Compose it in `mails`, with a kind constant of its own.
2. Send it through `notifications::create_in` in the action's
   transaction, with its `Cause`, and send what it answers after the
   commit. Convert `NotificationError` into the action's error.
3. Add its kind to the `[[notifications]]` limits it belongs under,
   such as `from_others_per_address` for one another person caused.

## Build order

1. **Invites and join requests.** Built 2026-11-30.
2. **Notifications.** The log, its limits, and every email through it.
   Built 2026-11-30.
3. **Suspensions and a staff page over the log.** Built 2026-11-30,
   see `suspensions.md`.
4. **To discuss:** muting a kind, one-click unsubscribe, and a list of
   addresses never to mail; merging notifications to admins into one,
   for when join requests notify them.
