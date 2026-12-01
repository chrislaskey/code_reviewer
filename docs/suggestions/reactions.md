# Reactions: later work

Ideas for reactions, not yet planned. See `docs/design/reactions.md`.

- **Leave the letters out of the picker.** The emoji catalog,
  `emojibase-data`, has the regional indicator letters A to Z. The
  picker shows them as boxed letters at the top. Leave out the
  `regional-indicator` subgroup, or show only flags.
- **Take back another's reaction from the sheet.** The list answers
  `permitted_ids.delete`, an admin's for anyone's, but the sheet shows
  no way to take back someone else's. A Remove beside each row of
  "who reacted" for an admin.
- **Quick reactions a community chooses.** With a list of emojis, the
  quick reactions are its first four. A community could choose them
  apart from the list.
- **Counts on the files grid.** File pages show reactions; the files
  index does not. `files_reactions` could count them beside each file,
  as a post's list does.
- **Post reactions on the Elixir backend.** The sample serves no posts,
  so none of their reactions. An app on Elixir with posts copies
  `files_reactions.ex`.
- **Tell the person reacted to.** A reaction to someone's post or file
  could notify them, through `core/src/notifications.rs`, with a limit
  in `core/limits.toml`.
- **Quote a comment to keep it.** Comments now go with their writer's
  membership. Quoting one in a reply would keep the words that matter
  when the writer leaves.
