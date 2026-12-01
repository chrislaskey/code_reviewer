# Notifications

A notification tells a person something happened that is for them,
such as a reaction to their post. It is a nudge to come back to the
app, not a message they must get at once. The apps on the template are
social apps, not messaging apps.

A notification goes out on one of three channels:

- **Live**: an update on the person's stream, while the app or a page
  is open, see `updates.md`.
- **Push**: to the person's phone, through Apple (APNs) or Google (FCM),
  while the app is closed.
- **Email**: a digest of what they have not seen, some hours later.

This design adds push and email beside the live updates. It also makes
the app's background sync tunable.

## Decisions

- **Simple and reliable, open to extension.** An app changes what is
  sent through config, `core/limits.toml` and the server's settings, and
  adds what is sent through seams. An app that needs something very
  different writes its own, or declares a divergence.
- **A notification kind says who hears of a change**, as the personal
  feed kinds do. The template's kinds are reactions and comments. An app
  adds its own, such as a new post in a community a person follows.
- **How often a kind pushes is a limit**, in `core/limits.toml`. The
  notification limits already count the log per recipient and kind, and
  can suppress what is over. A limit of one a day pushes the first
  reaction of the day; the rest wait for the digest. A kind with no
  limit of its own pushes each time, up to the flood cap.
- **The log is the queue.** Every notification is a row in
  `app_notifications`, with channel `push`: sent, suppressed by a
  limit, or skipped. Nothing else holds what waits.
- **The feed marker settles the rest.** What a person saw moves the
  marker of `app_feeds_viewed`. What they saw is never emailed.

## The background sync

The app syncs on a timer, besides on each update. With live updates,
the timer is mostly for what the updates leave out: a community's rows.
Two keys of the server's settings, `core/src/app/server_settings.rs`,
say how often:

| Key | Default | When |
| --- | --- | --- |
| `sync_every_seconds_with_updates_stream` | 120 | The app holds its stream of updates. |
| `sync_every_seconds_without_updates_stream` | 30 | It does not: the timer is all there is. |

Each is at least 5. A device reads them from its server's settings, kept
and refreshed as the others are, so an app tunes them per deployment
without a release.

## Notification kinds

`app::notifications_kinds`, a seam, lists each `NotificationKind`
(`core/src/notifications.rs`):

- `name`, as the log and the limits name it: `post_reaction`,
  `file_reaction`, `comment`.
- `table`, the table its rows are in.
- `feed`, the feed that shows it, which its live update names: the
  personal feed by default.
- `notified_of_row`: who acted on a row, and whom it is for, never them;
  none for a deleted row.

The personal feed's kinds are notification kinds too. An app's own kind
needs no feed. The updates' reader reads the same list, so a kind's
people get a live update too.

## Filling the log

A server task, `notifications::changes_logger::ChangesLogger`, reads
the change log,
`app_sync_changes`, as the updates' reader does. It keeps its place in
the database, so a restart catches up rather than skipping. For each
row a kind names someone for, it writes one row to `app_notifications`,
channel `push`, with the kind, the recipient's user id, the actor, and
the row as its subject:

- **Skipped** when the person has a stream open on this server, has no
  phone registered for push, or turned push off; or when the change is
  over 10 minutes old, as after a restart. Until step 3, every push is
  skipped.
- **Suppressed** when a limit of the kind's is reached.
- **Sent** otherwise, once Apple or Google took it.

Its place, `app_notifications_cursor`, is locked in the transaction
that writes the rows, so two servers on one database never send the
same push twice. Before its first read it starts at the newest change,
so a new server notifies nobody of its past. It checks for new changes
in a read-only transaction first, so an idle server on SQLite never
waits for the write lock.

## The email digest

A recurring job, `jobs::NotificationsDigest`, every 15 minutes, runs
`notifications::digests::send_due`. It emails each person who:

- had a push logged for them in the last 24 hours,
- has an account with a confirmed email, is not a trial user and is not
  suspended,
- has email on, the preference `notifications_email`, `daily` by
  default, else `off`, chosen on the profile page,
- had no digest in the last 24 hours,
- has personal feed items after what they saw and after their last
  digest, the oldest at least an hour old. A person who never opened
  the feed, and had no digest, counts the last 24 hours.

The job needs the mailer and the server's address, which the web server
gives its `Deployment`, `with_mailing`. Each line's words are the seam's,
`notifications_kinds::digest_line`: an app's own kind reads as a plain
line until it adds its own words.

The email lists the unseen items, at most 10 and how many more, grouped
as the feed groups them, in the person's language, with a link to the
feed. It is logged as kind `feed_digest`, with a limit of its own.

Every digest has a link to turn it off, and the one-click unsubscribe
headers (RFC 8058), `List-Unsubscribe` and `List-Unsubscribe-Post`,
which the mailer sends from `Mail::list_unsubscribe`. Both carry a token
of their own, `accounts_tokens::Context::Unsubscribe`, made for each
digest and good for ninety days. It signs nobody in.

- The link opens `/accounts/unsubscribes/new?token=...`, open to anyone.
  Opening it changes nothing, since mail scanners open links too. Its
  button does.
- The button, and a mail client's one-click, post to `POST
  /api/accounts/unsubscribes?token=...`, rate limited with the accounts
  routes, `accounts::unsubscribes::create`. It sets `notifications_email`
  to `off`, and works any number of times. An unknown or expired token
  is a 404.

## Push

- **Tokens**: a table of push tokens, one per device's account, kept by
  the server. A token goes on sign-out, and when Apple or Google refuses
  it.
- **Apple**: one HTTP/2 POST per push, with `reqwest`, signed by an
  ES256 token from `jsonwebtoken`, made again every 50 minutes. The
  connection is kept open. Code Reviewer sends its pushes this way.
- **The app**: `tauri-plugin-notifications`, pinned, asks permission
  and gets the token, sent again at each launch.
- **What it says**: who acted and on what, "Ana reacted 👍 to Roses",
  in the person's language. The badge is the personal feed's unseen
  count.
- **The preference** `notifications_push`, on by default.
- Android, through FCM, comes later.

## Build steps

1. **The background sync's intervals**, as the server's settings.
   **Done, 2026-12-01**: the timer in `tauri/src/sync.rs` reads them,
   and `updates::UpdatesStreamOpen` says which applies.
2. **Notification kinds, the logger and the email digest**, with the
   preferences and the unsubscribe link. **The kinds and the logger
   done, 2026-12-01**: every push is skipped until step 3. **The digest
   done, 2026-12-01**, with its preference and the unsubscribe link.
3. **iOS push**: tokens, the sender, the plugin.
