-- A comment is written in a community, under its writer's membership,
-- and goes with it, as a reaction does, see docs/design/reactions.md:
-- members of the community see it while the post is in it. The table is
-- made again with the two columns; the template's comments are dropped.
DROP TABLE app_comments;

CREATE TABLE app_comments (
  id uuid PRIMARY KEY,
  post_id uuid NOT NULL REFERENCES app_posts (id) ON DELETE CASCADE,
  community_id uuid NOT NULL REFERENCES app_communities (id) ON DELETE CASCADE,
  user_id uuid NOT NULL REFERENCES app_users (id) ON DELETE CASCADE,
  users_communities_id uuid NOT NULL REFERENCES app_users_communities (id) ON DELETE CASCADE,
  body text NOT NULL,
  inserted_at timestamptz NOT NULL,
  updated_at timestamptz NOT NULL,
  version bigint NOT NULL DEFAULT 1,
  deleted_at timestamptz
);

CREATE INDEX app_comments_post_id_inserted_at ON app_comments (post_id, inserted_at);
CREATE INDEX app_comments_community_id ON app_comments (community_id);
CREATE INDEX app_comments_user_id ON app_comments (user_id);
CREATE INDEX app_comments_users_communities_id ON app_comments (users_communities_id);
