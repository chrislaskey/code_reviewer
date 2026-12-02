-- Comments on posts, see src/app/comments.rs: an online table, which no
-- device holds, see docs/design/sync-modes.md. It keeps `version`, for a
-- change made from a stale copy, and none of the other sync columns. A
-- delete removes the row.
CREATE TABLE app_comments (
  id uuid PRIMARY KEY,
  post_id uuid NOT NULL REFERENCES app_posts (id) ON DELETE CASCADE,
  user_id uuid NOT NULL REFERENCES app_users (id) ON DELETE CASCADE,
  body text NOT NULL,
  inserted_at timestamptz NOT NULL,
  updated_at timestamptz NOT NULL,
  version bigint NOT NULL DEFAULT 1
);

CREATE INDEX app_comments_post_id_inserted_at ON app_comments (post_id, inserted_at);
CREATE INDEX app_comments_user_id ON app_comments (user_id);
