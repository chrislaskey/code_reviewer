# Updates: what was left out

Left for later, on purpose, from `docs/design/updates.md`.

- **Waking the readers at once.** The updates' reader and the
  notifications' logger read the change log about every half second. A
  write on the same server could wake them right after its commit, a
  `tokio::sync::Notify` in the server's state, keeping the poll for
  writes made by other servers.
- **Not telling the device that made the change.** A preference changed
  on a phone sends a `sync` update back to that phone too, which syncs
  once more for nothing. The stream could carry its device's id, and the
  change its writer's, so the update skips it.
- **A community's updates.** Off today, since one reaction in a large
  community would make every member read again. A table could opt in,
  rate-limited, for an app whose communities are small.
- **Several servers on one database.** Each server reads the log and
  serves its own streams, which already works. Whether a person is "in
  the app" is only known to the server holding their stream, so a push
  may go to someone connected to another server. A shared presence,
  PostgreSQL's `LISTEN/NOTIFY` or a table, would close that.
- **The remote backend's updates.** `updates/list_after` is named in
  the protocol; the Elixir sample answers 501, so its streams stay
  silent.
