//! `app_web`: the web server, see the library, configured by the
//! environment, or by a settings file with the environment over it:
//! `app_web --config <path>`, or the `APP_WEB_CONFIG` variable, see
//! `settings`. It serves until Ctrl-C or `SIGTERM`, then lets the open
//! requests finish. With other arguments it runs a command on the
//! database instead and exits: `jobs run` runs the jobs due,
//! `jobs run <name>` that job now, `ops staff create <email>` makes that
//! account staff, `accounts users create <email>` makes an account with a
//! password, `password <email>` gives it a new one and `delete <email>`
//! deletes it, `sync feed renew` gives the sync feed a new id after a
//! restore, and `accounts products sync` copies Stripe's catalog, see
//! `command_line`.

use std::env;
use std::path::PathBuf;
use std::time::Duration;

use app_web::ServerConfig;
use app_web::settings::Settings;

/// How long a stop waits for the open requests.
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(3);

#[tokio::main]
async fn main() -> Result<(), String> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "app_web=info,app_core=info,tower_http=info".into()),
        )
        .init();

    let mut arguments: Vec<String> = env::args().skip(1).collect();
    let settings = match settings_file(&mut arguments)? {
        Some(path) => Settings::from_file_and_environment(&path)?,
        None => Settings::from_environment(),
    };
    let config = ServerConfig::from_settings(&settings)?;
    if !arguments.is_empty() {
        return app_web::run_command(config, &arguments).await;
    }
    let server = app_web::start(config).await?;
    let signal = stop_signal().await;
    tracing::info!(
        "stopping: received {signal} (pid {}, parent pid {})",
        std::process::id(),
        parent_process_id()
    );
    server.shutdown(SHUTDOWN_TIMEOUT).await;
    Ok(())
}

/// The settings file: `--config <path>` before any command, taken out of
/// the arguments, else `APP_WEB_CONFIG`, else none.
fn settings_file(arguments: &mut Vec<String>) -> Result<Option<PathBuf>, String> {
    if arguments.first().map(String::as_str) == Some("--config") {
        if arguments.len() < 2 {
            return Err("--config needs a path".to_string());
        }
        let path = arguments.remove(1);
        arguments.remove(0);
        return Ok(Some(PathBuf::from(path)));
    }
    Ok(env::var_os("APP_WEB_CONFIG")
        .filter(|path| !path.is_empty())
        .map(PathBuf::from))
}

/// The id of the process that started this one, to tell who stopped it.
#[cfg(unix)]
fn parent_process_id() -> u32 {
    std::os::unix::process::parent_id()
}

/// There is no parent id to read off Unix.
#[cfg(not(unix))]
fn parent_process_id() -> u32 {
    0
}

/// Waits for Ctrl-C, or `SIGTERM`, the signal a host such as Fly stops with.
/// Answers the name of the one that came.
async fn stop_signal() -> &'static str {
    let ctrl_c = async {
        if let Err(error) = tokio::signal::ctrl_c().await {
            tracing::warn!("could not wait for Ctrl-C: {error}");
            std::future::pending::<()>().await;
        }
    };
    #[cfg(unix)]
    let terminate = async {
        use tokio::signal::unix::{SignalKind, signal};
        match signal(SignalKind::terminate()) {
            Ok(mut terminate) => {
                terminate.recv().await;
            }
            Err(error) => {
                tracing::warn!("could not wait for SIGTERM: {error}");
                std::future::pending::<()>().await;
            }
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        () = ctrl_c => "SIGINT (Ctrl-C)",
        () = terminate => "SIGTERM",
    }
}
