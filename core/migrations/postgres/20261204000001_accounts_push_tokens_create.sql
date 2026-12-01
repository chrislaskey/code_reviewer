-- The phones the server pushes notifications to, see
-- src/accounts/push_tokens.rs and docs/design/notifications.md: one row
-- per phone's token, kept under the app's sign-in that gave it, so a
-- sign-out, a suspension or an account's delete takes it. `platform` is
-- `apple`, later `google`; `environment` is the push service's the
-- app's build uses, `production` or `sandbox`. Only the server uses it.
CREATE TABLE accounts_push_tokens (
  id uuid PRIMARY KEY,
  user_id uuid NOT NULL REFERENCES accounts_users (id) ON DELETE CASCADE,
  accounts_token_id uuid NOT NULL REFERENCES accounts_tokens (id) ON DELETE CASCADE,
  platform text NOT NULL,
  environment text NOT NULL,
  token text NOT NULL UNIQUE,
  inserted_at timestamptz NOT NULL,
  updated_at timestamptz NOT NULL
);

CREATE INDEX accounts_push_tokens_user_id ON accounts_push_tokens (user_id);
CREATE INDEX accounts_push_tokens_accounts_token_id ON accounts_push_tokens (accounts_token_id);
