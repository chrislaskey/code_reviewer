# Notifications: what was left out

Left for later, on purpose, from `docs/design/notifications.md`.

- **Clearing the app's badge.** A push sets the badge to the unseen
  count, and nothing lowers it when the person reads the feed. The app
  could set it from the count it already reads after each sync, or the
  server could send a silent push with the new count, which Apple
  throttles.
- **Android, through FCM.** The plugin and the log are ready for it:
  a `google` platform for `accounts_push_tokens`, a sender beside
  `services::push::apple`, signed with a service account's OAuth token,
  and Firebase in the Android project.
- **Choices per kind.** One switch each for email and push today. A
  person could choose per kind, a preference keyed by the kind's name,
  as the limits are.
- **Web Push**, for people on the web alone: a service worker and VAPID
  keys. Safari on iOS supports it only for a web app added to the home
  screen.
- **Time zones.** The digest goes whenever it is due, not at a time of
  day. A person's time zone, a preference, would let it go in the
  morning.
- **A weekly digest**, as a second value of `notifications_email`.
- **Desktop notifications.** While the desktop app runs in the
  background, a `notification` update could show a system notification,
  as Code Reviewer's desktop does with `tauri-plugin-notification`.
- **Code Reviewer on the template's push.** It has its own Apple push,
  built before this. It could use `services::push` and
  `accounts_push_tokens`, and keep its session bells as a kind of its
  own.
