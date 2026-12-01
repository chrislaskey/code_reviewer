-- Who acted for an event and why, see docs/design/suspensions.md:
-- source is user, staff or server; source_id the staff member;
-- source_reason account_delete, suspension or suspension_end. user_id
-- stays the person whose row it is.
ALTER TABLE app_events ADD COLUMN source text NOT NULL DEFAULT 'user';
ALTER TABLE app_events ADD COLUMN source_id uuid;
ALTER TABLE app_events ADD COLUMN source_reason text;
