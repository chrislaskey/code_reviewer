# Multi-app: suggestions

Not built, to discuss first:

- Deleting an account: `accounts_users.deleted_at` is there for it, and
  the partial index frees the email, but nothing sets it yet.
- Permissions per ops tool, once ops has tools, see
  `docs/design/permissions.md`.
- `app_web accounts users roles list <email>`.
