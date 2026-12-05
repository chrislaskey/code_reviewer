//! `tailscale serve` for the server, so a phone reaches it on the
//! tailnet at `https://<mac>.<tailnet>.ts.net:<port>`, the form `bin/dev`
//! uses. It is turned on at start when the `tailscale` command is found
//! and Tailscale is up, and off at quit. Missing or down is not an error:
//! the server runs on localhost alone, and the log says why. With `--bg`,
//! serve is Tailscale's own setting, so while the app is closed the phone
//! gets an error from Tailscale rather than a stale server.

use std::path::{Path, PathBuf};
use std::time::Duration;

use tokio::process::Command;

/// Where the command is when the login shell's `PATH` lacks it: the
/// macOS app's bundle, then Homebrew's and the installer's.
const COMMON_PATHS: [&str; 3] = [
    "/Applications/Tailscale.app/Contents/MacOS/Tailscale",
    "/opt/homebrew/bin/tailscale",
    "/usr/local/bin/tailscale",
];
/// The shell asked for the `PATH` when `SHELL` is unset.
const FALLBACK_SHELL: &str = "/bin/zsh";
/// How long one `tailscale` command, or the login shell, may take.
const COMMAND_TIMEOUT: Duration = Duration::from_secs(10);

/// `tailscale serve` turned on for a port.
pub struct TailscaleServe {
    command: PathBuf,
    port: u16,
}

impl TailscaleServe {
    /// Turns serve on for `port` on `127.0.0.1`, or logs why not.
    pub async fn start(port: u16) -> Option<TailscaleServe> {
        let Some(command) = find_command().await else {
            log::info!("tailscale is not installed, so the server is on this Mac alone");
            return None;
        };
        if let Err(error) = run(&command, &["status"]).await {
            log::info!("Tailscale is not up, so the server is on this Mac alone: {error}");
            return None;
        }
        match run(&command, &serve_on_arguments(port)).await {
            Ok(()) => {
                log::info!("tailscale serve is on for port {port}");
                Some(TailscaleServe { command, port })
            }
            Err(error) => {
                log::warn!(
                    "tailscale serve did not start, so a phone can't reach the server: {error}"
                );
                None
            }
        }
    }

    /// Turns serve off for its port.
    pub async fn stop(self) {
        match run(&self.command, &serve_off_arguments(self.port)).await {
            Ok(()) => log::info!("tailscale serve is off for port {}", self.port),
            Err(error) => log::warn!("tailscale serve could not be turned off: {error}"),
        }
    }
}

fn serve_on_arguments(port: u16) -> Vec<String> {
    vec![
        "serve".to_string(),
        "--bg".to_string(),
        format!("--https={port}"),
        format!("http://127.0.0.1:{port}"),
    ]
}

fn serve_off_arguments(port: u16) -> Vec<String> {
    vec![
        "serve".to_string(),
        format!("--https={port}"),
        "off".to_string(),
    ]
}

/// The command on the login shell's `PATH`, since an app opened from
/// Finder doesn't get the terminal's, else in `COMMON_PATHS`.
async fn find_command() -> Option<PathBuf> {
    let shell = std::env::var("SHELL")
        .ok()
        .filter(|shell| !shell.is_empty())
        .unwrap_or_else(|| FALLBACK_SHELL.to_string());
    let login_shell = Command::new(shell)
        .args(["-l", "-c", "command -v tailscale"])
        .kill_on_drop(true)
        .output();
    if let Ok(Ok(output)) = tokio::time::timeout(COMMAND_TIMEOUT, login_shell).await
        && let Some(path) = String::from_utf8_lossy(&output.stdout)
            .lines()
            .map(str::trim)
            .find(|line| line.starts_with('/'))
    {
        return Some(PathBuf::from(path));
    }
    COMMON_PATHS
        .into_iter()
        .map(PathBuf::from)
        .find(|path| path.exists())
}

/// Runs `command` with `arguments`, its standard error the error.
async fn run(command: &Path, arguments: &[impl AsRef<std::ffi::OsStr>]) -> Result<(), String> {
    let output = Command::new(command)
        .args(arguments)
        .kill_on_drop(true)
        .output();
    let output = tokio::time::timeout(COMMAND_TIMEOUT, output)
        .await
        .map_err(|_| format!("no answer within {COMMAND_TIMEOUT:?}"))?
        .map_err(|error| error.to_string())?;
    if output.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    Err(if stderr.is_empty() {
        output.status.to_string()
    } else {
        stderr
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tailscale_serves_the_port_on_https_and_turns_it_off() {
        assert_eq!(
            serve_on_arguments(4821),
            ["serve", "--bg", "--https=4821", "http://127.0.0.1:4821"]
        );
        assert_eq!(serve_off_arguments(4821), ["serve", "--https=4821", "off"]);
    }
}
