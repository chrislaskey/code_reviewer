-- Requests to join a community whose join policy is `request`, see
-- src/app/join_requests.rs: a person asked, and an admin approves or
-- declines. Only the server holds them, see
-- docs/design/communities-visibility-and-joining.md. Every request is
-- kept, with who answered it and when, or when its person cancelled it.
CREATE TABLE app_join_requests (
  id uuid PRIMARY KEY,
  community_id uuid NOT NULL REFERENCES app_communities (id) ON DELETE CASCADE,
  user_id uuid NOT NULL REFERENCES app_users (id) ON DELETE CASCADE,
  approved_by_id uuid REFERENCES app_users (id) ON DELETE CASCADE,
  approved_at timestamptz,
  declined_by_id uuid REFERENCES app_users (id) ON DELETE CASCADE,
  declined_at timestamptz,
  cancelled_at timestamptz,
  inserted_at timestamptz NOT NULL,
  updated_at timestamptz NOT NULL
);

CREATE INDEX app_join_requests_community_id ON app_join_requests (community_id);
CREATE INDEX app_join_requests_user_id ON app_join_requests (user_id);
