-- A person's reaction to a file in a community, see
-- docs/design/reactions.md: an emoji or a file of the community, exactly
-- one, checked by the app. It is given under the person's membership and
-- goes with it. `reaction_file_id`, a file given as the reaction, has no
-- foreign key: a device may get a reaction before that file. Taking a
-- reaction back soft-deletes the row; giving it again revives the same
-- row, so the unique indexes are plain but for the column left empty.
CREATE TABLE app_files_reactions (
  id TEXT PRIMARY KEY NOT NULL,
  file_id TEXT NOT NULL REFERENCES app_files (id) ON DELETE CASCADE,
  community_id TEXT NOT NULL REFERENCES app_communities (id) ON DELETE CASCADE,
  user_id TEXT NOT NULL REFERENCES app_users (id) ON DELETE CASCADE,
  users_communities_id TEXT NOT NULL REFERENCES app_users_communities (id) ON DELETE CASCADE,
  emoji TEXT,
  reaction_file_id TEXT,
  inserted_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  version INTEGER NOT NULL DEFAULT 0,
  global_sync_version INTEGER CHECK (global_sync_version > 0),
  deleted_at TEXT,
  deleted_by_id TEXT
);

CREATE UNIQUE INDEX app_files_reactions_emoji ON app_files_reactions (file_id, community_id, user_id, emoji) WHERE emoji IS NOT NULL;
CREATE UNIQUE INDEX app_files_reactions_reaction_file ON app_files_reactions (file_id, community_id, user_id, reaction_file_id) WHERE reaction_file_id IS NOT NULL;
CREATE INDEX app_files_reactions_community_id ON app_files_reactions (community_id);
CREATE INDEX app_files_reactions_user_id ON app_files_reactions (user_id);
CREATE INDEX app_files_reactions_users_communities_id ON app_files_reactions (users_communities_id);
CREATE INDEX app_files_reactions_global_sync_version ON app_files_reactions (global_sync_version);
