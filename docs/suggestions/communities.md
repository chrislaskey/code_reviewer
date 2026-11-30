# Communities: what was left out

Built in the port of `phoenix/docs/design/multi-tenancy.md` (in the
history: `phoenix/` was removed after `f100d21`): communities,
memberships with join, leave and rejoin, a post in the communities its
owner chose, visibility, backfill and prune, see
`docs/design/offline-sync.md`. Left for later, on purpose:

- **A community's posts and members on its own page**, which shows
  only its name, Join or Leave, and a member's Edit and Delete today.
  `posts::list` already answers everything a user sees with each post's
  communities; a feed of one community is a filter on the
  same visibility predicate, and the members are the live memberships of
  the community, which a device holds once it is in it.
- **Roles beyond `member`.** `role` is a string column every row holds
  `member` in; `admin`, and whatever an admin may do, such as removing
  another member's post from the community, is an app's rule.
- **Who may edit or delete a community.** Any live member renames or
  deletes one today, `member` being the only role; there is no owner
  column. An app with admins narrows that to a role, in
  `communities::apply_in`, the one place both the server and a device
  check it. A community whose last member left can be changed by nobody
  until someone joins again.
- **Undoing a community's delete.** A delete takes every membership
  along at one moment, so reviving them would mirror a rejoin; nothing
  revives a community today.
- **Invites, what was left out.** An admin sees no list of the
  invites sent, though `app_invites` keeps each, with who sent and
  accepted it and when, so none is cancelled but by sending another.
  Old invites stay in `app_invites` until a purge removes them. Following
  an invite's link signed out leads to sign-in, then Home, not back to
  the invite: the invite is on the communities index when the email
  matches. The nav shows no count of invites waiting.
- **Join requests, what was left out.** Nobody is told of a request:
  no email to the admins, nor to the person once it is answered, and no
  count in the nav. A request carries no message from its person. The
  admins see no history of those answered, though `app_join_requests`
  keeps each.
- **Requests when a community goes private.** The requests waiting stay,
  and its admins may still approve them, though the people who asked no
  longer see the community until they are in it.
- **Unlisted communities.** A third visibility, `unlisted`: public to
  anyone with its link, but kept out of search. See
  `docs/design/communities-visibility-and-joining.md`.
- **A user's name or profile.** `app_users` holds an email; the pages
  show it as the author.
- **Registering, logging in, logging out, deleting an account.** Every
  deployment acts as the dev user, see "Who the user is" in
  `README.md`.
- **The event log on a device is kept forever.** Applied events are
  deleted from a device's queue, so only conflicts stay; the server's
  log grows with every write, and the purge removes only the events of
  rows that are gone.
- **An app without communities.** Communities are the template's
  sharing model, see `docs/design/template-and-apps.md`, so an app that
  has no use for them still runs through one. A setting that makes
  sign-up join every user to one shared community, and hides the
  community pages, would let such an app ignore them.
- **Searching communities by name.** The index shows the current
  community first, then All or My communities, with no search box. The
  only search built is the files index's (`docs/design/files-browsing.md`):
  one paged query in Rust, so the browser never filters. The header's
  community menu filters the person's own communities in the page
  instead. A search for every resource's index needs one pattern first:
  which indexes page, where the query runs, and how a filter such as
  "mine" joins it. Until then, My communities filters the loaded rows by
  their membership.
