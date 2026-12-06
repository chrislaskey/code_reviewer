//! Coding agent sessions in tmux (`src/sessions/`): guesses which shell,
//! terminal app and tmux the user has, lists the tmux sessions the app
//! started with the status of the agent (Claude Code, Cursor's `agent` or
//! Codex) in each, creates sessions (a git
//! worktree of a repository with a tmux session running a command in it)
//! and shows them in the terminal app.
//!
//! The app shares the user's tmux server, so it tells its own sessions apart
//! by name: every session it creates is named `<prefix>-<name>` (see
//! `SESSION_NAME_PREFIX`), and the list shows only those. Its git worktrees
//! are named the same, so after a restart, when the tmux sessions are gone,
//! they are found again in the repositories under the watched directories
//! and a session can be continued in them. A session is finished by merging
//! its branch or closing its worktree, as `bin/worktree` does.
//!
//! Every session gets a port of its own in its `PORT` variable, so the
//! servers started in different worktrees don't collide: the lowest from
//! `FIRST_SESSION_PORT` up that no running session holds, unless the user
//! picks one in the form. A repository's `bin/dev` reads it for the servers
//! it starts, as this repository's does.
//!
//! The settings are detected once per app run (see `AppState` in `lib.rs`)
//! and passed to every call.

use super::continue_command;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use futures_util::future::join_all;
use serde::{Deserialize, Serialize};
use tokio::process::Command;

use crate::app::sessions::artifacts::{
    ArtifactsFolder, ArtifactsRepositories, ArtifactsServer, find_checkout_artifacts,
};
use crate::app::sessions::history::{self, HistoryOption};
use crate::services::agents::chat::ChatHistory;
use crate::services::agents::claude_code::{self, ClaudeCodeSession};
use crate::services::agents::claude_code_chat;
use crate::services::agents::codex;
use crate::services::agents::codex_chat;
use crate::services::agents::cursor_agent;
use crate::services::agents::cursor_agent_chat;
use crate::services::agents::recent_writes::OpenFileCache;
use crate::services::agents::{AgentKind, AgentSession};
use crate::services::git_status::{self, GitStatus};
use crate::services::git_worktree::{self, Worktree};
use crate::services::process::{self, Process};
use crate::services::rex::{self, Terminal};
use crate::services::terminal_app::{self, InstalledTerminalApp, ShowOutcome, TerminalApp};
use crate::services::tmux::{self, Pane, Session, Tmux};

/// What the names of the sessions the app creates start with, as
/// `<prefix>-<name>`. The list shows only sessions and worktrees named so.
const SESSION_NAME_PREFIX: &str = "arc";
/// The branch a finished session's branch is merged into.
const MAIN_BRANCH: &str = "main";
/// The port the first session gets; the next free one after it for each
/// session after that, so with no gaps it's 4000 + the session count + 1.
const FIRST_SESSION_PORT: u16 = 4001;
/// Ports below this need root.
const LOWEST_ALLOWED_PORT: u16 = 1024;
/// The variable a session's port is set in.
const PORT_VARIABLE: &str = "PORT";
/// What the label of the first window of a Rex session the app started
/// starts with, before its port: Rex keeps no variables Arc can read back.
const REX_PORT_WINDOW_LABEL_PREFIX: &str = "PORT=";
const FALLBACK_SHELL: &str = "/bin/zsh";
/// Where tmux usually is: Homebrew on Apple Silicon, Homebrew on Intel and
/// MacPorts.
const COMMON_TMUX_PATHS: [&str; 3] = [
    "/opt/homebrew/bin/tmux",
    "/usr/local/bin/tmux",
    "/opt/local/bin/tmux",
];
/// How long the user's login shell may take to say where tmux is.
const LOGIN_SHELL_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Settings {
    pub shell: String,
    pub terminal_app: TerminalApp,
    pub tmux_path: String,
    /// Sessions and worktrees the app creates are named
    /// `<session_name_prefix>-<name>`.
    pub session_name_prefix: String,
    /// Where the app's worktrees are looked for, with `~` allowed: these
    /// directories and their first-level subdirectories that are git
    /// repositories. Kept in `directories`, not detected.
    pub watched_directories: Vec<String>,
    /// The branch Merge fast-forwards with a session's branch.
    pub main_branch: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct DetectedSettings {
    pub settings: Settings,
    pub terminal_apps: Vec<InstalledTerminalApp>,
    /// The repository new sessions are worktrees of, unless the user picks
    /// another.
    pub directory: String,
    /// Whether Rex is installed, for new sessions to run in.
    pub rex_installed: bool,
}

/// A session to create, as a page asks for it.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct NewSession {
    /// What the session runs in, tmux unless the request says.
    #[serde(default)]
    pub kind: SessionKind,
    pub name: String,
    /// The repository to make the worktree of, `~` allowed.
    pub repository: String,
    pub base_branch: String,
    /// What is typed into the session's shell; empty for none.
    pub command: String,
    pub port: u16,
}

/// What a new session runs in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SessionKind {
    #[default]
    Tmux,
    Rex,
}

pub async fn detect_settings() -> DetectedSettings {
    let shell = detect_shell().await;
    let tmux_path = detect_tmux_path(&shell).await;
    let terminal_apps = terminal_app::list_terminal_apps().await;
    let terminal_app = terminal_apps
        .iter()
        .find(|app| app.path.is_some())
        .map_or(TerminalApp::Terminal, |app| app.id);

    DetectedSettings {
        settings: Settings {
            shell,
            terminal_app,
            tmux_path,
            session_name_prefix: SESSION_NAME_PREFIX.to_string(),
            watched_directories: Vec::new(),
            main_branch: MAIN_BRANCH.to_string(),
        },
        terminal_apps,
        directory: detect_directory().display().to_string(),
        rex_installed: rex::is_installed(),
    }
}

/// `name` as the app names its sessions: `<prefix>-<name>`.
pub fn add_session_name_prefix(prefix: &str, name: &str) -> String {
    format!("{prefix}-{name}")
}

/// Whether `session_name` is one the app created, named `<prefix>-<name>`.
pub fn has_session_name_prefix(prefix: &str, session_name: &str) -> bool {
    session_name
        .strip_prefix(prefix)
        .and_then(|rest| rest.strip_prefix('-'))
        .is_some_and(|name| !name.is_empty())
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct SessionStatus {
    #[serde(flatten)]
    pub session: Session,
    /// The directory of the session's current pane.
    pub directory: Option<String>,
    /// The agent running in one of the session's panes.
    pub agent: Option<AgentSession>,
    /// The git status of the directory, when it's in a repository.
    pub git: Option<GitStatus>,
    /// The port in the session's `PORT` variable, when it has one.
    pub port: Option<u16>,
    /// The Rex terminal the session is, for one in Rex.
    #[serde(default)]
    pub rex: Option<Terminal>,
    /// Whether a Rex terminal is in one of the app's worktrees, so the Git
    /// menu applies. Always false for a tmux session.
    #[serde(default)]
    pub in_worktree: bool,
}

/// One of the app's running tmux sessions with the directory of its current
/// pane and the agent running in it: what `SessionStatus` has but its git
/// status and port, which take longer to find.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct SessionAgent {
    pub session: Session,
    pub directory: Option<String>,
    pub agent: Option<AgentSession>,
    /// The Rex terminal the session is, for one in Rex.
    #[serde(default)]
    pub rex: Option<Terminal>,
}

/// Whether `name` is a Rex terminal's block ID rather than a tmux session's
/// name.
pub fn is_rex_block_id(name: &str) -> bool {
    name.starts_with("block:")
}

/// Checks a Rex block ID is `block:` and then only letters, digits and `-`.
pub fn validate_rex_block_id(name: &str) -> Result<(), String> {
    let id = name.strip_prefix("block:").unwrap_or_default();
    if id.is_empty() || id.len() > 64 || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    {
        return Err(format!("{name} is not a Rex terminal's block ID"));
    }
    Ok(())
}

/// The tmux sessions the app started (see `has_session_name_prefix`) and
/// the Rex terminals with an agent or in a Rex session the app started,
/// each with the agent running in it. When only one of tmux and Rex
/// answers, its sessions are listed alone.
pub async fn list_session_agents(
    settings: &Settings,
    open_files: &OpenFileCache,
) -> Result<Vec<SessionAgent>, String> {
    let tmux = Tmux::new(&settings.tmux_path);
    let tmux_agents = async {
        let sessions = list_app_sessions(&tmux, settings).await?;
        find_session_agents(&tmux, open_files, sessions).await
    };
    let (tmux, rex) = tokio::join!(
        tmux_agents,
        list_rex_session_agents(settings, open_files, None)
    );
    match (tmux, rex) {
        (Ok(mut sessions), Ok(terminals)) => {
            sessions.extend(terminals);
            Ok(sessions)
        }
        (Ok(sessions), Err(error)) | (Err(error), Ok(sessions)) => {
            tracing::debug!(%error, "One session provider is unavailable");
            Ok(sessions)
        }
        (Err(tmux), Err(rex)) => Err(format!("{tmux}. {rex}")),
    }
}

/// The Rex terminals running an agent, and every terminal of the Rex
/// sessions the app started, as `<prefix>-<name>`, agent or not. With
/// `block_id`, only that terminal, agent or not. None when Rex isn't
/// installed.
async fn list_rex_session_agents(
    settings: &Settings,
    open_files: &OpenFileCache,
    block_id: Option<&str>,
) -> Result<Vec<SessionAgent>, String> {
    if !rex::is_installed() {
        return Ok(Vec::new());
    }
    let terminals: Vec<Terminal> = rex::list_terminals()
        .await?
        .into_iter()
        .filter(|terminal| block_id.is_none_or(|id| id == terminal.block_id))
        .collect();
    if terminals.is_empty() {
        return Ok(Vec::new());
    }
    let processes = process::list_processes().await?;
    let claude_code_sessions = claude_code::list_sessions(&processes).await;
    let foregrounds = join_all(
        terminals
            .iter()
            .map(|terminal| rex::get_foreground(&terminal.block_id)),
    )
    .await;

    let mut sessions = Vec::new();
    for (terminal, foreground) in terminals.into_iter().zip(foregrounds) {
        let foreground = match foreground {
            Ok(foreground) => foreground,
            Err(error) if block_id.is_some() => return Err(error),
            Err(error) => {
                tracing::debug!(block_id = %terminal.block_id, %error, "Skipping a Rex terminal that couldn't be read");
                continue;
            }
        };
        let agent = match &foreground {
            Some(foreground) => {
                find_rex_agent(open_files, foreground, &processes, &claude_code_sessions).await
            }
            None => None,
        };
        let started_here =
            has_session_name_prefix(&settings.session_name_prefix, &terminal.session_label);
        if agent.is_none() && !started_here && block_id.is_none() {
            continue;
        }
        sessions.push(SessionAgent {
            session: Session {
                name: terminal.block_id.clone(),
                window_count: 1,
                attached_clients: 0,
                current_command: foreground
                    .as_ref()
                    .map(|foreground| foreground.name.clone())
                    .unwrap_or_default(),
            },
            directory: foreground.map(|foreground| foreground.cwd),
            agent,
            rex: Some(terminal),
        });
    }
    if block_id.is_none() {
        sessions = one_entry_per_rex_session(sessions);
    }
    Ok(sessions)
}

/// Keeps each Rex session's terminals running an agent, else its first
/// terminal, so a session's extra shell tabs aren't listed as sessions.
fn one_entry_per_rex_session(sessions: Vec<SessionAgent>) -> Vec<SessionAgent> {
    let session_ids_with_agent: HashSet<String> = sessions
        .iter()
        .filter(|session| session.agent.is_some())
        .filter_map(|session| session.rex.as_ref())
        .map(|terminal| terminal.session_id.clone())
        .collect();
    let mut kept_without_agent = HashSet::new();
    sessions
        .into_iter()
        .filter(|session| {
            let Some(terminal) = &session.rex else {
                return true;
            };
            if session.agent.is_some() {
                return true;
            }
            !session_ids_with_agent.contains(&terminal.session_id)
                && kept_without_agent.insert(terminal.session_id.clone())
        })
        .collect()
}

/// The agent a Rex terminal's foreground process is: Claude Code, Codex or
/// Cursor's `agent`.
async fn find_rex_agent(
    open_files: &OpenFileCache,
    foreground: &rex::Foreground,
    processes: &[Process],
    claude_code_sessions: &[ClaudeCodeSession],
) -> Option<AgentSession> {
    let process = processes
        .iter()
        .find(|process| process.pid == foreground.pid)?;
    if process.is_claude_code() {
        let session = claude_code_sessions
            .iter()
            .find(|session| session.pid == foreground.pid)
            .cloned()
            .unwrap_or_else(|| ClaudeCodeSession::without_status_file(foreground.pid));
        Some(session.into())
    } else if process.is_codex() {
        Some(codex::get_session(open_files, foreground.pid, &foreground.cwd).await)
    } else if process.is_cursor_agent() {
        Some(cursor_agent::get_session(open_files, foreground.pid).await)
    } else {
        None
    }
}

/// The ports the Rex sessions the app started hold, from the label of
/// their first window (see `REX_PORT_WINDOW_LABEL_PREFIX`).
async fn list_rex_session_ports(settings: &Settings) -> Result<Vec<(String, u16)>, String> {
    if !rex::is_installed() {
        return Ok(Vec::new());
    }
    let mut ports: Vec<(String, u16)> = rex::list_terminals()
        .await?
        .into_iter()
        .filter(|terminal| {
            has_session_name_prefix(&settings.session_name_prefix, &terminal.session_label)
        })
        .filter_map(|terminal| Some((terminal.session_label, rex_port_of(&terminal.window_label)?)))
        .collect();
    ports.dedup();
    Ok(ports)
}

/// The port in a Rex window label the app gave, `PORT=<port>`.
fn rex_port_of(window_label: &str) -> Option<u16> {
    window_label
        .strip_prefix(REX_PORT_WINDOW_LABEL_PREFIX)?
        .parse()
        .ok()
}

/// One of the app's running sessions, with its agent and git status.
/// `name` is the full tmux session name, prefix included, or a Rex
/// terminal's block ID.
pub async fn get_session(
    settings: &Settings,
    open_files: &OpenFileCache,
    name: &str,
) -> Result<SessionStatus, String> {
    if is_rex_block_id(name) {
        let found = get_session_agent(settings, open_files, name).await?;
        let git = match &found.directory {
            Some(directory) => git_status::get_status(directory).await,
            None => None,
        };
        let port = found
            .rex
            .as_ref()
            .and_then(|terminal| rex_port_of(&terminal.window_label));
        let in_worktree = match &found.rex {
            Some(terminal) => {
                let worktrees = list_worktrees(settings).await;
                match_rex_worktree(&worktrees, terminal, found.directory.as_deref()).is_some()
            }
            None => false,
        };
        return Ok(SessionStatus {
            session: found.session,
            agent: found.agent,
            directory: found.directory,
            git,
            port,
            rex: found.rex,
            in_worktree,
        });
    }
    validate_app_session_name(settings, name)?;
    let tmux = Tmux::new(&settings.tmux_path);
    let session = find_app_session(&tmux, settings, name).await?;
    let mut statuses = get_session_statuses(&tmux, open_files, vec![session]).await?;
    let mut status = statuses
        .pop()
        .ok_or_else(|| format!("There is no session named {name}"))?;
    if let Some(directory) = &status.directory {
        status.git = git_status::get_status(directory).await;
    }
    Ok(status)
}

/// One of the app's running sessions with its agent, as
/// `list_session_agents` gives it.
async fn get_session_agent(
    settings: &Settings,
    open_files: &OpenFileCache,
    name: &str,
) -> Result<SessionAgent, String> {
    if is_rex_block_id(name) {
        return list_rex_session_agents(settings, open_files, Some(name))
            .await?
            .pop()
            .ok_or_else(|| format!("There is no Rex terminal {name}"));
    }
    validate_app_session_name(settings, name)?;
    let tmux = Tmux::new(&settings.tmux_path);
    let session = find_app_session(&tmux, settings, name).await?;
    find_session_agents(&tmux, open_files, vec![session])
        .await?
        .pop()
        .ok_or_else(|| format!("There is no session named {name}"))
}

/// The chat of the agent running in one of the app's sessions.
pub async fn get_agent_chat_history(
    settings: &Settings,
    open_files: &OpenFileCache,
    name: &str,
) -> Result<ChatHistory, String> {
    let session = get_session_agent(settings, open_files, name).await?;
    let agent = session
        .agent
        .ok_or_else(|| format!("No agent is running in {name}"))?;
    match agent.kind {
        AgentKind::ClaudeCode => {
            let session_id = agent
                .session_id
                .ok_or_else(|| format!("Claude Code in {name} hasn't reported its session yet"))?;
            tokio::task::spawn_blocking(move || claude_code_chat::read_chat_history(&session_id))
                .await
                .map_err(|error| format!("Reading the chat failed: {error}"))?
        }
        AgentKind::CursorAgent => {
            let chat_id = agent
                .session_id
                .ok_or_else(|| format!("Cursor's agent in {name} hasn't opened a chat yet"))?;
            tokio::task::spawn_blocking(move || cursor_agent_chat::read_chat_history(&chat_id))
                .await
                .map_err(|error| format!("Reading the chat failed: {error}"))?
        }
        AgentKind::Codex => {
            #[cfg(unix)]
            if crate::services::agents::codex_local::socket_path().is_some_and(|path| path.exists())
            {
                let session_id = match agent.session_id {
                    Some(id) => id,
                    None => {
                        codex::get_local_thread(
                            session
                                .directory
                                .as_deref()
                                .ok_or("The Codex pane has no working directory")?,
                        )
                        .await
                        .map_err(|error| error.to_string())?
                        .id
                    }
                };
                return codex_chat::read_local_chat_history(&session_id).await;
            }
            let session_id = agent
                .session_id
                .ok_or_else(|| format!("Codex in {name} hasn't started its rollout yet"))?;
            tokio::task::spawn_blocking(move || codex_chat::read_chat_history(&session_id))
                .await
                .map_err(|error| format!("Reading the chat failed: {error}"))?
        }
    }
}

/// Types `prompt` into the pane the agent of one of the app's sessions runs
/// in, and presses Enter.
pub async fn send_prompt_to_session(
    settings: &Settings,
    open_files: &OpenFileCache,
    name: &str,
    prompt: &str,
) -> Result<(), String> {
    let prompt = prompt.trim();
    if prompt.is_empty() {
        return Err("The prompt is empty".to_string());
    }
    if is_rex_block_id(name) {
        let session = get_session_agent(settings, open_files, name).await?;
        let agent = session
            .agent
            .ok_or_else(|| format!("No agent is running in the Rex terminal {name}"))?;
        return rex::send_prompt(name, prompt, agent.pid).await;
    }
    let session = get_session(settings, open_files, name).await?;
    let pane_id = session
        .agent
        .and_then(|agent| agent.tmux_pane_id)
        .ok_or_else(|| format!("No agent pane found in {name}"))?;
    Tmux::new(&settings.tmux_path)
        .send_prompt_to_pane(&pane_id, prompt)
        .await
}

pub(crate) fn validate_app_session_name(settings: &Settings, name: &str) -> Result<(), String> {
    tmux::validate_session_name(name)?;
    if !has_session_name_prefix(&settings.session_name_prefix, name) {
        return Err(format!("{name} is not a session this app started"));
    }
    Ok(())
}

/// The running tmux sessions the app started (see `has_session_name_prefix`).
async fn find_app_session(tmux: &Tmux, settings: &Settings, name: &str) -> Result<Session, String> {
    list_app_sessions(tmux, settings)
        .await?
        .into_iter()
        .find(|session| session.name == name)
        .ok_or_else(|| format!("There is no session named {name}"))
}

async fn list_app_sessions(tmux: &Tmux, settings: &Settings) -> Result<Vec<Session>, String> {
    Ok(tmux
        .list_sessions()
        .await?
        .into_iter()
        .filter(|session| has_session_name_prefix(&settings.session_name_prefix, &session.name))
        .collect())
}

/// The port a new session gets unless the user picks one: the lowest from
/// `FIRST_SESSION_PORT` up that none of the app's running sessions holds,
/// in tmux or Rex.
pub async fn get_default_session_port(settings: &Settings) -> Result<u16, String> {
    let used: Vec<u16> = list_all_session_ports(settings)
        .await?
        .into_iter()
        .map(|(_, port)| port)
        .collect();
    Ok(lowest_free_port(&used))
}

/// The ports the app's running tmux and Rex sessions hold, with the
/// session's name. Rex's are left out when Rex doesn't answer.
async fn list_all_session_ports(settings: &Settings) -> Result<Vec<(String, u16)>, String> {
    let tmux = Tmux::new(&settings.tmux_path);
    let (tmux_ports, rex_ports) = tokio::join!(
        list_session_ports(&tmux, settings),
        list_rex_session_ports(settings)
    );
    let mut ports = tmux_ports?;
    match rex_ports {
        Ok(rex_ports) => ports.extend(rex_ports),
        Err(error) => tracing::debug!(%error, "Rex's session ports are unavailable"),
    }
    Ok(ports)
}

/// The ports the app's running tmux sessions hold, with the session's name.
async fn list_session_ports(
    tmux: &Tmux,
    settings: &Settings,
) -> Result<Vec<(String, u16)>, String> {
    let sessions = list_app_sessions(tmux, settings).await?;
    let ports = get_session_ports(tmux, &sessions).await;
    Ok(sessions
        .into_iter()
        .zip(ports)
        .filter_map(|(session, port)| Some((session.name, port?)))
        .collect())
}

/// The port of each session, all asked at the same time. A session with no
/// `PORT` variable, or one that isn't a number, has none.
async fn get_session_ports(tmux: &Tmux, sessions: &[Session]) -> Vec<Option<u16>> {
    join_all(sessions.iter().map(|session| async move {
        tmux.get_environment_variable(&session.name, PORT_VARIABLE)
            .await
            .ok()
            .flatten()
            .and_then(|value| value.parse().ok())
    }))
    .await
}

fn lowest_free_port(used: &[u16]) -> u16 {
    (FIRST_SESSION_PORT..=u16::MAX)
        .find(|port| !used.contains(port))
        .unwrap_or(FIRST_SESSION_PORT)
}

fn validate_port(port: u16) -> Result<(), String> {
    if port < LOWEST_ALLOWED_PORT {
        return Err(format!(
            "Port {port} needs root, pick one of {LOWEST_ALLOWED_PORT} or more"
        ));
    }
    Ok(())
}

/// The main checkouts of the repositories in the watched directories.
pub async fn list_watched_main_checkouts(settings: &Settings) -> Vec<PathBuf> {
    git_worktree::list_main_checkouts(&watched_directories(settings)).await
}

/// The app's worktrees (named with the prefix) in the repositories under the
/// watched directories.
pub async fn list_worktrees(settings: &Settings) -> Vec<Worktree> {
    git_worktree::list_worktrees(&watched_directories(settings))
        .await
        .into_iter()
        .filter(|worktree| has_session_name_prefix(&settings.session_name_prefix, &worktree.name))
        .collect()
}

fn watched_directories(settings: &Settings) -> Vec<PathBuf> {
    settings
        .watched_directories
        .iter()
        .map(|directory| expand_home(directory))
        .collect()
}

/// Each session with its agent and port, with no git status yet.
async fn get_session_statuses(
    tmux: &Tmux,
    open_files: &OpenFileCache,
    sessions: Vec<Session>,
) -> Result<Vec<SessionStatus>, String> {
    let ports = get_session_ports(tmux, &sessions).await;
    let agents = find_session_agents(tmux, open_files, sessions).await?;
    Ok(agents
        .into_iter()
        .zip(ports)
        .map(|(agent, port)| SessionStatus {
            session: agent.session,
            directory: agent.directory,
            agent: agent.agent,
            git: None,
            port,
            rex: None,
            in_worktree: false,
        })
        .collect())
}

/// Each session with the agent running in it. Panes and processes are
/// listed only when there are sessions to look at.
async fn find_session_agents(
    tmux: &Tmux,
    open_files: &OpenFileCache,
    sessions: Vec<Session>,
) -> Result<Vec<SessionAgent>, String> {
    if sessions.is_empty() {
        return Ok(Vec::new());
    }
    let panes = tmux.list_panes().await?;
    let processes = process::list_processes().await?;
    let claude_code_sessions = claude_code::list_sessions(&processes).await;
    let running_pids: Vec<u32> = processes.iter().map(|process| process.pid).collect();
    open_files.forget_exited_processes(&running_pids);

    Ok(join_all(sessions.into_iter().map(|session| {
        let session_panes: Vec<&Pane> = panes
            .iter()
            .filter(|pane| pane.session_name == session.name)
            .collect();
        let processes = &processes;
        let claude_code_sessions = &claude_code_sessions;
        async move {
            SessionAgent {
                directory: current_pane(&session_panes).map(|pane| pane.current_path.clone()),
                agent: find_agent(open_files, &session_panes, processes, claude_code_sessions)
                    .await,
                session,
                rex: None,
            }
        }
    }))
    .await)
}

/// The current pane of the session's current window.
fn current_pane<'a>(session_panes: &[&'a Pane]) -> Option<&'a Pane> {
    session_panes
        .iter()
        .find(|pane| pane.window_active && pane.active)
        .or(session_panes.first())
        .copied()
}

/// The Claude Code session running in one of the session's panes: the one
/// whose status file names the pane, else a `claude` process on a pane's
/// tty, which has no status yet (its file isn't written, or it's a Claude
/// Code that writes none). `claude_code_sessions` come most recently updated
/// first, so that one wins when several run in the session.
fn find_claude_code(
    session_panes: &[&Pane],
    processes: &[Process],
    claude_code_sessions: &[ClaudeCodeSession],
) -> Option<ClaudeCodeSession> {
    let reported = claude_code_sessions
        .iter()
        .find(|session| session_panes.iter().any(|pane| runs_in_pane(session, pane)));
    if let Some(session) = reported {
        return Some(session.clone());
    }

    let (process, pane) = find_process_in_panes(session_panes, processes, Process::is_claude_code)?;
    Some(ClaudeCodeSession {
        tmux_pane_id: Some(pane.id.clone()),
        ..ClaudeCodeSession::without_status_file(process.pid)
    })
}

/// The agent running in one of the session's panes: Claude Code (see
/// `find_claude_code`), else a Cursor `agent` process on a pane's tty, else
/// a `codex` process on one, with the pane it runs in.
async fn find_agent(
    open_files: &OpenFileCache,
    session_panes: &[&Pane],
    processes: &[Process],
    claude_code_sessions: &[ClaudeCodeSession],
) -> Option<AgentSession> {
    if let Some(session) = find_claude_code(session_panes, processes, claude_code_sessions) {
        return Some(AgentSession::from(session));
    }
    if let Some((process, pane)) =
        find_process_in_panes(session_panes, processes, Process::is_cursor_agent)
    {
        return Some(AgentSession {
            tmux_pane_id: Some(pane.id.clone()),
            ..cursor_agent::get_session(open_files, process.pid).await
        });
    }
    let (process, pane) = find_process_in_panes(session_panes, processes, Process::is_codex)?;
    Some(AgentSession {
        tmux_pane_id: Some(pane.id.clone()),
        ..codex::get_session(open_files, process.pid, &pane.current_path).await
    })
}

/// A process `is_agent` accepts on one of the session's panes' ttys, with
/// that pane.
fn find_process_in_panes<'a, 'p>(
    session_panes: &[&'p Pane],
    processes: &'a [Process],
    is_agent: impl Fn(&Process) -> bool,
) -> Option<(&'a Process, &'p Pane)> {
    processes
        .iter()
        .filter(|process| is_agent(process))
        .find_map(|process| {
            let pane = session_panes
                .iter()
                .find(|pane| process.tty.as_deref() == Some(pane.tty.as_str()))?;
            Some((process, *pane))
        })
}

fn runs_in_pane(session: &ClaudeCodeSession, pane: &Pane) -> bool {
    session.tmux_pane_id.as_deref() == Some(pane.id.as_str())
        && session.tmux_session_name.as_deref() == Some(pane.session_name.as_str())
}

/// Creates a session named `<prefix>-<name>`: a git worktree of
/// `repository` on a branch of that same name, created from `base_branch`
/// unless it exists (see `git_worktree::add_worktree`), and a tmux or Rex
/// session (`kind`) running the user's shell in it with `PORT` set to
/// `port`, with `command` typed in, shown in the terminal app or Rex.
/// Returns what the session's page is named by: the tmux session's full
/// name, prefix included, or the Rex terminal's block ID.
pub async fn create_session(
    settings: &Settings,
    kind: SessionKind,
    name: &str,
    repository: &str,
    base_branch: &str,
    command: &str,
    port: u16,
) -> Result<String, String> {
    let name = name.trim();
    let base_branch = base_branch.trim();
    tmux::validate_session_name(name)?;
    let session_name = add_session_name_prefix(&settings.session_name_prefix, name);
    tmux::validate_session_name(&session_name)?;
    validate_port(port)?;
    let repository = expand_home(repository.trim());
    if !repository.is_dir() {
        return Err(format!("{} is not a directory", repository.display()));
    }
    let repository_root = git_worktree::find_repository_root(&repository).await?;

    let tmux = Tmux::new(&settings.tmux_path);
    let exists = match kind {
        SessionKind::Tmux => tmux.has_session(&session_name).await?,
        SessionKind::Rex => has_rex_session(&session_name).await?,
    };
    if exists {
        return Err(format!(
            "A session named {session_name} already exists, open it from the list"
        ));
    }
    let holder = list_all_session_ports(settings)
        .await?
        .into_iter()
        .find(|(_, held)| *held == port);
    if let Some((holder, _)) = holder {
        return Err(format!(
            "Port {port} is used by the session {holder}, pick another"
        ));
    }

    if git_worktree::worktree_path(&repository_root, &session_name).exists() {
        return Err(format!(
            "A worktree named {session_name} already exists in {}, continue it from the list",
            repository_root.display()
        ));
    }

    let worktree = git_worktree::add_worktree(&repository_root, &session_name, base_branch).await?;
    tracing::info!(
        "Added the worktree {} on the {} branch {}",
        worktree.path.display(),
        if worktree.branch_created {
            "new"
        } else {
            "existing"
        },
        worktree.branch
    );
    match kind {
        SessionKind::Tmux => {
            start_session_in_directory(
                settings,
                &session_name,
                &worktree.path,
                command,
                port,
                false,
            )
            .await?;
            Ok(session_name)
        }
        SessionKind::Rex => {
            start_rex_session_in_directory(&session_name, &worktree.path, command, port).await
        }
    }
}

/// Whether Rex has a session labeled `label`. Fails when Rex isn't running,
/// so no worktree is made for a session that can't start.
async fn has_rex_session(label: &str) -> Result<bool, String> {
    if !rex::is_installed() {
        return Err("Rex isn't installed".to_string());
    }
    let terminals = rex::list_terminals()
        .await
        .map_err(|error| format!("Rex isn't answering, is the Rex app open? {error}"))?;
    Ok(terminals
        .iter()
        .any(|terminal| terminal.session_label == label))
}

/// Creates the Rex session `session_name` running the user's shell in
/// `directory` with `PORT` set to `port`, its window labeled with the port
/// (see `REX_PORT_WINDOW_LABEL_PREFIX`), types `command` into it and shows
/// it in the Rex app. Returns the terminal's block ID.
async fn start_rex_session_in_directory(
    session_name: &str,
    directory: &Path,
    command: &str,
    port: u16,
) -> Result<String, String> {
    let port = port.to_string();
    let window_label = format!("{REX_PORT_WINDOW_LABEL_PREFIX}{port}");
    let terminal = rex::create_session(
        session_name,
        &window_label,
        &directory.display().to_string(),
        &[(PORT_VARIABLE, &port)],
    )
    .await?;
    tracing::info!("Started the Rex session {session_name} with {PORT_VARIABLE}={port}");
    if !command.trim().is_empty() {
        rex::send_command(&terminal.block_id, command.trim()).await?;
    }
    Ok(terminal.block_id)
}

/// Starts a session again in one of the app's worktrees (see
/// `SessionSummaries::worktrees`): a tmux session named after the worktree,
/// running the user's shell in it with the default port (see
/// `get_default_session_port`) and the command that resumes the agent last
/// chatting in it typed in (see `continue_command.rs`), opened in the
/// terminal app. `name` is the worktree's name, prefix included.
pub async fn continue_session(settings: &Settings, name: &str) -> Result<ShowOutcome, String> {
    let worktree = find_worktree(settings, name).await?;
    let tmux = Tmux::new(&settings.tmux_path);
    if tmux.has_session(name).await? {
        return Err(format!(
            "A session named {name} is already running, open it from the list"
        ));
    }
    let port = get_default_session_port(settings).await?;
    let directory = PathBuf::from(&worktree.path);
    let command = {
        let directory = directory.clone();
        tokio::task::spawn_blocking(move || continue_command::find_continue_command(&directory))
            .await
            .map_err(|error| format!("Finding the agent to continue failed: {error}"))?
    };

    start_session_in_directory(settings, name, &directory, &command, port, true).await
}

/// Finishes a session by merging its branch into `into_branch`, the main
/// branch or the base branch the session's branch was created from, a
/// fast-forward only (see `git_worktree::merge_worktree`), removing its
/// worktree, deleting the branch and closing its tmux session, like
/// `bin/worktree merge`. `name` is the worktree's name, prefix included.
/// Returns what was done, for the log.
pub async fn merge_session(
    settings: &Settings,
    name: &str,
    into_branch: &str,
) -> Result<String, String> {
    let SessionWorktree { worktree, rex } = find_session_worktree(settings, name).await?;
    let base_branch = match &worktree.branch {
        Some(branch) => git_status::get_base_branch(&worktree.path, branch).await,
        None => None,
    };
    if into_branch != settings.main_branch && base_branch.as_deref() != Some(into_branch) {
        return Err(format!(
            "{name} can only merge into {} or the branch it was created from",
            settings.main_branch
        ));
    }
    git_worktree::merge_worktree(&worktree, into_branch).await?;
    let artifacts_deleted = delete_worktree_artifacts(&worktree).await;
    let session_closed = close_sessions_if_running(settings, &worktree.name, rex.as_ref()).await?;
    Ok(format!(
        "Merged {name} into {into_branch}, removed the worktree and deleted the branch{artifacts_deleted}{session_closed}"
    ))
}

/// Rebases a session's branch onto `onto_branch`, without asking the agent.
/// Like a merge, `onto_branch` is the main branch or the one the session
/// was created from. Returns what was done, for the log.
pub async fn rebase_session(
    settings: &Settings,
    name: &str,
    onto_branch: &str,
) -> Result<String, String> {
    let worktree = find_session_worktree(settings, name).await?.worktree;
    let base_branch = match &worktree.branch {
        Some(branch) => git_status::get_base_branch(&worktree.path, branch).await,
        None => None,
    };
    if onto_branch != settings.main_branch && base_branch.as_deref() != Some(onto_branch) {
        return Err(format!(
            "{name} can only rebase onto {} or the branch it was created from",
            settings.main_branch
        ));
    }
    git_worktree::rebase_worktree(&worktree, onto_branch).await
}

/// Commits every change in a session's worktree with `message`, without
/// asking the agent. `history` says what of the chat is saved in the
/// worktree's `history/` folder first, so the commit has it. Returns what
/// was done, for the log.
pub async fn commit_session(
    settings: &Settings,
    open_files: &OpenFileCache,
    name: &str,
    message: &str,
    history: HistoryOption,
) -> Result<String, String> {
    let message = message.trim();
    if message.is_empty() {
        return Err("The commit message is empty".to_string());
    }
    let worktree = find_session_worktree(settings, name).await?.worktree;
    let saved = if history == HistoryOption::None {
        Vec::new()
    } else {
        let chat = get_agent_chat_history(settings, open_files, name).await?;
        let today = chrono::Local::now().date_naive();
        history::save(&worktree, &chat, history, today).await?
    };
    let commit = git_worktree::commit_all(&worktree, message).await?;
    let history_saved = match saved.len() {
        0 => String::new(),
        count => format!(
            ", with {count} history file{}",
            if count == 1 { "" } else { "s" }
        ),
    };
    Ok(format!("Committed {commit} in {name}{history_saved}"))
}

/// Finishes a session by removing its worktree, keeping the branch, and
/// closing its tmux session, like `bin/worktree close`. `name` is the
/// worktree's name, prefix included. Returns what was done, for the log.
pub async fn close_session(settings: &Settings, name: &str) -> Result<String, String> {
    let SessionWorktree { worktree, rex } = find_session_worktree(settings, name).await?;
    git_worktree::close_worktree(&worktree, &settings.main_branch).await?;
    let artifacts_deleted = delete_worktree_artifacts(&worktree).await;
    let session_closed = close_sessions_if_running(settings, &worktree.name, rex.as_ref()).await?;
    Ok(format!(
        "Removed the worktree of {name}, keeping its branch{artifacts_deleted}{session_closed}"
    ))
}

/// Deletes the artifacts of a worktree that is gone, kept in its
/// repository's main checkout. Returns a phrase for the log: the worktree
/// is gone either way, so a failure is only reported.
async fn delete_worktree_artifacts(worktree: &Worktree) -> String {
    let artifacts = ArtifactsServer::of_main_checkout(Path::new(&worktree.repository));
    let deleted = match ArtifactsFolder::new(Path::new(&worktree.repository), &worktree.name) {
        Ok(folder) => artifacts.delete_folder(&folder).await,
        Err(error) => Err(error),
    };
    match deleted {
        Ok(()) => ", and deleted its artifacts".to_string(),
        Err(error) => {
            tracing::warn!("{error}");
            format!(", but kept its artifacts: {error}")
        }
    }
}

/// One of the app's worktrees, by name.
async fn find_worktree(settings: &Settings, name: &str) -> Result<Worktree, String> {
    tmux::validate_session_name(name)?;
    if !has_session_name_prefix(&settings.session_name_prefix, name) {
        return Err(format!("{name} is not a worktree this app created"));
    }
    list_worktrees(settings)
        .await
        .into_iter()
        .find(|worktree| worktree.name == name)
        .ok_or_else(|| format!("There is no worktree named {name} under the watched directories"))
}

/// A worktree, with the Rex session to close with it when the app started
/// that session.
struct SessionWorktree {
    worktree: Worktree,
    rex: Option<Terminal>,
}

/// The worktree of one of the app's sessions. `name` is the worktree's name,
/// prefix included, or a Rex terminal's block ID.
async fn find_session_worktree(settings: &Settings, name: &str) -> Result<SessionWorktree, String> {
    if !is_rex_block_id(name) {
        let worktree = find_worktree(settings, name).await?;
        return Ok(SessionWorktree {
            worktree,
            rex: None,
        });
    }
    let terminal = rex::list_terminals()
        .await?
        .into_iter()
        .find(|terminal| terminal.block_id == name)
        .ok_or_else(|| format!("There is no Rex terminal {name}"))?;
    let directory = rex::get_foreground(name)
        .await?
        .map(|foreground| foreground.cwd);
    let worktrees = list_worktrees(settings).await;
    let worktree = match_rex_worktree(&worktrees, &terminal, directory.as_deref())
        .ok_or_else(|| format!("The Rex terminal {name} is not in a worktree this app created"))?;
    let started_here = terminal.session_label == worktree.name;
    Ok(SessionWorktree {
        worktree,
        rex: started_here.then_some(terminal),
    })
}

/// The worktree a Rex terminal is in: the one named like its Rex session,
/// else the one holding its foreground program's directory.
fn match_rex_worktree(
    worktrees: &[Worktree],
    terminal: &Terminal,
    directory: Option<&str>,
) -> Option<Worktree> {
    worktrees
        .iter()
        .find(|worktree| worktree.name == terminal.session_label)
        .or_else(|| {
            let directory = Path::new(directory?);
            worktrees
                .iter()
                .find(|worktree| directory.starts_with(&worktree.path))
        })
        .cloned()
}

/// Closes the worktree's tmux session and its Rex session when they're
/// running. Returns a phrase for the log.
async fn close_sessions_if_running(
    settings: &Settings,
    name: &str,
    rex: Option<&Terminal>,
) -> Result<String, String> {
    let mut closed = close_tmux_session_if_running(settings, name)
        .await?
        .to_string();
    if let Some(terminal) = rex {
        rex::kill_session(&terminal.session_id).await?;
        closed.push_str(", and closed the Rex session");
    }
    Ok(closed)
}

/// Closes the tmux session `name` when it's running. Returns a phrase for
/// the log.
async fn close_tmux_session_if_running(
    settings: &Settings,
    name: &str,
) -> Result<&'static str, String> {
    let tmux = Tmux::new(&settings.tmux_path);
    if !tmux.has_session(name).await? {
        return Ok("");
    }
    tmux.kill_session(name).await?;
    Ok(", and closed the tmux session")
}

/// Creates the tmux session `session_name` running the user's shell in
/// `directory` with `PORT` set to `port`, types `command` into it and, with
/// `open_window`, opens it in the terminal app.
async fn start_session_in_directory(
    settings: &Settings,
    session_name: &str,
    directory: &Path,
    command: &str,
    port: u16,
    open_window: bool,
) -> Result<ShowOutcome, String> {
    let tmux = Tmux::new(&settings.tmux_path);
    tmux.create_session(
        session_name,
        &settings.shell,
        &directory.display().to_string(),
        &[(PORT_VARIABLE, &port.to_string())],
    )
    .await?;
    tracing::info!("Started the session {session_name} with {PORT_VARIABLE}={port}");
    tmux.show_session_in_window_title(session_name).await?;
    if !command.trim().is_empty() {
        tmux.send_command(session_name, command.trim()).await?;
    }

    if open_window {
        terminal_app::open_window(settings.terminal_app, &settings.tmux_path, session_name).await?;
    }
    Ok(ShowOutcome::Opened)
}

/// Brings the terminal window of one of the app's sessions to the front, or
/// opens one. `name` is the full session name, prefix included. The window
/// title is set again in case the session was created by an earlier run.
pub async fn show_session_in_terminal_app(
    settings: &Settings,
    name: &str,
) -> Result<ShowOutcome, String> {
    if is_rex_block_id(name) {
        return show_rex_terminal(name).await;
    }
    validate_app_session_name(settings, name)?;
    let tmux = Tmux::new(&settings.tmux_path);
    if !tmux.has_session(name).await? {
        return Err(format!("There is no session named {name}"));
    }

    tmux.show_session_in_window_title(name).await?;
    let client_ttys = tmux.list_client_ttys(name).await?;
    terminal_app::show_tmux_session(
        settings.terminal_app,
        &settings.tmux_path,
        name,
        &client_ttys,
    )
    .await
}

/// Shows the Rex session a terminal is in, in the Rex app.
async fn show_rex_terminal(block_id: &str) -> Result<ShowOutcome, String> {
    let terminal = find_rex_terminal(block_id).await?;
    match rex::show_session(&terminal.session_id).await? {
        0 => Err("No Rex app is open to show the session in".to_string()),
        _ => Ok(ShowOutcome::Focused),
    }
}

/// One of the Rex terminals on this machine, by block ID.
async fn find_rex_terminal(block_id: &str) -> Result<Terminal, String> {
    rex::list_terminals()
        .await?
        .into_iter()
        .find(|terminal| terminal.block_id == block_id)
        .ok_or_else(|| format!("There is no Rex terminal {block_id}"))
}

/// The `http://localhost:<PORT>` of one of the app's sessions, to open in
/// a browser.
pub async fn get_session_browser_url(settings: &Settings, name: &str) -> Result<String, String> {
    if is_rex_block_id(name) {
        let terminal = find_rex_terminal(name).await?;
        let port = rex_port_of(&terminal.window_label)
            .ok_or_else(|| format!("{} has no {PORT_VARIABLE} to open", terminal.session_label))?;
        return Ok(localhost_url(port));
    }
    validate_app_session_name(settings, name)?;
    let tmux = Tmux::new(&settings.tmux_path);
    let port: u16 = tmux
        .get_environment_variable(name, PORT_VARIABLE)
        .await?
        .and_then(|value| value.parse().ok())
        .ok_or_else(|| format!("{name} has no {PORT_VARIABLE} to open"))?;
    Ok(localhost_url(port))
}

/// The address on the server of the artifacts of the checkout one of the
/// app's sessions is in, to open in a browser; an error when the server
/// doesn't show its repository's.
pub async fn get_session_artifacts_url(
    settings: &Settings,
    repositories: &ArtifactsRepositories,
    name: &str,
) -> Result<String, String> {
    let directory = find_session_directory(settings, name).await?;
    let (artifacts, folder) = find_checkout_artifacts(&directory).await?;
    if !repositories.contains(&artifacts) {
        return Err(format!(
            "{name}'s artifacts can't be shown: its repository isn't in {}, or another of the same name is",
            settings.watched_directories.join(", ")
        ));
    }
    Ok(artifacts.folder_path(&folder))
}

/// Saves an image, sent as base64, in the artifacts of the checkout one of
/// the app's sessions is in, kept in that repository's main checkout, and
/// returns its path, for its agent to read.
pub async fn save_prompt_image_for_session(
    settings: &Settings,
    name: &str,
    media_type: &str,
    data_base64: &str,
) -> Result<String, String> {
    let bytes = BASE64_STANDARD
        .decode(data_base64)
        .map_err(|error| format!("The image isn't valid base64: {error}"))?;
    let directory = find_session_directory(settings, name).await?;
    let (artifacts, folder) = find_checkout_artifacts(&directory).await?;
    let path = artifacts
        .save_prompt_image(&folder, media_type, &bytes)
        .await?;
    Ok(path.to_string_lossy().into_owned())
}

/// The directory the session `name` is working in.
async fn find_session_directory(settings: &Settings, name: &str) -> Result<PathBuf, String> {
    if is_rex_block_id(name) {
        let terminal = find_rex_terminal(name).await?;
        let directory = rex::get_foreground(&terminal.block_id)
            .await?
            .map(|foreground| foreground.cwd)
            .ok_or_else(|| format!("{name} has no directory to find artifacts for"))?;
        return Ok(PathBuf::from(directory));
    }
    validate_app_session_name(settings, name)?;
    let tmux = Tmux::new(&settings.tmux_path);
    let session = find_app_session(&tmux, settings, name).await?;
    let panes = tmux.list_panes().await?;
    let session_panes: Vec<&Pane> = panes
        .iter()
        .filter(|pane| pane.session_name == session.name)
        .collect();
    let directory = current_pane(&session_panes)
        .map(|pane| pane.current_path.clone())
        .ok_or_else(|| format!("{name} has no directory to find artifacts for"))?;
    Ok(PathBuf::from(directory))
}

fn localhost_url(port: u16) -> String {
    format!("http://localhost:{port}")
}

/// The root of the git repository the app runs in, else the directory it
/// runs in. Apps launched from Finder run in `/`, so then the user's home
/// directory.
fn detect_directory() -> PathBuf {
    let home = std::env::var("HOME").map(PathBuf::from).ok();
    std::env::current_dir()
        .ok()
        .filter(|directory| directory != Path::new("/"))
        .map(|directory| find_git_root(&directory).unwrap_or(directory))
        .or(home)
        .unwrap_or_else(|| PathBuf::from("/"))
}

/// The nearest directory at or above `directory` with a `.git` entry. It's a
/// file in worktrees and submodules, a directory otherwise.
fn find_git_root(directory: &Path) -> Option<PathBuf> {
    directory
        .ancestors()
        .find(|ancestor| ancestor.join(".git").exists())
        .map(Path::to_path_buf)
}

/// Expands a leading `~` to the user's home directory, like a shell does.
pub(crate) fn expand_home(path: &str) -> PathBuf {
    let Ok(home) = std::env::var("HOME") else {
        return PathBuf::from(path);
    };
    match path.strip_prefix('~') {
        Some("") => PathBuf::from(home),
        Some(rest) if rest.starts_with('/') => Path::new(&home).join(&rest[1..]),
        _ => PathBuf::from(path),
    }
}

/// The user's login shell. Apps launched from Finder get `SHELL` too.
async fn detect_shell() -> String {
    if let Ok(shell) = std::env::var("SHELL")
        && !shell.is_empty()
    {
        return shell;
    }

    let user = std::env::var("USER").unwrap_or_default();
    let output = Command::new("dscl")
        .args([".", "-read", &format!("/Users/{user}"), "UserShell"])
        .output()
        .await;
    output
        .ok()
        .and_then(|output| {
            String::from_utf8_lossy(&output.stdout)
                .strip_prefix("UserShell:")
                .map(|shell| shell.trim().to_string())
        })
        .filter(|shell| !shell.is_empty())
        .unwrap_or_else(|| FALLBACK_SHELL.to_string())
}

/// Asks the user's login shell, since an app launched from Finder doesn't
/// get the PATH the user's terminal has, then tries the usual places.
async fn detect_tmux_path(shell: &str) -> String {
    let login_shell = Command::new(shell)
        .args(["-l", "-c", "command -v tmux"])
        .kill_on_drop(true)
        .output();
    if let Ok(Ok(output)) = tokio::time::timeout(LOGIN_SHELL_TIMEOUT, login_shell).await {
        let stdout = String::from_utf8_lossy(&output.stdout);
        if let Some(path) = stdout
            .lines()
            .map(str::trim)
            .find(|line| line.starts_with('/'))
        {
            return path.to_string();
        }
    }

    COMMON_TMUX_PATHS
        .into_iter()
        .find(|path| std::path::Path::new(path).exists())
        .unwrap_or("tmux")
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pane(session_name: &str, id: &str, tty: &str, active: bool) -> Pane {
        Pane {
            session_name: session_name.into(),
            window_index: 0,
            window_name: "zsh".into(),
            window_active: true,
            id: id.into(),
            index: 0,
            active,
            pid: 1,
            tty: tty.into(),
            dead: false,
            current_command: "zsh".into(),
            current_path: format!("/code/{id}"),
        }
    }

    fn claude_process(pid: u32, tty: &str) -> Process {
        Process {
            pid,
            parent_pid: 1,
            process_group_id: pid,
            foreground_process_group_id: pid,
            in_foreground: true,
            tty: Some(tty.into()),
            state_code: "S+".into(),
            state: crate::services::process::ProcessState::Sleeping,
            cpu_percent: 0.0,
            name: "claude".into(),
            command: "/Users/me/.local/share/claude/versions/2.1.309".into(),
        }
    }

    fn cursor_agent_process(pid: u32, tty: &str) -> Process {
        Process {
            name: "agent".into(),
            command: "/Users/me/.local/bin/agent".into(),
            ..claude_process(pid, tty)
        }
    }

    fn reported_session(pid: u32, tmux_location: &str) -> ClaudeCodeSession {
        ClaudeCodeSession {
            status: Some("busy".into()),
            tmux_session_name: Some(tmux_location.split(':').next().unwrap_or("").into()),
            tmux_pane_id: tmux_location.rsplit('.').next().map(str::to_string),
            tmux_location: Some(tmux_location.into()),
            ..ClaudeCodeSession::without_status_file(pid)
        }
    }

    #[test]
    fn names_sessions_with_the_prefix() {
        assert_eq!(add_session_name_prefix("arc", "claude"), "arc-claude");
        assert!(has_session_name_prefix("arc", "arc-claude"));
        assert!(!has_session_name_prefix("arc", "arc-"));
        assert!(!has_session_name_prefix("arc", "arc"));
        assert!(!has_session_name_prefix("arc", "arcm-claude"));
        assert!(!has_session_name_prefix("arc", "claude"));
    }

    #[test]
    fn finds_the_claude_code_session_in_a_sessions_panes() {
        let panes = [
            pane("arc-review", "%1", "ttys001", false),
            pane("arc-review", "%2", "ttys002", true),
            pane("other", "%3", "ttys003", true),
        ];
        let review_panes: Vec<&Pane> = panes.iter().take(2).collect();
        let other_panes: Vec<&Pane> = panes.iter().skip(2).collect();
        let processes = [claude_process(10, "ttys002"), claude_process(30, "ttys003")];
        let reported = [reported_session(30, "other:@1.%3")];

        let in_review = find_claude_code(&review_panes, &processes, &reported)
            .expect("the claude process on the pane's tty is found");
        assert_eq!(in_review.pid, 10);
        assert_eq!(in_review.status, None);
        assert_eq!(in_review.tmux_pane_id.as_deref(), Some("%2"));

        let in_other = find_claude_code(&other_panes, &processes, &reported)
            .expect("the reported session is found");
        assert_eq!(in_other.pid, 30);
        assert_eq!(in_other.status.as_deref(), Some("busy"));

        assert_eq!(find_claude_code(&[], &processes, &reported), None);
        assert_eq!(
            current_pane(&review_panes).map(|pane| pane.id.as_str()),
            Some("%2")
        );
    }

    #[test]
    fn finds_the_cursor_agent_process_in_a_sessions_panes() {
        let panes = [
            pane("arc-review", "%1", "ttys001", true),
            pane("other", "%2", "ttys002", true),
        ];
        let review_panes: Vec<&Pane> = panes.iter().take(1).collect();
        let processes = [
            cursor_agent_process(10, "ttys001"),
            cursor_agent_process(20, "ttys002"),
            claude_process(30, "ttys001"),
        ];

        let (process, pane) =
            find_process_in_panes(&review_panes, &processes, Process::is_cursor_agent)
                .expect("the agent process on the pane's tty is found");
        assert_eq!(process.pid, 10);
        assert_eq!(pane.id, "%1");
        assert_eq!(
            find_process_in_panes(&[], &processes, Process::is_cursor_agent),
            None
        );
    }

    #[tokio::test]
    async fn gives_browser_urls_only_for_the_apps_sessions() {
        let settings = Settings {
            shell: "/bin/zsh".into(),
            terminal_app: TerminalApp::Terminal,
            tmux_path: "tmux".into(),
            session_name_prefix: "arc".into(),
            watched_directories: vec![],
            main_branch: "main".into(),
        };
        let refused = get_session_browser_url(&settings, "other-session").await;
        assert_eq!(
            refused,
            Err("other-session is not a session this app started".into())
        );
        assert_eq!(localhost_url(4040), "http://localhost:4040");
    }

    #[test]
    fn validates_rex_block_ids() {
        assert!(validate_rex_block_id("block:01a24247-eeba-7cc5").is_ok());
        assert!(validate_rex_block_id("block:").is_err());
        assert!(validate_rex_block_id("arc-a").is_err());
        assert!(validate_rex_block_id("block:a/b").is_err());
    }

    #[test]
    fn reads_the_port_in_a_rex_window_label() {
        assert_eq!(rex_port_of("PORT=4005"), Some(4005));
        assert_eq!(rex_port_of("PORT="), None);
        assert_eq!(rex_port_of("PORT=abc"), None);
        assert_eq!(rex_port_of("Window 20e0534a"), None);
    }

    fn terminal_in(session_label: &str) -> Terminal {
        Terminal {
            block_id: "block:one".into(),
            session_id: "session:one".into(),
            session_label: session_label.into(),
            window_label: "Window".into(),
        }
    }

    fn worktree_named(name: &str) -> Worktree {
        Worktree {
            name: name.into(),
            path: format!("/code/app/.worktrees/{name}"),
            branch: Some(name.into()),
            repository: "/code/app".into(),
        }
    }

    #[test]
    fn matches_a_rex_terminal_to_its_worktree_by_label_then_directory() {
        let worktrees = [worktree_named("arc-a"), worktree_named("arc-b")];
        let by_label = match_rex_worktree(&worktrees, &terminal_in("arc-b"), Some("/elsewhere"));
        assert_eq!(by_label.map(|worktree| worktree.name), Some("arc-b".into()));
        let by_directory = match_rex_worktree(
            &worktrees,
            &terminal_in("shy-moor"),
            Some("/code/app/.worktrees/arc-a/core"),
        );
        assert_eq!(
            by_directory.map(|worktree| worktree.name),
            Some("arc-a".into())
        );
        assert!(
            match_rex_worktree(&worktrees, &terminal_in("shy-moor"), Some("/code/app")).is_none()
        );
        assert!(match_rex_worktree(&worktrees, &terminal_in("shy-moor"), None).is_none());
    }

    #[test]
    fn tells_rex_block_ids_from_tmux_session_names() {
        assert!(is_rex_block_id(
            "block:01a24211-7670-7042-bce4-8271f227e288"
        ));
        assert!(!is_rex_block_id("arc-fix-login"));
    }

    #[test]
    fn gives_the_lowest_free_port() {
        assert_eq!(lowest_free_port(&[]), 4001);
        assert_eq!(lowest_free_port(&[4001, 4002]), 4003);
        assert_eq!(lowest_free_port(&[4002, 4040]), 4001);
        assert_eq!(lowest_free_port(&[4001, 4003]), 4002);
    }

    #[test]
    fn refuses_ports_that_need_root() {
        assert!(validate_port(80).is_err());
        assert!(validate_port(1024).is_ok());
        assert!(validate_port(4001).is_ok());
    }

    #[test]
    fn expands_a_leading_tilde() {
        let home = std::env::var("HOME").expect("HOME is set");
        assert_eq!(expand_home("~"), PathBuf::from(&home));
        assert_eq!(expand_home("~/code"), Path::new(&home).join("code"));
        assert_eq!(expand_home("/tmp/~"), PathBuf::from("/tmp/~"));
        assert_eq!(expand_home("~other/code"), PathBuf::from("~other/code"));
    }

    #[test]
    fn finds_the_nearest_git_root() {
        let root = std::env::temp_dir().join(format!("arc-git-root-{}", std::process::id()));
        let nested = root.join("repo/sub/dir");
        std::fs::create_dir_all(&nested).expect("directories are created");
        std::fs::create_dir(root.join("repo/.git")).expect(".git is created");

        let found = find_git_root(&nested);
        let outside = find_git_root(&root);
        std::fs::remove_dir_all(&root).expect("directories are removed");

        assert_eq!(found, Some(root.join("repo")));
        assert_eq!(outside, None);
    }
}
