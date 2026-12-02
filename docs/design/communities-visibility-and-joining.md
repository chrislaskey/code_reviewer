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
- **Only the server holds invites.** An invite carries a secret, its
  code, kept as its hash, and is mailed, as a sign-in code is. A device
  asks the server's API for them, as it does to delete an account. What
  an invite grants, the membership, is an event as every membership is.
- **An invite's link works for anyone signed in** who follows it, for
  seven days. Inviting the same email again sends a new code, and the
  old one stops working. The invites listed on the communities index
  are those to the person's account email.
- **Every invite is kept**, with who sent it, who accepted it, and when
  it was accepted or declined, so a list of those sent can be built.
- **Only admins invite**, `app:invites:create:community`.
- **Invites and join requests are limited**, so nobody floods an
  email or a community's admins: a day's invites per inviter and per
  email, and a day's requests per person and per community, cancelled
  ones included. See `limits.md`.
- **A join request is kept on the server too**, as an invite is.
  Approving one makes a membership for someone else, which no device
  event can do, so the server makes it, as accepting an invite does.
  Every request is kept, with who approved or declined it and when, or
  when its person cancelled it. A person has one request waiting per
  community at most; asking again answers the one waiting.
- **Admins answer requests**: `app:join_requests:list:community` to
  see those waiting, `app:join_requests:update:community` to approve or
  decline them.
- **Visibility and join policy change on the edit page**, together, as
  an admin's online write. Going private removes the community from the
  devices of those who are not members:
  - `made_private_global_sync_version` keeps the version at which it
    last went private.
  - A pull sends a non-member the community's row when it went private
    after their cursor, with its name and settings blanked. The device
    writes it, then its prune removes it, as they are not a member.
  - A community created private never went private, so no non-member's
    device is sent it, even in a first sync.
  - Going public again sends the whole row to everyone, as any change
    of a public community does.
- **Joining makes the community the current one**, so the person sees
  it at once. A member sees Current community on its row and its page,
  or Switch to, which makes it current. Leave is on the community's
  page only, and asks first.

## Build steps

1. **Visibility and join policy.** The two columns, their checks in
   `AcceptedCommunity`, and `visible_to!` in Rust and Elixir. The
   choice on the new community form: public and open, or private and
   invite only. Joining is refused unless the community is open, and
   Join is hidden. A private community is marked Private on the pages,
   and is pruned from a device that left it. A person's starting
   community is private. The backend protocol gains
   `communities/create`.
2. **Invites.** An admin invites an email from the community's page.
   The link is emailed, and expires. Following it signed out leads to
   sign-in with the email filled in; signed in, to join. Invites waiting
   for the person's email are shown on the communities index, to accept
   or decline.
3. **Join requests.** Public and request on the form. A person asks to
   join, sees that they asked, and may cancel. An admin sees the
   requests waiting on the community's page, and approves or declines
   each.
4. **Changing visibility and join policy** on the edit form. A
   community that goes private is removed from the devices of those
   who are not members.

All four steps are built.

Left for later: `unlisted`, a public community kept out of search but
open to anyone with its link, see `docs/suggestions/communities.md`.
