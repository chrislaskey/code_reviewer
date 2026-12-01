# Feeds: what was left out

Left for later, on purpose, from `docs/design/feeds.md`.

- **Flagging late rows as new.** A row written offline and pushed days
  later is older than the marker, so it is not shown as new. Flagging it
  needs the time each row reached the server, `received_at`, on every
  synced table, with the marker compared to that time instead.
- **The friends feed.** It comes with friendships and friends-only
  posts, see `docs/suggestions/sync-modes.md`.
- **Large public communities.** Once a device holds only recent rows,
  the community feed reads older pages from the server.
- **Notifications.** The personal feed is close to them. An email or a
  push for a response would go through `core/src/notifications.rs`.
