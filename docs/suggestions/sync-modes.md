# Sync modes: what was left out

Left for later, on purpose, from `docs/design/sync-modes.md`.

## Large public communities

One effort of its own, for an app with one large community everyone is
in, beside the small ones people make:

- **A window.** A device holds every row of an `offline` resource it
  may see. A large community would rather have its device hold the
  recent rows, the user's own and those they took part in, and read
  older ones from the server. How far back, by time or count, and
  whether each community sets it, is open.
- **Memberships and users.** A device holds every membership in its
  communities and every user who is a member. In a community of many
  thousands, memberships could sync as `own`, and users only as the
  authors of rows the device holds.
- **Friendships.** A grant of its own, mutual, with a request and an
  accept. It grants the friend's friends-only posts.
- **Friends-only posts.** `friends` as a post's audience. Such a post
  is in no community, so a community's feed stays the posts in it.
- **Community privacy.** Every community is visible to every user.
  Private communities need a listed, unlisted or private setting, and
  invites, before `app_communities` stops going to everyone.
- **Blocks.** A block hides a user's rows, which is a grant taken away.
  It needs a prune of its own.

## Elsewhere

- **Permissions.** Roles beyond `member`, admins changing others' rows
  (always online), and a per-row permission the pages read, such as
  `may_edit`, alongside the mode and owner.
- **Revoking what a device holds.** A prune runs on a device's next
  sync. A device that never syncs again keeps what it has. Content
  that must be revocable belongs in an `online` resource.
