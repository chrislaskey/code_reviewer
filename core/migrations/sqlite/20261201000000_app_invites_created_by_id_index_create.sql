-- Invites by who sent them, which `app::limits` counts, see
-- docs/design/limits.md.
CREATE INDEX app_invites_created_by_id ON app_invites (created_by_id);
