-- Invites to communities, see src/app/invites.rs: an email an admin
-- invited, with the code mailed to it, kept as its hash. Only the server
-- holds them, see docs/design/communities-visibility-and-joining.md.
-- Every invite is kept, with when it was accepted or declined, so an
-- admin can see those sent. Inviting the email again expires the last.
CREATE TABLE app_invites (
  id uuid PRIMARY KEY,
  community_id uuid NOT NULL REFERENCES app_communities (id) ON DELETE CASCADE,
  email text NOT NULL,
  code_hash text NOT NULL UNIQUE,
  created_by_id uuid NOT NULL REFERENCES app_users (id) ON DELETE CASCADE,
  accepted_by_id uuid REFERENCES app_users (id) ON DELETE CASCADE,
  expires_at timestamptz NOT NULL,
  accepted_at timestamptz,
  declined_at timestamptz,
  inserted_at timestamptz NOT NULL,
  updated_at timestamptz NOT NULL
);

CREATE INDEX app_invites_email ON app_invites (email);
CREATE INDEX app_invites_community_id ON app_invites (community_id);
