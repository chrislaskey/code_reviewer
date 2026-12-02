-- A comment's delete sets deleted_at, so the delete of a person's
-- content can be undone, see docs/design/suspensions.md; every read
-- skips a deleted comment, and the purge removes it after 90 days.
ALTER TABLE app_comments ADD COLUMN deleted_at timestamptz;
