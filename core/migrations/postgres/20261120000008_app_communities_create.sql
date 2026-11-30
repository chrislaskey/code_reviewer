-- Communities, see src/app/communities.rs: the soft boundary inside a
-- deployment, see docs/design/offline-sync.md. Any user creates one. Who
-- sees it and how they join is its visibility and join policy, see
-- docs/design/communities-visibility-and-joining.md. Its settings are
-- what its admins chose, see src/app/community_settings.rs.
-- made_private_global_sync_version is the version at which it last went
-- private, so a pull tells the devices that held it to remove it.
CREATE TABLE app_communities (
  id uuid PRIMARY KEY,
  name text NOT NULL,
  settings jsonb NOT NULL DEFAULT '{}',
  visibility text NOT NULL DEFAULT 'public',
  join_policy text NOT NULL DEFAULT 'open',
  made_private_global_sync_version bigint,
  inserted_at timestamptz NOT NULL,
  updated_at timestamptz NOT NULL,
  version bigint NOT NULL DEFAULT 0,
  global_sync_version BIGINT CHECK (global_sync_version > 0),
  deleted_at timestamptz,
  deleted_by_id uuid
);

CREATE INDEX app_communities_global_sync_version ON app_communities (global_sync_version);

-- Memberships, see src/app/memberships.rs: a user in a community, with a
-- role that is a string the app interprets. Leaving soft-deletes the
-- row; rejoining revives the same row, so the unique index is plain.
CREATE TABLE app_users_communities (
  id uuid PRIMARY KEY,
  user_id uuid NOT NULL REFERENCES app_users (id) ON DELETE CASCADE,
  community_id uuid NOT NULL REFERENCES app_communities (id) ON DELETE CASCADE,
  role text NOT NULL,
  inserted_at timestamptz NOT NULL,
  updated_at timestamptz NOT NULL,
  version bigint NOT NULL DEFAULT 0,
  global_sync_version BIGINT CHECK (global_sync_version > 0),
  deleted_at timestamptz,
  deleted_by_id uuid
);

CREATE UNIQUE INDEX app_users_communities_user_community ON app_users_communities (user_id, community_id);
CREATE INDEX app_users_communities_community_id ON app_users_communities (community_id);
CREATE INDEX app_users_communities_global_sync_version ON app_users_communities (global_sync_version);
