# Template update to 3b79aca, December 2026

Status: steps 1 to 5 and step 6's checks done 2026-12-02; the run waits for the merge into `main`, branch `cr-Templateupdate`.

## Goal

Merge Starter Pack `main` through `3b79aca` (72 commits, 35 changelog
entries, 2026-11-29 to 2026-12-01) into Code Reviewer. Make only the
changes the update requires. No new features, and no rewrites: existing
code keeps its shape, copied and changed where it must move.

## What applies

Most of the changelog's required steps are for an app that kept posts or
files, runs its own backend, or has its own synced tables. Code
Reviewer has none of these. Its own code (sessions, reviews, traces,
analysis, groups, avatars) uses none of the changed APIs.

What does apply:

- The merge's conflicts: about 26 by hand, besides the deleted examples
  `bin/framework update` keeps deleted.
- The examples the update adds to posts and files: comments, post and
  file reactions, and their feed and notification kinds.
- Server settings are flattened: `features.rs` goes, its keys move into
  `server_settings.rs`, and `SERVER_SETTINGS` loses `features`.
- New synced tables in the seam: user roles and product grants.
- Staff are a user role: the nav reads `permissions`, not `is_staff`.
- iPhone push: the template now has it. It becomes the base, and Code
  Reviewer's bells sit on it (step 5).
- Migrations changed in place: `bin/reset`, then the account and its
  `ops_staff` role again.

## Decisions, 2026-12-02

- **Push**: the template's push is the foundation: its token table
  (`accounts_push_tokens`, one row per sign-in), its sender
  (`services::push`, `APPLE_PUSH_*`) and its token registration in the
  app. The bells stay Code Reviewer's own, layered on top. The build may
  break between steps while this moves.
- **Feed**: the feeds have no kinds once posts and files are gone, so
  the Feed tab is left out of the nav. The feed code stays.
- **core_elixir/** stays, merged as it comes, for now.
- Migrations may be edited in place: nothing is deployed.

## Steps

Each step is one commit.

1. **This plan.**
2. **The merge.** `bin/framework update`, conflicts resolved: keep Code
   Reviewer's lines and the template's new framework lines, drop every
   posts, files, comments and reactions line. Cargo manifests take both
   sides' dependencies and features, with one
   `tauri-plugin-notifications`. Lock files regenerated, translations
   regenerated.
3. **The examples the update adds.** Delete comments, post reactions and
   file reactions (core, data, migrations, axum, tauri, pages), as
   `docs/design/examples-delete.md` says. Empty their lines from
   `feeds_kinds.rs`, `notifications_kinds.rs`, `online_tables.rs`,
   `feeds_kinds.js` and `core/permissions.toml`.
4. **The changelog's steps.** Server settings flattened (`.env`,
   `.env.example`). Synced tables listed. Nav: `permissions` for Ops, no
   Feed tab. Anything else the changelog requires that the build or
   tests show. Done: `core/permissions.toml` keeps three example
   permissions that framework code still names (see Notes for the
   template). The main checkout's `.env` is flattened at the merge into
   `main`, not before: the build on `main` still reads `features`.
5. **Push on the template's base.** The phone registers its token through
   the template (`accounts::push_tokens`, `PUT
   /api/accounts/current/push-token`), replacing
   `apple_push_registration.rs` and the sessions' push-token route. A
   bell's device is the sign-in its token belongs to, so the finished
   sessions watcher finds the phones in `accounts_push_tokens` and sends
   through `services::push`. Code Reviewer's own sender
   (`services/apple_push.rs`) and `apple_push_tokens.json` go. The APNs
   key moves to `APPLE_PUSH_*` in `.env`. Desktop notifications and the
   waiting list stay as they are.
6. **Checks and a run.** `bin/lint`, `cargo test --workspace
   --all-targets`, `cargo audit`, iOS clippy
   (`IPHONEOS_DEPLOYMENT_TARGET=15.0`). Done: all pass, except
   `core_elixir`'s `mix` steps of `bin/lint`, which fail on Hex's sign-in
   as before. The Spanish catalogs are main's and the template's
   together, regenerated. Left for after the merge into `main`:
   `bin/reset`, the account and its `ops_staff` role again, then the
   desktop app and the phone: sessions, bells and pushes, communities,
   ops.

## Notes for the template

Sent to the template as
`docs/suggestions/framework-update-findings-code-reviewer-2026-12.md`
in `starter_pack`, with more detail.


- `axum/` and `tauri/`'s `posts_reactions.rs` and `files_reactions.rs`
  are missing from `examples` in `framework.toml`.
- `bin/framework update` builds `framework_check` to keep an app's
  deleted examples deleted, but the build fails while `Cargo.toml` files
  conflict, so it kept none; they were `git rm`-ed by hand.
- `axum/src/tests/ops.rs`, a framework file, asserts `ops_staff` holds
  `app:posts:delete:all`, and `core_elixir`'s file reactions name
  `app:files_reactions:delete` and `:community`; the permissions test
  fails when an app deletes them with the examples.
- At the merge into `main`: rewrite `SERVER_SETTINGS` in the main
  checkout's `.env` without `features`, and add `APPLE_PUSH_*`.
