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
channel `push`, with the kind, the person in `user_id`, no `recipient`
since a push has no address, the actor, and the row as its subject:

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
feed. It is logged as kind `feed_digest`, to the address with the
person's `user_id`, with a limit of its own.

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

- **Tokens**: `accounts_push_tokens`, one row per phone's token, under
  the app's sign-in that gave it, an `accounts_tokens` row, so a
  sign-out, a suspension or an account's delete takes it by its foreign
  key. A token another person then signs in with on the same phone
  moves to them. The app gives its token at each launch, `PUT
  /api/accounts/current/push-token`, by its bearer token alone, with its
  platform, `apple`, and its environment, `production` or `sandbox`,
  as its build is: a debug build's is `sandbox`. A token Apple calls
  `BadDeviceToken` is tried once on the other host, since that is a
  guess. One refused as `Unregistered`, or bad on both, is forgotten.
- **Apple**: `services::push::apple`, behind the `apple-push` feature:
  one HTTP/2 POST per push to the host of the token's environment, with
  `reqwest`, signed by an ES256 token from `jsonwebtoken`, with
  aws-lc-rs, made again every 50 minutes. Code Reviewer sends its
  pushes this way. The server reads its key from `APPLE_PUSH_KEY`
  (the `.p8`), `APPLE_PUSH_KEY_ID`, `APPLE_PUSH_TEAM_ID` and
  `APPLE_PUSH_TOPIC`, the bundle id, `axum/src/config/push.rs`. With
  none set it pushes nothing, and logs each push skipped.
- **When**: `changes_logger` decides as it logs, see "Filling the log",
  and sends once its rows committed: to each of the person's phones,
  with their personal feed's unseen count as the badge. A push no phone
  took is logged `failed`.
- **How often**: the push limits of `core/limits.toml`, channel `push`.
  The template's: one reaction pushed a day to a person, and 50 pushes
  of any kind. A comment pushes each time, up to the 50.
- **What it says**: the kind's `push_text`, who did what, "Ana reacted
  to your post", in the person's language. Never what the post or the
  comment says, which would pass through Apple. It opens the personal
  feed, its `path`.
- **The preference** `notifications_push`, `on` by default, or `off`,
  on the profile page.
- **The app**: `tauri/src/accounts/push_tokens.rs`, with
  `tauri-plugin-notifications`, pinned to the version Code Reviewer
  runs, on iOS alone. The profile page's Notify this phone asks the
  person's permission and gives the server the token; after that the
  app gives it again at each launch and sign-in, asking nothing. A
  tapped notification opens its `path`, `onPushTapped` in `main.js`,
  through the capability `tauri/capabilities/ios-notifications.json`.
  The iOS app's entitlement `aps-environment` is `development`; an
  archive for the App Store makes it `production`. One phone's token is
  the last signed-in account's: switching accounts on it moves it at the
  next launch or sign-in.

### Setting up push

1. In the Apple Developer account, give the app's App ID the Push
   Notifications capability. Xcode's automatic signing does this when
   it builds with the entitlement.
2. Make an APNs key, Keys → +, Apple Push Notifications service. Keep its
   `.p8`, its Key ID and the Team ID.
3. Set the server's `APPLE_PUSH_KEY` (the `.p8`'s text, newlines as `\n`
   if need be), `APPLE_PUSH_KEY_ID`, `APPLE_PUSH_TEAM_ID` and
   `APPLE_PUSH_TOPIC`, the bundle id of `tauri/tauri.conf.json`, as
   secrets.
4. On the phone, sign in, then Profile → Notify this phone.
- Android, through FCM, comes later.

## Later

What was left out, the badge's clearing and Android among it, is
`docs/suggestions/notifications.md`.

## Build steps

1. **The background sync's intervals**, as the server's settings.
   **Done, 2026-12-01**: the timer in `tauri/src/sync.rs` reads them,
   and `updates::UpdatesStreamOpen` says which applies.
2. **Notification kinds, the logger and the email digest**, with the
   preferences and the unsubscribe link. **The kinds and the logger
   done, 2026-12-01**: every push is skipped until step 3. **The digest
   done, 2026-12-01**, with its preference and the unsubscribe link.
3. **iOS push**: tokens, the sender, the plugin. **Done, 2026-12-01**:
   the tokens, the sender, the logger's decisions and the push limits
   on the server; the plugin, the token at launch and sign-in, the
   button and the taps in the app. Not yet run on a phone.
