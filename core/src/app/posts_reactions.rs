//! A person's reactions to a post, an emoji or a file, each given in a
//! community the post is in, under their membership there, see
//! `docs/design/reactions.md`. A live member reacts, offline too.
//! Taking a reaction back soft-deletes its row and giving it again
//! revives the same row. The person takes back their own, offline; an
//! admin of the community, `app:posts_reactions:delete:community`, takes
//! back anyone's there, online. Leaving a community deletes the member's
//! reactions there with the membership, at the one moment, so rejoining
//! revives exactly those.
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
use crate::app::reactions::{self, ReactionCount, ReactionCountsInCommunity, ReactionNew};
use crate::app::{communities, posts_communities, users};
use crate::data::app_events::{self, Conflicts, Event, EventKind};
use crate::data::app_posts;
use crate::data::app_posts_communities;
use crate::data::app_posts_reactions::{self, AcceptedPostReaction, PostReaction, TABLE};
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

const CREATE_FIELDS: &[&str] = &["post_id", "community_id", "emoji", "file_id"];
const UPDATE_FIELDS: &[&str] = &["deleted_at"];

#[derive(Debug, Error)]
pub enum PostReactionError {
    #[error("the post is not in community {community_id}")]
    UnknownPost { community_id: Uuid },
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
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
}

/// A refusal by its reason, as the server answers it.
fn refused(reason: String) -> PostReactionError {
    match reason.as_str() {
        "not_owner" => PostReactionError::NotOwner,
        "permission_missing" => PostReactionError::PermissionMissing,
        _ => PostReactionError::Rejected(reason),
    }
}

impl From<OnlineWriteError> for PostReactionError {
    fn from(error: OnlineWriteError) -> PostReactionError {
        match error {
            OnlineWriteError::Rejected(reason) => refused(reason),
            error => PostReactionError::OnlineWrite(error),
        }
    }
}

impl From<serde_json::Error> for PostReactionError {
    fn from(error: serde_json::Error) -> PostReactionError {
        PostReactionError::Invalid(error.to_string())
    }
}

impl From<users::UserError> for PostReactionError {
    fn from(error: users::UserError) -> PostReactionError {
        PostReactionError::Invalid(error.to_string())
    }
}

/// A reaction as a page shows it, with who gave it; none once they are
/// gone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostReactionWithUser {
    pub reaction: PostReaction,
    pub user: Option<User>,
}

/// A post's reactions as a page shows them: counted, and each with who
/// gave it, newest first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostReactions {
    pub counts: Vec<ReactionCount>,
    pub rows: Vec<PostReactionWithUser>,
}

/// A post's reactions as a page gets them: with the ones the user may
/// take back, under `delete`, see `permitted_ids`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostReactionsListed {
    pub counts: Vec<ReactionCount>,
    pub rows: Vec<PostReactionWithUser>,
    pub permitted_ids: PermittedIds,
}

impl PostReactionsListed {
    /// The reactions with the ones the access lets the user take back.
    pub fn new(access: &Access, user: &User, reactions: PostReactions) -> PostReactionsListed {
        let permitted_ids = permitted_ids(access, user, &reactions.rows);
        PostReactionsListed {
            counts: reactions.counts,
            rows: reactions.rows,
            permitted_ids,
        }
    }
}

/// The post's reactions in the community, when the user is a live
/// member of it and the post is in it.
pub async fn list(
    deployment: &Deployment,
    user: &User,
    post_id: Uuid,
    community_id: Uuid,
) -> Result<PostReactions, PostReactionError> {
    let mut tx = deployment.begin().await?;
    let rows: Vec<PostReaction> = app_posts_reactions::list(
        &mut tx,
        app_posts_reactions::Filter::PostsVisibleTo {
            user_id: user.id,
            post_ids: &[post_id],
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
        .map(|reaction| PostReactionWithUser {
            user: users
                .iter()
                .find(|user| user.id == reaction.user_id)
                .cloned(),
            reaction,
        })
        .collect();
    Ok(PostReactions { counts, rows })
}

/// Counts each post's reactions the user sees in each of its
/// communities given, `(post_id, community_ids)`, in the order given.
pub(crate) async fn count_of_posts_in(
    tx: &mut Transaction,
    user: &User,
    posts: &[(Uuid, Vec<Uuid>)],
) -> Result<Vec<Vec<ReactionCountsInCommunity>>, PostReactionError> {
    let post_ids: Vec<Uuid> = posts.iter().map(|(post_id, _)| *post_id).collect();
    let rows = app_posts_reactions::list(
        tx,
        app_posts_reactions::Filter::PostsVisibleTo {
            user_id: user.id,
            post_ids: &post_ids,
        },
    )
    .await?;
    Ok(posts
        .iter()
        .map(|(post_id, community_ids)| {
            community_ids
                .iter()
                .map(|community_id| {
                    let in_community: Vec<&PostReaction> = rows
                        .iter()
                        .filter(|row| row.post_id == *post_id && row.community_id == *community_id)
                        .collect();
                    ReactionCountsInCommunity {
                        community_id: *community_id,
                        counts: reactions::count(&in_community, user.id),
                    }
                })
                .collect()
        })
        .collect())
}

impl reactions::Reaction for PostReaction {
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
        self.file_id
    }
}

/// Gives the user's reaction to the post in the community, or gives it
/// again: their own row, so offline on a device.
pub async fn create(
    deployment: &Deployment,
    user: &User,
    post_id: Uuid,
    community_id: Uuid,
    reaction: &ReactionNew,
) -> Result<PostReaction, PostReactionError> {
    let reaction = &reaction.as_kept();
    let (emoji, file_id) = match reaction {
        ReactionNew::Emoji(emoji) => (Some(emoji.as_str()), None),
        ReactionNew::File(file_id) => (None, Some(*file_id)),
    };
    let event = Event::create(
        TABLE,
        Uuid::now_v7(),
        json::object_fields(json!({
            "post_id": post_id,
            "community_id": community_id,
            "emoji": emoji,
            "file_id": file_id,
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
) -> Result<(), PostReactionError> {
    let applies_here = online_writes::applies_here(deployment).await?;
    let mut tx = deployment.begin().await?;
    let row = match app_posts_reactions::replication::get(&mut tx, id).await? {
        Some(row) if row.deleted_at.is_none() => row,
        _ => return Err(PostReactionError::NotFound { id }),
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
/// they hold `app:posts_reactions:delete`, anyone's in a community where
/// they hold `app:posts_reactions:delete:community`.
pub fn permitted_ids(access: &Access, user: &User, rows: &[PostReactionWithUser]) -> PermittedIds {
    let mut permitted = PermittedIds::default();
    for PostReactionWithUser { reaction, .. } in rows {
        let permission = if reaction.user_id == user.id {
            "app:posts_reactions:delete"
        } else {
            "app:posts_reactions:delete:community"
        };
        if permissions::enabled(access, reaction.community_id, permission) {
            permitted.insert("delete", reaction.id);
        }
    }
    permitted
}

fn deleted_at_event(row: &PostReaction, before: Value, after: Value) -> Event {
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
) -> Result<Answer, PostReactionError> {
    let mut tx = deployment.begin().await?;
    let applied = apply_in(&mut tx, deployment.role, user, event).await?;
    tx.commit().await?;
    Ok(applied.answer)
}

pub fn table_row(row: &PostReaction) -> Result<TableRow, PostReactionError> {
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
) -> Result<(), PostReactionError> {
    for mut row in app_posts_reactions::list(
        &mut *tx,
        app_posts_reactions::Filter::Membership(membership.id),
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
) -> Result<(), PostReactionError> {
    for mut row in app_posts_reactions::replication::list_of_membership_deleted_at(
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
/// post: a reaction to a post taken out of the community; true when it
/// was written.
pub(crate) async fn apply_server_row(
    tx: &mut Transaction,
    row: &Value,
) -> Result<bool, PostReactionError> {
    let row: PostReaction = serde_json::from_value(row.clone())?;
    if app_events::has_pending(tx, TABLE, row.id).await? {
        return Ok(false);
    }
    if crate::data::app_posts::replication::get(tx, row.post_id)
        .await?
        .is_none()
    {
        return Ok(false);
    }
    app_posts_reactions::replication::upsert(&mut *tx, &row).await?;
    Ok(true)
}

async fn get_in(tx: &mut Transaction, id: Uuid) -> Result<Option<PostReaction>, PostReactionError> {
    Ok(app_posts_reactions::replication::get(tx, id).await?)
}

/// Whether the post is live in the community.
async fn is_in_community(
    tx: &mut Transaction,
    post_id: Uuid,
    community_id: Uuid,
) -> Result<bool, PostReactionError> {
    let row = app_posts_communities::replication::get_by_post_and_community(
        &mut *tx,
        post_id,
        community_id,
    )
    .await?;
    Ok(row.is_some_and(|row| row.deleted_at.is_none()))
}

struct Applied {
    answer: Answer,
    row: Option<PostReaction>,
}

impl Applied {
    fn row(self) -> Result<PostReaction, PostReactionError> {
        match (self.answer.status, self.row) {
            (AnswerStatus::Rejected, _) => Err(refused(
                self.answer.reason.unwrap_or_else(|| "rejected".to_string()),
            )),
            (_, Some(row)) => Ok(row),
            (_, None) => Err(PostReactionError::Invalid("no row".to_string())),
        }
    }
}

/// Applies the event in the transaction, as what the person meant: a
/// create gives the reaction, or gives it again, whatever the server
/// already holds for it; an update of `deleted_at` takes it back or
/// gives it again. Only by a live member of the community, to a post in
/// it.
async fn apply_in(
    tx: &mut Transaction,
    role: Role,
    user: &User,
    event: &Event,
) -> Result<Applied, PostReactionError> {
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
            let Some(post_id) = id_field(&event.changes, "post_id") else {
                return rejected(event, "unknown_post", None);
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
            if !is_in_community(tx, post_id, community_id).await? {
                return rejected(event, "unknown_post", None);
            }
            let now = now();
            let new = PostReaction {
                id: event.row_id,
                post_id,
                community_id,
                user_id: user.id,
                users_communities_id: membership.id,
                emoji: event
                    .changes
                    .get("emoji")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                file_id: id_field(&event.changes, "file_id"),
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
            let accepted = match AcceptedPostReaction::new(new) {
                Ok(accepted) => accepted,
                Err(invalid) => return rejected(event, invalid.reason(), None),
            };
            let Some(community) = communities::get_in(tx, community_id)
                .await
                .map_err(|error| PostReactionError::Invalid(error.to_string()))?
            else {
                return rejected(event, "unknown_community", None);
            };
            let row = accepted.row();
            if !reactions::allows(&community.settings, row.emoji.as_deref(), row.file_id) {
                return rejected(event, "reaction_not_allowed", None);
            }
            match app_posts_reactions::replication::get_same(&mut *tx, accepted.row()).await? {
                Some(existing) if existing.deleted_at.is_none() => existing,
                Some(taken_back) => give_again(tx, role, taken_back, &membership).await?,
                None => {
                    if let Some(existing) = get_in(tx, event.row_id).await? {
                        return rejected(event, "exists", Some(existing));
                    }
                    app_posts_reactions::create(&mut *tx, role, accepted).await?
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
                    if !is_in_community(tx, row.post_id, row.community_id).await? {
                        return rejected(event, "unknown_post", Some(row));
                    }
                    give_again(tx, role, row, &membership).await?
                }
                (None, Some(at)) => {
                    let access = permissions::of_user_in(tx, user).await?;
                    let permission = if row.user_id == user.id {
                        "app:posts_reactions:delete"
                    } else {
                        "app:posts_reactions:delete:community"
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
    mut row: PostReaction,
    membership: &Membership,
) -> Result<PostReaction, PostReactionError> {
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
    row: &mut PostReaction,
) -> Result<(), PostReactionError> {
    row.updated_at = now();
    if role == Role::Server {
        row.version += 1;
    }
    *row = app_posts_reactions::update(&mut *tx, role, row.clone()).await?;
    Ok(())
}

fn rejected(
    event: &Event,
    reason: impl Into<String>,
    row: Option<PostReaction>,
) -> Result<Applied, PostReactionError> {
    let server = row.as_ref().map(table_row).transpose()?;
    Ok(Applied {
        answer: Answer::rejected(event.id, reason, server),
        row,
    })
}

fn invalid(error: memberships::MembershipError) -> PostReactionError {
    match error {
        memberships::MembershipError::Database(error) => PostReactionError::Database(error),
        other => PostReactionError::Invalid(other.to_string()),
    }
}

/// Posts' reactions as a synced table, see `synced_tables`.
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
            ("post_id", "app_posts"),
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
        Ok(app_posts_reactions::maintenance::delete(tx, id).await?)
    }

    async fn local_user_creates(
        &self,
        tx: &mut Transaction,
        user: &User,
    ) -> Result<Vec<LocalCreate>, TableError> {
        let rows = app_posts_reactions::replication::list_of_user(tx, user.id).await?;
        Ok(rows
            .into_iter()
            .filter(|row| row.deleted_at.is_none())
            .map(|row| LocalCreate {
                id: row.id,
                inserted_at: row.inserted_at,
                parents: vec![row.post_id, row.community_id, row.users_communities_id],
                changes: json::object_fields(json!({
                    "post_id": row.post_id,
                    "community_id": row.community_id,
                    "emoji": row.emoji,
                    "file_id": row.file_id,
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
        Ok(app_posts_reactions::maintenance::move_rows_to_community(
            tx,
            from_community_id,
            to.community_id,
            to.id,
        )
        .await?)
    }

    async fn prune(&self, tx: &mut Transaction, user: &User) -> Result<u64, TableError> {
        Ok(app_posts_reactions::maintenance::prune(tx, user.id).await?)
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
            app_posts_reactions::replication::list_synced_after(tx, user.id, range, limit).await?;
        Ok(rows.iter().map(table_row).collect::<Result<_, _>>()?)
    }

    /// The post's live row in the community, which brings the post along,
    /// and the membership the reaction was given under. A reaction to a
    /// post taken out of the community brings no post, since the user
    /// may never have seen it.
    async fn parents(
        &self,
        tx: &mut Transaction,
        row: &TableRow,
    ) -> Result<Vec<TableRow>, TableError> {
        let row: PostReaction = serde_json::from_value(row.row.clone())?;
        let mut parents = Vec::new();
        if let Some(in_community) = app_posts_communities::replication::get_by_post_and_community(
            tx,
            row.post_id,
            row.community_id,
        )
        .await?
            && in_community.deleted_at.is_none()
        {
            parents.push(posts_communities::table_row(&in_community)?);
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
        let rows = app_posts_reactions::replication::list_live_of_community_after(
            tx,
            community_id,
            range,
            limit,
        )
        .await?;
        Ok(rows.iter().map(table_row).collect::<Result<_, _>>()?)
    }
}

/// Reactions given to posts in a community, in its feed, see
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
            app_posts_reactions::list_live_in_community_before(tx, community_id, before, limit)
                .await?;
        feed_rows(tx, rows).await
    }
}

/// Others' reactions to the user's posts, in the personal feed, see
/// `app::feeds`.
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
        "post_reaction"
    }

    fn push_text(&self, locale: &str, actor_name: &str) -> String {
        t!(locale, "{name} reacted to your post", name = actor_name)
    }

    fn table(&self) -> &'static str {
        TABLE
    }

    async fn notified_of_row(
        &self,
        tx: &mut Transaction,
        id: Uuid,
    ) -> Result<Option<Notified>, TableError> {
        let Some(reaction) = app_posts_reactions::replication::get(tx, id).await? else {
            return Ok(None);
        };
        if reaction.deleted_at.is_some() {
            return Ok(None);
        }
        let posts = app_posts::list_live_by_ids(tx, &[reaction.post_id]).await?;
        Ok(Some(Notified::of_others(
            reaction.user_id,
            posts.into_iter().map(|post| post.user_id),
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
        let rows = app_posts_reactions::list_live_by_others_to_posts_of_user_before(
            tx, user_id, before, limit,
        )
        .await?;
        feed_rows(tx, rows).await
    }
}

/// The reactions as feed rows, each about its post.
async fn feed_rows(
    tx: &mut Transaction,
    rows: Vec<PostReaction>,
) -> Result<Vec<FeedRow>, TableError> {
    let post_ids: Vec<Uuid> = rows.iter().map(|row| row.post_id).collect();
    let posts = app_posts::list_live_by_ids(tx, &post_ids).await?;
    Ok(rows
        .into_iter()
        .map(|row| FeedRow {
            id: row.id,
            at: row.inserted_at,
            community_id: row.community_id,
            user_id: row.user_id,
            about: Some(FeedAbout {
                kind: "post".to_string(),
                id: row.post_id,
                label: posts
                    .iter()
                    .find(|post| post.id == row.post_id)
                    .map(|post| post.body.clone()),
            }),
            fields: json::object_fields(
                json!({ "emoji": row.emoji, "reaction_file_id": row.file_id }),
            ),
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{communities, memberships, posts, posts_communities, users};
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

    /// Each reaction the user sees on the post in the community, as
    /// "emoji count".
    async fn counts(
        deployment: &Deployment,
        user: &User,
        post_id: Uuid,
        community_id: Uuid,
    ) -> Vec<String> {
        list(deployment, user, post_id, community_id)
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

    struct Garden {
        alice: User,
        bob: User,
        gardening: crate::data::app_communities::Community,
        roses: crate::data::app_posts::Post,
    }

    /// Alice's community, which Bob joined, with her post in it.
    async fn garden(deployment: &Deployment) -> Garden {
        let alice = users::create(deployment, "alice@example.com", "Alice")
            .await
            .expect("a user");
        let bob = users::create(deployment, "bob@example.com", "Bob")
            .await
            .expect("a user");
        let gardening = communities::create(
            deployment,
            &alice,
            &communities::CommunityNew::public_open("Gardening"),
        )
        .await
        .expect("a community");
        memberships::create(deployment, &bob, gardening.id)
            .await
            .expect("joined");
        let roses = posts::create(deployment, &alice, "roses", &[gardening.id])
            .await
            .expect("a post");
        Garden {
            alice,
            bob,
            gardening,
            roses,
        }
    }

    #[tokio::test]
    async fn posts_reactions_given_counted_taken_back_and_given_again_on_the_same_row() {
        with_each_database(|database| async move {
            let deployment = server(database);
            let Garden {
                alice,
                bob,
                gardening,
                roses,
            } = garden(&deployment).await;

            let fire = create(&deployment, &bob, roses.id, gardening.id, &emoji("🔥"))
                .await
                .expect("a reaction");
            create(&deployment, &alice, roses.id, gardening.id, &emoji("🔥"))
                .await
                .expect("a reaction");
            create(&deployment, &bob, roses.id, gardening.id, &emoji("❤"))
                .await
                .expect("a reaction");
            let again = create(&deployment, &bob, roses.id, gardening.id, &emoji("🔥"))
                .await
                .expect("the same one");
            assert_eq!(again.id, fire.id, "one row per reaction");
            assert_eq!(
                counts(&deployment, &bob, roses.id, gardening.id).await,
                ["🔥 2", "❤️ 1"]
            );
            let shown = list(&deployment, &bob, roses.id, gardening.id)
                .await
                .expect("shown");
            assert_eq!(shown.counts[0].mine, Some(fire.id));
            assert_eq!(shown.rows.len(), 3);
            assert_eq!(
                shown.rows[0].user.as_ref().map(|user| user.name.as_str()),
                Some("Bob")
            );

            delete(&deployment, &bob, fire.id)
                .await
                .expect("taken back");
            assert_eq!(
                counts(&deployment, &bob, roses.id, gardening.id).await,
                ["🔥 1", "❤️ 1"]
            );
            let given_again = create(&deployment, &bob, roses.id, gardening.id, &emoji("🔥"))
                .await
                .expect("given again");
            assert_eq!(given_again.id, fire.id, "the same row, revived");
            assert_eq!(
                counts(&deployment, &bob, roses.id, gardening.id).await,
                ["🔥 2", "❤️ 1"]
            );
        })
        .await;
    }

    #[tokio::test]
    async fn posts_reactions_refused_outside_the_community_unless_one_emoji_or_a_file_allowed() {
        with_each_database(|database| async move {
            let deployment = server(database);
            let Garden {
                alice,
                bob,
                gardening,
                roses,
            } = garden(&deployment).await;
            let carol = users::create(&deployment, "carol@example.com", "Carol")
                .await
                .expect("a user");
            let cooking = communities::create(
                &deployment,
                &bob,
                &communities::CommunityNew::public_open("Cooking"),
            )
            .await
            .expect("a community");

            let error = create(&deployment, &carol, roses.id, gardening.id, &emoji("🔥"))
                .await
                .expect_err("carol is not a member");
            assert!(matches!(error, PostReactionError::Rejected(reason) if reason == "not_a_member"));
            let error = create(&deployment, &bob, roses.id, cooking.id, &emoji("🔥"))
                .await
                .expect_err("the post is not in cooking");
            assert!(matches!(error, PostReactionError::Rejected(reason) if reason == "unknown_post"));
            for text in ["", "a", "🔥🔥", "nice 🔥"] {
                let error = create(&deployment, &bob, roses.id, gardening.id, &emoji(text))
                    .await
                    .expect_err("not one emoji");
                assert!(
                    matches!(&error, PostReactionError::Rejected(reason) if reason == "not_one_emoji"),
                    "{text:?}: {error:?}"
                );
            }
            let file_id = Uuid::now_v7();
            let error = create(
                &deployment,
                &alice,
                roses.id,
                gardening.id,
                &ReactionNew::File(file_id),
            )
            .await
            .expect_err("no file is allowed by default");
            assert!(
                matches!(error, PostReactionError::Rejected(reason) if reason == "reaction_not_allowed")
            );
            communities::update_settings(
                &deployment,
                &alice,
                gardening.id,
                &json!({ "reactions_emojis": ["🔥"], "reactions_file_ids": [file_id] }),
            )
            .await
            .expect("the settings");
            let file = create(
                &deployment,
                &alice,
                roses.id,
                gardening.id,
                &ReactionNew::File(file_id),
            )
            .await
            .expect("a file the community allows");
            assert_eq!(file.emoji, None);
            create(&deployment, &bob, roses.id, gardening.id, &emoji("🔥"))
                .await
                .expect("an emoji the community allows");
            let error = create(&deployment, &bob, roses.id, gardening.id, &emoji("😂"))
                .await
                .expect_err("not in the community's list");
            assert!(
                matches!(error, PostReactionError::Rejected(reason) if reason == "reaction_not_allowed")
            );

            let both = Event::create(
                TABLE,
                Uuid::now_v7(),
                json::object_fields(json!({
                    "post_id": roses.id,
                    "community_id": gardening.id,
                    "emoji": "🔥",
                    "file_id": Uuid::now_v7(),
                })),
                now(),
            );
            let answer = apply_event(&deployment, &bob, &both).await.expect("answered");
            assert_eq!(answer.reason.as_deref(), Some("emoji_or_file"));
        })
        .await;
    }

    #[tokio::test]
    async fn posts_reactions_an_admin_takes_back_anothers_and_a_member_does_not() {
        with_each_database(|database| async move {
            let deployment = server(database);
            let Garden {
                alice,
                bob,
                gardening,
                roses,
            } = garden(&deployment).await;
            let alices = create(&deployment, &alice, roses.id, gardening.id, &emoji("🔥"))
                .await
                .expect("a reaction");
            let bobs = create(&deployment, &bob, roses.id, gardening.id, &emoji("😂"))
                .await
                .expect("a reaction");

            let shown = list(&deployment, &bob, roses.id, gardening.id)
                .await
                .expect("shown");
            let access = permissions::of_user(&deployment, &bob)
                .await
                .expect("access");
            let permitted = permitted_ids(&access, &bob, &shown.rows);
            assert!(permitted.contains("delete", bobs.id));
            assert!(!permitted.contains("delete", alices.id));
            let error = delete(&deployment, &bob, alices.id)
                .await
                .expect_err("bob is a member");
            assert!(matches!(error, PostReactionError::NotOwner));

            let access = permissions::of_user(&deployment, &alice)
                .await
                .expect("access");
            assert!(permitted_ids(&access, &alice, &shown.rows).contains("delete", bobs.id));
            delete(&deployment, &alice, bobs.id)
                .await
                .expect("taken back by the admin");
            assert_eq!(
                counts(&deployment, &bob, roses.id, gardening.id).await,
                ["🔥 1"]
            );
        })
        .await;
    }

    #[tokio::test]
    async fn posts_reactions_go_with_a_membership_and_come_back_with_it() {
        with_each_database(|database| async move {
            let deployment = server(database);
            let Garden {
                alice,
                bob,
                gardening,
                roses,
            } = garden(&deployment).await;
            create(&deployment, &bob, roses.id, gardening.id, &emoji("🔥"))
                .await
                .expect("a reaction");
            let taken_back = create(&deployment, &bob, roses.id, gardening.id, &emoji("😂"))
                .await
                .expect("a reaction");
            delete(&deployment, &bob, taken_back.id)
                .await
                .expect("taken back before leaving");

            memberships::delete(&deployment, &bob, gardening.id)
                .await
                .expect("left");
            assert!(
                counts(&deployment, &alice, roses.id, gardening.id)
                    .await
                    .is_empty()
            );

            memberships::create(&deployment, &bob, gardening.id)
                .await
                .expect("rejoined");
            assert_eq!(
                counts(&deployment, &alice, roses.id, gardening.id).await,
                ["🔥 1"],
                "only what left with him"
            );
        })
        .await;
    }

    #[tokio::test]
    async fn posts_reactions_hidden_while_the_post_is_out_of_the_community() {
        with_each_database(|database| async move {
            let deployment = server(database);
            let Garden {
                alice,
                bob,
                gardening,
                roses,
            } = garden(&deployment).await;
            create(&deployment, &bob, roses.id, gardening.id, &emoji("🔥"))
                .await
                .expect("a reaction");

            posts_communities::remove(&deployment, &alice, roses.id, gardening.id)
                .await
                .expect("taken out");
            assert!(
                counts(&deployment, &alice, roses.id, gardening.id)
                    .await
                    .is_empty()
            );
            let error = create(&deployment, &bob, roses.id, gardening.id, &emoji("😂"))
                .await
                .expect_err("not in the community now");
            assert!(
                matches!(error, PostReactionError::Rejected(reason) if reason == "unknown_post")
            );

            posts_communities::add(&deployment, &alice, roses.id, gardening.id)
                .await
                .expect("put back");
            assert_eq!(
                counts(&deployment, &alice, roses.id, gardening.id).await,
                ["🔥 1"]
            );
        })
        .await;
    }

    #[tokio::test]
    async fn posts_reactions_given_and_taken_back_offline_reach_the_other_members_device() {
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
            let roses = posts::create(&server, &alice, "roses", &[gardening.id])
                .await
                .expect("a post");
            let a = device_of(&alice, &alice_token).await;
            let b = device_of(&bob, &bob_token).await;
            sync(&a, &server).await;
            sync(&b, &server).await;

            let fire = create(&b, &bob, roses.id, gardening.id, &emoji("🔥"))
                .await
                .expect("given offline");
            assert_eq!(counts(&b, &bob, roses.id, gardening.id).await, ["🔥 1"]);
            let report = sync(&b, &server).await;
            assert_eq!(report.pushed, 1);
            assert_eq!(report.rejected, 0);
            sync(&a, &server).await;
            assert_eq!(counts(&a, &alice, roses.id, gardening.id).await, ["🔥 1"]);

            delete(&b, &bob, fire.id).await.expect("taken back offline");
            sync(&b, &server).await;
            sync(&a, &server).await;
            assert!(counts(&a, &alice, roses.id, gardening.id).await.is_empty());
            assert!(
                counts(&server, &alice, roses.id, gardening.id)
                    .await
                    .is_empty()
            );
        })
        .await;
    }

    #[tokio::test]
    async fn posts_reactions_of_a_community_joined_reach_the_new_members_device() {
        with_each_database(|database| async move {
            let server = server(database);
            let (alice, _) = user_with_token(&server, "alice@example.com").await;
            let (bob, bob_token) = user_with_token(&server, "bob@example.com").await;
            let gardening = communities::create(
                &server,
                &alice,
                &communities::CommunityNew::public_open("Gardening"),
            )
            .await
            .expect("a community");
            let roses = posts::create(&server, &alice, "roses", &[gardening.id])
                .await
                .expect("a post");
            create(&server, &alice, roses.id, gardening.id, &emoji("🔥"))
                .await
                .expect("a reaction");
            let b = device_of(&bob, &bob_token).await;
            sync(&b, &server).await;

            memberships::create(&b, &bob, gardening.id)
                .await
                .expect("joined offline");
            sync(&b, &server).await;
            assert_eq!(counts(&b, &bob, roses.id, gardening.id).await, ["🔥 1"]);

            memberships::delete(&b, &bob, gardening.id)
                .await
                .expect("left");
            let report = sync(&b, &server).await;
            assert!(report.pruned > 0);
            assert!(counts(&b, &bob, roses.id, gardening.id).await.is_empty());
        })
        .await;
    }
}

#[cfg(test)]
mod community_feed_tests {
    use crate::app::communities::{self, CommunityNew};
    use crate::app::feeds::{FeedFilter, FeedPage};
    use crate::app::reactions::ReactionNew;
    use crate::app::{communities_feed, memberships};
    use crate::app::{posts, posts_communities, posts_reactions};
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
    async fn posts_reactions_community_feed_lists_a_reaction_while_the_post_is_in_the_community() {
        with_each_database(|database| async move {
            let server = Deployment::new(database, Role::Server);
            let (alice, _) = user_with_token(&server, "alice@example.com").await;
            let (bob, _) = user_with_token(&server, "bob@example.com").await;
            let community_id = community_of(&server, &alice, &bob).await;
            let post = posts::create(&server, &alice, "Roses", &[community_id])
                .await
                .expect("a post");
            let given = ReactionNew::Emoji("👍".to_string());
            posts_reactions::create(&server, &bob, post.id, community_id, &given)
                .await
                .expect("a reaction");

            let page = feed_of(&server, &alice, community_id, "reaction").await;
            assert_eq!(page.rows.len(), 1);
            assert_eq!(page.rows[0].fields["emoji"], "👍");
            assert_eq!(page.rows[0].user.as_ref().map(|user| user.id), Some(bob.id));
            let about = page.rows[0].about.clone().expect("about the post");
            assert_eq!((about.kind.as_str(), about.id), ("post", post.id));

            let another = ReactionNew::Emoji("❤".to_string());
            posts_reactions::create(&server, &alice, post.id, community_id, &another)
                .await
                .expect("another reaction");
            let page = feed_of(&server, &alice, community_id, "reaction").await;
            assert_eq!(page.rows.len(), 1, "two reactions to one post as one");
            assert_eq!(
                page.rows[0].user.as_ref().map(|user| user.id),
                Some(alice.id)
            );
            assert_eq!(page.rows[0].grouped.len(), 1);
            assert_eq!(page.rows[0].grouped[0].fields["emoji"], "👍");

            posts_communities::remove(&server, &alice, post.id, community_id)
                .await
                .expect("the post taken out");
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
    async fn posts_reactions_personal_feed_lists_others_reactions_to_the_users_posts() {
        with_each_database(|database| async move {
            let server = Deployment::new(database, Role::Server);
            let (alice, _) = user_with_token(&server, "alice@example.com").await;
            let (bob, _) = user_with_token(&server, "bob@example.com").await;
            let community_id = community_of(&server, &alice, &bob).await;
            let post = posts::create(&server, &alice, "Roses", &[community_id])
                .await
                .expect("a post");
            let bobs = posts::create(&server, &bob, "Tulips", &[community_id])
                .await
                .expect("bob's post");
            let given = ReactionNew::Emoji("👍".to_string());
            posts_reactions::create(&server, &bob, post.id, community_id, &given)
                .await
                .expect("bob's reaction");
            posts_reactions::create(&server, &alice, post.id, community_id, &given)
                .await
                .expect("her own");
            posts_reactions::create(&server, &alice, bobs.id, community_id, &given)
                .await
                .expect("hers to bob's post");

            let page = personal_of(&server, &alice, "reaction").await;
            assert_eq!(page.rows.len(), 1, "bob's alone");
            assert_eq!(page.rows[0].user.as_ref().map(|user| user.id), Some(bob.id));
            let about = page.rows[0].about.clone().expect("about the post");
            assert_eq!((about.kind.as_str(), about.id), ("post", post.id));
            assert_eq!(personal_of(&server, &bob, "reaction").await.rows.len(), 1);

            posts_communities::remove(&server, &alice, post.id, community_id)
                .await
                .expect("the post taken out");
            assert!(
                personal_of(&server, &alice, "reaction")
                    .await
                    .rows
                    .is_empty()
            );
        })
        .await;
    }

    #[tokio::test]
    async fn posts_reactions_tell_the_posts_maker_and_nobody_for_their_own() {
        use crate::data::app_feeds_viewed::Feed;
        use crate::updates::{self, Update, Updates};

        with_each_database(|database| async move {
            let server = Deployment::new(database, Role::Server);
            let (alice, _) = user_with_token(&server, "alice@example.com").await;
            let (bob, _) = user_with_token(&server, "bob@example.com").await;
            let community_id = community_of(&server, &alice, &bob).await;
            let post = posts::create(&server, &bob, "Roses", &[community_id])
                .await
                .expect("a post");
            let sent = Updates::default();
            let mut alices = sent.open(alice.id);
            let mut bobs = sent.open(bob.id);
            let after = updates::head(&server).await.expect("the head");

            let given = ReactionNew::Emoji("👍".to_string());
            posts_reactions::create(&server, &alice, post.id, community_id, &given)
                .await
                .expect("a reaction");
            let read = updates::read_after(&server, &sent, after)
                .await
                .expect("read");
            assert_eq!(
                updates::tests::taken(&mut bobs),
                [Update::Notification {
                    feed: Feed::Personal
                }]
            );
            assert!(updates::tests::taken(&mut alices).is_empty());

            posts_reactions::create(&server, &bob, post.id, community_id, &given)
                .await
                .expect("his own reaction");
            updates::read_after(&server, &sent, read)
                .await
                .expect("read");
            assert!(updates::tests::taken(&mut bobs).is_empty(), "his own");
            assert!(updates::tests::taken(&mut alices).is_empty());
        })
        .await;
    }

    #[tokio::test]
    async fn posts_reactions_push_the_first_of_the_day_and_hold_the_rest_for_the_digest() {
        use crate::accounts::push_tokens::{self, PushTokenNew};
        use crate::notifications::changes_logger;
        use crate::services::push::PushSender;
        use crate::updates::Updates;

        with_each_database(|database| async move {
            let sender = PushSender::memory();
            let server = Deployment::new(database, Role::Server).with_push(sender.clone());
            let updates = Updates::default();
            let (alice, _) = user_with_token(&server, "alice@example.com").await;
            let (bob, bobs_sign_in) = user_with_token(&server, "bob@example.com").await;
            let community_id = community_of(&server, &alice, &bob).await;
            let phone = PushTokenNew {
                platform: "apple".to_string(),
                environment: "sandbox".to_string(),
                token: "bobsphone".to_string(),
            };
            push_tokens::update(&server, &bobs_sign_in, &bob, &phone)
                .await
                .expect("his phone");
            let roses = posts::create(&server, &bob, "Roses", &[community_id])
                .await
                .expect("a post");
            let tulips = posts::create(&server, &bob, "Tulips", &[community_id])
                .await
                .expect("a post");
            changes_logger::log_changes(&server, &updates, crate::deployment::now())
                .await
                .expect("started");

            for post in [&roses, &tulips] {
                let given = ReactionNew::Emoji("👍".to_string());
                posts_reactions::create(&server, &alice, post.id, community_id, &given)
                    .await
                    .expect("a reaction");
            }
            changes_logger::log_changes(&server, &updates, crate::deployment::now())
                .await
                .expect("logged");
            let sent = sender.sent();
            assert_eq!(sent.len(), 1, "the first of the day");
            assert_eq!(
                sent[0].1.body,
                format!("{} reacted to your post", alice.name)
            );
        })
        .await;
    }
}
