//! Following the active account's stream of updates, see
//! `docs/design/updates.md`: one task for as long as the app runs. Each
//! update starts a sync, whose `synced` event the pages already reload
//! on. Opening the stream again after it ended syncs once, for what was
//! missed. The stream is open only while an account is signed in,
//! online and not a local user's; every `CHECK_EVERY` it is closed when
//! that changed, or another account became active. A 401 or a 410
//! starts a sync, which signs out or removes the account as it does for
//! its own. A stream that would not open is tried again later, longer
//! each time; the half-minute sync is the net under it.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use tauri::{App, AppHandle, Manager};
use uuid::Uuid;

use app_core::app::users;
use app_core::services::web_server::UpdatesStream;
use app_core::sync::{self, SyncError};

use crate::device_accounts::DeviceAccounts;

/// How often an open stream checks it is still the one to hold, and a
/// closed one whether it may open.
const CHECK_EVERY: Duration = Duration::from_secs(10);
/// The waits before opening again a stream that failed, longest last.
const RETRY_AFTER: [Duration; 4] = [
    Duration::from_secs(1),
    Duration::from_secs(5),
    Duration::from_secs(30),
    Duration::from_secs(120),
];

/// Whether the app holds its stream of updates now, which the
/// background sync's interval depends on, see `sync`.
#[derive(Default)]
pub struct UpdatesStreamOpen(AtomicBool);

impl UpdatesStreamOpen {
    pub fn get(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }

    fn set(&self, open: bool) {
        self.0.store(open, Ordering::SeqCst);
    }
}

pub fn setup(app: &App) {
    app.manage(UpdatesStreamOpen::default());
    let app = app.handle().clone();
    tauri::async_runtime::spawn(async move { follow(&app).await });
}

/// Holds the stream of whichever account is active, for as long as the
/// app runs.
async fn follow(app: &AppHandle) {
    let mut failures = 0;
    let mut opened_before = false;
    loop {
        let Some((account_id, opened)) = open(app).await else {
            tokio::time::sleep(CHECK_EVERY).await;
            continue;
        };
        let mut stream = match opened {
            Ok(stream) => stream,
            Err(error) => {
                if matches!(error, SyncError::Unauthorized | SyncError::AccountDeleted) {
                    crate::sync::spawn(app.clone());
                }
                log::info!("the stream of updates did not open: {error}");
                tokio::time::sleep(RETRY_AFTER[failures.min(RETRY_AFTER.len() - 1)]).await;
                failures += 1;
                continue;
            }
        };
        failures = 0;
        if opened_before {
            crate::sync::spawn(app.clone());
        }
        opened_before = true;
        let open = app.state::<UpdatesStreamOpen>();
        open.set(true);
        let ended = read(app, account_id, &mut stream).await;
        open.set(false);
        match ended {
            Ok(()) => log::info!("the stream of updates ended"),
            Err(error) => {
                log::info!("the stream of updates was lost: {error}");
                tokio::time::sleep(RETRY_AFTER[0]).await;
            }
        }
    }
}

/// Opens the active account's stream: none when it may not have one.
async fn open(app: &AppHandle) -> Option<(Uuid, Result<UpdatesStream, SyncError>)> {
    let device = app.state::<DeviceAccounts>();
    let account_id = device.active_id().await?;
    let (deployment, transport) = device.active_with_transport().await.ok()?;
    let status = sync::status(&deployment).await.ok()?;
    if !status.signed_in || status.local || status.offline {
        return None;
    }
    let (_, token) = users::signed_in_with_token(&deployment).await.ok()?;
    Some((account_id, transport.updates_open(&token).await))
}

/// Syncs on each update, until the stream ends or is no longer the one
/// to hold.
async fn read(
    app: &AppHandle,
    account_id: Uuid,
    stream: &mut UpdatesStream,
) -> Result<(), SyncError> {
    let mut check = tokio::time::interval(CHECK_EVERY);
    check.tick().await;
    loop {
        tokio::select! {
            update = stream.next() => {
                if update?.is_none() {
                    return Ok(());
                }
                crate::sync::spawn(app.clone());
            }
            _ = check.tick() => {
                if !still_holds(app, account_id).await {
                    return Ok(());
                }
            }
        }
    }
}

/// Whether the account is still active, signed in and online.
async fn still_holds(app: &AppHandle, account_id: Uuid) -> bool {
    let device = app.state::<DeviceAccounts>();
    if device.active_id().await != Some(account_id) {
        return false;
    }
    let Ok(deployment) = device.active().await else {
        return false;
    };
    sync::status(&deployment)
        .await
        .is_ok_and(|status| status.signed_in && !status.local && !status.offline)
}
