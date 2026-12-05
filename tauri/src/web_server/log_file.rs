//! The log of the app and its server: `server.log` in the app's log
//! folder, since an app opened from Finder has no terminal. The server
//! logs with `tracing` and the app with `log`, which the subscriber
//! takes too.

use std::fs::OpenOptions;
use std::sync::Mutex;

use tauri::{AppHandle, Manager};

const FILTER: &str = "app_tauri_lib=info,app_web=info,app_core=info,tower_http=info";

/// Sends the logs to the file from now on.
pub fn open(app: &AppHandle) -> Result<(), String> {
    let directory = app
        .path()
        .app_log_dir()
        .map_err(|error| error.to_string())?;
    std::fs::create_dir_all(&directory)
        .map_err(|error| format!("{}: {error}", directory.display()))?;
    let path = directory.join("server.log");
    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .map_err(|error| format!("{}: {error}", path.display()))?;
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::new(FILTER))
        .with_ansi(false)
        .with_writer(Mutex::new(file))
        .try_init()
        .map_err(|error| error.to_string())
}
