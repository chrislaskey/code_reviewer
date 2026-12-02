//! Comments: some text on a post, by its user, written in a community
//! the post is in, under their membership there, and seen by that
//! community's live members while the post is in it. A comment goes with
//! its writer's membership, and a rejoin brings back exactly those, as a
//! reaction does, see `docs/design/reactions.md`. An online table, see `docs/design/sync-modes.md`: no device
//! holds it, so a device reads comments from the server and sends each
//! write to it at once, `sync::online_reads` and `sync::online_writes`.
//! A local user has no server, so has no comments.
//!
//! Every write is an event, applied on the server by `apply_in`, which
//! records it, as a pushed event of a synced table is. The user acting
//! owns what they create, and may change or delete only what they own.
//! A delete sets `deleted_at`; the purge removes the row after 90 days.

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use thiserror::Error;
use uuid::Uuid;

use crate::app::feeds::{CommunityFeedKind, FeedAbout, FeedKind, FeedRow, PersonalFeedKind};
use crate::app::memberships;
use crate::app::users::{self, UserError};
use crate::data::app_comments::{self, AcceptedComment, Comment, CommentInvalid, TABLE};
use crate::data::app_events::{self, Conflicts, Event, EventKind, Fields};
use crate::data::app_posts;
use crate::data::app_users::User;
use crate::data::app_users_communities::Membership;
use crate::database::Transaction;
use crate::deployment::{Deployment, Role, now};
use crate::helpers::json;
use crate::helpers::search::Before;
use crate::helpers::translations::t;
use crate::notifications::{NotificationKind, Notified};
use crate::permissions::{self, Access, Listed, PermittedIds, Shown};
use crate::sync::event_table::{EventTable, Mode, Owner};
use crate::sync::events::{self, Answer, AnswerStatus};
use crate::sync::online_reads::{self, OnlineReadError};
use crate::sync::online_writes::{self, OnlineWriteError};
use crate::sync::synced_table::TableError;
use crate::sync::{self, TableRow};

/// The fields an event may set when it creates a comment.
const CREATE_FIELDS: &[&str] = &["post_id", "community_id", "body"];
/// The fields an event may change on a comment. Setting `deleted_at`
/// deletes it.
const UPDATE_FIELDS: &[&str] = &["body", "deleted_at"];

/// A comment as the pages show it: with who wrote it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommentWithOwner {
    pub comment: Comment,
    pub owner: User,
}

#[derive(Debug, Error)]
pub enum CommentError {
    #[error("comment {id} not found")]
    NotFound { id: Uuid },
    #[error("post {id} not found")]
    PostNotFound { id: Uuid },
    #[error(transparent)]
    Validation(#[from] CommentInvalid),
    #[error("only the owner can change a comment")]
    NotOwner,
    #[error("Your role in the post's communities does not allow this")]
    PermissionMissing,
    #[error("{0}")]
    Invalid(String),
    #[error("the change was refused: {0}")]
    Rejected(String),
    /// Someone changed the comment first; the server kept their value.
    #[error("Someone else changed this first, and their change was kept")]
    Conflict(Conflicts),
    #[error(transparent)]
    User(#[from] UserError),
    #[error(transparent)]
    OnlineRead(#[from] OnlineReadError),
    #[error(transparent)]
    OnlineWrite(OnlineWriteError),
    #[error(transparent)]
    Record(#[from] crate::sync::events::RecordError),
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
}

/// A refusal by its reason, as the server answers it.
fn refused(reason: String) -> CommentError {
    match reason.as_str() {
        "not_owner" => CommentError::NotOwner,
        "permission_missing" => CommentError::PermissionMissing,
        _ => CommentError::Rejected(reason),
    }
}

impl From<OnlineWriteError> for CommentError {
    fn from(error: OnlineWriteError) -> CommentError {
        match error {
            OnlineWriteError::Rejected(reason) => refused(reason),
            error => CommentError::OnlineWrite(error),
        }
    }
}

impl From<serde_json::Error> for CommentError {
    fn from(error: serde_json::Error) -> CommentError {
        CommentError::Invalid(error.to_string())
    }
}

/// The comments on a post written in the community, oldest first, each
/// with its owner: none unless the user is a live member of it.
pub async fn list(
    deployment: &Deployment,
    user: &User,
    post_id: Uuid,
    community_id: Uuid,
) -> Result<Vec<CommentWithOwner>, CommentError> {
    if asks_the_server(deployment).await? {
        let path = format!("/api/posts/{post_id}/comments?community_id={community_id}");
        let listed: Listed<CommentWithOwner> = online_reads::get(deployment, &path).await?;
        return Ok(listed.rows);
    }
    let mut tx = deployment.begin().await?;
    if app_posts::get(&mut tx, user.id, post_id).await?.is_none() {
        return Err(CommentError::PostNotFound { id: post_id });
    }
    let comments =
        app_comments::list_of_post_visible_to(&mut tx, user.id, post_id, Some(community_id))
            .await?;
    let listed = with_owners(&mut tx, comments).await?;
    tx.commit().await?;
    Ok(listed)
}

/// One comment the user sees, by its id, with its owner.
pub async fn get(
    deployment: &Deployment,
    user: &User,
    id: Uuid,
) -> Result<CommentWithOwner, CommentError> {
    if asks_the_server(deployment).await? {
        let path = format!("/api/comments/{id}");
        let shown: Shown<CommentWithOwner> = online_reads::get(deployment, &path).await?;
        return Ok(shown.row);
    }
    let mut tx = deployment.begin().await?;
    let comment = get_visible(&mut tx, user, id).await?;
    let mut listed = with_owners(&mut tx, vec![comment]).await?;
    tx.commit().await?;
    listed.pop().ok_or(CommentError::NotFound { id })
}

/// Writes a new comment of the user's on a post, in a community of the
/// post's they are a live member of.
pub async fn create(
    deployment: &Deployment,
    user: &User,
    post_id: Uuid,
    community_id: Uuid,
    body: &str,
) -> Result<Comment, CommentError> {
    let body = app_comments::checked_body(body)?;
    let event = Event::create(
        TABLE,
        Uuid::now_v7(),
        json::object_fields(json!({
            "post_id": post_id,
            "community_id": community_id,
            "body": body,
        })),
        now(),
    );
    written(deployment, user, event).await?.comment()
}

/// Writes a new body over the user's comment.
pub async fn update(
    deployment: &Deployment,
    user: &User,
    id: Uuid,
    body: &str,
) -> Result<Comment, CommentError> {
    let body = app_comments::checked_body(body)?;
    let comment = get_own(deployment, user, id).await?;
    if comment.body == body {
        return Ok(comment);
    }
    let event = Event::update(
        TABLE,
        id,
        comment.version,
        json::object_fields(json!({ "body": comment.body })),
        json::object_fields(json!({ "body": body })),
        now(),
    );
    written(deployment, user, event).await?.comment()
}

/// Deletes a comment, a soft delete: the user's own, or as their role in
/// the post's communities allows, see `permitted_ids`.
pub async fn delete(deployment: &Deployment, user: &User, id: Uuid) -> Result<(), CommentError> {
    let comment = get(deployment, user, id).await?.comment;
    let now = now();
    let event = changed_event(
        &comment,
        json!({ "deleted_at": null }),
        json!({ "deleted_at": now }),
        now,
    );
    written(deployment, user, event).await?.checked()
}

/// The event that changes the comment from `base` to `changes`.
fn changed_event(comment: &Comment, base: Value, changes: Value, made_at: DateTime<Utc>) -> Event {
    Event::update(
        TABLE,
        comment.id,
        comment.version,
        json::object_fields(base),
        json::object_fields(changes),
        made_at,
    )
}

/// Whether this deployment asks the server for comments: a device does,
/// but a local user's, which has no server.
async fn asks_the_server(deployment: &Deployment) -> Result<bool, CommentError> {
    if deployment.role == Role::Server {
        return Ok(false);
    }
    if sync::status(deployment)
        .await
        .map_err(OnlineReadError::from)?
        .local
    {
        return Err(UserError::LocalUser.into());
    }
    Ok(true)
}

/// The event written: sent to the server from a device, applied here on
/// the server.
async fn written(
    deployment: &Deployment,
    user: &User,
    event: Event,
) -> Result<Written, CommentError> {
    if asks_the_server(deployment).await? {
        let row = online_writes::send(deployment, user, event).await?;
        let comment = row.map(|row| serde_json::from_value(row.row)).transpose()?;
        return Ok(Written {
            answer: None,
            comment,
        });
    }
    let mut tx = deployment.begin().await?;
    let applied = apply_in(&mut tx, deployment.role, user, &event).await?;
    tx.commit().await?;
    Ok(applied.written())
}

/// A write's outcome: the answer when it was applied here, as a sent
/// one's refusal is already the error, and the comment as it now
/// stands, none once deleted.
struct Written {
    answer: Option<Answer>,
    comment: Option<Comment>,
}

impl Written {
    /// The comment written, unless the answer refused it.
    fn comment(self) -> Result<Comment, CommentError> {
        self.checked()?;
        self.comment
            .ok_or_else(|| CommentError::Invalid("no comment in the answer".to_string()))
    }

    /// Nothing, unless the answer refused the write.
    fn checked(&self) -> Result<(), CommentError> {
        let Some(answer) = &self.answer else {
            return Ok(());
        };
        match answer.status {
            AnswerStatus::Applied => Ok(()),
            AnswerStatus::Conflict => Err(CommentError::Conflict(answer.conflicts.clone())),
            AnswerStatus::Rejected => Err(refused(
                answer
                    .reason
                    .clone()
                    .unwrap_or_else(|| "rejected".to_string()),
            )),
        }
    }
}

/// The comments the user may act on: `update` and `delete` of their own,
/// and `delete` of another's, each as their role in the comment's
/// community allows.
pub fn permitted_ids(access: &Access, user: &User, rows: &[CommentWithOwner]) -> PermittedIds {
    let mut permitted = PermittedIds::default();
    for row in rows {
        let id = row.comment.id;
        let community_id = row.comment.community_id;
        if row.comment.user_id == user.id {
            for (action, permission) in [
                ("update", "app:comments:update"),
                ("delete", "app:comments:delete"),
            ] {
                if permissions::enabled(access, community_id, permission) {
                    permitted.insert(action, id);
                }
            }
        } else if permissions::enabled(access, community_id, "app:comments:delete:community") {
            permitted.insert("delete", id);
        }
    }
    permitted
}

/// The comment, if the user owns it.
async fn get_own(deployment: &Deployment, user: &User, id: Uuid) -> Result<Comment, CommentError> {
    let shown = get(deployment, user, id).await?;
    if shown.comment.user_id != user.id {
        return Err(CommentError::NotOwner);
    }
    Ok(shown.comment)
}

/// The comment, if the user sees it.
async fn get_visible(tx: &mut Transaction, user: &User, id: Uuid) -> Result<Comment, CommentError> {
    let Some(comment) = app_comments::get(tx, id).await? else {
        return Err(CommentError::NotFound { id });
    };
    if !app_comments::is_visible_to(tx, user.id, &comment).await? {
        return Err(CommentError::NotFound { id });
    }
    Ok(comment)
}

/// The comments with their owners, in the order given.
async fn with_owners(
    tx: &mut Transaction,
    comments: Vec<Comment>,
) -> Result<Vec<CommentWithOwner>, CommentError> {
    let user_ids: Vec<Uuid> = comments.iter().map(|comment| comment.user_id).collect();
    let owners = users::list_by_ids(tx, &user_ids).await?;
    comments
        .into_iter()
        .map(|comment| {
            let owner = owners
                .iter()
                .find(|owner| owner.id == comment.user_id)
                .cloned()
                .ok_or(CommentError::Invalid(format!(
                    "comment {} has no owner",
                    comment.id
                )))?;
            Ok(CommentWithOwner { comment, owner })
        })
        .collect()
}

/// The comment as it travels on the wire.
pub fn table_row(comment: &Comment) -> Result<TableRow, CommentError> {
    Ok(TableRow {
        table: TABLE.to_string(),
        row: serde_json::to_value(comment)?,
    })
}

/// An event applied: the answer, and the comment as it now stands.
struct Applied {
    answer: Answer,
    comment: Option<Comment>,
}

impl Applied {
    fn written(self) -> Written {
        Written {
            answer: Some(self.answer),
            comment: self.comment,
        }
    }
}

/// Applies the event in the transaction, on the server: checks the
/// fields it changes, that the user sees the post and owns the comment,
/// merges it into the row, writes or deletes the row, and records the
/// answer. A device holds no comments, so applies none.
async fn apply_in(
    tx: &mut Transaction,
    role: Role,
    user: &User,
    event: &Event,
) -> Result<Applied, CommentError> {
    if role == Role::Device {
        return rejected(event, "online_only", None);
    }
    if let Some(recorded) = app_events::get(tx, event.id).await? {
        let comment = app_comments::get(tx, event.row_id).await?;
        let server = comment.as_ref().map(table_row).transpose()?;
        return Ok(Applied {
            answer: recorded.answer(server),
            comment,
        });
    }
    let allowed = match event.kind {
        EventKind::Create => CREATE_FIELDS,
        EventKind::Update => UPDATE_FIELDS,
    };
    if let Some(reason) = events::not_editable(&event.changes, allowed) {
        let comment = app_comments::get(tx, event.row_id).await?;
        return rejected(event, reason, comment);
    }

    let now = now();
    match event.kind {
        EventKind::Create => {
            if let Some(existing) = app_comments::get(tx, event.row_id).await? {
                return rejected(event, "exists", Some(existing));
            }
            let blank = Comment {
                id: event.row_id,
                post_id: Uuid::nil(),
                community_id: Uuid::nil(),
                user_id: user.id,
                users_communities_id: Uuid::nil(),
                body: String::new(),
                inserted_at: event.row_inserted_at(now),
                updated_at: now,
                version: 1,
                deleted_at: None,
            };
            let accepted = blank
                .with_fields(&event.changes)
                .and_then(|comment| Ok(AcceptedComment::new(comment)?));
            let mut comment = match accepted {
                Ok(comment) => comment.into_row(),
                Err(error) => return rejected(event, format!("invalid: {error}"), None),
            };
            let Some(membership) = memberships::get_live_in(tx, user.id, comment.community_id)
                .await
                .map_err(|error| CommentError::Invalid(error.to_string()))?
            else {
                return rejected(event, "not_a_member", None);
            };
            if !post_is_in_community(tx, comment.post_id, comment.community_id).await? {
                return rejected(event, "unknown_post", None);
            }
            comment.users_communities_id = membership.id;
            let comment = app_comments::create(tx, role, AcceptedComment::new(comment)?).await?;
            finish(tx, user, event, Conflicts::new(), Some(comment)).await
        }
        EventKind::Update => {
            let Some(comment) = app_comments::get_including_deleted(tx, event.row_id).await? else {
                return rejected(event, "unknown_comment", None);
            };
            // Only staff or the server revive a comment, which nobody sees
            let reviving = event.changes.get("deleted_at").is_some_and(Value::is_null);
            if comment.deleted_at.is_some() && (event.source.is_user() || !reviving) {
                return rejected(event, "unknown_comment", None);
            }
            // Staff or the server act for the person, past the person's checks
            if event.source.is_user()
                && let Some(reason) = update_refusal(tx, user, &comment, event).await?
            {
                let comment = (reason != "unknown_comment").then_some(comment);
                return rejected(event, reason, comment);
            }
            let (changes, conflicts) = events::merge(
                &comment.fields(UPDATE_FIELDS)?,
                comment.version,
                event.base_version,
                &event.base,
                &event.changes,
            );
            if changes.is_empty() {
                return finish(tx, user, event, conflicts, Some(comment)).await;
            }
            let mut updated = match comment.with_fields(&changes) {
                Ok(updated) => updated,
                Err(error) => {
                    return rejected(event, format!("invalid: {error}"), Some(comment));
                }
            };
            updated.updated_at = now;
            updated.version += 1;
            let updated = match AcceptedComment::new(updated) {
                Ok(updated) => updated,
                Err(error) => {
                    return rejected(event, format!("invalid: {error}"), Some(comment));
                }
            };
            let updated = app_comments::update(tx, role, updated).await?;
            // A deleted comment is answered with no row, as nobody sees it
            let updated = updated.deleted_at.is_none().then_some(updated);
            finish(tx, user, event, conflicts, updated).await
        }
    }
}

/// Why the user may not make the update, if they may not: the comment
/// must be one they see, and their own, as their role in its community
/// allows, or anyone's delete with `app:comments:delete:community`.
async fn update_refusal(
    tx: &mut Transaction,
    user: &User,
    comment: &Comment,
    event: &Event,
) -> Result<Option<&'static str>, CommentError> {
    if !app_comments::is_visible_to(tx, user.id, comment).await? {
        return Ok(Some("unknown_comment"));
    }
    let deleting = event
        .changes
        .get("deleted_at")
        .is_some_and(|value| !value.is_null());
    let access = permissions::of_user_in(tx, user).await?;
    if comment.user_id != user.id {
        let permitted = deleting
            && permissions::enabled(
                &access,
                comment.community_id,
                "app:comments:delete:community",
            );
        if !permitted {
            return Ok(Some("not_owner"));
        }
        return Ok(None);
    }
    let permission = if deleting {
        "app:comments:delete"
    } else {
        "app:comments:update"
    };
    if !permissions::enabled(&access, comment.community_id, permission) {
        return Ok(Some("permission_missing"));
    }
    Ok(None)
}

/// Whether the post is live in the community.
async fn post_is_in_community(
    tx: &mut Transaction,
    post_id: Uuid,
    community_id: Uuid,
) -> Result<bool, CommentError> {
    let row = crate::data::app_posts_communities::replication::get_by_post_and_community(
        tx,
        post_id,
        community_id,
    )
    .await?;
    Ok(row.is_some_and(|row| row.deleted_at.is_none()))
}

/// Writes the comment's delete, or its revive, over its row: copied down
/// from its membership, so recorded by no event of its own.
async fn write_deleted_at(
    tx: &mut Transaction,
    role: Role,
    mut comment: Comment,
    deleted_at: Option<DateTime<Utc>>,
) -> Result<(), CommentError> {
    comment.deleted_at = deleted_at;
    comment.updated_at = now();
    comment.version += 1;
    app_comments::update(tx, role, AcceptedComment::new(comment)?).await?;
    Ok(())
}

/// Answers an applied event and records it.
async fn finish(
    tx: &mut Transaction,
    user: &User,
    event: &Event,
    conflicts: Conflicts,
    comment: Option<Comment>,
) -> Result<Applied, CommentError> {
    let answer = match &comment {
        Some(comment) => Answer::applied(event.id, comment.version, conflicts, table_row(comment)?),
        None => Answer {
            id: event.id,
            status: AnswerStatus::Applied,
            version: None,
            conflicts,
            reason: None,
            server: None,
        },
    };
    events::record(tx, user.id, event, &answer).await?;
    Ok(Applied { answer, comment })
}

fn rejected(
    event: &Event,
    reason: impl Into<String>,
    comment: Option<Comment>,
) -> Result<Applied, CommentError> {
    let server = comment.as_ref().map(table_row).transpose()?;
    Ok(Applied {
        answer: Answer::rejected(event.id, reason, server),
        comment,
    })
}

impl Comment {
    /// The named fields as they travel on the wire.
    fn fields(&self, names: &[&str]) -> Result<Fields, CommentError> {
        let mut all = json::object_fields(serde_json::to_value(self)?);
        all.retain(|name, _| names.contains(&name.as_str()));
        Ok(all)
    }

    /// The comment with the fields written over it, not yet checked.
    fn with_fields(&self, changes: &Fields) -> Result<Comment, CommentError> {
        let mut all = json::object_fields(serde_json::to_value(self)?);
        for (name, value) in changes {
            all.insert(name.clone(), value.clone());
        }
        Ok(serde_json::from_value(Value::Object(all))?)
    }
}

/// Comments as an online table, see `online_tables`.
pub struct Online;

#[async_trait]
impl EventTable for Online {
    fn table(&self) -> &'static str {
        TABLE
    }

    fn mode(&self) -> Mode {
        Mode::Online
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

    /// A comment is written under its writer's membership, so it leaves
    /// with it, a leave, a community's delete and the shared delete alike.
    async fn delete_with_membership(
        &self,
        tx: &mut Transaction,
        role: Role,
        membership: &Membership,
    ) -> Result<(), TableError> {
        for comment in app_comments::list_live_of_membership(tx, membership.id).await? {
            write_deleted_at(tx, role, comment, membership.deleted_at).await?;
        }
        Ok(())
    }

    async fn revive_with_membership(
        &self,
        tx: &mut Transaction,
        role: Role,
        membership: &Membership,
        left_at: DateTime<Utc>,
    ) -> Result<(), TableError> {
        for comment in
            app_comments::list_of_membership_deleted_at(tx, membership.id, left_at).await?
        {
            write_deleted_at(tx, role, comment, None).await?;
        }
        Ok(())
    }

    async fn delete_deleted_before(
        &self,
        tx: &mut Transaction,
        before: DateTime<Utc>,
    ) -> Result<u64, TableError> {
        Ok(app_comments::maintenance::delete_deleted_before(tx, before).await?)
    }
}

/// Comments written in a community, in its feed, see `app::feeds`: on
/// the server alone, so a device asks for them.
pub struct CommunityFeed;

impl FeedKind for CommunityFeed {
    fn kind(&self) -> &'static str {
        "comment"
    }

    fn online(&self) -> bool {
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
            app_comments::list_live_in_community_before(tx, community_id, before, limit).await?;
        feed_rows(tx, rows).await
    }
}

/// Others' comments on the user's posts, in the personal feed, see
/// `app::feeds`: on the server alone, so a device asks for them.
pub struct PersonalFeed;

impl FeedKind for PersonalFeed {
    fn kind(&self) -> &'static str {
        "comment"
    }

    fn online(&self) -> bool {
        true
    }
}

/// Whom the personal feed's rows are for, see `notifications`.
#[async_trait]
impl NotificationKind for PersonalFeed {
    fn name(&self) -> &'static str {
        "comment"
    }

    fn push_text(&self, locale: &str, actor_name: &str) -> String {
        t!(locale, "{name} commented on your post", name = actor_name)
    }

    fn table(&self) -> &'static str {
        TABLE
    }

    async fn notified_of_row(
        &self,
        tx: &mut Transaction,
        id: Uuid,
    ) -> Result<Option<Notified>, TableError> {
        let Some(comment) = app_comments::get(tx, id).await? else {
            return Ok(None);
        };
        let posts = app_posts::list_live_by_ids(tx, &[comment.post_id]).await?;
        Ok(Some(Notified::of_others(
            comment.user_id,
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
        let rows =
            app_comments::list_live_by_others_on_posts_of_user_before(tx, user_id, before, limit)
                .await?;
        feed_rows(tx, rows).await
    }
}

/// The comments as feed rows, each about its post.
async fn feed_rows(tx: &mut Transaction, rows: Vec<Comment>) -> Result<Vec<FeedRow>, TableError> {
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
            fields: json::object_fields(json!({ "body": row.body })),
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{communities, local_users, memberships, posts, users::tests::device};
    use crate::data::app_communities::Community;
    use crate::data::app_posts::Post;
    use crate::data::app_sync_changes;
    use crate::database::with_each_database;
    use crate::services::web_server::{InProcess, OnlineRequests, WebServer};
    use crate::sync::SyncError;
    use crate::sync::tests::{device_of, user_with_token};

    /// The server in this process with the comment routes a device reads,
    /// as the web server answers them.
    struct ServerWithCommentRoutes(Deployment);

    #[async_trait]
    impl OnlineRequests for ServerWithCommentRoutes {
        async fn push(
            &self,
            token: &str,
            request: sync::PushRequest,
        ) -> Result<sync::PushResponse, SyncError> {
            OnlineRequests::push(&self.0, token, request).await
        }

        async fn get(&self, token: &str, path: &str) -> Result<Value, SyncError> {
            let server = &self.0;
            let user = users::get_by_token(server, token)
                .await
                .map_err(|_| SyncError::Unauthorized)?;
            let refused = |error: CommentError| SyncError::Refused(error.to_string());
            let id = |part: &str| {
                Uuid::parse_str(part).map_err(|error| SyncError::Malformed(error.to_string()))
            };
            let (route, query) = path.split_once('?').unwrap_or((path, ""));
            let community_id = query.strip_prefix("community_id=").unwrap_or_default();
            let parts: Vec<&str> = route.trim_start_matches('/').split('/').collect();
            let answer = match parts.as_slice() {
                // Answered as the web server's routes are, beside which the
                // device works its own permitted ids out
                ["api", "posts", post_id, "comments"] => serde_json::to_value(Listed {
                    rows: list(server, &user, id(post_id)?, id(community_id)?)
                        .await
                        .map_err(refused)?,
                    permitted_ids: PermittedIds::default(),
                }),
                ["api", "comments", comment_id] => serde_json::to_value(Shown {
                    row: get(server, &user, id(comment_id)?).await.map_err(refused)?,
                    permitted_ids: PermittedIds::default(),
                }),
                _ => return Err(SyncError::Transport(format!("no route {path}"))),
            };
            answer.map_err(|error| SyncError::Malformed(error.to_string()))
        }
    }

    /// A community with alice and bob in it, and a post of alice's in it.
    async fn post_in_a_community(server: &Deployment, alice: &User, bob: &User) -> (Post, Uuid) {
        let community: Community = communities::create(
            server,
            alice,
            &communities::CommunityNew::public_open("Gardening"),
        )
        .await
        .expect("a community");
        memberships::create(server, bob, community.id)
            .await
            .expect("joined");
        let post = posts::create(server, alice, "Roses", &[community.id])
            .await
            .expect("a post");
        (post, community.id)
    }

    async fn events_recorded(server: &Deployment) -> i64 {
        let mut tx = server.begin().await.expect("a transaction");
        let count = app_events::count(&mut tx, app_events::EventStatus::Applied)
            .await
            .expect("counted");
        tx.commit().await.expect("committed");
        count
    }

    /// The comment's changes in the server's change log, oldest first.
    async fn changes_of(server: &Deployment, id: Uuid) -> Vec<app_sync_changes::Change> {
        let mut tx = server.begin().await.expect("a transaction");
        let changes = app_sync_changes::list_after(&mut tx, 0, i64::MAX)
            .await
            .expect("the change log");
        tx.commit().await.expect("committed");
        changes
            .into_iter()
            .filter(|change| change.table_name == TABLE && change.row_id == id)
            .collect()
    }

    #[tokio::test]
    async fn comments_record_each_write_in_the_change_log() {
        with_each_database(|database| async move {
            let server = Deployment::new(database, Role::Server);
            let (alice, _) = user_with_token(&server, "alice@example.com").await;
            let (bob, _) = user_with_token(&server, "bob@example.com").await;
            let (post, community_id) = post_in_a_community(&server, &alice, &bob).await;

            let comment = create(&server, &bob, post.id, community_id, "Lovely")
                .await
                .expect("a comment");
            assert_eq!(changes_of(&server, comment.id).await.len(), 1, "created");
            update(&server, &bob, comment.id, "Very lovely")
                .await
                .expect("updated");
            delete(&server, &bob, comment.id).await.expect("deleted");
            assert_eq!(
                changes_of(&server, comment.id).await.len(),
                3,
                "every write"
            );

            let left = create(&server, &bob, post.id, community_id, "Bye")
                .await
                .expect("a comment");
            memberships::delete(&server, &bob, community_id)
                .await
                .expect("left");
            assert_eq!(
                changes_of(&server, left.id).await.len(),
                2,
                "the delete that went with the membership"
            );
        })
        .await;
    }

    #[tokio::test]
    async fn comments_changes_are_skipped_by_the_pull_and_removed_by_the_purge() {
        with_each_database(|database| async move {
            let server = Deployment::new(database, Role::Server);
            let (alice, _) = user_with_token(&server, "alice@example.com").await;
            let (bob, bob_token) = user_with_token(&server, "bob@example.com").await;
            let (post, community_id) = post_in_a_community(&server, &alice, &bob).await;
            let b = device_of(&bob, &bob_token).await;
            sync::run(&b, &InProcess { server: &server })
                .await
                .expect("a sync");

            let comment = create(&server, &alice, post.id, community_id, "Thanks")
                .await
                .expect("a comment");
            let change = changes_of(&server, comment.id).await.remove(0);
            let report = sync::run(&b, &InProcess { server: &server })
                .await
                .expect("a sync");
            assert_eq!(report.pulled, 0, "no row for the comment");
            assert!(!report.resynced);
            let cursor = sync::status(&b)
                .await
                .expect("the status")
                .cursor
                .expect("a cursor");
            assert!(
                cursor.global_sync_version >= change.global_sync_version,
                "the device moved past the comment's version"
            );

            crate::sync::purge::run(&server, now() + chrono::Duration::days(91))
                .await
                .expect("purged");
            assert!(changes_of(&server, comment.id).await.is_empty());
            sync::run(&b, &InProcess { server: &server })
                .await
                .expect("a sync after the purge");
        })
        .await;
    }

    #[tokio::test]
    async fn comments_are_written_by_their_owner_and_seen_with_the_post() {
        with_each_database(|database| async move {
            let server = Deployment::new(database, Role::Server);
            let (alice, _) = user_with_token(&server, "alice@example.com").await;
            let (bob, _) = user_with_token(&server, "bob@example.com").await;
            let (carol, _) = user_with_token(&server, "carol@example.com").await;
            let (post, community_id) = post_in_a_community(&server, &alice, &bob).await;
            let recorded = events_recorded(&server).await;

            let comment = create(&server, &bob, post.id, community_id, "  Lovely  ")
                .await
                .expect("a comment");
            assert_eq!(comment.body, "Lovely");
            assert_eq!(comment.version, 1);
            assert_eq!(events_recorded(&server).await, recorded + 1, "recorded");

            let listed = list(&server, &alice, post.id, community_id)
                .await
                .expect("listed");
            assert_eq!(listed.len(), 1);
            assert_eq!(listed[0].comment, comment);
            assert_eq!(listed[0].owner.id, bob.id);

            let error = list(&server, &carol, post.id, community_id)
                .await
                .expect_err("carol doesn't see the post");
            assert!(matches!(error, CommentError::PostNotFound { .. }));
            let error = create(&server, &carol, post.id, community_id, "Hi")
                .await
                .expect_err("carol is not a member");
            assert!(matches!(error, CommentError::Rejected(reason) if reason == "not_a_member"));
            let error = update(&server, &alice, comment.id, "Mine now")
                .await
                .expect_err("bob's comment");
            assert!(matches!(error, CommentError::NotOwner));
            let error = create(&server, &bob, post.id, community_id, "   ")
                .await
                .expect_err("blank");
            assert!(matches!(error, CommentError::Validation(_)));

            let updated = update(&server, &bob, comment.id, "Very lovely")
                .await
                .expect("updated");
            assert_eq!(updated.version, 2);

            delete(&server, &bob, comment.id).await.expect("deleted");
            assert!(
                list(&server, &alice, post.id, community_id)
                    .await
                    .expect("listed")
                    .is_empty()
            );
            let mut tx = server.begin().await.expect("a transaction");
            assert!(
                app_comments::get(&mut tx, comment.id)
                    .await
                    .expect("read")
                    .is_none(),
                "the row is gone"
            );
            tx.commit().await.expect("committed");
            assert_eq!(events_recorded(&server).await, recorded + 3, "every write");
        })
        .await;
    }

    #[tokio::test]
    async fn comments_of_others_are_deleted_by_an_admin_of_the_posts_community_alone() {
        with_each_database(|database| async move {
            let server = Deployment::new(database, Role::Server);
            let (alice, _) = user_with_token(&server, "alice@example.com").await;
            let (bob, _) = user_with_token(&server, "bob@example.com").await;
            let (post, community_id) = post_in_a_community(&server, &alice, &bob).await;
            let alices = create(&server, &alice, post.id, community_id, "Thanks")
                .await
                .expect("a comment");
            let bobs = create(&server, &bob, post.id, community_id, "Lovely")
                .await
                .expect("a comment");
            let rows = list(&server, &alice, post.id, community_id)
                .await
                .expect("listed");

            let access = permissions::of_user(&server, &bob).await.expect("access");
            let permitted = permitted_ids(&access, &bob, &rows);
            assert!(permitted.contains("delete", bobs.id));
            assert!(permitted.contains("update", bobs.id));
            assert!(!permitted.contains("delete", alices.id), "bob is a member");
            let error = delete(&server, &bob, alices.id)
                .await
                .expect_err("not bob's");
            assert!(matches!(error, CommentError::NotOwner));

            let access = permissions::of_user(&server, &alice).await.expect("access");
            let permitted = permitted_ids(&access, &alice, &rows);
            assert!(permitted.contains("delete", bobs.id), "alice is the admin");
            assert!(
                !permitted.contains("update", bobs.id),
                "but writes no one's words"
            );
            delete(&server, &alice, bobs.id)
                .await
                .expect("deleted by the admin");
            let error = update(&server, &alice, bobs.id, "Edited")
                .await
                .expect_err("gone");
            assert!(matches!(error, CommentError::NotFound { .. }));
        })
        .await;
    }

    #[tokio::test]
    async fn comments_go_with_their_writers_membership_and_come_back_with_it() {
        with_each_database(|database| async move {
            let server = Deployment::new(database, Role::Server);
            let (alice, _) = user_with_token(&server, "alice@example.com").await;
            let (bob, _) = user_with_token(&server, "bob@example.com").await;
            let (post, community_id) = post_in_a_community(&server, &alice, &bob).await;
            create(&server, &bob, post.id, community_id, "Lovely")
                .await
                .expect("a comment");
            let deleted = create(&server, &bob, post.id, community_id, "Oops")
                .await
                .expect("a comment");
            delete(&server, &bob, deleted.id)
                .await
                .expect("deleted before leaving");

            memberships::delete(&server, &bob, community_id)
                .await
                .expect("left");
            assert!(
                list(&server, &alice, post.id, community_id)
                    .await
                    .expect("listed")
                    .is_empty()
            );

            memberships::create(&server, &bob, community_id)
                .await
                .expect("rejoined");
            let bodies: Vec<String> = list(&server, &alice, post.id, community_id)
                .await
                .expect("listed")
                .into_iter()
                .map(|shown| shown.comment.body)
                .collect();
            assert_eq!(bodies, ["Lovely"], "only what left with him");
        })
        .await;
    }

    #[tokio::test]
    async fn comments_keep_the_first_of_two_changes_from_one_version() {
        with_each_database(|database| async move {
            let server = Deployment::new(database, Role::Server);
            let (alice, _) = user_with_token(&server, "alice@example.com").await;
            let (bob, _) = user_with_token(&server, "bob@example.com").await;
            let (post, community_id) = post_in_a_community(&server, &alice, &bob).await;
            let comment = create(&server, &bob, post.id, community_id, "Lovely")
                .await
                .expect("a comment");
            update(&server, &bob, comment.id, "Very lovely")
                .await
                .expect("updated");

            let stale = Event::update(
                TABLE,
                comment.id,
                comment.version,
                json::object_fields(json!({ "body": "Lovely" })),
                json::object_fields(json!({ "body": "Quite lovely" })),
                now(),
            );
            let answer = Online
                .apply_event(&server, &bob, &stale)
                .await
                .expect("answered");
            assert_eq!(answer.status, AnswerStatus::Conflict);
            let shown = get(&server, &bob, comment.id).await.expect("found");
            assert_eq!(shown.comment.body, "Very lovely", "the first change kept");
        })
        .await;
    }

    #[tokio::test]
    async fn comments_on_a_device_are_read_and_written_on_the_server() {
        with_each_database(|database| async move {
            let server = Deployment::new(database, Role::Server);
            let (alice, _) = user_with_token(&server, "alice@example.com").await;
            let (bob, bob_token) = user_with_token(&server, "bob@example.com").await;
            let (post, community_id) = post_in_a_community(&server, &alice, &bob).await;
            let b = device_of(&bob, &bob_token)
                .await
                .with_web_server(WebServer::new(ServerWithCommentRoutes(server.clone())));
            sync::run(&b, &InProcess { server: &server })
                .await
                .expect("a sync");

            let comment = create(&b, &bob, post.id, community_id, "Lovely")
                .await
                .expect("sent to the server");
            let on_server = list(&server, &alice, post.id, community_id)
                .await
                .expect("listed");
            assert_eq!(on_server[0].comment, comment);
            assert_eq!(
                list(&b, &bob, post.id, community_id).await.expect("listed"),
                on_server
            );
            assert_eq!(
                sync::status(&b).await.expect("the status").pending,
                0,
                "nothing queued"
            );

            update(&b, &bob, comment.id, "Very lovely")
                .await
                .expect("updated on the server");
            delete(&b, &bob, comment.id)
                .await
                .expect("deleted on the server");
            assert!(
                list(&server, &alice, post.id, community_id)
                    .await
                    .expect("listed")
                    .is_empty()
            );

            sync::set_offline(&b, true).await.expect("working offline");
            let error = list(&b, &bob, post.id, community_id)
                .await
                .expect_err("offline");
            assert!(matches!(
                error,
                CommentError::OnlineRead(OnlineReadError::NotConnected)
            ));
            let error = create(&b, &bob, post.id, community_id, "Hi")
                .await
                .expect_err("offline");
            assert!(matches!(
                error,
                CommentError::OnlineWrite(OnlineWriteError::NotConnected)
            ));
        })
        .await;
    }

    #[tokio::test]
    async fn comments_need_an_account_on_a_local_users_device() {
        let device = device().await;
        let local = local_users::create(
            &device,
            Uuid::now_v7(),
            &local_users::new_name(),
            "Alice's Laptop",
        )
        .await
        .expect("a local user");
        let post = posts::create(
            &device,
            &local,
            "Roses",
            &[crate::app::posts::tests::personal(&device, &local).await],
        )
        .await
        .expect("a post");

        let error = list(&device, &local, post.id, Uuid::now_v7())
            .await
            .expect_err("no server");
        assert!(matches!(error, CommentError::User(UserError::LocalUser)));
        let error = create(&device, &local, post.id, Uuid::now_v7(), "Hi")
            .await
            .expect_err("no server");
        assert!(matches!(error, CommentError::User(UserError::LocalUser)));
    }
}

#[cfg(test)]
mod user_content_tests {
    use chrono::{DateTime, Utc};

    use crate::accounts::user_content::{delete_in, revive_in};
    use crate::app::communities::{self, CommunityNew};
    use crate::app::{comments, memberships, posts, users};
    use crate::data::app_events::{
        self, EventSource, SOURCE_REASON_SUSPENSION, SOURCE_REASON_SUSPENSION_END, Source,
    };
    use crate::data::app_users::User;
    use crate::database::with_each_database;
    use crate::deployment::{Deployment, Role, now};

    async fn bodies_seen_by(server: &Deployment, user: &User) -> Vec<String> {
        let mut bodies: Vec<String> =
            crate::app::posts::tests::list_in_every_community(server, user)
                .await
                .expect("listed")
                .into_iter()
                .map(|shown| shown.post.body)
                .collect();
        bodies.sort();
        bodies
    }

    async fn in_one_transaction(server: &Deployment, user: &User, at: DateTime<Utc>, revive: bool) {
        let mut tx = server.begin().await.expect("begin");
        crate::data::app_sync_versions::lock(&mut tx)
            .await
            .expect("the feed lock");
        if revive {
            let source = EventSource::staff(None, SOURCE_REASON_SUSPENSION_END);
            revive_in(&mut tx, user, at, &source)
                .await
                .expect("revived");
        } else {
            let source = EventSource::staff(None, SOURCE_REASON_SUSPENSION);
            delete_in(&mut tx, user, at, &source)
                .await
                .expect("deleted");
        }
        tx.commit().await.expect("commit");
    }

    #[tokio::test]
    async fn user_content_delete_takes_it_from_every_community_and_revive_brings_back_only_that() {
        with_each_database(|database| async move {
            let server = Deployment::new(database, Role::Server);
            let alice = users::create(&server, "alice@example.com", "alice")
                .await
                .expect("alice");
            let bob = users::create(&server, "bob@example.com", "bob")
                .await
                .expect("bob");
            let shared = communities::create(&server, &bob, &CommunityNew::public_open("Shared"))
                .await
                .expect("shared");
            let alone =
                communities::create(&server, &alice, &CommunityNew::private_invite("Alone"))
                    .await
                    .expect("alone");
            let joined = memberships::create(&server, &alice, shared.id)
                .await
                .expect("joined");
            memberships::update(&server, &bob, joined.id, "admin")
                .await
                .expect("made an admin");
            posts::create(&server, &alice, "kept", &[shared.id])
                .await
                .expect("a post");
            let gone = posts::create(&server, &alice, "gone", &[shared.id])
                .await
                .expect("a post");
            posts::delete(&server, &alice, gone.id)
                .await
                .expect("deleted by alice");
            let bobs = posts::create(&server, &bob, "bob's", &[shared.id])
                .await
                .expect("a post");
            comments::create(&server, &alice, bobs.id, shared.id, "hello")
                .await
                .expect("a comment");

            let at = now();
            in_one_transaction(&server, &alice, at, false).await;
            assert_eq!(bodies_seen_by(&server, &bob).await, ["bob's"]);
            let comments_seen = comments::list(&server, &bob, bobs.id, shared.id)
                .await
                .expect("listed");
            assert!(comments_seen.is_empty(), "her comment goes");
            assert!(communities::get(&server, &alice, alone.id).await.is_err());
            let mine = memberships::list_mine(&server, &alice)
                .await
                .expect("listed");
            assert!(mine.is_empty());

            in_one_transaction(&server, &alice, at, true).await;
            assert_eq!(
                bodies_seen_by(&server, &bob).await,
                ["bob's", "kept"],
                "not the post she deleted herself"
            );
            let comments_seen = comments::list(&server, &bob, bobs.id, shared.id)
                .await
                .expect("listed");
            assert_eq!(comments_seen.len(), 1);
            assert!(communities::get(&server, &alice, alone.id).await.is_ok());
            let mine = memberships::list_mine(&server, &alice)
                .await
                .expect("listed");
            assert_eq!(mine.len(), 2);
            let in_shared = mine
                .iter()
                .find(|membership| membership.community_id == shared.id)
                .expect("back in shared");
            assert_eq!(in_shared.role, "admin", "with the role she had");
            // A comment goes and comes back with her membership, recorded by
            // the membership's events, not its own
            let mut tx = server.begin().await.expect("begin");
            for table in [crate::data::app_posts::TABLE] {
                let reasons: Vec<_> = app_events::list_of_table(&mut tx, table)
                    .await
                    .expect("listed")
                    .into_iter()
                    .filter(|stored| stored.event.source.source == Source::Staff)
                    .map(|stored| (stored.user_id, stored.event.source.reason))
                    .collect();
                let suspended = (alice.id, Some(SOURCE_REASON_SUSPENSION.to_string()));
                let lifted = (alice.id, Some(SOURCE_REASON_SUSPENSION_END.to_string()));
                assert_eq!(reasons, [suspended, lifted], "events of hers, in {table}");
            }
            tx.commit().await.expect("commit");
        })
        .await;
    }
}

#[cfg(test)]
mod community_feed_tests {
    use crate::app::communities::{self, CommunityNew};
    use crate::app::feeds::{FeedFilter, FeedPage};
    use crate::app::{comments, posts, posts_communities};
    use crate::app::{communities_feed, memberships};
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
    async fn comments_community_feed_lists_a_live_comment_on_a_post_in_the_community() {
        with_each_database(|database| async move {
            let server = Deployment::new(database, Role::Server);
            let (alice, _) = user_with_token(&server, "alice@example.com").await;
            let (bob, _) = user_with_token(&server, "bob@example.com").await;
            let community_id = community_of(&server, &alice, &bob).await;
            let post = posts::create(&server, &alice, "Roses", &[community_id])
                .await
                .expect("a post");
            let comment = comments::create(&server, &bob, post.id, community_id, "Lovely")
                .await
                .expect("a comment");
            let kept = comments::create(&server, &bob, post.id, community_id, "Still lovely")
                .await
                .expect("another");

            let page = feed_of(&server, &alice, community_id, "comment").await;
            assert_eq!(page.rows.len(), 2);
            assert_eq!(page.rows[0].id, kept.id);
            assert_eq!(page.rows[0].fields["body"], "Still lovely");
            let about = page.rows[0].about.clone().expect("about the post");
            assert_eq!((about.kind.as_str(), about.id), ("post", post.id));
            assert_eq!(about.label.as_deref(), Some("Roses"));

            comments::delete(&server, &bob, comment.id)
                .await
                .expect("deleted");
            assert_eq!(
                feed_of(&server, &alice, community_id, "comment")
                    .await
                    .rows
                    .len(),
                1
            );
            posts_communities::remove(&server, &alice, post.id, community_id)
                .await
                .expect("the post taken out");
            assert!(
                feed_of(&server, &alice, community_id, "comment")
                    .await
                    .rows
                    .is_empty()
            );
        })
        .await;
    }

    #[tokio::test]
    async fn comments_personal_feed_lists_others_comments_on_the_users_posts() {
        with_each_database(|database| async move {
            let server = Deployment::new(database, Role::Server);
            let (alice, _) = user_with_token(&server, "alice@example.com").await;
            let (bob, _) = user_with_token(&server, "bob@example.com").await;
            let community_id = community_of(&server, &alice, &bob).await;
            let post = posts::create(&server, &alice, "Roses", &[community_id])
                .await
                .expect("a post");
            let comment = comments::create(&server, &bob, post.id, community_id, "Lovely")
                .await
                .expect("bob's comment");
            comments::create(&server, &alice, post.id, community_id, "Thanks")
                .await
                .expect("her own");

            let page = personal_of(&server, &alice, "comment").await;
            assert_eq!(page.rows.len(), 1, "bob's alone");
            assert_eq!(page.rows[0].id, comment.id);
            assert_eq!(page.rows[0].fields["body"], "Lovely");
            assert!(personal_of(&server, &bob, "comment").await.rows.is_empty());

            comments::delete(&server, &bob, comment.id)
                .await
                .expect("deleted");
            assert!(
                personal_of(&server, &alice, "comment")
                    .await
                    .rows
                    .is_empty()
            );
        })
        .await;
    }

    #[tokio::test]
    async fn comments_tell_the_posts_maker() {
        use crate::data::app_feeds_viewed::Feed;
        use crate::updates::{self, Update, Updates};

        with_each_database(|database| async move {
            let server = Deployment::new(database, Role::Server);
            let (alice, _) = user_with_token(&server, "alice@example.com").await;
            let (bob, _) = user_with_token(&server, "bob@example.com").await;
            let community_id = community_of(&server, &alice, &bob).await;
            let post = posts::create(&server, &alice, "Roses", &[community_id])
                .await
                .expect("a post");
            let sent = Updates::default();
            let mut alices = sent.open(alice.id);
            let after = updates::head(&server).await.expect("the head");

            comments::create(&server, &bob, post.id, community_id, "Lovely")
                .await
                .expect("a comment");
            updates::read_after(&server, &sent, after)
                .await
                .expect("read");
            assert_eq!(
                updates::tests::taken(&mut alices),
                [Update::Notification {
                    feed: Feed::Personal
                }]
            );
        })
        .await;
    }
}
