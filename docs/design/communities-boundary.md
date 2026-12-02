# Communities are the boundary

A community is a tenant. What is in one community is shown in that
community only. Nothing from two communities is shown together, unless
a named function says it crosses on purpose. This page is the rule,
where each layer keeps it, and how a new resource follows it.

## The rule

- **The current community is where a person reads and writes.** A list
  shows what is in it. A new post, file, reaction or comment goes in it.
  It is chosen per device, or per browser on the web, see
  `core/src/app/current_community.rs`.
- **A resource is in one community at least.** A post or a file chosen
  in none is refused: `PostError::NoCommunity`, and files' "needs a
  community". A person always has one: sign-up makes their private
  community, Personal. On a server with a single community, the forms
  show no choice and put it there.
- **A person sees a resource only in their own communities.** A post
  names only the communities the viewer is a live member of. Their own
  post in none of them is not found, as anyone's is.
- **Visibility is membership.** A community the person is not a live
  member of shows them nothing, even when they name it.

## Where each layer keeps it

**The data layer filters, with the community optional.** A table's
module under `core/src/data/` takes the community as a filter, applied
in SQL:

- `app_posts::Filter::VisibleTo { user_id, community_id }`
- `app_files::search(tx, user_id, community_id, ..)`
- the reactions tables' `*VisibleTo { .., community_id }`
- `app_comments::list_of_post_visible_to(.., community_id)`

With `Some`, the SQL keeps the rows in that community, which must be
one of the user's. With `None`, it keeps every community of the user's,
for the work that needs that: the sync, the personal feed and counting.

**The application layer requires it.** A function under
`core/src/app/` that a page calls takes a `community_id: Uuid`, so a
page cannot forget it: `posts::list`, `FileFilter.community_id`,
`posts_reactions::list`, `files_reactions::list`, `comments::list`. Its
route takes `?community_id=`, its command a `community_id`.

**The pages pass the current community.** An index asks for its id with
`currentCommunityIdGet()`. A post's or a file's page opened from
elsewhere, such as the personal feed, switches to the item's first
community of the person's when the current one is not among them,
`currentCommunityUpdateToOneOf()`, and says so. A reaction or a comment
is given in the current community.

## What crosses, on purpose

- **The personal feed**, the email digest and the pushes. They are
  about the person: other people's actions on what they made, in any of
  their communities. Each item names its community, `community_name`,
  and opening it switches there.
- **The sync.** A device holds every community the person is in, so it
  works offline and switches at once.
- **Counting a post's reactions in each of its communities**, for the
  posts list, `ReactionCountsInCommunity`. The page draws the current
  community's.

A new crossing is a function of its own, named for what it does, such
as an author's view of a post's reactions everywhere. It is never a
community left out of a call.

## A new resource

1. Its rows are in communities through a link table, as
   `app_posts_communities` is, or have a `community_id`, as reactions
   and comments do. Creating one in none is refused.
2. Its data module's list takes `community_id: Option<Uuid>`, applied
   in SQL, and keeps to the user's live memberships.
3. Its `core/src/app/` list takes `community_id: Uuid`, and so do its
   route and command.
4. Its index passes `currentCommunityIdGet()`. Its show page switches
   with `currentCommunityUpdateToOneOf()`.
5. A test shows that another community's rows are not listed, and that
   a community the user is not in lists nothing.
