//! Discovery and prompt delivery through the local Rex CLI.
use std::path::Path;

use serde::Deserialize;
use serde::de::DeserializeOwned;
use tokio::process::Command;

const BUNDLED_CLI: &str =
    "/Applications/Rex.app/Contents/Helpers/Rex Server.rex/Contents/MacOS/rex";

fn command(args: &[&str]) -> Command {
    let cli = if Path::new(BUNDLED_CLI).is_file() {
        BUNDLED_CLI
    } else {
        "rex"
    };
    let mut command = Command::new(cli);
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
    sessions: Vec<Session>,
}

#[derive(Deserialize)]
struct Session {
    session_id: String,
}

#[derive(Deserialize)]
struct Blocks {
    blocks: Vec<Block>,
}

#[derive(Deserialize)]
struct Block {
    block_id: String,
    host_id: String,
    creator_name: String,
}

/// The local terminal blocks across all Rex sessions.
pub async fn list_blocks() -> Result<Vec<String>, String> {
    let (server, sessions) = tokio::try_join!(
        read::<Server>(&["whoami", "--json"]),
        read::<Sessions>(&["ls", "--json"])
    )?;
    let mut ids = Vec::new();
    for session in sessions.sessions {
        let blocks: Blocks = read(&["block", "ls", "-s", &session.session_id, "--json"]).await?;
        ids.extend(
            blocks
                .blocks
                .into_iter()
                .filter(|block| {
                    block.host_id == server.host_id
                        && block.creator_name == "com.superlogical.terminal"
                })
                .map(|block| block.block_id),
        );
    }
    Ok(ids)
}

/// The program currently receiving input in a terminal block.
#[derive(Deserialize)]
pub struct Foreground {
    pub pid: u32,
    pub cwd: String,
}

#[derive(Deserialize)]
struct Process {
    foreground: Option<Foreground>,
}

/// Reads the foreground process of a block returned by Rex.
pub async fn foreground(id: &str) -> Result<Option<Foreground>, String> {
    Ok(read::<Process>(&["block", "call", "-b", id, "process"])
        .await?
        .foreground)
}

/// Pastes one prompt and submits it to the foreground agent.
pub async fn send_prompt(id: &str, prompt: &str, pid: u32) -> Result<(), String> {
    if prompt
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        return Err("The prompt contains terminal control characters".into());
    }
    let paste = format!("\x1b[200~{prompt}\x1b[201~");
    use std::process::Stdio;
    use tokio::io::AsyncWriteExt;
    let mut child = command(&["send", "-b", id])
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
    if foreground(id)
        .await?
        .is_none_or(|process| process.pid != pid)
    {
        return Err("The agent exited before the prompt was submitted".into());
    }
    run(&["send-key", "-b", id, "enter"]).await?;
    Ok(())
}
