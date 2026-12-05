//! The setup guide's stored progress, `device_setup_guide_steps` in
//! `device.db`, see `app_core::setup_guide`: each step the person marked
//! done or skipped. A step of the device is stored with no account, so it
//! holds for every account and before any; a step of an account is
//! stored with the active account's id, and goes when the account is
//! removed from the device.

use chrono::{DateTime, Utc};
use uuid::fmt::Hyphenated;

use app_core::deployment::now;
use app_core::setup_guide::{Progress, Scope, StoredStatus, StoredStep};

use super::{DeviceAccounts, DeviceAccountsError};

#[derive(sqlx::FromRow)]
struct Row {
    account_id: Option<Hyphenated>,
    step: String,
    status: String,
    updated_at: DateTime<Utc>,
}

fn status_text(status: StoredStatus) -> &'static str {
    match status {
        StoredStatus::Done => "done",
        StoredStatus::Skipped => "skipped",
    }
}

fn status_of(text: &str) -> Option<StoredStatus> {
    match text {
        "done" => Some(StoredStatus::Done),
        "skipped" => Some(StoredStatus::Skipped),
        _ => None,
    }
}

impl DeviceAccounts {
    /// The progress of the device's steps, and of the active account's,
    /// if any.
    pub async fn setup_guide_progress(&self) -> Result<Progress, DeviceAccountsError> {
        let account_id = self.active_id().await.map(Hyphenated::from);
        let rows: Vec<Row> = sqlx::query_as(
            "SELECT account_id, step, status, updated_at FROM device_setup_guide_steps
             WHERE account_id IS NULL OR account_id = $1",
        )
        .bind(account_id)
        .fetch_all(&self.list)
        .await?;
        let mut progress = Progress::default();
        for row in rows {
            let Some(status) = status_of(&row.status) else {
                continue;
            };
            let stored = StoredStep {
                status,
                updated_at: row.updated_at,
            };
            match row.account_id {
                None => progress.device.insert(row.step, stored),
                Some(_) => progress.account.insert(row.step, stored),
            };
        }
        Ok(progress)
    }

    /// Stores what the person did with a step: of the device, or of the
    /// active account.
    pub async fn setup_guide_step_update(
        &self,
        step: &str,
        scope: Scope,
        status: StoredStatus,
    ) -> Result<(), DeviceAccountsError> {
        let account_id = match scope {
            Scope::Device => None,
            Scope::Account => Some(Hyphenated::from(
                self.active_id()
                    .await
                    .ok_or(DeviceAccountsError::NobodyActive)?,
            )),
        };
        let mut tx = self.list.begin().await?;
        sqlx::query(
            "DELETE FROM device_setup_guide_steps
             WHERE COALESCE(account_id, '') = COALESCE($1, '') AND step = $2",
        )
        .bind(account_id)
        .bind(step)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "INSERT INTO device_setup_guide_steps (account_id, step, status, updated_at)
             VALUES ($1, $2, $3, $4)",
        )
        .bind(account_id)
        .bind(step)
        .bind(status_text(status))
        .bind(now())
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::SERVER_URL;
    use super::*;
    use app_core::database::Database;
    use app_core::deployment::{Deployment, Role};
    use app_core::services::web_server::InProcess;

    #[tokio::test]
    async fn setup_guide_steps_by_device_and_by_account() {
        let directory = tempfile::tempdir().expect("a directory");
        let device = DeviceAccounts::open(directory.path(), SERVER_URL)
            .await
            .expect("opened");

        device
            .setup_guide_step_update("welcome", Scope::Device, StoredStatus::Done)
            .await
            .expect("stored before any account");
        let error = device
            .setup_guide_step_update("theme", Scope::Account, StoredStatus::Skipped)
            .await
            .expect_err("no account yet");
        assert!(matches!(error, DeviceAccountsError::NobodyActive));

        device.local_user_create("Laptop").await.expect("skipped");
        device
            .setup_guide_step_update("theme", Scope::Account, StoredStatus::Skipped)
            .await
            .expect("stored for the account");
        device
            .setup_guide_step_update("welcome", Scope::Device, StoredStatus::Skipped)
            .await
            .expect("stored again");

        let progress = device.setup_guide_progress().await.expect("read");
        assert_eq!(progress.device.len(), 1);
        assert_eq!(progress.device["welcome"].status, StoredStatus::Skipped);
        assert_eq!(progress.account.len(), 1);
        assert_eq!(progress.account["theme"].status, StoredStatus::Skipped);

        let id = device.active_id().await.expect("active");
        device.deactivate().await.expect("deactivated");
        let progress = device.setup_guide_progress().await.expect("read");
        assert!(progress.account.is_empty(), "only the active account's");
        assert_eq!(progress.device.len(), 1);

        let database = Database::open_sqlite_in_memory()
            .await
            .expect("an in-memory database");
        let server = Deployment::new(database, Role::Server);
        device
            .remove(&InProcess { server: &server }, id, true)
            .await
            .expect("removed");
        let count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM device_setup_guide_steps WHERE account_id IS NOT NULL",
        )
        .fetch_one(&device.list)
        .await
        .expect("counted");
        assert_eq!(count, 0, "an account's steps go with it");
    }
}
