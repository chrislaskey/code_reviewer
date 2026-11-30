-- A person's roles on the server, outside any community, see
-- src/accounts/user_roles.rs: one row per account and role, such as
-- `ops_staff`. What each role holds is core/permissions.toml's
-- `user_roles`. Given from the server's command line, and synced to its
-- own user's devices only, `own` mode, so a device checks them as the
-- server does; a revoked role is a soft delete, so it reaches them. No
-- foreign key, since a device's accounts_users is empty, so an account's
-- deletion and the purge remove its rows themselves.
CREATE TABLE accounts_users_roles (
  id uuid PRIMARY KEY,
  user_id uuid NOT NULL,
  role text NOT NULL,
  inserted_at timestamptz NOT NULL,
  updated_at timestamptz NOT NULL,
  version bigint NOT NULL DEFAULT 0,
  global_sync_version BIGINT CHECK (global_sync_version > 0),
  deleted_at timestamptz,
  deleted_by_id uuid
);

CREATE UNIQUE INDEX accounts_users_roles_user_id_role ON accounts_users_roles (user_id, role);
CREATE INDEX accounts_users_roles_global_sync_version ON accounts_users_roles (global_sync_version);
