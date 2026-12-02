-- Invites to communities, see src/app/invites.rs: an email an admin
-- invited, with the code mailed to it, kept as its hash. Only the server
-- holds them, see docs/design/communities-visibility-and-joining.md.
-- Every invite is kept, with when it was accepted or declined, so an
-- admin can see those sent. Inviting the email again expires the last.
CREATE TABLE app_invites (
  id TEXT PRIMARY KEY NOT NULL,
  community_id TEXT NOT NULL REFERENCES app_communities (id) ON DELETE CASCADE,
  email TEXT NOT NULL,
  code_hash TEXT NOT NULL UNIQUE,
  created_by_id TEXT NOT NULL REFERENCES app_users (id) ON DELETE CASCADE,
  accepted_by_id TEXT REFERENCES app_users (id) ON DELETE CASCADE,
  expires_at TEXT NOT NULL,
  accepted_at TEXT,
  declined_at TEXT,
  inserted_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
);

CREATE INDEX app_invites_email ON app_invites (email);
CREATE INDEX app_invites_community_id ON app_invites (community_id);
