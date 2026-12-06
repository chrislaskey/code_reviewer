//! The sessions API, `app_core::app::sessions::host`: the tmux sessions
//! and git worktrees on the server's machine, and the coding agents in
//! them. It runs programs there, so only an app's bearer token reaches
//! it. Showing a session in a terminal window is for the machine itself:
//! a request not sent to the machine's own address, as one through
//! `tailscale serve` from the tailnet, is refused. A device, for its
//! bells, the notifications it collects and its push token, is the hash of its
//! bearer token, `device_id_of`.

pub mod artifacts;

use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use serde::Deserialize;

use app_core::app::server_state::ServerState;
use app_core::app::sessions::directories::DirectoriesWithRepositories;
use app_core::app::sessions::history::HistoryOption;
use app_core::app::sessions::notifications::SessionNotification;
use app_core::app::sessions::summaries::SessionSummaries;
use app_core::app::sessions::{DetectedSettings, NewSession, SessionStatus};
use app_core::data::accounts_tokens;
use app_core::deployment::Deployment;
use app_core::services::agents::chat::ChatHistory;
use app_core::services::terminal_app::ShowOutcome;

use crate::api_error::ApiError;
use crate::user_auth::{CurrentToken, CurrentUserFromBearerToken, is_localhost};

/// The largest image pasted into a prompt, sent as base64.
pub const PROMPT_IMAGE_MAX_BYTES: usize = 64 * 1024 * 1024;

/// The header `tailscale serve` adds to a request from the tailnet.
const TAILSCALE_USER_LOGIN_HEADER: &str = "tailscale-user-login";

/// The header `tailscale serve` adds to every request it passes on.
const FORWARDED_FOR_HEADER: &str = "x-forwarded-for";

#[derive(Deserialize)]
pub struct DirectoriesFields {
    pub directories: Vec<String>,
}

#[derive(Deserialize)]
pub struct NewPrompt {
    pub prompt: String,
}

#[derive(Deserialize)]
pub struct NewPromptImage {
    pub media_type: String,
    pub data_base64: String,
}

#[derive(Deserialize)]
pub struct NewCommit {
    pub message: String,
    #[serde(default)]
    pub history: HistoryOption,
}

#[derive(Deserialize)]
pub struct NewRebase {
    pub onto_branch: String,
}

#[derive(Deserialize)]
pub struct NewMerge {
    pub into_branch: String,
}

#[derive(Deserialize)]
pub struct BellFields {
    pub enabled: bool,
}

/// Whether a request was sent to this machine's own address, not
/// through `tailscale serve`. Asked of the address, since serve leaves
/// out `Tailscale-User-Login` for a tagged device; serve keeps the
/// tailnet `Host` and always adds `X-Forwarded-For`.
fn is_from_this_machine(headers: &HeaderMap) -> bool {
    is_localhost(headers)
        && !headers.contains_key(TAILSCALE_USER_LOGIN_HEADER)
        && !headers.contains_key(FORWARDED_FOR_HEADER)
}

/// The device a request is from: its sign-in's token, hashed as the
/// server keeps it, so a sign-out ends it.
fn device_id_of(token: &str) -> String {
    accounts_tokens::hash(token)
}

pub async fn settings_get(
    State(state): State<Arc<ServerState>>,
    State(deployment): State<Deployment>,
    CurrentUserFromBearerToken(_user): CurrentUserFromBearerToken,
) -> Json<DetectedSettings> {
    Json(state.sessions.settings_get(&deployment).await)
}

pub async fn directories_get(
    State(state): State<Arc<ServerState>>,
    State(deployment): State<Deployment>,
    CurrentUserFromBearerToken(_user): CurrentUserFromBearerToken,
) -> Json<DirectoriesWithRepositories> {
    Json(state.sessions.directories_get(&deployment).await)
}

pub async fn directories_update(
    State(state): State<Arc<ServerState>>,
    State(deployment): State<Deployment>,
    CurrentUserFromBearerToken(_user): CurrentUserFromBearerToken,
    Json(fields): Json<DirectoriesFields>,
) -> Result<Json<DirectoriesWithRepositories>, ApiError> {
    Ok(Json(
        state
            .sessions
            .directories_update(&deployment, fields.directories)
            .await?,
    ))
}

pub async fn default_port_get(
    State(state): State<Arc<ServerState>>,
    State(deployment): State<Deployment>,
    CurrentUserFromBearerToken(_user): CurrentUserFromBearerToken,
) -> Result<Json<u16>, ApiError> {
    Ok(Json(state.sessions.default_port_get(&deployment).await?))
}

pub async fn list(
    State(state): State<Arc<ServerState>>,
    State(deployment): State<Deployment>,
    CurrentUserFromBearerToken(_user): CurrentUserFromBearerToken,
    CurrentToken(token): CurrentToken,
) -> Result<Json<SessionSummaries>, ApiError> {
    Ok(Json(
        state
            .sessions
            .list(&deployment, &device_id_of(&token))
            .await?,
    ))
}

pub async fn create(
    State(state): State<Arc<ServerState>>,
    State(deployment): State<Deployment>,
    CurrentUserFromBearerToken(_user): CurrentUserFromBearerToken,
    Json(new): Json<NewSession>,
) -> Result<Json<String>, ApiError> {
    Ok(Json(state.sessions.create(&deployment, &new).await?))
}

pub async fn get(
    State(state): State<Arc<ServerState>>,
    State(deployment): State<Deployment>,
    CurrentUserFromBearerToken(_user): CurrentUserFromBearerToken,
    Path(name): Path<String>,
) -> Result<Json<SessionStatus>, ApiError> {
    Ok(Json(state.sessions.get(&deployment, &name).await?))
}

pub async fn delete(
    State(state): State<Arc<ServerState>>,
    State(deployment): State<Deployment>,
    CurrentUserFromBearerToken(_user): CurrentUserFromBearerToken,
    Path(name): Path<String>,
) -> Result<Json<String>, ApiError> {
    Ok(Json(state.sessions.delete(&deployment, &name).await?))
}

pub async fn chat_get(
    State(state): State<Arc<ServerState>>,
    State(deployment): State<Deployment>,
    CurrentUserFromBearerToken(_user): CurrentUserFromBearerToken,
    Path(name): Path<String>,
) -> Result<Json<ChatHistory>, ApiError> {
    Ok(Json(state.sessions.chat_get(&deployment, &name).await?))
}

pub async fn prompts_create(
    State(state): State<Arc<ServerState>>,
    State(deployment): State<Deployment>,
    CurrentUserFromBearerToken(_user): CurrentUserFromBearerToken,
    Path(name): Path<String>,
    Json(new): Json<NewPrompt>,
) -> Result<Json<()>, ApiError> {
    Ok(Json(
        state
            .sessions
            .prompts_create(&deployment, &name, &new.prompt)
            .await?,
    ))
}

pub async fn prompt_images_create(
    State(state): State<Arc<ServerState>>,
    State(deployment): State<Deployment>,
    CurrentUserFromBearerToken(_user): CurrentUserFromBearerToken,
    Path(name): Path<String>,
    Json(new): Json<NewPromptImage>,
) -> Result<Json<String>, ApiError> {
    let path = state
        .sessions
        .prompt_images_create(&deployment, &name, &new.media_type, &new.data_base64)
        .await?;
    Ok(Json(path))
}

pub async fn continuations_create(
    State(state): State<Arc<ServerState>>,
    State(deployment): State<Deployment>,
    CurrentUserFromBearerToken(_user): CurrentUserFromBearerToken,
    Path(name): Path<String>,
) -> Result<Json<ShowOutcome>, ApiError> {
    Ok(Json(
        state
            .sessions
            .continuations_create(&deployment, &name)
            .await?,
    ))
}

pub async fn commits_create(
    State(state): State<Arc<ServerState>>,
    State(deployment): State<Deployment>,
    CurrentUserFromBearerToken(_user): CurrentUserFromBearerToken,
    Path(name): Path<String>,
    Json(new): Json<NewCommit>,
) -> Result<Json<String>, ApiError> {
    Ok(Json(
        state
            .sessions
            .commits_create(&deployment, &name, &new.message, new.history)
            .await?,
    ))
}

pub async fn rebases_create(
    State(state): State<Arc<ServerState>>,
    State(deployment): State<Deployment>,
    CurrentUserFromBearerToken(_user): CurrentUserFromBearerToken,
    Path(name): Path<String>,
    Json(new): Json<NewRebase>,
) -> Result<Json<String>, ApiError> {
    Ok(Json(
        state
            .sessions
            .rebases_create(&deployment, &name, &new.onto_branch)
            .await?,
    ))
}

pub async fn merges_create(
    State(state): State<Arc<ServerState>>,
    State(deployment): State<Deployment>,
    CurrentUserFromBearerToken(_user): CurrentUserFromBearerToken,
    Path(name): Path<String>,
    Json(new): Json<NewMerge>,
) -> Result<Json<String>, ApiError> {
    Ok(Json(
        state
            .sessions
            .merges_create(&deployment, &name, &new.into_branch)
            .await?,
    ))
}

pub async fn terminal_windows_create(
    State(state): State<Arc<ServerState>>,
    State(deployment): State<Deployment>,
    CurrentUserFromBearerToken(_user): CurrentUserFromBearerToken,
    headers: HeaderMap,
    Path(name): Path<String>,
) -> Result<Json<ShowOutcome>, ApiError> {
    if !is_from_this_machine(&headers) {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "The terminal app opens only on the computer running the server; copy the attach command to use the session from here",
        ));
    }
    Ok(Json(
        state
            .sessions
            .terminal_windows_create(&deployment, &name)
            .await?,
    ))
}

pub async fn browser_url_get(
    State(state): State<Arc<ServerState>>,
    State(deployment): State<Deployment>,
    CurrentUserFromBearerToken(_user): CurrentUserFromBearerToken,
    Path(name): Path<String>,
) -> Result<Json<String>, ApiError> {
    Ok(Json(
        state.sessions.browser_url_get(&deployment, &name).await?,
    ))
}

pub async fn artifacts_url_get(
    State(state): State<Arc<ServerState>>,
    State(deployment): State<Deployment>,
    CurrentUserFromBearerToken(_user): CurrentUserFromBearerToken,
    Path(name): Path<String>,
) -> Result<Json<String>, ApiError> {
    Ok(Json(
        state.sessions.artifacts_url_get(&deployment, &name).await?,
    ))
}

pub async fn bell_get(
    State(state): State<Arc<ServerState>>,
    State(deployment): State<Deployment>,
    CurrentUserFromBearerToken(_user): CurrentUserFromBearerToken,
    CurrentToken(token): CurrentToken,
    Path(name): Path<String>,
) -> Result<Json<bool>, ApiError> {
    Ok(Json(
        state
            .sessions
            .bell_get(&deployment, &device_id_of(&token), &name)
            .await?,
    ))
}

pub async fn bell_update(
    State(state): State<Arc<ServerState>>,
    State(deployment): State<Deployment>,
    CurrentUserFromBearerToken(_user): CurrentUserFromBearerToken,
    CurrentToken(token): CurrentToken,
    Path(name): Path<String>,
    Json(fields): Json<BellFields>,
) -> Result<Json<bool>, ApiError> {
    let enabled = state
        .sessions
        .bell_update(&deployment, &device_id_of(&token), &name, fields.enabled)
        .await?;
    Ok(Json(enabled))
}

/// The notifications waiting for the device, else the next ones within
/// 25 seconds, else none.
pub async fn notifications_waiting_list(
    State(state): State<Arc<ServerState>>,
    State(deployment): State<Deployment>,
    CurrentUserFromBearerToken(_user): CurrentUserFromBearerToken,
    CurrentToken(token): CurrentToken,
) -> Json<Vec<SessionNotification>> {
    Json(
        state
            .sessions
            .notifications_wait(&deployment, &device_id_of(&token))
            .await,
    )
}
