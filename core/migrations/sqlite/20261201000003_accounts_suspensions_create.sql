-- Suspensions, see src/accounts/suspensions.rs and
-- docs/design/suspensions.md: one row per suspension, so a person's
-- history shows. A row with no ended_at is live, one a person at most,
-- which the code checks. user_id has no foreign key, so the history
-- outlives the account; email is theirs at the time. account_deleted_at
-- is set when staff delete the account and block its email: the row
-- stays live, so the email cannot sign up again until it ends.
CREATE TABLE accounts_suspensions (
  id TEXT PRIMARY KEY NOT NULL,
  user_id TEXT NOT NULL,
  email TEXT NOT NULL,
  reason TEXT NOT NULL,
  notes TEXT,
  source TEXT NOT NULL,
  created_by_id TEXT,
  ended_at TEXT,
  ended_by_id TEXT,
  end_notes TEXT,
  account_deleted_at TEXT,
  account_deleted_by_id TEXT,
  inserted_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
);

CREATE INDEX accounts_suspensions_user_id ON accounts_suspensions (user_id);
CREATE INDEX accounts_suspensions_email ON accounts_suspensions (email);
