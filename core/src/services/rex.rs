//! The local Rex server, through the Rex CLI: its terminals, the program in
//! the foreground of each, new sessions and prompts typed into them.
use std::path::{Path, PathBuf};
use std::process::Stdio;

use futures_util::future::join_all;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

/// The CLI inside the app, used when `rex` isn't on the PATH, as for an app
/// launched from Finder.
const BUNDLED_CLI: &str =
    "/Applications/Rex.app/Contents/Helpers/Rex Server.rex/Contents/MacOS/rex";
/// The creator of Rex's terminal blocks.
const TERMINAL_CREATOR: &str = "com.superlogical.terminal";

/// Where the Rex CLI is, or `None` when Rex isn't installed.
pub fn find_cli() -> Option<PathBuf> {
    if Path::new(BUNDLED_CLI).is_file() {
        return Some(PathBuf::from(BUNDLED_CLI));
    }
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|directory| directory.join("rex"))
        .find(|cli| cli.is_file())
}

/// Whether Rex is installed on this machine.
pub fn is_installed() -> bool {
    find_cli().is_some()
}

fn command(args: &[&str]) -> Command {
    let mut command = Command::new(find_cli().unwrap_or_else(|| PathBuf::from("rex")));
    command
        .args(["--autostart=false", "--timeout", "3s"])
        .args(args)
        .kill_on_drop(true);
    command
}

async fn run(args: &[&str]) -> Result<Vec<u8>, String> {
    let output = command(args)
        .output()
        .await
        .map_err(|e| format!("Could not run Rex: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "Rex failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(output.stdout)
}

async fn read<T: DeserializeOwned>(args: &[&str]) -> Result<T, String> {
    serde_json::from_slice(&run(args).await?).map_err(|e| format!("Invalid Rex response: {e}"))
}

#[derive(Deserialize)]
struct Server {
    host_id: String,
}

#[derive(Deserialize)]
struct Sessions {
    sessions: Vec<SessionId>,
}

#[derive(Deserialize)]
struct SessionId {
    session_id: String,
}

#[derive(Deserialize)]
struct SessionLayout {
    session_id: String,
    label: String,
    windows: Vec<Window>,
}

#[derive(Deserialize)]
struct Window {
    label: String,
    layers: Vec<Layer>,
}

#[derive(Deserialize)]
struct Layer {
    blocks: Vec<Block>,
}

#[derive(Deserialize)]
struct Block {
    block_id: String,
    host_id: String,
    creator_name: String,
}

/// A terminal block in a Rex session, with the labels the Rex app shows.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct Terminal {
    pub block_id: String,
    pub session_id: String,
    pub session_label: String,
    /// The label of the window (tab) the terminal is in.
    pub window_label: String,
}

/// The terminals on this machine, in every Rex session. A session closed
/// while it's being read is left out.
pub async fn list_terminals() -> Result<Vec<Terminal>, String> {
    let (server, sessions) = tokio::try_join!(
        read::<Server>(&["whoami", "--json"]),
        read::<Sessions>(&["ls", "--json"])
    )?;
    let layouts = join_all(sessions.sessions.iter().map(|session| async move {
        read::<SessionLayout>(&["session", "inspect", &session.session_id, "--json"]).await
    }))
    .await;
    let mut terminals = Vec::new();
    for layout in layouts {
        let layout = match layout {
            Ok(layout) => layout,
            Err(error) => {
                tracing::debug!(%error, "Skipping a Rex session that couldn't be read");
                continue;
            }
        };
        for window in &layout.windows {
            let blocks = window.layers.iter().flat_map(|layer| &layer.blocks);
            terminals.extend(
                blocks
                    .filter(|block| {
                        block.host_id == server.host_id && block.creator_name == TERMINAL_CREATOR
                    })
                    .map(|block| Terminal {
                        block_id: block.block_id.clone(),
                        session_id: layout.session_id.clone(),
                        session_label: layout.label.clone(),
                        window_label: window.label.clone(),
                    }),
            );
        }
    }
    Ok(terminals)
}

/// The program currently receiving input in a terminal block.
#[derive(Clone, Debug, Deserialize)]
pub struct Foreground {
    pub pid: u32,
    pub name: String,
    pub cwd: String,
}

#[derive(Deserialize)]
struct Process {
    foreground: Option<Foreground>,
}

/// The foreground process of a terminal block, or `None` when nothing runs
/// in it, as after its program exited.
pub async fn get_foreground(block_id: &str) -> Result<Option<Foreground>, String> {
    Ok(
        read::<Process>(&["block", "call", "-b", block_id, "process"])
            .await?
            .foreground,
    )
}

#[derive(Deserialize)]
struct CreatedSession {
    session_id: String,
    initial_windows: Vec<CreatedWindow>,
}

#[derive(Deserialize)]
struct CreatedWindow {
    block_ids: Vec<String>,
}

/// A session Rex created, with the terminal it holds.
pub struct NewTerminal {
    pub session_id: String,
    pub block_id: String,
}

/// Creates a session labeled `label`, with one window labeled
/// `window_label` holding a terminal running the user's shell in
/// `directory`, with the `environment` variables set.
pub async fn create_session(
    label: &str,
    window_label: &str,
    directory: &str,
    environment: &[(&str, &str)],
) -> Result<NewTerminal, String> {
    let variables: Vec<String> = environment
        .iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect();
    let mut args = vec!["new", label, "--cwd", directory, "--window", window_label];
    for variable in &variables {
        args.extend(["--env", variable.as_str()]);
    }
    args.push("--json");
    let created: CreatedSession = read(&args).await?;
    let block_id = created
        .initial_windows
        .into_iter()
        .flat_map(|window| window.block_ids)
        .next()
        .ok_or("Rex created a session with no terminal")?;
    Ok(NewTerminal {
        session_id: created.session_id,
        block_id,
    })
}

/// Types `text` into a terminal and presses Enter.
pub async fn send_command(block_id: &str, text: &str) -> Result<(), String> {
    run(&["send", "-b", block_id, text]).await?;
    run(&["send-key", "-b", block_id, "enter"]).await?;
    Ok(())
}

/// Ends a session and every program running in it.
pub async fn kill_session(session_id: &str) -> Result<(), String> {
    run(&["kill", session_id]).await?;
    Ok(())
}

#[derive(Deserialize)]
struct Clients {
    clients: Vec<Client>,
}

#[derive(Deserialize)]
struct Client {
    client_id: String,
    info: Option<ClientInfo>,
    connection_state: String,
}

#[derive(Deserialize)]
struct ClientInfo {
    kind: String,
}

/// Shows a session in every connected Rex app and brings the Rex app to the
/// front. Returns how many showed it. When none did and a Rex app refused,
/// returns its error, such as Remote Control being off in its settings.
pub async fn show_session(session_id: &str) -> Result<usize, String> {
    let clients: Clients = read(&["client", "ls", "--json"]).await?;
    let apps = clients.clients.iter().filter(|client| {
        client.connection_state == "connected"
            && client.info.as_ref().is_some_and(|info| info.kind == "app")
    });
    let argument = format!("session_id={session_id}");
    let argument = argument.as_str();
    let shown = join_all(apps.map(|app| async move {
        run(&["-C", &app.client_id, "do", "session.select", argument]).await
    }))
    .await;
    let mut count = 0;
    let mut last_error = None;
    for result in shown {
        match result {
            Ok(_) => count += 1,
            Err(error) => {
                tracing::debug!(%error, "A Rex app didn't show the session");
                last_error = Some(error);
            }
        }
    }
    match (count, last_error) {
        (0, Some(error)) => Err(error),
        _ => {
            bring_app_to_front().await;
            Ok(count)
        }
    }
}

/// Activates the Rex app, as clicking its Dock icon does.
async fn bring_app_to_front() {
    if cfg!(target_os = "macos") {
        if let Err(error) = Command::new("open").args(["-a", "Rex"]).status().await {
            tracing::debug!(%error, "Bringing Rex to the front failed");
        }
    }
}

/// Pastes one prompt and submits it to the foreground agent.
pub async fn send_prompt(block_id: &str, prompt: &str, pid: u32) -> Result<(), String> {
    if prompt
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        return Err("The prompt contains terminal control characters".into());
    }
    let paste = format!("\x1b[200~{prompt}\x1b[201~");
    let mut child = command(&["send", "-b", block_id])
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("Could not start Rex: {error}"))?;
    let mut input = child.stdin.take().ok_or("Rex did not open its input")?;
    input
        .write_all(paste.as_bytes())
        .await
        .map_err(|error| format!("Writing to Rex failed: {error}"))?;
    drop(input);
    let output = child
        .wait_with_output()
        .await
        .map_err(|error| format!("Waiting for Rex failed: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "Rex send failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    tokio::time::sleep(super::tmux::paste_settle_time(prompt)).await;
    if get_foreground(block_id)
        .await?
        .is_none_or(|process| process.pid != pid)
    {
        return Err("The agent exited before the prompt was submitted".into());
    }
    run(&["send-key", "-b", block_id, "enter"]).await?;
    Ok(())
}
