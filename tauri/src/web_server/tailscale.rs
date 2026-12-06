//! `tailscale serve` for the server, so a phone reaches it on the
//! tailnet at `https://<mac>.<tailnet>.ts.net:<port>`, the form `bin/dev`
//! uses. It is turned on at start when the `tailscale` command is found
//! and Tailscale is up, and off at quit. Missing or down is not an error:
//! the server runs on localhost alone, and the log says why. With `--bg`,
//! serve is Tailscale's own setting, so while the app is closed the phone
//! gets an error from Tailscale rather than a stale server. The address
//! is read from `tailscale status --json`, else why there is none is
//! kept, for the phone sign-in QR code.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;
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
    url: String,
}

/// Why a phone can't reach the server on the tailnet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TailscaleUnavailable {
    NotInstalled,
    NotUp,
    ServeFailed,
}

/// The parts of `tailscale status --json` read here.
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Status {
    backend_state: String,
    #[serde(rename = "Self")]
    this_device: Option<StatusDevice>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct StatusDevice {
    #[serde(rename = "DNSName")]
    dns_name: String,
}

impl TailscaleServe {
    /// Turns serve on for `port` on `127.0.0.1`, or logs and answers why
    /// not.
    pub async fn start(port: u16) -> Result<TailscaleServe, TailscaleUnavailable> {
        let Some(command) = find_command().await else {
            log::info!("tailscale is not installed, so the server is on this Mac alone");
            return Err(TailscaleUnavailable::NotInstalled);
        };
        let status = match run(&command, &["status", "--json"]).await {
            Ok(status) => status,
            Err(error) => {
                log::info!("Tailscale is not up, so the server is on this Mac alone: {error}");
                return Err(TailscaleUnavailable::NotUp);
            }
        };
        let Some(url) = tailnet_url(&status, port) else {
            log::info!("Tailscale is not up, so the server is on this Mac alone");
            return Err(TailscaleUnavailable::NotUp);
        };
        match run(&command, &serve_on_arguments(port)).await {
            Ok(_) => {
                log::info!("tailscale serve is on at {url}");
                Ok(TailscaleServe { command, port, url })
            }
            Err(error) => {
                log::warn!(
                    "tailscale serve did not start, so a phone can't reach the server: {error}"
                );
                Err(TailscaleUnavailable::ServeFailed)
            }
        }
    }

    /// Where a phone on the tailnet reaches the server,
    /// `https://<mac>.<tailnet>.ts.net:<port>`.
    pub fn url(&self) -> &str {
        &self.url
    }

    /// Turns serve off for its port.
    pub async fn stop(self) {
        match run(&self.command, &serve_off_arguments(self.port)).await {
            Ok(_) => log::info!("tailscale serve is off for port {}", self.port),
            Err(error) => log::warn!("tailscale serve could not be turned off: {error}"),
        }
    }
}

/// The device's address on the tailnet from `tailscale status --json`,
/// with `port`; none unless Tailscale is running and the device has a
/// name.
fn tailnet_url(status_json: &str, port: u16) -> Option<String> {
    let status: Status = serde_json::from_str(status_json).ok()?;
    if status.backend_state != "Running" {
        return None;
    }
    let dns_name = status.this_device?.dns_name;
    let host = dns_name.trim_end_matches('.');
    if host.is_empty() {
        return None;
    }
    Some(format!("https://{host}:{port}"))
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

/// Runs `command` with `arguments`, answering its standard output, its
/// standard error the error.
async fn run(command: &Path, arguments: &[impl AsRef<std::ffi::OsStr>]) -> Result<String, String> {
    let output = Command::new(command)
        .args(arguments)
        .kill_on_drop(true)
        .output();
    let output = tokio::time::timeout(COMMAND_TIMEOUT, output)
        .await
        .map_err(|_| format!("no answer within {COMMAND_TIMEOUT:?}"))?
        .map_err(|error| error.to_string())?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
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

    #[test]
    fn tailscale_tailnet_url_from_the_status() {
        let running = r#"{
            "Version": "1.90.0",
            "BackendState": "Running",
            "MagicDNSSuffix": "tail1234.ts.net",
            "Self": {
                "ID": "n1",
                "HostName": "mac",
                "DNSName": "mac.tail1234.ts.net.",
                "TailscaleIPs": ["100.64.0.1"]
            },
            "Peer": {}
        }"#;
        assert_eq!(
            tailnet_url(running, 4821).as_deref(),
            Some("https://mac.tail1234.ts.net:4821")
        );
    }

    #[test]
    fn tailscale_tailnet_url_none_unless_running_with_a_name() {
        let stopped = r#"{"BackendState": "Stopped", "Self": {"DNSName": "mac.tail1234.ts.net."}}"#;
        let needs_login = r#"{"BackendState": "NeedsLogin", "Self": {"DNSName": ""}}"#;
        let no_name = r#"{"BackendState": "Running", "Self": {"DNSName": ""}}"#;
        let no_device = r#"{"BackendState": "Running"}"#;
        assert_eq!(tailnet_url(stopped, 4821), None);
        assert_eq!(tailnet_url(needs_login, 4821), None);
        assert_eq!(tailnet_url(no_name, 4821), None);
        assert_eq!(tailnet_url(no_device, 4821), None);
        assert_eq!(tailnet_url("not json", 4821), None);
    }
}
