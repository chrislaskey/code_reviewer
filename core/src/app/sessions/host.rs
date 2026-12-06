//! The sessions as the server's machine runs them, `SessionHost`: what
//! the routes call, one method each, with the state they share kept in
//! `ServerState` for as long as the server is up. A device, for its bells
//! and the notifications it collects, is the hash of its sign-in's token;
//! its bells are kept in the server's data folder, `data_directory`. A
//! phone's push tokens are the template's, kept under the same sign-in.

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use thiserror::Error;
use tokio::sync::OnceCell;

use crate::app::sessions::artifacts::{ArtifactsRepositories, FoundArtifact};
use crate::app::sessions::directories::{self, DirectoriesWithRepositories, SessionDirectories};
use crate::app::sessions::history::HistoryOption;
use crate::app::sessions::notifications::{SessionNotification, SessionNotifications};
use crate::app::sessions::summaries::{SessionSummaries, SessionSummaryCache};
use crate::app::sessions::{self, DetectedSettings, NewSession, SessionStatus, Settings};
use crate::data::accounts_push_tokens::{self, PushToken};
use crate::data::accounts_tokens::{self, Context};
use crate::data::app_users;
use crate::database::Database;
use crate::deployment::{Deployment, now};
use crate::services::agents::chat::ChatHistory;
use crate::services::agents::recent_writes::OpenFileCache;
use crate::services::git_worktree;
use crate::services::push::{Push, PushError};
use crate::services::terminal_app::ShowOutcome;

/// The main checkout of the repository the server runs in, whichever
/// worktree it runs in.
fn find_current_main_checkout() -> Option<PathBuf> {
    let directory = std::env::current_dir().ok()?;
    git_worktree::find_main_checkout_blocking(&directory)
}

/// The server's data folder when its database is not a SQLite file:
/// `axum/data/`, where dev's SQLite file is.
const DEFAULT_DATA_DIRECTORY: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../axum/data");
/// How long a device's request for notifications waits for one.
const NOTIFICATIONS_WAIT: Duration = Duration::from_secs(25);
/// Which pushes a phone shows together.
const PUSH_THREAD: &str = "sessions";

/// Why a session could not be listed, made or changed, as the tools on
/// the server's machine said.
#[derive(Debug, Error)]
#[error("{0}")]
pub struct SessionError(pub String);

/// The sessions' shared state.
pub struct SessionHost {
    /// The shell, terminal app and tmux, detected on first use.
    settings: OnceCell<DetectedSettings>,
    /// The sessions list, served at once and refreshed behind it.
    summaries: SessionSummaryCache,
    /// The file each Cursor or Codex process writes, so `lsof` isn't run
    /// on every refresh.
    open_files: Arc<OpenFileCache>,
    /// The main checkout of the repository the server runs in, its
    /// artifacts shown first; `None` outside a repository, as the
    /// installed app runs.
    main_checkout: Option<PathBuf>,
    /// Each device's bells, and the notifications it hasn't collected,
    /// read on first use from the server's data folder.
    notifications: OnceLock<SessionNotifications>,
    /// The directories listed for new sessions, read on first use from
    /// the server's data folder.
    directories: OnceLock<SessionDirectories>,
}

impl Default for SessionHost {
    fn default() -> SessionHost {
        let open_files = Arc::new(OpenFileCache::new());
        SessionHost {
            settings: OnceCell::new(),
            summaries: SessionSummaryCache::new(Arc::clone(&open_files)),
            open_files,
            main_checkout: find_current_main_checkout(),
            notifications: OnceLock::new(),
            directories: OnceLock::new(),
        }
    }
}

impl SessionHost {
    /// The sessions' state, with the bells in `data_directory`.
    pub fn open(data_directory: &Path) -> SessionHost {
        let host = SessionHost::default();
        let _ = host.notifications.set(open_notifications(data_directory));
        let _ = host.directories.set(open_directories(data_directory));
        host
    }

    /// The detected settings, with the watched directories as listed now.
    async fn detected_settings(&self, deployment: &Deployment) -> DetectedSettings {
        let mut detected = self
            .settings
            .get_or_init(sessions::detect_settings)
            .await
            .clone();
        detected.settings.watched_directories = self.directories(deployment).list();
        detected
    }

    async fn settings(&self, deployment: &Deployment) -> Settings {
        self.detected_settings(deployment).await.settings
    }

    /// The detected shell, terminal app and tmux, and where new sessions start.
    pub async fn settings_get(&self, deployment: &Deployment) -> DetectedSettings {
        self.detected_settings(deployment).await
    }

    /// The directories listed for new sessions' repositories, and the
    /// repositories found in them.
    pub async fn directories_get(&self, deployment: &Deployment) -> DirectoriesWithRepositories {
        let listed = self.directories(deployment).list();
        directories::list_with_repositories(&listed).await
    }

    /// Replaces the listed directories, which are the watched directories
    /// too, and answers them with their repositories.
    pub async fn directories_update(
        &self,
        deployment: &Deployment,
        directories: Vec<String>,
    ) -> Result<DirectoriesWithRepositories, SessionError> {
        let listed = self
            .directories(deployment)
            .update(directories)
            .map_err(SessionError)?;
        self.summaries.forget().await;
        Ok(directories::list_with_repositories(&listed).await)
    }

    /// The listed directories, read on first use from `deployment`'s data
    /// folder, see `data_directory`.
    fn directories(&self, deployment: &Deployment) -> &SessionDirectories {
        self.directories
            .get_or_init(|| open_directories(&data_directory(deployment)))
    }

    /// The port a new session gets unless the user picks one: the lowest
    /// free one among the running sessions.
    pub async fn default_port_get(&self, deployment: &Deployment) -> Result<u16, SessionError> {
        sessions::get_default_session_port(&self.settings(deployment).await)
            .await
            .map_err(SessionError)
    }

    /// The tmux sessions the app started, each with its agent status and
    /// `device_id`'s bell, and its worktrees without a session, as found up
    /// to a few seconds ago.
    pub async fn list(
        &self,
        deployment: &Deployment,
        device_id: &str,
    ) -> Result<SessionSummaries, SessionError> {
        let mut summaries = self.list_without_bells(deployment).await?;
        let notifications = self.notifications(deployment);
        for session in &mut summaries.sessions {
            session.notifications_enabled = notifications.is_enabled(&session.name, device_id);
        }
        Ok(summaries)
    }

    /// The sessions list as cached, with every bell off.
    pub async fn list_without_bells(
        &self,
        deployment: &Deployment,
    ) -> Result<SessionSummaries, SessionError> {
        self.summaries
            .list_session_summaries(&self.settings(deployment).await)
            .await
            .map_err(SessionError)
    }

    /// One session, with its agent and git status. `name` is the full
    /// session name, prefix included.
    pub async fn get(
        &self,
        deployment: &Deployment,
        name: &str,
    ) -> Result<SessionStatus, SessionError> {
        sessions::get_session(&self.settings(deployment).await, &self.open_files, name)
            .await
            .map_err(SessionError)
    }

    /// A git worktree of `repository` on a branch named `name`, from
    /// `base_branch` unless the branch exists, and a tmux or Rex session in
    /// it (`kind`) with `PORT` set to `port`, `command` typed into it and
    /// shown in the terminal app or Rex. Answers what the session's page is
    /// named by: the tmux session's full name or the Rex terminal's block ID.
    pub async fn create(
        &self,
        deployment: &Deployment,
        new: &NewSession,
    ) -> Result<String, SessionError> {
        let created = sessions::create_session(
            &self.settings(deployment).await,
            new.kind,
            &new.name,
            &new.repository,
            &new.base_branch,
            &new.command,
            new.port,
        )
        .await;
        if created.is_ok() {
            self.directories_add_repository(deployment, &new.repository)
                .await;
        }
        self.summaries.forget().await;
        created.map_err(SessionError)
    }

    /// Adds a new session's repository to the listed directories when none
    /// holds it, so its worktree is watched. A failure is logged, as the
    /// session is made either way.
    async fn directories_add_repository(&self, deployment: &Deployment, repository: &str) {
        let directory = sessions::expand_home(repository.trim());
        let added = match git_worktree::find_checkout(&directory).await {
            Ok(checkout) => {
                self.directories(deployment)
                    .add_repository(&checkout.main_checkout)
                    .await
            }
            Err(error) => Err(error),
        };
        match added {
            Ok(true) => tracing::info!("Added {repository} to the session directories"),
            Ok(false) => {}
            Err(error) => {
                tracing::warn!("Adding {repository} to the session directories failed: {error}")
            }
        }
    }

    /// Removes a session's worktree, keeping its branch, and closes its
    /// tmux session. Answers what was done.
    pub async fn delete(
        &self,
        deployment: &Deployment,
        name: &str,
    ) -> Result<String, SessionError> {
        let closed = sessions::close_session(&self.settings(deployment).await, name).await;
        self.summaries.forget().await;
        self.remove_bells_after(deployment, &closed, name);
        closed.map_err(SessionError)
    }

    /// The chat of the agent in a session, read from the transcript it writes.
    pub async fn chat_get(
        &self,
        deployment: &Deployment,
        name: &str,
    ) -> Result<ChatHistory, SessionError> {
        sessions::get_agent_chat_history(&self.settings(deployment).await, &self.open_files, name)
            .await
            .map_err(SessionError)
    }

    /// Types `prompt` into the agent's pane and presses Enter.
    pub async fn prompts_create(
        &self,
        deployment: &Deployment,
        name: &str,
        prompt: &str,
    ) -> Result<(), SessionError> {
        sessions::send_prompt_to_session(
            &self.settings(deployment).await,
            &self.open_files,
            name,
            prompt,
        )
        .await
        .map_err(SessionError)
    }

    /// Saves an image, sent as base64, in the artifacts of a session's
    /// checkout, in its own repository, and answers its path, to put in a prompt.
    pub async fn prompt_images_create(
        &self,
        deployment: &Deployment,
        name: &str,
        media_type: &str,
        data_base64: &str,
    ) -> Result<String, SessionError> {
        sessions::save_prompt_image_for_session(
            &self.settings(deployment).await,
            name,
            media_type,
            data_base64,
        )
        .await
        .map_err(SessionError)
    }

    /// Starts a tmux session again in a worktree, named after it, and opens
    /// it in the terminal app.
    pub async fn continuations_create(
        &self,
        deployment: &Deployment,
        name: &str,
    ) -> Result<ShowOutcome, SessionError> {
        let continued = sessions::continue_session(&self.settings(deployment).await, name).await;
        self.summaries.forget().await;
        continued.map_err(SessionError)
    }

    /// Commits every change in a session's worktree with `message`, after
    /// saving the history `history` says in it. Answers what was done.
    pub async fn commits_create(
        &self,
        deployment: &Deployment,
        name: &str,
        message: &str,
        history: HistoryOption,
    ) -> Result<String, SessionError> {
        let committed = sessions::commit_session(
            &self.settings(deployment).await,
            &self.open_files,
            name,
            message,
            history,
        )
        .await;
        self.summaries.forget().await;
        committed.map_err(SessionError)
    }

    /// Rebases a session's branch onto `onto_branch`. Answers what was done.
    pub async fn rebases_create(
        &self,
        deployment: &Deployment,
        name: &str,
        onto_branch: &str,
    ) -> Result<String, SessionError> {
        let rebased =
            sessions::rebase_session(&self.settings(deployment).await, name, onto_branch).await;
        self.summaries.forget().await;
        rebased.map_err(SessionError)
    }

    /// Merges a session's branch into `into_branch` (fast-forward only),
    /// removes its worktree, deletes the branch and closes its tmux
    /// session. Answers what was done.
    pub async fn merges_create(
        &self,
        deployment: &Deployment,
        name: &str,
        into_branch: &str,
    ) -> Result<String, SessionError> {
        let merged =
            sessions::merge_session(&self.settings(deployment).await, name, into_branch).await;
        self.summaries.forget().await;
        self.remove_bells_after(deployment, &merged, name);
        merged.map_err(SessionError)
    }

    /// Brings a session's terminal window to the front, or opens one.
    pub async fn terminal_windows_create(
        &self,
        deployment: &Deployment,
        name: &str,
    ) -> Result<ShowOutcome, SessionError> {
        sessions::show_session_in_terminal_app(&self.settings(deployment).await, name)
            .await
            .map_err(SessionError)
    }

    /// A session's `http://localhost:<port>`, to open in a browser.
    pub async fn browser_url_get(
        &self,
        deployment: &Deployment,
        name: &str,
    ) -> Result<String, SessionError> {
        sessions::get_session_browser_url(&self.settings(deployment).await, name)
            .await
            .map_err(SessionError)
    }

    /// The address of a session's artifacts on the server, such as
    /// `/artifacts/arc/arc-x/`; an error when the server doesn't
    /// run in a git checkout.
    pub async fn artifacts_url_get(
        &self,
        deployment: &Deployment,
        name: &str,
    ) -> Result<String, SessionError> {
        let repositories = self.artifacts_repositories(deployment).await;
        sessions::get_session_artifacts_url(&self.settings(deployment).await, &repositories, name)
            .await
            .map_err(SessionError)
    }

    /// What an address below `/artifacts/` shows, `path` decoded.
    pub async fn artifacts_find(&self, deployment: &Deployment, path: String) -> FoundArtifact {
        let repositories = self.artifacts_repositories(deployment).await;
        tokio::task::spawn_blocking(move || repositories.find(&path))
            .await
            .unwrap_or(FoundArtifact::Missing)
    }

    /// The artifacts shown: the server's own repository's, then those of
    /// the repositories in the watched directories, found again each time.
    async fn artifacts_repositories(&self, deployment: &Deployment) -> ArtifactsRepositories {
        let watched = sessions::list_watched_main_checkouts(&self.settings(deployment).await).await;
        let main_checkouts: Vec<PathBuf> =
            self.main_checkout.iter().cloned().chain(watched).collect();
        ArtifactsRepositories::new(&main_checkouts)
    }

    /// The bells and the notifications waiting, read on first use from
    /// `deployment`'s data folder, see `data_directory`.
    pub fn notifications(&self, deployment: &Deployment) -> &SessionNotifications {
        self.notifications
            .get_or_init(|| open_notifications(&data_directory(deployment)))
    }

    /// Whether `device_id`'s bell is on for a session.
    pub async fn bell_get(
        &self,
        deployment: &Deployment,
        device_id: &str,
        name: &str,
    ) -> Result<bool, SessionError> {
        self.validate_bell_session_name(deployment, name).await?;
        Ok(self.notifications(deployment).is_enabled(name, device_id))
    }

    /// Turns `device_id`'s bell for a session on or off: while on, the
    /// device is notified each time the session's agent finishes.
    pub async fn bell_update(
        &self,
        deployment: &Deployment,
        device_id: &str,
        name: &str,
        enabled: bool,
    ) -> Result<bool, SessionError> {
        self.validate_bell_session_name(deployment, name).await?;
        self.notifications(deployment)
            .set_enabled(name, device_id, enabled)
            .map_err(SessionError)?;
        Ok(enabled)
    }

    /// A bell's session is a tmux session the app started or a Rex terminal.
    async fn validate_bell_session_name(
        &self,
        deployment: &Deployment,
        name: &str,
    ) -> Result<(), SessionError> {
        if sessions::is_rex_block_id(name) {
            return sessions::validate_rex_block_id(name).map_err(SessionError);
        }
        sessions::validate_app_session_name(&self.settings(deployment).await, name)
            .map_err(SessionError)
    }

    /// The notifications waiting for `device_id`, else the next ones within
    /// 25 seconds, else none: for the device to ask again at once.
    pub async fn notifications_wait(
        &self,
        deployment: &Deployment,
        device_id: &str,
    ) -> Vec<SessionNotification> {
        self.notifications(deployment)
            .wait_for(device_id, NOTIFICATIONS_WAIT)
            .await
    }

    /// Pushes `notification` to the phones of each device whose bell is on
    /// for its session: the push tokens kept under the device's sign-in.
    /// Forgets the tokens the push service no longer takes.
    pub async fn send_push_notifications(
        &self,
        deployment: &Deployment,
        notification: &SessionNotification,
    ) {
        let Some(sender) = &deployment.push else {
            return;
        };
        let push = Push {
            title: notification.title.clone(),
            body: notification.body.clone(),
            badge: None,
            thread: PUSH_THREAD.to_string(),
            path: format!("/sessions/{}", notification.session_name),
        };
        for device_id in self
            .notifications(deployment)
            .list_device_ids_for(&notification.session_name)
        {
            let tokens = match push_tokens_of_device(deployment, &device_id).await {
                Ok(tokens) => tokens,
                Err(error) => {
                    tracing::warn!("Reading a device's push tokens failed: {error}");
                    continue;
                }
            };
            for token in tokens {
                match sender.send(&token, &push).await {
                    Ok(()) => {}
                    Err(error @ PushError::TokenNotValid(_)) => {
                        tracing::warn!("Pushing to a phone: {error}; forgetting its token");
                        if let Err(error) = push_token_delete(deployment, &token.token).await {
                            tracing::warn!("Forgetting a phone's push token failed: {error}");
                        }
                    }
                    Err(error) => tracing::warn!("Pushing to a phone: {error}"),
                }
            }
        }
    }

    /// Turns off every bell of each device with a bell on for `name` whose
    /// sign-in no longer works: it signed out, or its account was deleted.
    pub async fn remove_signed_out_devices(&self, deployment: &Deployment, name: &str) {
        let notifications = self.notifications(deployment);
        for device_id in notifications.list_device_ids_for(name) {
            match device_signs_in(deployment, &device_id).await {
                Ok(true) => {}
                Ok(false) => {
                    if let Err(error) = notifications.remove_device(&device_id) {
                        tracing::warn!("Forgetting a signed-out device failed: {error}");
                    }
                }
                Err(error) => tracing::warn!("Checking a device's sign-in failed: {error}"),
            }
        }
    }

    fn remove_bells_after(
        &self,
        deployment: &Deployment,
        finished: &Result<String, String>,
        name: &str,
    ) {
        if finished.is_ok()
            && let Err(error) = self
                .notifications(deployment)
                .remove_sessions(&[name.to_string()])
        {
            tracing::warn!("Turning off the bells of {name} failed: {error}");
        }
    }
}

/// Whether the token whose hash is `device_id` still signs a live user in.
async fn device_signs_in(deployment: &Deployment, device_id: &str) -> Result<bool, sqlx::Error> {
    let (api_made_after, session_made_after) = accounts_tokens::made_after_to_be_valid(now());
    let mut tx = deployment.begin().await?;
    let user = app_users::authentication::get_by_token_hash(
        &mut tx,
        device_id,
        api_made_after,
        session_made_after,
    )
    .await?;
    tx.commit().await?;
    Ok(user.is_some_and(|user| user.deleted_at.is_none()))
}

/// The push tokens kept under the sign-in whose token's hash is
/// `device_id`, none once it signed out.
async fn push_tokens_of_device(
    deployment: &Deployment,
    device_id: &str,
) -> Result<Vec<PushToken>, sqlx::Error> {
    let mut tx = deployment.begin().await?;
    let tokens = match accounts_tokens::get_valid(&mut tx, device_id, Context::Api, now()).await? {
        Some(sign_in) => accounts_push_tokens::list_of_user(&mut tx, sign_in.user_id)
            .await?
            .into_iter()
            .filter(|token| token.accounts_token_id == sign_in.id)
            .collect(),
        None => Vec::new(),
    };
    tx.commit().await?;
    Ok(tokens)
}

async fn push_token_delete(deployment: &Deployment, token: &str) -> Result<(), sqlx::Error> {
    let mut tx = deployment.begin().await?;
    accounts_push_tokens::delete_by_token(&mut tx, token).await?;
    tx.commit().await
}

/// The server's data folder: the folder of its SQLite file, which
/// `DATABASE_URL` names, else `DEFAULT_DATA_DIRECTORY`.
pub fn data_directory(deployment: &Deployment) -> PathBuf {
    if let Database::Sqlite(pool) = &deployment.database
        && let Some(folder) = pool.connect_options().get_filename().parent()
        && !folder.as_os_str().is_empty()
    {
        return folder.to_path_buf();
    }
    PathBuf::from(DEFAULT_DATA_DIRECTORY)
}

fn open_notifications(data_directory: &Path) -> SessionNotifications {
    SessionNotifications::open(data_directory).unwrap_or_else(|error| {
        tracing::warn!("The bells could not be read, so they start empty: {error}");
        SessionNotifications::empty(data_directory)
    })
}

fn open_directories(data_directory: &Path) -> SessionDirectories {
    SessionDirectories::open(data_directory).unwrap_or_else(|error| {
        tracing::warn!("The session directories could not be read, so none are listed: {error}");
        SessionDirectories::empty(data_directory)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounts::push_tokens::PushTokenNew;
    use crate::deployment::Role;
    use crate::services::push::PushSender;

    #[tokio::test]
    async fn session_host_data_directory_is_the_folder_of_the_sqlite_file() {
        let directory = tempfile::tempdir().expect("a directory");
        let database = Database::open_sqlite_file(&directory.path().join("server/app.db"))
            .await
            .expect("a database");
        let deployment = Deployment::new(database, Role::Server);

        assert_eq!(data_directory(&deployment), directory.path().join("server"));
    }

    #[tokio::test]
    async fn session_host_data_directory_of_a_database_in_memory_is_the_default() {
        let database = Database::open_sqlite_in_memory().await.expect("a database");
        let deployment = Deployment::new(database, Role::Server);

        assert_eq!(
            data_directory(&deployment),
            PathBuf::from(DEFAULT_DATA_DIRECTORY)
        );
    }

    #[tokio::test]
    async fn session_host_turns_off_the_bells_of_a_device_that_signed_out() {
        let database = Database::open_sqlite_in_memory().await.expect("a database");
        let deployment = Deployment::new(database, Role::Server);
        let email = "dana@example.com";
        let password = "correct horse battery";
        crate::accounts::users::create(&deployment, email, password)
            .await
            .expect("an account");
        let phone = crate::accounts::sign_in_with_password(&deployment, email, password)
            .await
            .expect("signed in");
        let laptop = crate::accounts::sign_in_with_password(&deployment, email, password)
            .await
            .expect("signed in");
        let directory = tempfile::tempdir().expect("a directory");
        let host = SessionHost::open(directory.path());
        let phone_id = accounts_tokens::hash(&phone.token);
        let laptop_id = accounts_tokens::hash(&laptop.token);
        for device_id in [&phone_id, &laptop_id] {
            host.notifications(&deployment)
                .set_enabled("arc-fix", device_id, true)
                .expect("a bell");
        }

        crate::accounts::sign_out(&deployment, &laptop.token)
            .await
            .expect("signed out");
        host.remove_signed_out_devices(&deployment, "arc-fix").await;

        assert_eq!(
            host.notifications(&deployment)
                .list_device_ids_for("arc-fix"),
            vec![phone_id]
        );
    }

    #[tokio::test]
    async fn session_host_pushes_to_the_phones_of_the_devices_whose_bell_is_on() {
        let database = Database::open_sqlite_in_memory().await.expect("a database");
        let deployment = Deployment::new(database, Role::Server).with_push(PushSender::memory());
        let directory = tempfile::tempdir().expect("a directory");
        let host = SessionHost::open(directory.path());
        for (email, push_token, bell) in [
            ("dana@example.com", "abc123", true),
            ("erin@example.com", "def456", false),
        ] {
            let (user, sign_in) = crate::sync::tests::user_with_token(&deployment, email).await;
            let phone = PushTokenNew {
                platform: "apple".to_string(),
                environment: "sandbox".to_string(),
                token: push_token.to_string(),
            };
            crate::accounts::push_tokens::update(&deployment, &sign_in, &user, &phone)
                .await
                .expect("its push token");
            host.notifications(&deployment)
                .set_enabled("arc-fix", &accounts_tokens::hash(&sign_in), bell)
                .expect("a bell");
        }

        let notification = SessionNotification {
            session_name: "arc-fix".to_string(),
            title: "arc-fix".to_string(),
            body: "Done".to_string(),
        };
        host.send_push_notifications(&deployment, &notification)
            .await;

        let sent = deployment.push.as_ref().expect("a sender").sent();
        assert_eq!(sent.len(), 1, "only the phone whose bell is on");
        assert_eq!(sent[0].0, "abc123");
        assert_eq!(sent[0].1.body, "Done");
        assert_eq!(sent[0].1.path, "/sessions/arc-fix");
    }
}
