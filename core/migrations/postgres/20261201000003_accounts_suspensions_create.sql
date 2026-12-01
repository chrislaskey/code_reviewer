-- Suspensions, see src/accounts/suspensions.rs and
-- docs/design/suspensions.md: one row per suspension, so a person's
-- history shows. A row with no ended_at is live, one a person at most,
-- which the code checks. user_id has no foreign key, so the history
-- outlives the account; email is theirs at the time. account_deleted_at
-- is set when staff delete the account and block its email: the row
-- stays live, so the email cannot sign up again until it ends.
CREATE TABLE accounts_suspensions (
  id uuid PRIMARY KEY,
  user_id uuid NOT NULL,
  email text NOT NULL,
  reason text NOT NULL,
  notes text,
  source text NOT NULL,
  created_by_id uuid,
  ended_at timestamptz,
  ended_by_id uuid,
  end_notes text,
  account_deleted_at timestamptz,
  account_deleted_by_id uuid,
  inserted_at timestamptz NOT NULL,
  updated_at timestamptz NOT NULL
);

CREATE INDEX accounts_suspensions_user_id ON accounts_suspensions (user_id);
CREATE INDEX accounts_suspensions_email ON accounts_suspensions (email);
