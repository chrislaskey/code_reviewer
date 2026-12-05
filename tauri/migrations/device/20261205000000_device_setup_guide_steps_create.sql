-- What the person did with each step of the setup guide, see
-- src/device_accounts/setup_guide_steps.rs and docs/design/setup-guide.md:
-- a step done that has nothing to check, or skipped. A step of the device,
-- such as a permission, has no account; a step of an account on this
-- device names it, and goes when the account is removed. What a step's
-- own check can tell is never stored.
CREATE TABLE device_setup_guide_steps (
  account_id TEXT REFERENCES device_accounts (id) ON DELETE CASCADE,
  step TEXT NOT NULL,
  status TEXT NOT NULL,
  updated_at TEXT NOT NULL
);

CREATE UNIQUE INDEX device_setup_guide_steps_account_id_step
  ON device_setup_guide_steps (COALESCE(account_id, ''), step);
