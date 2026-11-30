-- The grants of the products a person holds, see
-- src/accounts/user_product_grants.rs: one row per account and grant,
-- such as `single_user_subscription`. What each grant gives is
-- core/entitlements.toml's, see docs/design/entitlements.md. Written by
-- the server from its copy of the stores, and synced to its own user's
-- devices only, `own` mode, so a device checks entitlements as the server
-- does. `ends_at` is a plan's period end, which a device trusts offline
-- until then; none for a one-time purchase. A grant no longer held is a
-- soft delete, so it reaches the devices. No foreign key, since a
-- device's accounts_users is empty, so an account's deletion and the
-- purge remove its rows themselves.
CREATE TABLE accounts_users_product_grants (
  id uuid PRIMARY KEY,
  user_id uuid NOT NULL,
  product_grant text NOT NULL,
  ends_at timestamptz,
  inserted_at timestamptz NOT NULL,
  updated_at timestamptz NOT NULL,
  version bigint NOT NULL DEFAULT 0,
  global_sync_version BIGINT CHECK (global_sync_version > 0),
  deleted_at timestamptz,
  deleted_by_id uuid
);

CREATE UNIQUE INDEX accounts_users_product_grants_user_id_product_grant ON accounts_users_product_grants (user_id, product_grant);
CREATE INDEX accounts_users_product_grants_global_sync_version ON accounts_users_product_grants (global_sync_version);
