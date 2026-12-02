-- The log of every notification the server sends, see
-- src/notifications.rs and docs/design/limits.md: which kind, on which
-- channel, to whom, the address of an email and the person of a push,
-- who caused it and what it is about, and whether it was sent, or
-- suppressed by a limit, or skipped. The limits count it. Only the
-- server holds it, and keeps a row for `notifications::KEPT_FOR`. The
-- ids have no foreign keys, so the row outlives a deleted account until
-- then.
CREATE TABLE app_notifications (
  id TEXT PRIMARY KEY NOT NULL,
  kind TEXT NOT NULL,
  channel TEXT NOT NULL,
  recipient TEXT,
  user_id TEXT,
  actor_id TEXT,
  subject_id TEXT,
  outcome TEXT NOT NULL,
  inserted_at TEXT NOT NULL
);

CREATE INDEX app_notifications_recipient ON app_notifications (recipient, inserted_at);
CREATE INDEX app_notifications_user_id ON app_notifications (user_id, inserted_at);
CREATE INDEX app_notifications_actor_id ON app_notifications (actor_id, inserted_at);
CREATE INDEX app_notifications_inserted_at ON app_notifications (inserted_at);
