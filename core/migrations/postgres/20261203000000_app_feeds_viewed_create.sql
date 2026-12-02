-- How far a person has seen each of their feeds, see
-- docs/design/feeds.md: one row per user and feed, synced to the
-- person's own devices. `viewed_until` only moves forward. A community's
-- feed names its community; the other feeds leave it empty, so each
-- unique index is partial. `community_id` has no foreign key: a device
-- prunes a private community it left, and may pull a marker before its
-- community.
CREATE TABLE app_feeds_viewed (
  id uuid PRIMARY KEY,
  user_id uuid NOT NULL REFERENCES app_users (id) ON DELETE CASCADE,
  feed text NOT NULL,
  community_id uuid,
  viewed_until timestamptz NOT NULL,
  inserted_at timestamptz NOT NULL,
  updated_at timestamptz NOT NULL,
  version bigint NOT NULL DEFAULT 0,
  global_sync_version BIGINT CHECK (global_sync_version > 0),
  deleted_at timestamptz,
  deleted_by_id uuid
);

CREATE UNIQUE INDEX app_feeds_viewed_community ON app_feeds_viewed (user_id, feed, community_id) WHERE community_id IS NOT NULL;
CREATE UNIQUE INDEX app_feeds_viewed_no_community ON app_feeds_viewed (user_id, feed) WHERE community_id IS NULL;
CREATE INDEX app_feeds_viewed_global_sync_version ON app_feeds_viewed (global_sync_version);
