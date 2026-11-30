-- A person's roles on the server, outside any community, see
-- src/accounts/user_roles.rs: one row per account and role, such as
-- `ops_staff`. What each role holds is core/permissions.toml's
-- `user_roles`. Server only: it never syncs.
CREATE TABLE accounts_users_roles (
  user_id uuid NOT NULL REFERENCES accounts_users (id) ON DELETE CASCADE,
  role text NOT NULL,
  inserted_at timestamptz NOT NULL,
  PRIMARY KEY (user_id, role)
);
