# Search: finding a resource's rows on its index

How an index page finds rows by name and by filters, a page at a time,
for any resource. Files were built first, see `files-browsing.md`;
communities follow. This is the pattern a new resource follows too, with
the checklist below.

## Decisions

- **One query, in Rust, run where the data is.** A resource's
  `list(deployment, user, &<Resource>Filter)` runs against the device's
  SQLite for a resource the device holds (an `offline` one, see
  `sync-modes.md`), so it works offline, and against the server's
  database on the web. A remote backend is asked the same filter. The
  pages never filter or sort rows themselves: a filter is a field of the
  struct and a condition in the SQL.
- **A filter is a typed struct per resource**, with the search's fields,
  then `offset` and `limit`. There is no query language and no generic
  filter: each resource's struct says what it filters on.
- **The answer is `{total, rows}`**, `helpers::search::Found`: how many
  rows pass in all, and the page asked for. A route that answers which
  rows the person may act on adds `permitted_ids`, as
  `permissions::ListedFound`.
- **Pages by offset**, at most `helpers::search::MAX_LIMIT` rows at
  once. A page jumps to a position, and a sync starts the pages over.
- **The name matches when it contains the text, in any case.** No
  wildcards: a `%` or `_` typed is looked for as itself. The match is
  one macro per database, `name_contains_sqlite!` and
  `name_contains_postgres!`. SQLite folds the case of ASCII letters
  only, Postgres of every letter.
- **Each resource has a stable order**, with `id` last to break ties:
  files newest first, communities by name.
- **The SQL stays explicit per resource.** Each filter is a condition
  written for SQLite and for Postgres, and the shared parts are the
  name match and the limit, not a query builder.
- **The page searches after a pause in typing**, `searchWaitMs`: 50 ms
  in the app, a local read, and 200 ms on the web, a request. An answer
  to an older search is dropped.
- **A list shows the first page and loads more** with a button, through
  `PagedSearch` (`svelte/src/lib/paged_search.svelte.js`). Drawing only
  the rows on screen is for a resource with tens of thousands of rows,
  as the files grid is (`TileGrid`), not part of the pattern.
- **A quick switcher is not a search.** The header's community menu
  filters the person's own communities as they type, and never shows
  others: finding a community to join is the communities index's.

## Adding search to a resource

1. **Core**: a `<Resource>Filter` with its fields and `offset` and
   `limit`, in the resource's `app/` module, and `list` taking it,
   checking the limit with `helpers::search::checked_limit`, and
   answering `Found<Row>`. Keep an unfiltered `list_all` if other code
   needs every row. A resource in communities has a required
   `community_id` in its filter, see `communities-boundary.md`.
2. **Data**: one search function per adapter in `data/<table>/`, a
   `COUNT(*)` and a page with `LIMIT` and `OFFSET`, each under the
   table's `visible_to!`, the name matched with the dialect's macro.
3. **Remote backend**: the same filter in the protocol's
   `<resource>/list`, answering `{total, rows}`, see
   `backend-protocol.md`, and in `core_elixir/` when the sample serves
   the resource.
4. **Route**: `GET /api/<resource>?name=…&offset=…&limit=…`, its other
   filters as query parameters, answering `Found`, or `ListedFound`
   with `permitted_ids`.
5. **Command**: `<resource>_list` taking the filter struct.
6. **Pages**: `<resource>List(filter)` in both files of
   `svelte/src/lib/core/`; on the index, an `Input` of type search, the
   filters as buttons or a select, `PagedSearch` over the list, and a
   search after `searchWaitMs`.
7. **Tests**, each on both databases: a part of the name matches, in
   any case; `%` and `_` match only themselves; the total and the pages
   by offset and limit; a row the person does not see is never found;
   each of the resource's filters; a limit over the maximum refused.

## Build steps

1. **The shared pieces**, from files, with no change to what files do:
   `helpers::search` (`Found`, `MAX_LIMIT`, `checked_limit`, the name
   macros), `PagedSearch` over `{total, rows}`, and `searchWaitMs`.
2. **Communities**: `CommunityFilter { name, membership, offset, limit
   }`, `membership` all or mine; the index's search box and its All and
   My communities in the query; the pages that want the person's own
   communities ask for them so: the header's menu, and the post and
   file forms' community choices.
3. **Pointers**: `AGENTS.md` names this document beside adding an app
   feature.

All three steps are built.

Left for later: discovering communities on the server alone, for a
deployment of many public ones, see "Large public communities" in
`docs/suggestions/sync-modes.md`.
