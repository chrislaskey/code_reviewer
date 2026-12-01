//! File reactions answered by the remote backend, the
//! `files_reactions/*` operations of `docs/design/backend-protocol.md`.
//! The backend answers the rows; Rust counts them, as for its own.

use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use super::{FileReactionError, FileReactionWithUser, FileReactions};
use crate::app::reactions::{self, ReactionNew};
use crate::data::app_files_reactions::FileReaction;
use crate::data::app_users::User;
use crate::services::backend::RemoteBackend;

#[derive(Deserialize)]
struct Listed {
    rows: Vec<FileReactionWithUser>,
}

pub(super) async fn list(
    backend: &RemoteBackend,
    user: &User,
    file_id: Uuid,
    community_id: Uuid,
) -> Result<FileReactions, FileReactionError> {
    let request = json!({ "actor_id": user.id, "file_id": file_id });
    let Listed { rows } = backend.call("files_reactions/list", &request).await?;
    let rows: Vec<FileReactionWithUser> = rows
        .into_iter()
        .filter(|row| row.reaction.community_id == community_id)
        .collect();
    let reactions: Vec<&FileReaction> = rows.iter().map(|row| &row.reaction).collect();
    Ok(FileReactions {
        counts: reactions::count(&reactions, user.id),
        rows,
    })
}

pub(super) async fn create(
    backend: &RemoteBackend,
    user: &User,
    file_id: Uuid,
    community_id: Uuid,
    reaction: &ReactionNew,
) -> Result<FileReaction, FileReactionError> {
    let request = json!({
        "actor_id": user.id,
        "file_id": file_id,
        "community_id": community_id,
        "reaction": reaction,
    });
    Ok(backend.call("files_reactions/create", &request).await?)
}

pub(super) async fn delete(
    backend: &RemoteBackend,
    user: &User,
    id: Uuid,
) -> Result<(), FileReactionError> {
    let request = json!({ "actor_id": user.id, "id": id });
    let _: serde_json::Value = backend.call("files_reactions/delete", &request).await?;
    Ok(())
}
