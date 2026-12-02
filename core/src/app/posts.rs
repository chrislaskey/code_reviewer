//! Posts: the first resource. A post is some text with an owner, written,
//! edited and deleted by its owner from any deployment, in the
//! communities the owner chose, see `posts_communities`, and seen by its
//! owner and the members of those communities. Called through the
//! module, `posts::list`, as the standard library's `fs::read` is.
//!
//! Every write is an event applied by `apply_event`, on the server at
//! once and on a device at once too, where it is queued and the server
//! answers it on the next push with the same function, see `events`. The
//! user acting owns what they create, may change only what they own,
//! and is recorded as `deleted_by_id` on what they delete, which takes
//! the post's community rows with it.

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use thiserror::Error;
use uuid::Uuid;

use crate::app::communities;
use crate::app::posts_communities::{self, PostCommunityError};
use crate::app::posts_reactions;
use crate::app::reactions::ReactionCountsInCommunity;
use crate::app::users;
use crate::data::app_communities::Community;
use crate::data::app_events::{self, Conflicts, Event, EventKind, EventSource, Fields};
use crate::data::app_posts::{self, AcceptedPost, Post, PostInvalid, TABLE};
use crate::data::app_users::User;
use crate::database::Transaction;
use crate::deployment::{Deployment, Role, now};
use crate::helpers::json;
use crate::permissions::{self, Access, PermittedIds};
use crate::sync::TableRow;
use crate::sync::VersionRange;
use crate::sync::event_table::{EventTable, Mode, Owner};
use crate::sync::events::{self, Answer, AnswerStatus};
use crate::sync::online_writes::{self, OnlineWriteError};
use crate::sync::synced_table::{
    CurrentFields, LocalCreate, SyncedTable, SyncedTableServer, TableError,
};

/// The fields an event may set when it creates a post.
const CREATE_FIELDS: &[&str] = &["body"];
/// The fields an event may change on a post.
const UPDATE_FIELDS: &[&str] = &["body", "deleted_at"];

/// A post as the pages show it: with who wrote it, where it is, and its
/// reactions the user sees, counted in each of its communities.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostWithOwnerAndCommunities {
    pub post: Post,
    pub owner: User,
    pub communities: Vec<Community>,
    pub reactions: Vec<ReactionCountsInCommunity>,
}

#[derive(Debug, Error)]
pub enum PostError {
    #[error("post {id} not found")]
    NotFound { id: Uuid },
    #[error(transparent)]
    Validation(#[from] PostInvalid),
    #[error("only the owner can change a post")]
    NotOwner,
    #[error("Your role in the post's communities does not allow this")]
    PermissionMissing,
    #[error("a post needs a community")]
    NoCommunity,
    #[error("{0}")]
    Invalid(String),
    #[error("the change was refused: {0}")]
    Rejected(String),
    #[error(transparent)]
    Community(#[from] PostCommunityError),
    #[error(transparent)]
    Record(#[from] crate::sync::events::RecordError),
    #[error(transparent)]
    OnlineWrite(OnlineWriteError),
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
}

/// A refusal by its reason, as the server answers it.
fn refused(reason: String) -> PostError {
    match reason.as_str() {
        "not_owner" => PostError::NotOwner,
        "permission_missing" => PostError::PermissionMissing,
        _ => PostError::Rejected(reason),
    }
}

impl From<OnlineWriteError> for PostError {
    fn from(error: OnlineWriteError) -> PostError {
        match error {
            OnlineWriteError::Rejected(reason) => refused(reason),
            error => PostError::OnlineWrite(error),
        }
    }
}

impl From<serde_json::Error> for PostError {
    fn from(error: serde_json::Error) -> PostError {
        PostError::Invalid(error.to_string())
    }
}

/// The posts in the community, not deleted, newest first, each with its
/// owner and communities: none unless the user is a live member of it.
pub async fn list(
    deployment: &Deployment,
    user: &User,
    community_id: Uuid,
) -> Result<Vec<PostWithOwnerAndCommunities>, PostError> {
    let mut tx = deployment.begin().await?;
    let filter = app_posts::Filter::VisibleTo {
        user_id: user.id,
        community_id: Some(community_id),
    };
    let posts = app_posts::list(&mut tx, filter).await?;
    let listed = with_owners_and_communities(&mut tx, user, posts).await?;
    tx.commit().await?;
    Ok(listed)
}

/// One post in a community the user is a live member of, by its id,
/// unless deleted, with its owner and those communities: their own post
/// in none of them is not found either.
pub async fn get(
    deployment: &Deployment,
    user: &User,
    id: Uuid,
) -> Result<PostWithOwnerAndCommunities, PostError> {
    let mut tx = deployment.begin().await?;
    let post = get_live(&mut tx, user, id).await?;
    let mut listed = with_owners_and_communities(&mut tx, user, vec![post]).await?;
    tx.commit().await?;
    listed
        .pop()
        .filter(|row| !row.communities.is_empty())
        .ok_or(PostError::NotFound { id })
}

/// Writes a new post of the user's, with an id and the time from this
/// deployment, in the communities, one at least, which the user must be
/// in.
pub async fn create(
    deployment: &Deployment,
    user: &User,
    body: &str,
    community_ids: &[Uuid],
) -> Result<Post, PostError> {
    let body = app_posts::checked_body(body)?;
    checked_community_ids(community_ids)?;
    let event = Event::create(
        TABLE,
        Uuid::now_v7(),
        json::object_fields(json!({ "body": body })),
        now(),
    );
    let mut tx = deployment.begin().await?;
    let post = apply_in(&mut tx, deployment.role, user, &event)
        .await?
        .post()?;
    posts_communities::set_in(&mut tx, deployment.role, user, post.id, community_ids).await?;
    tx.commit().await?;
    Ok(post)
}

/// Writes a new body over the user's post, with the time from this
/// deployment, and makes its communities among the user's exactly
/// these, one at least.
pub async fn update(
    deployment: &Deployment,
    user: &User,
    id: Uuid,
    body: &str,
    community_ids: &[Uuid],
) -> Result<Post, PostError> {
    let body = app_posts::checked_body(body)?;
    checked_community_ids(community_ids)?;
    let mut tx = deployment.begin().await?;
    let post = get_own(&mut tx, user, id).await?;
    let post = if post.body == body {
        post
    } else {
        let event = Event::update(
            TABLE,
            id,
            post.version,
            json::object_fields(json!({ "body": post.body })),
            json::object_fields(json!({ "body": body })),
            now(),
        );
        apply_in(&mut tx, deployment.role, user, &event)
            .await?
            .post()?
    };
    posts_communities::set_in(&mut tx, deployment.role, user, post.id, community_ids).await?;
    tx.commit().await?;
    Ok(post)
}

/// Deletes a post: a soft delete, so it syncs like any edit. The user's
/// own, or anyone's for staff, `app:posts:delete:all`, which the server
/// decides, so another's is online on a device.
pub async fn delete(deployment: &Deployment, user: &User, id: Uuid) -> Result<(), PostError> {
    let applies_here = online_writes::applies_here(deployment).await?;
    let mut tx = deployment.begin().await?;
    let access = permissions::of_user_in(&mut tx, user).await?;
    // Staff delete a post they may not see, from the ops app say
    let post = if permissions::enabled_for_user(&access, "app:posts:delete:all") {
        match get_in(&mut tx, id).await? {
            Some(post) if post.deleted_at.is_none() => post,
            _ => return Err(PostError::NotFound { id }),
        }
    } else {
        get_live(&mut tx, user, id).await?
    };
    if post.user_id != user.id && !applies_here {
        tx.commit().await?;
        online_writes::send(deployment, user, deleted_event(&post)).await?;
        return Ok(());
    }
    let applied = apply_in(&mut tx, deployment.role, user, &deleted_event(&post)).await?;
    tx.commit().await?;
    applied.post().map(|_| ())
}

/// The event that soft-deletes the post.
fn deleted_event(post: &Post) -> Event {
    deleted_event_at(post, now())
}

fn deleted_event_at(post: &Post, at: DateTime<Utc>) -> Event {
    Event::update(
        TABLE,
        post.id,
        post.version,
        json::object_fields(json!({ "deleted_at": null })),
        json::object_fields(json!({ "deleted_at": at })),
        at,
    )
}

/// The event that clears the post's delete at `at`.
fn revived_event(post: &Post, at: DateTime<Utc>) -> Event {
    Event::update(
        TABLE,
        post.id,
        post.version,
        json::object_fields(json!({ "deleted_at": at })),
        json::object_fields(json!({ "deleted_at": null })),
        now(),
    )
}

/// Applies an event of the user's to its post and answers it: what the
/// server does with a pushed event, and what a local write does on any
/// deployment.
pub async fn apply_event(
    deployment: &Deployment,
    user: &User,
    event: &Event,
) -> Result<Answer, PostError> {
    let mut tx = deployment.begin().await?;
    let applied = apply_in(&mut tx, deployment.role, user, event).await?;
    tx.commit().await?;
    Ok(applied.answer)
}

/// The post as it travels on the wire.
pub fn table_row(post: &Post) -> Result<TableRow, PostError> {
    Ok(TableRow {
        table: TABLE.to_string(),
        row: serde_json::to_value(post)?,
    })
}

/// The posts with their owners, the live communities of theirs the user
/// is a member of, and the user's view of their reactions, in the order
/// given.
async fn with_owners_and_communities(
    tx: &mut Transaction,
    user: &User,
    posts: Vec<Post>,
) -> Result<Vec<PostWithOwnerAndCommunities>, PostError> {
    let user_ids: Vec<Uuid> = posts.iter().map(|post| post.user_id).collect();
    let owners = users::list_by_ids(tx, &user_ids)
        .await
        .map_err(|error| PostError::Invalid(error.to_string()))?;
    let post_ids: Vec<Uuid> = posts.iter().map(|post| post.id).collect();
    let rows = posts_communities::list_visible_of_posts(tx, user, &post_ids).await?;
    let community_ids: Vec<Uuid> = rows.iter().map(|row| row.community_id).collect();
    let communities = communities::list_by_ids(tx, &community_ids)
        .await
        .map_err(|error| PostError::Invalid(error.to_string()))?;
    let communities_of_posts: Vec<Vec<Community>> = posts
        .iter()
        .map(|post| {
            rows.iter()
                .filter(|row| row.post_id == post.id)
                .filter_map(|row| {
                    communities
                        .iter()
                        .find(|community| community.id == row.community_id)
                })
                .filter(|community| community.deleted_at.is_none())
                .cloned()
                .collect()
        })
        .collect();
    let posts_with_community_ids: Vec<(Uuid, Vec<Uuid>)> = posts
        .iter()
        .zip(&communities_of_posts)
        .map(|(post, communities)| {
            let community_ids = communities.iter().map(|community| community.id).collect();
            (post.id, community_ids)
        })
        .collect();
    let reactions = posts_reactions::count_of_posts_in(tx, user, &posts_with_community_ids)
        .await
        .map_err(|error| PostError::Invalid(error.to_string()))?;
    posts
        .into_iter()
        .zip(communities_of_posts)
        .zip(reactions)
        .map(|((post, communities), reactions)| {
            let owner = owners
                .iter()
                .find(|owner| owner.id == post.user_id)
                .cloned()
                .ok_or(PostError::Invalid(format!("post {} has no owner", post.id)))?;
            Ok(PostWithOwnerAndCommunities {
                post,
                owner,
                communities,
                reactions,
            })
        })
        .collect()
}

/// The row by its id, deleted or not, whoever sees it.
pub(crate) async fn get_in(tx: &mut Transaction, id: Uuid) -> Result<Option<Post>, PostError> {
    Ok(app_posts::replication::get(tx, id).await?)
}

/// The posts the user may act on: `update` and `delete` of their own, as
/// their roles in each post's communities allow, and `delete` of anyone's
/// for staff, `app:posts:delete:all`.
pub fn permitted_ids(
    access: &Access,
    user: &User,
    rows: &[PostWithOwnerAndCommunities],
) -> PermittedIds {
    let mut permitted = PermittedIds::default();
    if permissions::enabled_for_user(access, "app:posts:delete:all") {
        for row in rows {
            permitted.insert("delete", row.post.id);
        }
    }
    for row in rows.iter().filter(|row| row.post.user_id == user.id) {
        let community_ids: Vec<Uuid> = row
            .communities
            .iter()
            .map(|community| community.id)
            .collect();
        for (action, permission) in [
            ("update", "app:posts:update"),
            ("delete", "app:posts:delete"),
        ] {
            if permissions::enabled_on_own_row(access, &community_ids, permission) {
                permitted.insert(action, row.post.id);
            }
        }
    }
    permitted
}

/// A post is in one community at least, so it is shown somewhere.
fn checked_community_ids(community_ids: &[Uuid]) -> Result<(), PostError> {
    if community_ids.is_empty() {
        return Err(PostError::NoCommunity);
    }
    Ok(())
}

/// The live communities the post is in.
async fn community_ids_of(tx: &mut Transaction, post_id: Uuid) -> Result<Vec<Uuid>, PostError> {
    Ok(posts_communities::list_live_of_posts(tx, &[post_id])
        .await?
        .into_iter()
        .map(|row| row.community_id)
        .collect())
}

/// The live post, if the user sees it.
async fn get_live(tx: &mut Transaction, user: &User, id: Uuid) -> Result<Post, PostError> {
    match app_posts::get(tx, user.id, id).await? {
        Some(post) if post.deleted_at.is_none() => Ok(post),
        _ => Err(PostError::NotFound { id }),
    }
}

/// The live post, if the user owns it.
async fn get_own(tx: &mut Transaction, user: &User, id: Uuid) -> Result<Post, PostError> {
    let post = get_live(tx, user, id).await?;
    if post.user_id != user.id {
        return Err(PostError::NotOwner);
    }
    Ok(post)
}

/// An event applied: the answer, and the post as it now stands.
pub(crate) struct Applied {
    pub answer: Answer,
    pub post: Option<Post>,
}

impl Applied {
    fn post(self) -> Result<Post, PostError> {
        match (self.answer.status, self.post) {
            (AnswerStatus::Rejected, _) => Err(refused(
                self.answer.reason.unwrap_or_else(|| "rejected".to_string()),
            )),
            (_, Some(post)) => Ok(post),
            (_, None) => Err(PostError::NotFound { id: self.answer.id }),
        }
    }
}

/// Applies the event in the transaction: checks the fields it changes
/// and that the user owns the post, merges it into the row, writes the
/// row, and then the role's part, the record of the answer on the server
/// or the queue on a device.
pub(crate) async fn apply_in(
    tx: &mut Transaction,
    role: Role,
    user: &User,
    event: &Event,
) -> Result<Applied, PostError> {
    if role == Role::Server
        && let Some(recorded) = app_events::get(tx, event.id).await?
    {
        let post = get_in(tx, event.row_id).await?;
        let server = post.as_ref().map(table_row).transpose()?;
        return Ok(Applied {
            answer: recorded.answer(server),
            post,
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
        let post = get_in(tx, event.row_id).await?;
        return rejected(event, reason, post);
    }

    let now = now();
    let post = match event.kind {
        EventKind::Create => {
            if let Some(existing) = get_in(tx, event.row_id).await? {
                return rejected(event, "exists", Some(existing));
            }
            let version = match role {
                Role::Server => 1,
                Role::Device => 0,
            };
            let blank = Post {
                id: event.row_id,
                user_id: user.id,
                body: String::new(),
                inserted_at: event.row_inserted_at(now),
                updated_at: now,
                version,
                global_sync_version: None,
                deleted_at: None,
                deleted_by_id: None,
            };
            let accepted = blank
                .with_fields(&event.changes)
                .and_then(|post| Ok(AcceptedPost::new(post)?));
            let post = match accepted {
                Ok(post) => post,
                Err(error) => return rejected(event, format!("invalid: {error}"), None),
            };
            let post = app_posts::create(tx, role, post).await?;
            finish(tx, role, user, event, Conflicts::new(), post).await?
        }
        EventKind::Update => {
            let Some(post) = get_in(tx, event.row_id).await? else {
                return rejected(event, "unknown_post", None);
            };
            // Staff or the server act for the person, past the person's checks
            if event.source.is_user()
                && let Some(reason) = update_refusal(tx, user, &post, event).await?
            {
                return rejected(event, reason, Some(post));
            }
            let (changes, conflicts) = events::merge(
                &post.fields(UPDATE_FIELDS)?,
                post.version,
                event.base_version,
                &event.base,
                &event.changes,
            );
            let post = if changes.is_empty() {
                post
            } else {
                let mut updated = match post.with_fields(&changes) {
                    Ok(updated) => updated,
                    Err(error) => return rejected(event, format!("invalid: {error}"), Some(post)),
                };
                updated.updated_at = now;
                if changes.contains_key("deleted_at") {
                    updated.deleted_by_id = updated.deleted_at.map(|_| user.id);
                }
                if role == Role::Server {
                    updated.version += 1;
                }
                let updated = match AcceptedPost::new(updated) {
                    Ok(updated) => updated,
                    Err(error) => return rejected(event, format!("invalid: {error}"), Some(post)),
                };
                let updated = app_posts::update(tx, role, updated).await?;
                if changes.contains_key("deleted_at") {
                    match (post.deleted_at, updated.deleted_at) {
                        (_, Some(_)) => {
                            posts_communities::delete_with_post(tx, role, &updated).await?;
                        }
                        (Some(deleted_at), None) => {
                            posts_communities::revive_with_post(tx, role, &updated, deleted_at)
                                .await?;
                        }
                        (None, None) => {}
                    }
                }
                updated
            };
            finish(tx, role, user, event, conflicts, post).await?
        }
    };
    Ok(post)
}

/// Why the user may not make the update, if they may not: only their
/// own post, as their roles in its communities allow, or anyone's
/// delete for staff, `app:posts:delete:all`.
async fn update_refusal(
    tx: &mut Transaction,
    user: &User,
    post: &Post,
    event: &Event,
) -> Result<Option<&'static str>, PostError> {
    let access = permissions::of_user_in(tx, user).await?;
    if post.user_id != user.id {
        let deleting = event
            .changes
            .get("deleted_at")
            .is_some_and(|value| !value.is_null());
        // Staff take anyone's post down everywhere, and change no one's
        if !(deleting && permissions::enabled_for_user(&access, "app:posts:delete:all")) {
            return Ok(Some("not_owner"));
        }
        return Ok(None);
    }
    let permission = if event.changes.contains_key("deleted_at") {
        "app:posts:delete"
    } else {
        "app:posts:update"
    };
    let community_ids = community_ids_of(tx, post.id).await?;
    if !permissions::enabled_on_own_row(&access, &community_ids, permission) {
        return Ok(Some("permission_missing"));
    }
    Ok(None)
}

/// Answers an applied event and does the role's part.
async fn finish(
    tx: &mut Transaction,
    role: Role,
    user: &User,
    event: &Event,
    conflicts: Conflicts,
    post: Post,
) -> Result<Applied, PostError> {
    let answer = Answer::applied(event.id, post.version, conflicts, table_row(&post)?);
    match role {
        Role::Server => events::record(tx, user.id, event, &answer).await?,
        Role::Device => events::queue(tx, user.id, event).await?,
    }
    Ok(Applied {
        answer,
        post: Some(post),
    })
}

fn rejected(
    event: &Event,
    reason: impl Into<String>,
    post: Option<Post>,
) -> Result<Applied, PostError> {
    let server = post.as_ref().map(table_row).transpose()?;
    Ok(Applied {
        answer: Answer::rejected(event.id, reason, server),
        post,
    })
}

impl Post {
    /// The named fields as they travel on the wire.
    pub(crate) fn fields(&self, names: &[&str]) -> Result<Fields, PostError> {
        let mut all = json::object_fields(serde_json::to_value(self)?);
        all.retain(|name, _| names.contains(&name.as_str()));
        Ok(all)
    }

    /// The post with the fields written over it, not yet checked.
    fn with_fields(&self, changes: &Fields) -> Result<Post, PostError> {
        let mut all = json::object_fields(serde_json::to_value(self)?);
        for (name, value) in changes {
            all.insert(name.clone(), value.clone());
        }
        Ok(serde_json::from_value(Value::Object(all))?)
    }
}

/// Posts as a synced table, see `synced_tables`.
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

    /// A post is its writer's, so it goes with their account, as an
    /// event of theirs.
    async fn delete_of_user(
        &self,
        tx: &mut Transaction,
        role: Role,
        user: &User,
        at: DateTime<Utc>,
        source: &EventSource,
    ) -> Result<(), TableError> {
        for post in app_posts::list(tx, app_posts::Filter::OwnedBy(user.id)).await? {
            let event = deleted_event_at(&post, at).with_source(source);
            apply_in(tx, role, user, &event).await?.post()?;
        }
        Ok(())
    }

    async fn revive_of_user(
        &self,
        tx: &mut Transaction,
        role: Role,
        user: &User,
        at: DateTime<Utc>,
        source: &EventSource,
    ) -> Result<(), TableError> {
        for post in app_posts::replication::list_of_user_deleted_at(tx, user.id, at).await? {
            let event = revived_event(&post, at).with_source(source);
            apply_in(tx, role, user, &event).await?.post()?;
        }
        Ok(())
    }
}

#[async_trait]
impl SyncedTable for Synced {
    fn foreign_keys(&self) -> &'static [(&'static str, &'static str)] {
        &[("user_id", "app_users")]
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
        let post: Post = serde_json::from_value(row.row.clone())?;
        if app_events::has_pending(tx, TABLE, post.id).await? {
            return Ok(false);
        }
        app_posts::replication::upsert(tx, &post).await?;
        Ok(true)
    }

    async fn delete_row(&self, tx: &mut Transaction, id: Uuid) -> Result<(), TableError> {
        Ok(app_posts::maintenance::delete(tx, id).await?)
    }

    async fn local_user_creates(
        &self,
        tx: &mut Transaction,
        user: &User,
    ) -> Result<Vec<LocalCreate>, TableError> {
        let posts = app_posts::list(
            tx,
            app_posts::Filter::VisibleTo {
                user_id: user.id,
                community_id: None,
            },
        )
        .await?;
        Ok(posts
            .into_iter()
            .map(|post| LocalCreate {
                id: post.id,
                inserted_at: post.inserted_at,
                parents: Vec::new(),
                changes: json::object_fields(json!({ "body": post.body })),
            })
            .collect())
    }

    async fn label(&self, tx: &mut Transaction, id: Uuid) -> Result<Option<String>, TableError> {
        let post = get_in(tx, id).await?;
        Ok(post.map(|post| post.body.lines().next().unwrap_or_default().to_string()))
    }

    async fn current_fields(
        &self,
        tx: &mut Transaction,
        id: Uuid,
    ) -> Result<Option<CurrentFields>, TableError> {
        let Some(post) = get_in(tx, id).await? else {
            return Ok(None);
        };
        if post.deleted_at.is_some() {
            return Ok(None);
        }
        Ok(Some(CurrentFields {
            version: post.version,
            fields: post.fields(UPDATE_FIELDS)?,
        }))
    }

    async fn prune(&self, tx: &mut Transaction, user: &User) -> Result<u64, TableError> {
        Ok(app_posts::maintenance::prune(tx, user.id).await?)
    }

    fn counted_before_a_move(&self) -> bool {
        true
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
        let posts = app_posts::replication::list(tx, user.id, range, limit).await?;
        Ok(posts.iter().map(table_row).collect::<Result<_, _>>()?)
    }

    async fn parents(
        &self,
        tx: &mut Transaction,
        row: &TableRow,
    ) -> Result<Vec<TableRow>, TableError> {
        let post: Post = serde_json::from_value(row.row.clone())?;
        let owner = users::get_in(tx, post.user_id).await?;
        Ok(owner
            .iter()
            .map(users::table_row)
            .collect::<Result<_, _>>()?)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::app::users;
    use crate::data::app_events::EventStatus;
    use crate::database::{Database, with_each_database};

    fn server(database: Database) -> Deployment {
        Deployment::new(database, Role::Server)
    }

    /// A user registered on the server.
    pub(crate) async fn user(deployment: &Deployment, email: &str) -> User {
        users::create(deployment, email, email.split('@').next().unwrap_or(email))
            .await
            .expect("a user")
    }

    /// A private community of the user's own, as sign-up makes, for a
    /// post that is theirs alone.
    pub(crate) async fn personal(deployment: &Deployment, user: &User) -> Uuid {
        communities::create(
            deployment,
            user,
            &communities::CommunityNew::private_invite("Personal"),
        )
        .await
        .expect("a community")
        .id
    }

    /// The posts in every community the user is in, newest first, each
    /// once: what a test of who sees a post asks.
    pub(crate) async fn list_in_every_community(
        deployment: &Deployment,
        user: &User,
    ) -> Result<Vec<PostWithOwnerAndCommunities>, PostError> {
        let mut tx = deployment.begin().await?;
        let memberships = crate::data::app_users_communities::list(
            &mut tx,
            crate::data::app_users_communities::Filter::User(user.id),
        )
        .await?;
        tx.commit().await?;
        let mut listed: Vec<PostWithOwnerAndCommunities> = Vec::new();
        for membership in memberships {
            for row in list(deployment, user, membership.community_id).await? {
                if !listed.iter().any(|seen| seen.post.id == row.post.id) {
                    listed.push(row);
                }
            }
        }
        listed.sort_by_key(|row| std::cmp::Reverse((row.post.inserted_at, row.post.id)));
        Ok(listed)
    }

    async fn events_with_status(deployment: &Deployment, status: EventStatus) -> i64 {
        let mut tx = deployment.begin().await.expect("a transaction");
        app_events::count(&mut tx, status).await.expect("a count")
    }

    #[tokio::test]
    async fn posts_delete_of_anothers_post_is_for_staff_and_takes_it_everywhere() {
        with_each_database(|database| async move {
            let deployment = server(database);
            let bob = user(&deployment, "bob@example.com").await;
            let dana = user(&deployment, "dana@example.com").await;
            let gardening = communities::create(
                &deployment,
                &bob,
                &communities::CommunityNew::public_open("Gardening"),
            )
            .await
            .expect("a community");
            let roses = create(&deployment, &bob, "roses", &[gardening.id])
                .await
                .expect("a post");

            let error = delete(&deployment, &dana, roses.id)
                .await
                .expect_err("dana is no staff");
            assert!(matches!(error, PostError::NotFound { .. }));
            crate::accounts::user_roles::create(&deployment, "dana@example.com", "ops_staff")
                .await
                .expect("dana is staff");
            let access = permissions::of_user(&deployment, &dana)
                .await
                .expect("access");
            let shown = get(&deployment, &bob, roses.id).await.expect("the post");
            assert!(permitted_ids(&access, &dana, &[shown]).contains("delete", roses.id));

            delete(&deployment, &dana, roses.id)
                .await
                .expect("deleted by staff");
            let error = get(&deployment, &bob, roses.id).await.expect_err("gone");
            assert!(matches!(error, PostError::NotFound { .. }));
        })
        .await;
    }

    #[tokio::test]
    async fn posts_create_with_unknown_community_rolls_back_row_and_event() {
        with_each_database(|database| async move {
            let deployment = server(database);
            let alice = user(&deployment, "alice@example.com").await;
            let before = events_with_status(&deployment, EventStatus::Applied).await;
            assert!(
                create(&deployment, &alice, "rolled back", &[Uuid::now_v7()])
                    .await
                    .is_err()
            );
            assert!(
                list_in_every_community(&deployment, &alice)
                    .await
                    .expect("posts")
                    .is_empty()
            );
            assert_eq!(
                events_with_status(&deployment, EventStatus::Applied).await,
                before
            );
        })
        .await;
    }

    #[tokio::test]
    async fn posts_records_get_excludes_inaccessible_and_deleted_rows() {
        with_each_database(|database| async move {
            let deployment = server(database);
            let alice = user(&deployment, "alice@example.com").await;
            let bob = user(&deployment, "bob@example.com").await;
            let post = create(
                &deployment,
                &alice,
                "private",
                &[personal(&deployment, &alice).await],
            )
            .await
            .expect("post");
            let mut tx = deployment.begin().await.expect("transaction");
            assert!(
                app_posts::get(&mut tx, bob.id, post.id)
                    .await
                    .expect("read")
                    .is_none()
            );
            assert!(
                app_posts::get(&mut tx, alice.id, post.id)
                    .await
                    .expect("read")
                    .is_some()
            );
            tx.commit().await.expect("commit");
            delete(&deployment, &alice, post.id).await.expect("delete");
            let mut tx = deployment.begin().await.expect("transaction");
            assert!(
                app_posts::get(&mut tx, alice.id, post.id)
                    .await
                    .expect("read")
                    .is_none()
            );
            assert!(
                app_posts::replication::get(&mut tx, post.id)
                    .await
                    .expect("tombstone")
                    .expect("row")
                    .deleted_at
                    .is_some()
            );
        })
        .await;
    }

    #[tokio::test]
    async fn posts_list_newest_first() {
        with_each_database(|database| async move {
            let deployment = server(database);
            let alice = user(&deployment, "alice@example.com").await;
            let first = create(
                &deployment,
                &alice,
                "first",
                &[personal(&deployment, &alice).await],
            )
            .await
            .expect("a post");
            let second = create(
                &deployment,
                &alice,
                "second",
                &[personal(&deployment, &alice).await],
            )
            .await
            .expect("a post");

            let posts = list_in_every_community(&deployment, &alice)
                .await
                .expect("the posts");
            let listed: Vec<&Post> = posts.iter().map(|listed| &listed.post).collect();
            assert_eq!(listed, vec![&second, &first]);
            assert_eq!(posts[0].owner, alice);
            assert_eq!(posts[0].communities.len(), 1);
        })
        .await;
    }

    #[tokio::test]
    async fn posts_list_and_get_show_a_user_their_own_posts_only() {
        with_each_database(|database| async move {
            let deployment = server(database);
            let alice = user(&deployment, "alice@example.com").await;
            let bob = user(&deployment, "bob@example.com").await;
            let post = create(
                &deployment,
                &alice,
                "alice's",
                &[personal(&deployment, &alice).await],
            )
            .await
            .expect("a post");
            assert_eq!(post.user_id, alice.id);

            assert!(
                list_in_every_community(&deployment, &bob)
                    .await
                    .expect("the posts")
                    .is_empty()
            );
            let error = get(&deployment, &bob, post.id)
                .await
                .expect_err("not bob's");
            assert!(matches!(error, PostError::NotFound { .. }));
            assert_eq!(
                get(&deployment, &alice, post.id)
                    .await
                    .expect("the post")
                    .post,
                post
            );
        })
        .await;
    }

    #[tokio::test]
    async fn posts_list_and_get_name_only_the_communities_the_user_is_in() {
        with_each_database(|database| async move {
            let deployment = server(database);
            let alice = user(&deployment, "alice@example.com").await;
            let bob = user(&deployment, "bob@example.com").await;
            let hello = communities::create(
                &deployment,
                &alice,
                &communities::CommunityNew::public_open("Hello"),
            )
            .await
            .expect("a community");
            let secret = communities::create(
                &deployment,
                &alice,
                &communities::CommunityNew::private_invite("Secret"),
            )
            .await
            .expect("a community");
            crate::app::memberships::create(&deployment, &bob, hello.id)
                .await
                .expect("joined");
            let roses = create(&deployment, &alice, "roses", &[hello.id, secret.id])
                .await
                .expect("a post");

            let names = |row: &PostWithOwnerAndCommunities| -> Vec<String> {
                row.communities.iter().map(|c| c.name.clone()).collect()
            };
            let listed = list_in_every_community(&deployment, &bob)
                .await
                .expect("bob's posts");
            assert_eq!(names(&listed[0]), ["Hello"], "never the private one");
            assert_eq!(listed[0].reactions.len(), 1);
            let shown = get(&deployment, &bob, roses.id).await.expect("the post");
            assert_eq!(names(&shown), ["Hello"]);
            let shown = get(&deployment, &alice, roses.id).await.expect("the post");
            assert_eq!(names(&shown), ["Hello", "Secret"], "the author is in both");
        })
        .await;
    }

    #[tokio::test]
    async fn posts_list_shows_the_community_asked_for_only() {
        with_each_database(|database| async move {
            let deployment = server(database);
            let alice = user(&deployment, "alice@example.com").await;
            let bob = user(&deployment, "bob@example.com").await;
            let hello = communities::create(
                &deployment,
                &alice,
                &communities::CommunityNew::public_open("Hello"),
            )
            .await
            .expect("a community");
            let mine = personal(&deployment, &alice).await;
            create(&deployment, &alice, "in hello", &[hello.id])
                .await
                .expect("a post");
            create(&deployment, &alice, "mine alone", &[mine])
                .await
                .expect("a post");
            let bodies = |rows: Vec<PostWithOwnerAndCommunities>| -> Vec<String> {
                rows.into_iter().map(|row| row.post.body).collect()
            };

            let in_hello = list(&deployment, &alice, hello.id).await.expect("posts");
            assert_eq!(bodies(in_hello), ["in hello"], "not her post elsewhere");
            let in_mine = list(&deployment, &alice, mine).await.expect("posts");
            assert_eq!(bodies(in_mine), ["mine alone"]);
            let not_bobs = list(&deployment, &bob, hello.id).await.expect("posts");
            assert!(not_bobs.is_empty(), "bob is not in hello");
        })
        .await;
    }

    #[tokio::test]
    async fn posts_get_of_ones_own_post_in_none_of_ones_communities_is_not_found() {
        with_each_database(|database| async move {
            let deployment = server(database);
            let alice = user(&deployment, "alice@example.com").await;
            let bob = user(&deployment, "bob@example.com").await;
            let hello = communities::create(
                &deployment,
                &bob,
                &communities::CommunityNew::public_open("Hello"),
            )
            .await
            .expect("a community");
            crate::app::memberships::create(&deployment, &alice, hello.id)
                .await
                .expect("joined");
            let post = create(&deployment, &alice, "roses", &[hello.id])
                .await
                .expect("a post");
            get(&deployment, &alice, post.id).await.expect("in hello");

            posts_communities::remove(&deployment, &bob, post.id, hello.id)
                .await
                .expect("taken out by the admin");
            let error = get(&deployment, &alice, post.id)
                .await
                .expect_err("in none of hers");
            assert!(matches!(error, PostError::NotFound { .. }));
        })
        .await;
    }

    #[tokio::test]
    async fn posts_get_missing() {
        with_each_database(|database| async move {
            let deployment = server(database);
            let alice = user(&deployment, "alice@example.com").await;
            let id = Uuid::now_v7();

            let error = get(&deployment, &alice, id)
                .await
                .expect_err("no such post");
            assert!(matches!(error, PostError::NotFound { id: missing } if missing == id));
        })
        .await;
    }

    #[tokio::test]
    async fn posts_create_trims_and_refuses_blank() {
        with_each_database(|database| async move {
            let deployment = server(database);
            let alice = user(&deployment, "alice@example.com").await;
            let post = create(
                &deployment,
                &alice,
                "  spaced  ",
                &[personal(&deployment, &alice).await],
            )
            .await
            .expect("a post");
            assert_eq!(post.body, "spaced");

            let error = create(
                &deployment,
                &alice,
                " \n ",
                &[personal(&deployment, &alice).await],
            )
            .await
            .expect_err("blank");
            assert!(matches!(
                error,
                PostError::Validation(PostInvalid::BlankBody)
            ));
            assert_eq!(
                list_in_every_community(&deployment, &alice)
                    .await
                    .expect("the posts")
                    .len(),
                1
            );
        })
        .await;
    }

    #[tokio::test]
    async fn posts_create_and_update_refuse_a_body_over_the_maximum_length() {
        with_each_database(|database| async move {
            let deployment = server(database);
            let alice = user(&deployment, "alice@example.com").await;
            let longest = "é".repeat(app_posts::MAX_BODY_LENGTH);
            let mine = personal(&deployment, &alice).await;
            let post = create(&deployment, &alice, &longest, &[mine])
                .await
                .expect("the maximum, counted in characters");
            let too_long = format!("{longest}é");
            let error = create(&deployment, &alice, &too_long, &[mine])
                .await
                .expect_err("one more");
            assert!(matches!(
                error,
                PostError::Validation(PostInvalid::BodyTooLong)
            ));
            let error = update(&deployment, &alice, post.id, &too_long, &[mine])
                .await
                .expect_err("one more");
            assert!(matches!(
                error,
                PostError::Validation(PostInvalid::BodyTooLong)
            ));

            let pushed = Event::create(
                TABLE,
                Uuid::now_v7(),
                json::object_fields(json!({ "body": too_long })),
                now(),
            );
            let answer = apply_event(&deployment, &alice, &pushed)
                .await
                .expect("answered");
            assert_eq!(answer.status, AnswerStatus::Rejected, "a pushed one too");
            assert_eq!(
                list_in_every_community(&deployment, &alice)
                    .await
                    .expect("the posts")
                    .len(),
                1
            );
        })
        .await;
    }

    #[tokio::test]
    async fn posts_create_on_the_server_is_version_one_and_logged_with_its_user() {
        with_each_database(|database| async move {
            let deployment = server(database);
            let alice = user(&deployment, "alice@example.com").await;
            let mine = personal(&deployment, &alice).await;
            let applied = events_with_status(&deployment, EventStatus::Applied).await;
            let post = create(&deployment, &alice, "a post", &[mine])
                .await
                .expect("a post");
            assert_eq!(post.version, 1);
            assert!(post.global_sync_version.is_some(), "published");
            assert_eq!(
                events_with_status(&deployment, EventStatus::Applied).await,
                applied + 2,
                "the post and its community"
            );
            assert_eq!(
                events_with_status(&deployment, EventStatus::Pending).await,
                0
            );
            let mut tx = deployment.begin().await.expect("a transaction");
            let logged = app_events::conflicts(&mut tx).await.expect("none");
            assert!(logged.is_empty());
        })
        .await;
    }

    #[tokio::test]
    async fn posts_create_on_a_device_is_version_zero_and_queued() {
        let alice = users::tests::alice();
        let deployment = users::tests::device_of(&alice, "a token").await;
        let mine = personal(&deployment, &alice).await;
        let pending_before = events_with_status(&deployment, EventStatus::Pending).await;
        let post = create(&deployment, &alice, "a post", &[mine])
            .await
            .expect("a post");
        assert_eq!(post.version, 0);
        assert_eq!(post.global_sync_version, None);
        assert_eq!(post.user_id, alice.id);
        assert_eq!(
            events_with_status(&deployment, EventStatus::Pending).await,
            pending_before + 2,
            "the post and its community"
        );
        let mut tx = deployment.begin().await.expect("a transaction");
        let pending = app_events::pending(&mut tx).await.expect("the queue");
        assert!(pending.iter().all(|event| event.user_id == alice.id));
    }

    #[tokio::test]
    async fn posts_update() {
        with_each_database(|database| async move {
            let deployment = server(database);
            let alice = user(&deployment, "alice@example.com").await;
            let mine = personal(&deployment, &alice).await;
            let written = create(&deployment, &alice, "before", &[mine])
                .await
                .expect("a post");

            let updated = update(&deployment, &alice, written.id, "after", &[mine])
                .await
                .expect("updated");
            assert_eq!(updated.body, "after");
            assert_eq!(updated.inserted_at, written.inserted_at);
            assert!(updated.updated_at >= written.updated_at);
            assert_eq!(updated.version, 2);
            assert_eq!(
                get(&deployment, &alice, written.id)
                    .await
                    .expect("the post")
                    .post,
                updated
            );

            let same = update(&deployment, &alice, written.id, "after", &[mine])
                .await
                .expect("unchanged");
            assert_eq!(same.version, 2);

            let error = update(&deployment, &alice, written.id, "", &[mine])
                .await
                .expect_err("blank");
            assert!(matches!(
                error,
                PostError::Validation(PostInvalid::BlankBody)
            ));
            let error = update(&deployment, &alice, Uuid::now_v7(), "x", &[mine])
                .await
                .expect_err("missing");
            assert!(matches!(error, PostError::NotFound { .. }));
            let error = update(&deployment, &alice, written.id, "after", &[])
                .await
                .expect_err("in no community");
            assert!(matches!(error, PostError::NoCommunity));
            let error = create(&deployment, &alice, "nowhere", &[])
                .await
                .expect_err("in no community");
            assert!(matches!(error, PostError::NoCommunity));
        })
        .await;
    }

    #[tokio::test]
    async fn posts_delete_hides_the_post_and_records_who() {
        with_each_database(|database| async move {
            let deployment = server(database);
            let alice = user(&deployment, "alice@example.com").await;
            let written = create(
                &deployment,
                &alice,
                "going",
                &[personal(&deployment, &alice).await],
            )
            .await
            .expect("a post");

            delete(&deployment, &alice, written.id)
                .await
                .expect("deleted");
            let error = get(&deployment, &alice, written.id)
                .await
                .expect_err("gone");
            assert!(matches!(error, PostError::NotFound { .. }));
            assert!(
                list_in_every_community(&deployment, &alice)
                    .await
                    .expect("the posts")
                    .is_empty()
            );
            let error = delete(&deployment, &alice, written.id)
                .await
                .expect_err("already gone");
            assert!(matches!(error, PostError::NotFound { .. }));

            let mut tx = deployment.begin().await.expect("a transaction");
            let row = get_in(&mut tx, written.id)
                .await
                .expect("the row")
                .expect("kept");
            assert!(row.deleted_at.is_some());
            assert_eq!(row.deleted_by_id, Some(alice.id));
            assert_eq!(row.version, 2);
        })
        .await;
    }

    #[tokio::test]
    async fn posts_apply_event_answers_a_retry_the_same_without_applying_twice() {
        with_each_database(|database| async move {
            let deployment = server(database);
            let alice = user(&deployment, "alice@example.com").await;
            let post = create(
                &deployment,
                &alice,
                "before",
                &[personal(&deployment, &alice).await],
            )
            .await
            .expect("a post");
            let event = Event::update(
                TABLE,
                post.id,
                1,
                json::object_fields(json!({ "body": "before" })),
                json::object_fields(json!({ "body": "after" })),
                now(),
            );

            let first = apply_event(&deployment, &alice, &event)
                .await
                .expect("applied");
            let again = apply_event(&deployment, &alice, &event)
                .await
                .expect("answered again");
            assert_eq!(first.status, AnswerStatus::Applied);
            assert_eq!(again.version, first.version);
            assert_eq!(
                get(&deployment, &alice, post.id)
                    .await
                    .expect("the post")
                    .post
                    .version,
                2
            );
        })
        .await;
    }

    #[tokio::test]
    async fn posts_apply_event_refuses_a_field_it_may_not_change() {
        with_each_database(|database| async move {
            let deployment = server(database);
            let alice = user(&deployment, "alice@example.com").await;
            let post = create(
                &deployment,
                &alice,
                "a post",
                &[personal(&deployment, &alice).await],
            )
            .await
            .expect("a post");
            let event = Event::update(
                TABLE,
                post.id,
                1,
                json::object_fields(json!({})),
                json::object_fields(json!({ "user_id": Uuid::now_v7(), "body": "x" })),
                now(),
            );

            let answer = apply_event(&deployment, &alice, &event)
                .await
                .expect("answered");
            assert_eq!(answer.status, AnswerStatus::Rejected);
            assert_eq!(answer.reason.as_deref(), Some("not_editable: user_id"));
            assert_eq!(
                get(&deployment, &alice, post.id)
                    .await
                    .expect("the post")
                    .post
                    .body,
                "a post"
            );
        })
        .await;
    }

    #[tokio::test]
    async fn posts_apply_event_refuses_another_users_change_with_the_servers_row() {
        with_each_database(|database| async move {
            let deployment = server(database);
            let alice = user(&deployment, "alice@example.com").await;
            let bob = user(&deployment, "bob@example.com").await;
            let post = create(
                &deployment,
                &alice,
                "alice's",
                &[personal(&deployment, &alice).await],
            )
            .await
            .expect("a post");
            let event = Event::update(
                TABLE,
                post.id,
                1,
                json::object_fields(json!({ "body": "alice's" })),
                json::object_fields(json!({ "body": "bob's" })),
                now(),
            );

            let answer = apply_event(&deployment, &bob, &event)
                .await
                .expect("answered");
            assert_eq!(answer.status, AnswerStatus::Rejected);
            assert_eq!(answer.reason.as_deref(), Some("not_owner"));
            assert_eq!(
                answer.server.expect("the row").row["body"],
                json!("alice's")
            );
            let bobs = personal(&deployment, &bob).await;
            let error = update(&deployment, &bob, post.id, "bob's", &[bobs])
                .await
                .expect_err("not bob's");
            assert!(matches!(error, PostError::NotFound { .. }));
        })
        .await;
    }

    #[tokio::test]
    async fn posts_apply_event_refuses_an_invalid_create() {
        with_each_database(|database| async move {
            let deployment = server(database);
            let alice = user(&deployment, "alice@example.com").await;
            let event = Event::create(
                TABLE,
                Uuid::now_v7(),
                json::object_fields(json!({ "body": "  " })),
                now(),
            );

            let answer = apply_event(&deployment, &alice, &event)
                .await
                .expect("answered");
            assert_eq!(answer.status, AnswerStatus::Rejected);
            assert_eq!(
                answer.reason.as_deref(),
                Some("invalid: a post needs some text")
            );
            assert!(
                list_in_every_community(&deployment, &alice)
                    .await
                    .expect("the posts")
                    .is_empty()
            );
        })
        .await;
    }
}
