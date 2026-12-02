-- How far the notifications' logger has read the change log,
-- app_sync_changes, see src/notifications/changes_logger.rs and
-- docs/design/notifications.md: one row, `last_read_version`, the global
-- sync version of the last change it read. Empty until it first runs,
-- when it starts at the newest change, so a new server notifies nobody
-- of its past.
CREATE TABLE app_notifications_cursor (
  id INTEGER PRIMARY KEY NOT NULL,
  last_read_version BIGINT
);

INSERT INTO app_notifications_cursor (id) VALUES (1);
