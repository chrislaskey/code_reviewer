//! A person's reactions to a file, an emoji or another file, each given
//! in a community the file is in, under their membership there, see
//! `docs/design/reactions.md`. A live member reacts, offline too.
//! Taking a reaction back soft-deletes its row and giving it again
//! revives the same row. The person takes back their own, offline; an
//! admin of the community, `app:files_reactions:delete:community`, takes
//! back anyone's there, online. Leaving a community deletes the member's
//! reactions there with the membership, at the one moment, so rejoining
//! revives exactly those.
//!
//! The second reactions table, after `posts_reactions`: an app's own
//! resource gets reactions the same way.
//!
//! The server decides these rows as it does a post's community rows: a
//! device's event is applied through the same give and take back, and
//! the server's row comes back.

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use thiserror::Error;
use uuid::Uuid;

use crate::app::feeds::{CommunityFeedKind, FeedAbout, FeedKind, FeedRow, PersonalFeedKind};
use crate::app::memberships::{self, id_field};
use crate::app::reactions::{self, ReactionCount, ReactionNew};
use crate::app::{communities, files_communities, users};
use crate::data::app_events::{self, Conflicts, Event, EventKind};
use crate::data::app_files;
use crate::data::app_files_communities;
use crate::data::app_files_reactions::{self, AcceptedFileReaction, FileReaction, TABLE};
use crate::data::app_users::User;
use crate::data::app_users_communities::Membership;
use crate::database::Transaction;
use crate::deployment::{Deployment, Role, now};
use crate::helpers::json;
use crate::helpers::search::Before;
use crate::helpers::translations::t;
use crate::notifications::{NotificationKind, Notified};
use crate::permissions::{self, Access, PermittedIds};
use crate::sync::TableRow;
use crate::sync::VersionRange;
use crate::sync::event_table::{EventTable, Mode, Owner};
use crate::sync::events::{self, Answer, AnswerStatus};
use crate::sync::online_writes::{self, OnlineWriteError};
use crate::sync::synced_table::{LocalCreate, SyncedTable, SyncedTableServer, TableError};

#[cfg(feature = "remote-backend")]
mod from_backend;

const CREATE_FIELDS: &[&str] = &["file_id", "community_id", "emoji", "reaction_file_id"];
const UPDATE_FIELDS: &[&str] = &["deleted_at"];

#[derive(Debug, Error)]
pub enum FileReactionError {
    #[error("the file is not in community {community_id}")]
    UnknownFile { community_id: Uuid },
    #[error("not a member of community {community_id}")]
    NotAMember { community_id: Uuid },
    #[error("reaction {id} not found")]
    NotFound { id: Uuid },
    #[error("Your role in the community does not allow this")]
    PermissionMissing,
    #[error("only the person who reacted takes it back")]
    NotOwner,
    #[error("{0}")]
    Invalid(String),
    #[error("the change was refused: {0}")]
    Rejected(String),
    #[error(transparent)]
    Record(#[from] crate::sync::events::RecordError),
    #[error(transparent)]
    OnlineWrite(OnlineWriteError),
    /// The remote backend failed, or refused the reaction.
    #[cfg(feature = "remote-backend")]
    #[error(transparent)]
    Backend(#[from] crate::services::backend::BackendError),
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
}

/// A refusal by its reason, as the server answers it.
fn refused(reason: String) -> FileReactionError {
    match reason.as_str() {
        "not_owner" => FileReactionError::NotOwner,
        "permission_missing" => FileReactionError::PermissionMissing,
        _ => FileReactionError::Rejected(reason),
    }
}

impl From<OnlineWriteError> for FileReactionError {
    fn from(error: OnlineWriteError) -> FileReactionError {
        match error {
            OnlineWriteError::Rejected(reason) => refused(reason),
            error => FileReactionError::OnlineWrite(error),
        }
    }
}

impl From<serde_json::Error> for FileReactionError {
    fn from(error: serde_json::Error) -> FileReactionError {
        FileReactionError::Invalid(error.to_string())
    }
}

impl From<users::UserError> for FileReactionError {
    fn from(error: users::UserError) -> FileReactionError {
        FileReactionError::Invalid(error.to_string())
    }
}

/// A reaction as a page shows it, with who gave it; none once they are
/// gone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileReactionWithUser {
    pub reaction: FileReaction,
    pub user: Option<User>,
}

/// A file's reactions as a page shows them: counted, and each with who
/// gave it, newest first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileReactions {
    pub counts: Vec<ReactionCount>,
    pub rows: Vec<FileReactionWithUser>,
}

/// A file's reactions as a page gets them: with the ones the user may
/// take back, under `delete`, see `permitted_ids`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileReactionsListed {
    pub counts: Vec<ReactionCount>,
    pub rows: Vec<FileReactionWithUser>,
    pub permitted_ids: PermittedIds,
}

impl FileReactionsListed {
    /// The reactions with the ones the access lets the user take back.
    pub fn new(access: &Access, user: &User, reactions: FileReactions) -> FileReactionsListed {
        let permitted_ids = permitted_ids(access, user, &reactions.rows);
        FileReactionsListed {
            counts: reactions.counts,
            rows: reactions.rows,
            permitted_ids,
        }
    }
}

/// The file's reactions in the community, when the user is a live
/// member of it and the file is in it.
pub async fn list(
    deployment: &Deployment,
    user: &User,
    file_id: Uuid,
    community_id: Uuid,
) -> Result<FileReactions, FileReactionError> {
    #[cfg(feature = "remote-backend")]
    if let Some(backend) = &deployment.remote_backend {
        return from_backend::list(backend, user, file_id, community_id).await;
    }
    let mut tx = deployment.begin().await?;
    let rows: Vec<FileReaction> = app_files_reactions::list(
        &mut tx,
        app_files_reactions::Filter::FilesVisibleTo {
            user_id: user.id,
            file_ids: &[file_id],
        },
    )
    .await?
    .into_iter()
    .filter(|row| row.community_id == community_id)
    .collect();
    let mut user_ids: Vec<Uuid> = rows.iter().map(|row| row.user_id).collect();
    user_ids.sort();
    user_ids.dedup();
    let users = users::list_by_ids(&mut tx, &user_ids).await?;
    tx.commit().await?;
    let counts = reactions::count(&rows, user.id);
    let rows = rows
        .into_iter()
        .map(|reaction| FileReactionWithUser {
            user: users
                .iter()
                .find(|user| user.id == reaction.user_id)
                .cloned(),
            reaction,
        })
        .collect();
    Ok(FileReactions { counts, rows })
}

impl reactions::Reaction for FileReaction {
    fn id(&self) -> Uuid {
        self.id
    }

    fn user_id(&self) -> Uuid {
        self.user_id
    }

    fn emoji(&self) -> Option<&str> {
        self.emoji.as_deref()
    }

    fn file_id(&self) -> Option<Uuid> {
        self.reaction_file_id
    }
}

/// Gives the user's reaction to the file in the community, or gives it
/// again: their own row, so offline on a device.
pub async fn create(
    deployment: &Deployment,
    user: &User,
    file_id: Uuid,
    community_id: Uuid,
    reaction: &ReactionNew,
) -> Result<FileReaction, FileReactionError> {
    let reaction = &reaction.as_kept();
    #[cfg(feature = "remote-backend")]
    if let Some(backend) = &deployment.remote_backend {
        return from_backend::create(backend, user, file_id, community_id, reaction).await;
    }
    let (emoji, reaction_file_id) = match reaction {
        ReactionNew::Emoji(emoji) => (Some(emoji.as_str()), None),
        ReactionNew::File(reaction_file_id) => (None, Some(*reaction_file_id)),
    };
    let event = Event::create(
        TABLE,
        Uuid::now_v7(),
        json::object_fields(json!({
            "file_id": file_id,
            "community_id": community_id,
            "emoji": emoji,
            "reaction_file_id": reaction_file_id,
        })),
        now(),
    );
    let mut tx = deployment.begin().await?;
    let row = apply_in(&mut tx, deployment.role, user, &event)
        .await?
        .row()?;
    tx.commit().await?;
    Ok(row)
}

/// Takes the reaction back: the user's own, offline, or another's as an
/// admin of its community, which the server decides, so online on a
/// device.
pub async fn delete(
    deployment: &Deployment,
    user: &User,
    id: Uuid,
) -> Result<(), FileReactionError> {
    #[cfg(feature = "remote-backend")]
    if let Some(backend) = &deployment.remote_backend {
        return from_backend::delete(backend, user, id).await;
    }
    let applies_here = online_writes::applies_here(deployment).await?;
    let mut tx = deployment.begin().await?;
    let row = match app_files_reactions::replication::get(&mut tx, id).await? {
        Some(row) if row.deleted_at.is_none() => row,
        _ => return Err(FileReactionError::NotFound { id }),
    };
    let event = deleted_at_event(&row, json!(null), json!(now()));
    if row.user_id != user.id && !applies_here {
        tx.commit().await?;
        online_writes::send(deployment, user, event).await?;
        return Ok(());
    }
    apply_in(&mut tx, deployment.role, user, &event)
        .await?
        .row()?;
    tx.commit().await?;
    Ok(())
}

/// The reactions the user may take back, under `delete`: their own where
/// they hold `app:files_reactions:delete`, anyone's in a community where
/// they hold `app:files_reactions:delete:community`.
pub fn permitted_ids(access: &Access, user: &User, rows: &[FileReactionWithUser]) -> PermittedIds {
    let mut permitted = PermittedIds::default();
    for FileReactionWithUser { reaction, .. } in rows {
        let permission = if reaction.user_id == user.id {
            "app:files_reactions:delete"
        } else {
            "app:files_reactions:delete:community"
        };
        if permissions::enabled(access, reaction.community_id, permission) {
            permitted.insert("delete", reaction.id);
        }
    }
    permitted
}

fn deleted_at_event(row: &FileReaction, before: Value, after: Value) -> Event {
    Event::update(
        TABLE,
        row.id,
        row.version,
        json::object_fields(json!({ "deleted_at": before })),
        json::object_fields(json!({ "deleted_at": after })),
        now(),
    )
}

/// Applies an event of the user's to a row and answers it.
pub async fn apply_event(
    deployment: &Deployment,
    user: &User,
    event: &Event,
) -> Result<Answer, FileReactionError> {
    let mut tx = deployment.begin().await?;
    let applied = apply_in(&mut tx, deployment.role, user, event).await?;
    tx.commit().await?;
    Ok(applied.answer)
}

pub fn table_row(row: &FileReaction) -> Result<TableRow, FileReactionError> {
    Ok(TableRow {
        table: TABLE.to_string(),
        row: serde_json::to_value(row)?,
    })
}

/// Deletes the member's live reactions in the community with their
/// membership, at its moment.
async fn delete_with_membership(
    tx: &mut Transaction,
    role: Role,
    membership: &Membership,
) -> Result<(), FileReactionError> {
    for mut row in app_files_reactions::list(
        &mut *tx,
        app_files_reactions::Filter::Membership(membership.id),
    )
    .await?
    {
        row.deleted_at = membership.deleted_at;
        row.deleted_by_id = membership.deleted_by_id;
        write_changed(tx, role, &mut row).await?;
    }
    Ok(())
}

/// Revives the reactions that left with the membership at `left_at`.
async fn revive_with_membership(
    tx: &mut Transaction,
    role: Role,
    membership: &Membership,
    left_at: DateTime<Utc>,
) -> Result<(), FileReactionError> {
    for mut row in app_files_reactions::replication::list_of_membership_deleted_at(
        &mut *tx,
        membership.id,
        left_at,
    )
    .await?
    {
        row.deleted_at = None;
        row.deleted_by_id = None;
        write_changed(tx, role, &mut row).await?;
    }
    Ok(())
}

/// Writes the server's row over the device's, unless an event of the
/// device's for it is still pending, or the device does not have its
/// file: a reaction to a file taken out of the community; true when it
/// was written.
pub(crate) async fn apply_server_row(
    tx: &mut Transaction,
    row: &Value,
) -> Result<bool, FileReactionError> {
    let row: FileReaction = serde_json::from_value(row.clone())?;
    if app_events::has_pending(tx, TABLE, row.id).await? {
        return Ok(false);
    }
    if crate::data::app_files::replication::get(tx, row.file_id)
        .await?
        .is_none()
    {
        return Ok(false);
    }
    app_files_reactions::replication::upsert(&mut *tx, &row).await?;
    Ok(true)
}

async fn get_in(tx: &mut Transaction, id: Uuid) -> Result<Option<FileReaction>, FileReactionError> {
    Ok(app_files_reactions::replication::get(tx, id).await?)
}

/// Whether the file is live in the community.
async fn is_in_community(
    tx: &mut Transaction,
    file_id: Uuid,
    community_id: Uuid,
) -> Result<bool, FileReactionError> {
    let row = app_files_communities::replication::get_by_file_and_community(
        &mut *tx,
        file_id,
        community_id,
    )
    .await?;
    Ok(row.is_some_and(|row| row.deleted_at.is_none()))
}

struct Applied {
    answer: Answer,
    row: Option<FileReaction>,
}

impl Applied {
    fn row(self) -> Result<FileReaction, FileReactionError> {
        match (self.answer.status, self.row) {
            (AnswerStatus::Rejected, _) => Err(refused(
                self.answer.reason.unwrap_or_else(|| "rejected".to_string()),
            )),
            (_, Some(row)) => Ok(row),
            (_, None) => Err(FileReactionError::Invalid("no row".to_string())),
        }
    }
}

/// Applies the event in the transaction, as what the person meant: a
/// create gives the reaction, or gives it again, whatever the server
/// already holds for it; an update of `deleted_at` takes it back or
/// gives it again. Only by a live member of the community, to a file in
/// it.
async fn apply_in(
    tx: &mut Transaction,
    role: Role,
    user: &User,
    event: &Event,
) -> Result<Applied, FileReactionError> {
    if role == Role::Server
        && let Some(recorded) = app_events::get(tx, event.id).await?
    {
        let row = get_in(tx, event.row_id).await?;
        let server = row.as_ref().map(table_row).transpose()?;
        return Ok(Applied {
            answer: recorded.answer(server),
            row,
        });
    }
    // A retry is answered above without waiting for the feed. Two at once
    // both reach here, and the second fails on the event's id.
    crate::data::app_sync_versions::lock_for_role(tx, role).await?;

    let allowed = match event.kind {
        EventKind::Create => CREATE_FIELDS,
        EventKind::Update => UPDATE_FIELDS,
    };
    if let Some(reason) = events::not_editable(&event.changes, allowed) {
        let row = get_in(tx, event.row_id).await?;
        return rejected(event, reason, row);
    }

    let row = match event.kind {
        EventKind::Create => {
            let Some(file_id) = id_field(&event.changes, "file_id") else {
                return rejected(event, "unknown_file", None);
            };
            let Some(community_id) = id_field(&event.changes, "community_id") else {
                return rejected(event, "unknown_community", None);
            };
            let Some(membership) = memberships::get_live_in(tx, user.id, community_id)
                .await
                .map_err(invalid)?
            else {
                return rejected(event, "not_a_member", None);
            };
            if !is_in_community(tx, file_id, community_id).await? {
                return rejected(event, "unknown_file", None);
            }
            let now = now();
            let new = FileReaction {
                id: event.row_id,
                file_id,
                community_id,
                user_id: user.id,
                users_communities_id: membership.id,
                emoji: event
                    .changes
                    .get("emoji")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                reaction_file_id: id_field(&event.changes, "reaction_file_id"),
                inserted_at: event.row_inserted_at(now),
                updated_at: now,
                version: match role {
                    Role::Server => 1,
                    Role::Device => 0,
                },
                global_sync_version: None,
                deleted_at: None,
                deleted_by_id: None,
            };
            let accepted = match AcceptedFileReaction::new(new) {
                Ok(accepted) => accepted,
                Err(invalid) => return rejected(event, invalid.reason(), None),
            };
            let Some(community) = communities::get_in(tx, community_id)
                .await
                .map_err(|error| FileReactionError::Invalid(error.to_string()))?
            else {
                return rejected(event, "unknown_community", None);
            };
            let row = accepted.row();
            if !reactions::allows(
                &community.settings,
                row.emoji.as_deref(),
                row.reaction_file_id,
            ) {
                return rejected(event, "reaction_not_allowed", None);
            }
            match app_files_reactions::replication::get_same(&mut *tx, accepted.row()).await? {
                Some(existing) if existing.deleted_at.is_none() => existing,
                Some(taken_back) => give_again(tx, role, taken_back, &membership).await?,
                None => {
                    if let Some(existing) = get_in(tx, event.row_id).await? {
                        return rejected(event, "exists", Some(existing));
                    }
                    app_files_reactions::create(&mut *tx, role, accepted).await?
                }
            }
        }
        EventKind::Update => {
            let Some(row) = get_in(tx, event.row_id).await? else {
                return rejected(event, "unknown_row", None);
            };
            let deleted_at: Option<DateTime<Utc>> = match event.changes.get("deleted_at") {
                Some(value) => match serde_json::from_value(value.clone()) {
                    Ok(deleted_at) => deleted_at,
                    Err(error) => return rejected(event, format!("invalid: {error}"), Some(row)),
                },
                None => row.deleted_at,
            };
            match (row.deleted_at, deleted_at) {
                (Some(_), None) => {
                    if row.user_id != user.id {
                        return rejected(event, "not_owner", Some(row));
                    }
                    let Some(membership) = memberships::get_live_in(tx, user.id, row.community_id)
                        .await
                        .map_err(invalid)?
                    else {
                        return rejected(event, "not_a_member", Some(row));
                    };
                    if !is_in_community(tx, row.file_id, row.community_id).await? {
                        return rejected(event, "unknown_file", Some(row));
                    }
                    give_again(tx, role, row, &membership).await?
                }
                (None, Some(at)) => {
                    let access = permissions::of_user_in(tx, user).await?;
                    let permission = if row.user_id == user.id {
                        "app:files_reactions:delete"
                    } else {
                        "app:files_reactions:delete:community"
                    };
                    if !permissions::enabled(&access, row.community_id, permission) {
                        let reason = if row.user_id == user.id {
                            "permission_missing"
                        } else {
                            "not_owner"
                        };
                        return rejected(event, reason, Some(row));
                    }
                    let mut taken_back = row;
                    taken_back.deleted_at = Some(at);
                    taken_back.deleted_by_id = Some(user.id);
                    write_changed(tx, role, &mut taken_back).await?;
                    taken_back
                }
                _ => row,
            }
        }
    };
    let answer = Answer::applied(event.id, row.version, Conflicts::new(), table_row(&row)?);
    match role {
        Role::Server => events::record(tx, user.id, event, &answer).await?,
        Role::Device => events::queue(tx, user.id, event).await?,
    }
    Ok(Applied {
        answer,
        row: Some(row),
    })
}

/// Revives the row under the person's membership now.
async fn give_again(
    tx: &mut Transaction,
    role: Role,
    mut row: FileReaction,
    membership: &Membership,
) -> Result<FileReaction, FileReactionError> {
    row.users_communities_id = membership.id;
    row.deleted_at = None;
    row.deleted_by_id = None;
    write_changed(tx, role, &mut row).await?;
    Ok(row)
}

/// Writes the row over itself as the role does: the server increments
/// the version and sets the sync time.
async fn write_changed(
    tx: &mut Transaction,
    role: Role,
    row: &mut FileReaction,
) -> Result<(), FileReactionError> {
    row.updated_at = now();
    if role == Role::Server {
        row.version += 1;
    }
    *row = app_files_reactions::update(&mut *tx, role, row.clone()).await?;
    Ok(())
}

fn rejected(
    event: &Event,
    reason: impl Into<String>,
    row: Option<FileReaction>,
) -> Result<Applied, FileReactionError> {
    let server = row.as_ref().map(table_row).transpose()?;
    Ok(Applied {
        answer: Answer::rejected(event.id, reason, server),
        row,
    })
}

fn invalid(error: memberships::MembershipError) -> FileReactionError {
    match error {
        memberships::MembershipError::Database(error) => FileReactionError::Database(error),
        other => FileReactionError::Invalid(other.to_string()),
    }
}

/// Files' reactions as a synced table, see `synced_tables`.
pub struct Synced;

#[async_trait]
impl EventTable for Synced {
    fn table(&self) -> &'static str {
        TABLE
    }

    fn mode(&self) -> Mode {
        Mode::Offline
    }

    fn owner(&self) -> Owner {
        Owner::User { column: "user_id" }
    }

    async fn apply_in(
        &self,
        tx: &mut Transaction,
        role: Role,
        user: &User,
        event: &Event,
    ) -> Result<Answer, TableError> {
        Ok(apply_in(tx, role, user, event).await?.answer)
    }

    /// A reaction is given under its person's membership, so it leaves
    /// with it.
    async fn delete_with_membership(
        &self,
        tx: &mut Transaction,
        role: Role,
        membership: &Membership,
    ) -> Result<(), TableError> {
        Ok(delete_with_membership(tx, role, membership).await?)
    }

    async fn revive_with_membership(
        &self,
        tx: &mut Transaction,
        role: Role,
        membership: &Membership,
        left_at: DateTime<Utc>,
    ) -> Result<(), TableError> {
        Ok(revive_with_membership(tx, role, membership, left_at).await?)
    }
}

#[async_trait]
impl SyncedTable for Synced {
    fn foreign_keys(&self) -> &'static [(&'static str, &'static str)] {
        &[
            ("file_id", "app_files"),
            ("community_id", "app_communities"),
            ("user_id", "app_users"),
            ("users_communities_id", "app_users_communities"),
        ]
    }

    fn server(&self) -> Option<&dyn SyncedTableServer> {
        Some(self)
    }

    fn maker_column(&self) -> Option<&'static str> {
        Some("user_id")
    }

    async fn apply_server_row(
        &self,
        tx: &mut Transaction,
        _user: &User,
        row: &TableRow,
    ) -> Result<bool, TableError> {
        Ok(apply_server_row(tx, &row.row).await?)
    }

    async fn delete_row(&self, tx: &mut Transaction, id: Uuid) -> Result<(), TableError> {
        Ok(app_files_reactions::maintenance::delete(tx, id).await?)
    }

    async fn local_user_creates(
        &self,
        tx: &mut Transaction,
        user: &User,
    ) -> Result<Vec<LocalCreate>, TableError> {
        let rows = app_files_reactions::replication::list_of_user(tx, user.id).await?;
        Ok(rows
            .into_iter()
            .filter(|row| row.deleted_at.is_none())
            .map(|row| LocalCreate {
                id: row.id,
                inserted_at: row.inserted_at,
                parents: vec![row.file_id, row.community_id, row.users_communities_id],
                changes: json::object_fields(json!({
                    "file_id": row.file_id,
                    "community_id": row.community_id,
                    "emoji": row.emoji,
                    "reaction_file_id": row.reaction_file_id,
                })),
            })
            .collect())
    }

    async fn move_rows_to_community(
        &self,
        tx: &mut Transaction,
        from_community_id: Uuid,
        to: &Membership,
    ) -> Result<(), TableError> {
        Ok(app_files_reactions::maintenance::move_rows_to_community(
            tx,
            from_community_id,
            to.community_id,
            to.id,
        )
        .await?)
    }

    async fn prune(&self, tx: &mut Transaction, user: &User) -> Result<u64, TableError> {
        Ok(app_files_reactions::maintenance::prune(tx, user.id).await?)
    }
}

#[async_trait]
impl SyncedTableServer for Synced {
    async fn list_synced_after(
        &self,
        tx: &mut Transaction,
        user: &User,
        range: &VersionRange,
        limit: usize,
    ) -> Result<Vec<TableRow>, TableError> {
        let rows =
            app_files_reactions::replication::list_synced_after(tx, user.id, range, limit).await?;
        Ok(rows.iter().map(table_row).collect::<Result<_, _>>()?)
    }

    /// The file's live row in the community, which brings the file along,
    /// and the membership the reaction was given under. A reaction to a
    /// file taken out of the community brings no file, since the user
    /// may never have seen it.
    async fn parents(
        &self,
        tx: &mut Transaction,
        row: &TableRow,
    ) -> Result<Vec<TableRow>, TableError> {
        let row: FileReaction = serde_json::from_value(row.row.clone())?;
        let mut parents = Vec::new();
        if let Some(in_community) = app_files_communities::replication::get_by_file_and_community(
            tx,
            row.file_id,
            row.community_id,
        )
        .await?
            && in_community.deleted_at.is_none()
        {
            parents.push(files_communities::table_row(&in_community)?);
        }
        if let Some(membership) = memberships::get_in(tx, row.users_communities_id).await? {
            parents.push(memberships::table_row(&membership)?);
        }
        Ok(parents)
    }

    async fn list_live_in_community_after(
        &self,
        tx: &mut Transaction,
        community_id: Uuid,
        range: &VersionRange,
        limit: usize,
    ) -> Result<Vec<TableRow>, TableError> {
        let rows = app_files_reactions::replication::list_live_of_community_after(
            tx,
            community_id,
            range,
            limit,
        )
        .await?;
        Ok(rows.iter().map(table_row).collect::<Result<_, _>>()?)
    }
}

/// Reactions given to files in a community, in its feed, see
/// `app::feeds`.
pub struct CommunityFeed;

impl FeedKind for CommunityFeed {
    fn kind(&self) -> &'static str {
        "reaction"
    }

    fn grouped(&self) -> bool {
        true
    }
}

#[async_trait]
impl CommunityFeedKind for CommunityFeed {
    async fn list_in_community_before(
        &self,
        tx: &mut Transaction,
        community_id: Uuid,
        before: Option<Before>,
        limit: usize,
    ) -> Result<Vec<FeedRow>, TableError> {
        let rows =
            app_files_reactions::list_live_in_community_before(tx, community_id, before, limit)
                .await?;
        feed_rows(tx, rows).await
    }
}

/// Others' reactions to the files the user created, in the personal
/// feed, see `app::feeds`.
pub struct PersonalFeed;

impl FeedKind for PersonalFeed {
    fn kind(&self) -> &'static str {
        "reaction"
    }

    fn grouped(&self) -> bool {
        true
    }
}

/// Whom the personal feed's rows are for, see `notifications`.
#[async_trait]
impl NotificationKind for PersonalFeed {
    fn name(&self) -> &'static str {
        "file_reaction"
    }

    fn push_text(&self, locale: &str, actor_name: &str) -> String {
        t!(locale, "{name} reacted to your file", name = actor_name)
    }

    fn table(&self) -> &'static str {
        TABLE
    }

    async fn notified_of_row(
        &self,
        tx: &mut Transaction,
        id: Uuid,
    ) -> Result<Option<Notified>, TableError> {
        let Some(reaction) = app_files_reactions::replication::get(tx, id).await? else {
            return Ok(None);
        };
        if reaction.deleted_at.is_some() {
            return Ok(None);
        }
        let files = app_files::list_live_by_ids(tx, &[reaction.file_id]).await?;
        Ok(Some(Notified::of_others(
            reaction.user_id,
            files.into_iter().map(|file| file.created_by_id),
        )))
    }
}

#[async_trait]
impl PersonalFeedKind for PersonalFeed {
    async fn list_of_user_before(
        &self,
        tx: &mut Transaction,
        user_id: Uuid,
        before: Option<Before>,
        limit: usize,
    ) -> Result<Vec<FeedRow>, TableError> {
        let rows = app_files_reactions::list_live_by_others_to_files_created_by_user_before(
            tx, user_id, before, limit,
        )
        .await?;
        feed_rows(tx, rows).await
    }
}

/// The reactions as feed rows, each about its file.
async fn feed_rows(
    tx: &mut Transaction,
    rows: Vec<FileReaction>,
) -> Result<Vec<FeedRow>, TableError> {
    let file_ids: Vec<Uuid> = rows.iter().map(|row| row.file_id).collect();
    let files = app_files::list_live_by_ids(tx, &file_ids).await?;
    Ok(rows
        .into_iter()
        .map(|row| FeedRow {
            id: row.id,
            at: row.inserted_at,
            community_id: row.community_id,
            user_id: row.user_id,
            about: Some(FeedAbout {
                kind: "file".to_string(),
                id: row.file_id,
                label: files
                    .iter()
                    .find(|file| file.id == row.file_id)
                    .map(|file| file.name.clone()),
            }),
            fields: json::object_fields(
                json!({ "emoji": row.emoji, "reaction_file_id": row.reaction_file_id }),
            ),
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::files::{self, FileNew};
    use crate::app::{communities, memberships, users};
    use crate::data::app_files::File;
    use crate::database::{Database, with_each_database};
    use crate::services::web_server::InProcess;
    use crate::sync::tests::{device_of, user_with_token};
    use crate::sync::{Report, run};

    async fn sync(device: &Deployment, server: &Deployment) -> Report {
        run(device, &InProcess { server }).await.expect("a sync")
    }

    fn server(database: Database) -> Deployment {
        Deployment::new(database, Role::Server)
    }

    fn emoji(text: &str) -> ReactionNew {
        ReactionNew::Emoji(text.to_string())
    }

    /// A file with its content on its row, in the community.
    async fn note(deployment: &Deployment, user: &User, community_id: Uuid) -> File {
        let new = FileNew {
            id: Uuid::now_v7(),
            name: "notes.txt".to_string(),
            content_type: "text/plain".to_string(),
            size: 0,
            sha256: String::new(),
            content: Some("roses".to_string()),
            community_ids: vec![community_id],
        };
        files::create(deployment, user, &new).await.expect("a file")
    }

    /// Each reaction the user sees on the file in the community, as
    /// "emoji count".
    async fn counts(
        deployment: &Deployment,
        user: &User,
        file_id: Uuid,
        community_id: Uuid,
    ) -> Vec<String> {
        list(deployment, user, file_id, community_id)
            .await
            .expect("the reactions")
            .counts
            .into_iter()
            .map(|counted| {
                let given = counted
                    .emoji
                    .or(counted.file_id.map(|id| id.to_string()))
                    .unwrap_or_default();
                format!("{given} {}", counted.count)
            })
            .collect()
    }

    #[tokio::test]
    async fn files_reactions_given_taken_back_and_with_a_file_the_community_allows() {
        with_each_database(|database| async move {
            let deployment = server(database);
            let alice = users::create(&deployment, "alice@example.com", "Alice")
                .await
                .expect("a user");
            let bob = users::create(&deployment, "bob@example.com", "Bob")
                .await
                .expect("a user");
            let gardening = communities::create(
                &deployment,
                &alice,
                &communities::CommunityNew::public_open("Gardening"),
            )
            .await
            .expect("a community");
            memberships::create(&deployment, &bob, gardening.id)
                .await
                .expect("joined");
            let notes = note(&deployment, &alice, gardening.id).await;
            let sticker = note(&deployment, &alice, gardening.id).await;

            let fire = create(&deployment, &bob, notes.id, gardening.id, &emoji("🔥"))
                .await
                .expect("a reaction");
            let error = create(
                &deployment,
                &bob,
                notes.id,
                gardening.id,
                &ReactionNew::File(sticker.id),
            )
            .await
            .expect_err("no file is allowed by default");
            assert!(
                matches!(error, FileReactionError::Rejected(reason) if reason == "reaction_not_allowed")
            );
            communities::update_settings(
                &deployment,
                &alice,
                gardening.id,
                &json!({ "reactions_file_ids": [sticker.id] }),
            )
            .await
            .expect("the settings");
            let given = create(
                &deployment,
                &bob,
                notes.id,
                gardening.id,
                &ReactionNew::File(sticker.id),
            )
            .await
            .expect("a file the community allows");
            assert_eq!(given.reaction_file_id, Some(sticker.id));
            assert_eq!(given.file_id, notes.id);
            assert_eq!(
                counts(&deployment, &alice, notes.id, gardening.id).await,
                ["🔥 1".to_string(), format!("{} 1", sticker.id)]
            );

            delete(&deployment, &bob, fire.id).await.expect("taken back");
            assert_eq!(counts(&deployment, &alice, notes.id, gardening.id).await.len(), 1);
            delete(&deployment, &bob, given.id)
                .await
                .expect("his own, taken back");
        })
        .await;
    }

    #[tokio::test]
    async fn files_reactions_go_with_a_membership_and_reach_the_other_members_device() {
        with_each_database(|database| async move {
            let server = server(database);
            let (alice, alice_token) = user_with_token(&server, "alice@example.com").await;
            let (bob, bob_token) = user_with_token(&server, "bob@example.com").await;
            let gardening = communities::create(
                &server,
                &alice,
                &communities::CommunityNew::public_open("Gardening"),
            )
            .await
            .expect("a community");
            memberships::create(&server, &bob, gardening.id)
                .await
                .expect("joined");
            let notes = note(&server, &alice, gardening.id).await;
            let a = device_of(&alice, &alice_token).await;
            let b = device_of(&bob, &bob_token).await;
            sync(&a, &server).await;
            sync(&b, &server).await;

            create(&b, &bob, notes.id, gardening.id, &emoji("🔥"))
                .await
                .expect("given offline");
            let report = sync(&b, &server).await;
            assert_eq!(report.pushed, 1);
            assert_eq!(report.rejected, 0);
            sync(&a, &server).await;
            assert_eq!(counts(&a, &alice, notes.id, gardening.id).await, ["🔥 1"]);

            memberships::delete(&server, &bob, gardening.id)
                .await
                .expect("left");
            sync(&a, &server).await;
            assert!(counts(&a, &alice, notes.id, gardening.id).await.is_empty());
            memberships::create(&server, &bob, gardening.id)
                .await
                .expect("rejoined");
            sync(&a, &server).await;
            assert_eq!(counts(&a, &alice, notes.id, gardening.id).await, ["🔥 1"]);
        })
        .await;
    }
}

#[cfg(test)]
mod community_feed_tests {
    use crate::app::communities::{self, CommunityNew};
    use crate::app::feeds::{FeedFilter, FeedPage};
    use crate::app::files::{self, FileNew};
    use crate::app::reactions::ReactionNew;
    use crate::app::{communities_feed, memberships};
    use crate::app::{files_communities, files_reactions};
    use crate::data::app_users::User;
    use crate::database::with_each_database;
    use crate::deployment::{Deployment, Role};
    use crate::sync::tests::user_with_token;
    use uuid::Uuid;

    /// A community of alice's with bob in it.
    async fn community_of(server: &Deployment, alice: &User, bob: &User) -> Uuid {
        let community = communities::create(server, alice, &CommunityNew::public_open("Garden"))
            .await
            .expect("a community");
        memberships::create(server, bob, community.id)
            .await
            .expect("joined");
        community.id
    }

    async fn feed_of(server: &Deployment, user: &User, community_id: Uuid, kind: &str) -> FeedPage {
        let filter = FeedFilter {
            kinds: vec![kind.to_string()],
            ..FeedFilter::default()
        };
        communities_feed::get(server, user, community_id, &filter)
            .await
            .expect("the feed")
    }

    async fn personal_of(server: &Deployment, user: &User, kind: &str) -> FeedPage {
        let filter = FeedFilter {
            kinds: vec![kind.to_string()],
            ..FeedFilter::default()
        };
        crate::app::personal_feed::get(server, user, &filter)
            .await
            .expect("the personal feed")
    }

    #[tokio::test]
    async fn files_reactions_community_feed_lists_a_reaction_while_the_file_is_in_the_community() {
        with_each_database(|database| async move {
            let server = Deployment::new(database, Role::Server);
            let (alice, _) = user_with_token(&server, "alice@example.com").await;
            let (bob, _) = user_with_token(&server, "bob@example.com").await;
            let community_id = community_of(&server, &alice, &bob).await;
            let new = FileNew {
                id: Uuid::now_v7(),
                name: "notes.txt".to_string(),
                content_type: "text/plain".to_string(),
                size: 0,
                sha256: String::new(),
                content: Some("roses".to_string()),
                community_ids: vec![community_id],
            };
            let file = files::create(&server, &alice, &new).await.expect("a file");
            let given = ReactionNew::Emoji("🌹".to_string());
            files_reactions::create(&server, &bob, file.id, community_id, &given)
                .await
                .expect("a reaction");

            let page = feed_of(&server, &alice, community_id, "reaction").await;
            assert_eq!(page.rows.len(), 1);
            assert_eq!(page.rows[0].fields["emoji"], "🌹");
            let about = page.rows[0].about.clone().expect("about the file");
            assert_eq!((about.kind.as_str(), about.id), ("file", file.id));
            assert_eq!(about.label.as_deref(), Some("notes.txt"));

            files_communities::delete(&server, &alice, file.id, community_id)
                .await
                .expect("the file taken out");
            assert!(
                feed_of(&server, &alice, community_id, "reaction")
                    .await
                    .rows
                    .is_empty()
            );
        })
        .await;
    }

    #[tokio::test]
    async fn files_reactions_personal_feed_lists_others_reactions_to_the_files_the_user_created() {
        with_each_database(|database| async move {
            let server = Deployment::new(database, Role::Server);
            let (alice, _) = user_with_token(&server, "alice@example.com").await;
            let (bob, _) = user_with_token(&server, "bob@example.com").await;
            let community_id = community_of(&server, &alice, &bob).await;
            let new = FileNew {
                id: Uuid::now_v7(),
                name: "notes.txt".to_string(),
                content_type: "text/plain".to_string(),
                size: 0,
                sha256: String::new(),
                content: Some("roses".to_string()),
                community_ids: vec![community_id],
            };
            let file = files::create(&server, &alice, &new).await.expect("a file");
            let given = ReactionNew::Emoji("🌹".to_string());
            files_reactions::create(&server, &bob, file.id, community_id, &given)
                .await
                .expect("bob's reaction");
            files_reactions::create(&server, &alice, file.id, community_id, &given)
                .await
                .expect("her own");

            let page = personal_of(&server, &alice, "reaction").await;
            assert_eq!(page.rows.len(), 1, "bob's alone");
            let about = page.rows[0].about.clone().expect("about the file");
            assert_eq!((about.kind.as_str(), about.id), ("file", file.id));
            assert!(personal_of(&server, &bob, "reaction").await.rows.is_empty());
        })
        .await;
    }
}
