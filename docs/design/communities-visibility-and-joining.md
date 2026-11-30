# Communities: visibility and joining

Who finds a community, and how someone gets in. A community is public
or private, and has a join policy: open, request or invite. It builds
on `offline-sync.md` and `sync-modes.md`, since what a person sees is
also what their device holds.

## Decisions

- **Two columns, not settings.** `app_communities.visibility` and
  `app_communities.join_policy` are text columns. They decide what
  syncs to whom, through `visible_to!`, and a search filters on them.
  `CommunitySettings` stays the app's own keys, see `permissions.md`.
- **The rules are in Rust, not the database.** `AcceptedCommunity`
  refuses a value it doesn't know and a combination that isn't
  allowed. The migration holds only the columns and their defaults.
- **Three combinations are allowed:**

  | Visibility | Join policy | Means |
  | --- | --- | --- |
  | `public` | `open` | Anyone finds it and joins. The default, for a new community too. |
  | `public` | `request` | Anyone finds it and asks to join. An admin approves. |
  | `private` | `invite` | Only its members see it. An admin invites. |

  A public community that is invite only is refused: being found
  gives nothing to do. A private community that is open or takes
  requests is refused: nobody can find it to join or ask.
- **The community a person starts with is private** and invite only:
  a sign-up's Personal, a guest's and a local user's.
- **The pages offer one choice of three**, the rows of the table, on
  the new community form. The columns stay two, so a search filters on
  either.
- **A private community is seen by its live members only.** It never
  reaches another person's device. Leaving it removes it from the
  device, through the communities table's `prune`.
- **Joining needs an open community**, on the server and on a device
  alike. The first member is the exception, since they create it.
  Anyone else joins a request community by an approved request, and an
  invite community by an invite.
- **A join request is a table of its own**, not a membership waiting
  for approval. Every visibility rule in the app means a live
  membership, so a pending one could never leak a private community's
  rows.
- **An invite is an expiring code sent by email.** The link works for
  someone signed up, who joins, and for someone who isn't, who signs up
  and joins. A person whose email has invites waiting sees them on the
  communities index, however they signed up. Nothing makes them answer
  first.
- **Visibility can change** after the community is created. Going
  private removes the community from the devices of those who are not
  members.

## Build steps

1. **Visibility and join policy.** The two columns, their checks in
   `AcceptedCommunity`, and `visible_to!` in Rust and Elixir. The
   choice on the new community form: public and open, or private and
   invite only. Joining is refused unless the community is open, and
   Join is hidden. A private community is marked Private on the pages,
   and is pruned from a device that left it. A person's starting
   community is private. The backend protocol gains
   `communities/create`.
2. **Invites.** An admin invites an email. The code is emailed, and
   expires. Following it signs up or signs in, then joins. Invites
   waiting for the person's email are shown on the communities index,
   to accept or decline. Joining a private community backfills its row.
3. **Join requests.** Public and request on the form. A person asks to
   join, and an admin sees the requests, then approves or declines them.
4. **Changing visibility and join policy** on the edit form. A
   community that goes private is removed from the devices of those
   who are not members.

Left for later: `unlisted`, a public community kept out of search but
open to anyone with its link, see `docs/suggestions/communities.md`.
