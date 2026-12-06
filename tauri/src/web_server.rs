//! The web server the desktop app runs while it is open, with the
//! `server` feature: Arc's Developer ID build for macOS. It starts in
//! `setup` and stops when the app quits. The app reaches it over HTTP on
//! `127.0.0.1`, as the phone and the browser do, see
//! `docs/plans/desktop-runs-web-server.md`.
//!
//! Its settings are `server.toml` in the app's data folder, written with
//! the port when missing, see `settings_file`, and never the
//! environment: an app opened from a terminal would take that shell's
//! `PORT` or `DATABASE_URL`. The app sets what only it knows over the
//! file: the database under `server/` in its data folder and, in a
//! bundle, the pages in its Resources. A debug build's data folder is
//! `dev/`, see `dev_directories`. Its log, and the app's, go to
//! `server.log` in the app's log folder, see `log_file`. A phone
//! reaches it through `tailscale serve`, turned on while the app runs,
//! see `tailscale`.

mod log_file;
mod settings_file;
pub mod tailscale;

use std::net::{Ipv4Addr, SocketAddr};
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

use app_web::settings::Settings;
use app_web::{RunningServer, ServerConfig};
use tauri::{App, AppHandle, Emitter, Manager};
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};

use crate::web_server::tailscale::{TailscaleServe, TailscaleUnavailable};

/// How long a quit waits for the server's open requests.
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(3);
/// The port when `server.toml` names none.
const DEFAULT_PORT: u16 = 4821;
/// Where the bundle keeps the pages, in its Resources.
const PAGES_FOLDER: &str = "pages";
/// Emitted once the tailnet address is known, or why there is none.
pub const TAILNET_ADDRESS_CHANGED_EVENT: &str = "web_server_tailnet_address_changed";

/// The server the app started, until it quits.
pub struct DesktopWebServer {
    address: SocketAddr,
    running: Mutex<Option<RunningServer>>,
    tailscale_serve: Mutex<Option<TailscaleServe>>,
    tailnet_address: Mutex<TailnetAddress>,
}

/// Where a phone on the tailnet reaches the server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TailnetAddress {
    /// `tailscale serve` is still starting.
    Starting,
    /// `https://<mac>.<tailnet>.ts.net:<port>`.
    Url(String),
    Unavailable(TailscaleUnavailable),
}

/// Starts the server and keeps it in the app's state. A server that
/// fails to start, such as on a busy port, is shown in a dialog, and the
/// app runs without it.
pub fn start(app: &App) {
    let handle = app.handle();
    if let Err(error) = log_file::open(handle) {
        eprintln!("The server's log could not be opened: {error}");
    }
    match start_server(handle) {
        Ok(server) => {
            let port = server.address().port();
            app.manage(DesktopWebServer {
                address: server.address(),
                running: Mutex::new(Some(server)),
                tailscale_serve: Mutex::new(None),
                tailnet_address: Mutex::new(TailnetAddress::Starting),
            });
            spawn_tailscale_serve(handle.clone(), port);
        }
        Err(error) => {
            log::error!("The server did not start: {error}");
            handle
                .dialog()
                .message(error)
                .title("Arc's server did not start")
                .kind(MessageDialogKind::Error)
                .show(|_| {});
        }
    }
}

/// The server the app runs, `http://127.0.0.1:<port>`, for the app
/// itself; none when it did not start.
pub fn url(app: &AppHandle) -> Option<String> {
    let state = app.try_state::<DesktopWebServer>()?;
    Some(url_of(state.address))
}

/// The server's deployment, for the commands that call `app_core` on it
/// with no route, such as the first account; none when it did not start
/// or has stopped.
pub fn deployment(app: &AppHandle) -> Option<app_core::deployment::Deployment> {
    let state = app.try_state::<DesktopWebServer>()?;
    let running = match state.running.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    running.as_ref().map(RunningServer::deployment)
}

/// Where a phone on the tailnet reaches the server; none when it did not
/// start.
pub fn tailnet_address(app: &AppHandle) -> Option<TailnetAddress> {
    let state = app.try_state::<DesktopWebServer>()?;
    let address = match state.tailnet_address.lock() {
        Ok(guard) => guard.clone(),
        Err(poisoned) => poisoned.into_inner().clone(),
    };
    Some(address)
}

/// Where the app reaches a server listening on `address`: `127.0.0.1`
/// when it listens on every address.
fn url_of(address: SocketAddr) -> String {
    let mut address = address;
    if address.ip().is_unspecified() {
        address.set_ip(Ipv4Addr::LOCALHOST.into());
    }
    format!("http://{address}")
}

/// Turns `tailscale serve` off, then stops the server, waiting up to
/// `SHUTDOWN_TIMEOUT` for its requests.
pub fn stop(app: &AppHandle) {
    let Some(state) = app.try_state::<DesktopWebServer>() else {
        return;
    };
    // The server first, so a serve that starts now sees it stopped
    let running = take(&state.running);
    if let Some(serve) = take(&state.tailscale_serve) {
        tauri::async_runtime::block_on(serve.stop());
    }
    if let Some(server) = running {
        log::info!("Stopping the server");
        tauri::async_runtime::block_on(server.shutdown(SHUTDOWN_TIMEOUT));
    }
}

/// Turns `tailscale serve` on for `port`, after the window is up, since
/// asking the login shell and Tailscale takes a moment.
fn spawn_tailscale_serve(app: AppHandle, port: u16) {
    tauri::async_runtime::spawn(async move {
        let state = app.state::<DesktopWebServer>();
        let serve = match TailscaleServe::start(port).await {
            Ok(serve) => serve,
            Err(reason) => {
                tailnet_address_update(&app, &state, TailnetAddress::Unavailable(reason));
                return;
            }
        };
        let url = serve.url().to_string();
        let not_kept = {
            let mut tailscale_serve = match state.tailscale_serve.lock() {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };
            if is_running(&state) {
                *tailscale_serve = Some(serve);
                None
            } else {
                Some(serve)
            }
        };
        match not_kept {
            None => tailnet_address_update(&app, &state, TailnetAddress::Url(url)),
            // The app quit while serve was starting
            Some(serve) => serve.stop().await,
        }
    });
}

/// Keeps where a phone reaches the server and tells the pages.
fn tailnet_address_update(app: &AppHandle, state: &DesktopWebServer, address: TailnetAddress) {
    match state.tailnet_address.lock() {
        Ok(mut guard) => *guard = address,
        Err(poisoned) => *poisoned.into_inner() = address,
    }
    if let Err(error) = app.emit(TAILNET_ADDRESS_CHANGED_EVENT, ()) {
        log::warn!("could not tell the pages the tailnet address changed: {error}");
    }
}

fn is_running(state: &DesktopWebServer) -> bool {
    match state.running.lock() {
        Ok(guard) => guard.is_some(),
        Err(poisoned) => poisoned.into_inner().is_some(),
    }
}

/// What `value` holds, leaving none.
fn take<T>(value: &Mutex<Option<T>>) -> Option<T> {
    match value.lock() {
        Ok(mut guard) => guard.take(),
        Err(poisoned) => poisoned.into_inner().take(),
    }
}

fn start_server(app: &AppHandle) -> Result<RunningServer, String> {
    let data_directory = app
        .path()
        .app_data_dir()
        .map_err(|error| format!("The app's data folder: {error}"))?;
    let settings_path = data_directory.join("server.toml");
    settings_file::write_if_missing(&settings_path, DEFAULT_PORT)?;
    let mut settings = Settings::from_file(&settings_path)?;
    let pages = app
        .path()
        .resource_dir()
        .ok()
        .map(|resources| resources.join(PAGES_FOLDER));
    set_app_values(&mut settings, &data_directory, pages.as_deref())?;
    let config = ServerConfig::from_settings(&settings)
        .map_err(|error| format!("{}: {error}", settings_path.display()))?;
    tauri::async_runtime::block_on(app_web::start(config))
}

/// Sets the values only the app knows over the file's: the database in
/// `server/` under `data_directory`, the pages in `pages` when the bundle
/// has them, else the checkout's, and the server's URL on its port when
/// the file names none.
fn set_app_values(
    settings: &mut Settings,
    data_directory: &Path,
    pages: Option<&Path>,
) -> Result<(), String> {
    let database = data_directory.join("server").join("app.db");
    settings.set("DATABASE_URL", format!("sqlite:{}", database.display()))?;
    if let Some(pages) = pages.filter(|pages| pages.join("dist").is_dir()) {
        settings.set("SVELTE_DIST", path_text(&pages.join("dist")))?;
        settings.set("SVELTE_OPS_DIST", path_text(&pages.join("dist-ops")))?;
    }
    if settings.get("SERVER_URL").is_none() {
        let port = settings
            .get("PORT")
            .unwrap_or_else(|| DEFAULT_PORT.to_string());
        settings.set("SERVER_URL", format!("http://localhost:{}", port.trim()))?;
    }
    Ok(())
}

fn path_text(path: &Path) -> String {
    path.display().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn web_server_url_is_on_localhost() {
        assert_eq!(
            url_of("127.0.0.1:4821".parse().unwrap()),
            "http://127.0.0.1:4821"
        );
        assert_eq!(
            url_of("0.0.0.0:4900".parse().unwrap()),
            "http://127.0.0.1:4900"
        );
        assert_eq!(
            url_of("[::]:4900".parse().unwrap()),
            "http://127.0.0.1:4900"
        );
    }

    #[test]
    fn web_server_sets_the_database_in_the_data_folder() {
        let mut settings = Settings::default();
        set_app_values(&mut settings, Path::new("/data"), None).unwrap();

        assert_eq!(
            settings.get("DATABASE_URL").as_deref(),
            Some("sqlite:/data/server/app.db")
        );
        assert_eq!(settings.get("SVELTE_DIST"), None, "no pages in a bundle");
        assert_eq!(
            settings.get("SERVER_URL").as_deref(),
            Some("http://localhost:4821")
        );
    }

    #[test]
    fn web_server_sets_the_pages_the_bundle_has() {
        let resources = tempfile::tempdir().unwrap();
        let pages = resources.path().join(PAGES_FOLDER);
        std::fs::create_dir_all(pages.join("dist")).unwrap();
        let mut settings = Settings::default();
        set_app_values(&mut settings, Path::new("/data"), Some(&pages)).unwrap();

        assert_eq!(
            settings.get("SVELTE_DIST"),
            Some(path_text(&pages.join("dist")))
        );
        assert_eq!(
            settings.get("SVELTE_OPS_DIST"),
            Some(path_text(&pages.join("dist-ops")))
        );
    }

    #[test]
    fn web_server_url_follows_the_files_port_unless_the_file_names_one() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("server.toml");
        std::fs::write(&path, "port = 4900\n").unwrap();
        let mut settings = Settings::from_file(&path).unwrap();
        set_app_values(&mut settings, Path::new("/data"), None).unwrap();
        assert_eq!(
            settings.get("SERVER_URL").as_deref(),
            Some("http://localhost:4900")
        );

        std::fs::write(&path, "server_url = \"https://mac.example.ts.net:4821\"\n").unwrap();
        let mut settings = Settings::from_file(&path).unwrap();
        set_app_values(&mut settings, Path::new("/data"), None).unwrap();
        assert_eq!(
            settings.get("SERVER_URL").as_deref(),
            Some("https://mac.example.ts.net:4821")
        );
    }
}
