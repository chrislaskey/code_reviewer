//! Memberships: a user in a community, with a role from
//! `core/permissions.toml`: `admin` for the community's first member,
//! `member` for everyone who joins after. A community with members
//! always has an admin, so the last admin can neither leave nor stop
//! being one. Joining writes the row; leaving
//! soft-deletes it and takes the member's own rows in the community
//! along, every row under it deleted at the one moment; rejoining
//! revives the same row and exactly what left with it, see
//! `SyncedTable::delete_with_membership`. Once the purge has removed the
//! row, rejoining starts fresh.
//!
//! The server decides these rows: a device's event is what the person
//! meant, applied through the same join and leave, and the server's row
//! comes back whatever the device wrote.

use crate::data::app_communities;
use crate::data::app_invites;
use crate::data::app_join_requests;
use crate::data::app_users_communities::{self, Membership, ROLE_ADMIN, ROLE_MEMBER, TABLE};
use crate::data::trial_users;
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use thiserror::Error;
use uuid::Uuid;

use crate::app::{communities, users};
use crate::data::app_communities::Community;
use crate::data::app_events::{self, Conflicts, Event, EventKind, EventSource, Fields};
use crate::data::app_sync_backfills;
use crate::data::app_users::User;
use crate::database::Transaction;
use crate::deployment::{Deployment, Role, now};
use crate::helpers::json;
use crate::permissions::{self, Access, PermittedIds};
use crate::sync::TableRow;
use crate::sync::VersionRange;
use crate::sync::event_table::{EventTable, Mode, Owner};
use crate::sync::events::{self, Answer, AnswerStatus};
use crate::sync::grants::Grant;
use crate::sync::online_writes::{self, OnlineWriteError};
use crate::sync::synced_table::{LocalCreate, SyncedTable, SyncedTableServer, TableError};
use crate::sync::tables;

const CREATE_FIELDS: &[&str] = &["user_id", "community_id", "role"];
const UPDATE_FIELDS: &[&str] = &["role", "deleted_at"];

#[derive(Debug, Error)]
pub enum MembershipError {
    #[error("not a member of community {community_id}")]
    NotFound { community_id: Uuid },
    #[error("{0}")]
    Invalid(String),
    #[error("Only an admin of the community can do this")]
    PermissionMissing,
    #[error("The community needs another admin first")]
    LastAdmin,
    #[error("This community takes new members by invite or request")]
    JoinNotOpen,
    #[error("the change was refused: {0}")]
    Rejected(String),
    #[error(transparent)]
    User(Box<crate::app::users::UserError>),
    #[error(transparent)]
    Record(#[from] crate::sync::events::RecordError),
    #[error(transparent)]
    OnlineWrite(Box<OnlineWriteError>),
    /// A synced table's own module failed.
    #[error(transparent)]
    Table(#[from] TableError),
    /// The remote backend failed, or answered what this error has no
    /// variant for.
    #[cfg(feature = "remote-backend")]
    #[error(transparent)]
    Backend(#[from] crate::services::backend::BackendError),
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
}

/// A refusal by its reason, as the server answers it.
fn refused(reason: String) -> MembershipError {
    match reason.as_str() {
        "permission_missing" => MembershipError::PermissionMissing,
        "last_admin" => MembershipError::LastAdmin,
        "join_not_open" => MembershipError::JoinNotOpen,
        _ => MembershipError::Rejected(reason),
    }
}

impl From<OnlineWriteError> for MembershipError {
    fn from(error: OnlineWriteError) -> MembershipError {
        match error {
            OnlineWriteError::Rejected(reason) => refused(reason),
            error => MembershipError::OnlineWrite(Box::new(error)),
        }
    }
}

impl From<crate::app::users::UserError> for MembershipError {
    fn from(error: crate::app::users::UserError) -> MembershipError {
        MembershipError::User(Box::new(error))
    }
}

impl From<serde_json::Error> for MembershipError {
    fn from(error: serde_json::Error) -> MembershipError {
        MembershipError::Invalid(error.to_string())
    }
}

/// The user's live memberships, oldest first.
pub async fn list_mine(
    deployment: &Deployment,
    user: &User,
) -> Result<Vec<Membership>, MembershipError> {
    let mut tx = deployment.begin().await?;
    let memberships =
        app_users_communities::list(&mut tx, app_users_communities::Filter::User(user.id)).await?;
    tx.commit().await?;
    Ok(memberships)
}

/// A membership as the members list shows it: with whose it is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MembershipWithUser {
    pub membership: Membership,
    pub user: User,
}

/// The live members of a community the user is a member of, oldest
/// first, each with their user.
pub async fn list_of_community(
    deployment: &Deployment,
    user: &User,
    community_id: Uuid,
) -> Result<Vec<MembershipWithUser>, MembershipError> {
    #[cfg(feature = "remote-backend")]
    if let Some(backend) = &deployment.remote_backend {
        let request = serde_json::json!({ "actor_id": user.id, "community_id": community_id });
        return Ok(backend.call("memberships/list", &request).await?);
    }
    let mut tx = deployment.begin().await?;
    if get_live_in(&mut tx, user.id, community_id).await?.is_none() {
        return Err(MembershipError::NotFound { community_id });
    }
    let memberships = app_users_communities::list(
        &mut tx,
        app_users_communities::Filter::Community(community_id),
    )
    .await?;
    let user_ids: Vec<Uuid> = memberships
        .iter()
        .map(|membership| membership.user_id)
        .collect();
    let users = users::list_by_ids(&mut tx, &user_ids).await?;
    tx.commit().await?;
    memberships
        .into_iter()
        .map(|membership| {
            let user = users
                .iter()
                .find(|user| user.id == membership.user_id)
                .cloned()
                .ok_or_else(|| {
                    MembershipError::Invalid(format!("membership {} has no user", membership.id))
                })?;
            Ok(MembershipWithUser { membership, user })
        })
        .collect()
}

/// The members the user may act on: `update`, giving another role, as
/// `update` allows it. The user's own membership is among the rows, so
/// their role is read from them.
pub fn permitted_ids(user: &User, rows: &[MembershipWithUser]) -> PermittedIds {
    let access = permissions::of_memberships(
        rows.iter()
            .map(|row| &row.membership)
            .filter(|membership| membership.user_id == user.id),
    );
    let mut permitted = PermittedIds::default();
    for row in rows {
        if may_change_role(&access, user, &row.membership) {
            permitted.insert("update", row.membership.id);
        }
    }
    permitted
}

/// Joins the community, or rejoins it, reviving the membership left
/// behind and what left with it. The live membership either way.
pub async fn create(
    deployment: &Deployment,
    user: &User,
    community_id: Uuid,
) -> Result<Membership, MembershipError> {
    #[cfg(feature = "remote-backend")]
    if let Some(backend) = &deployment.remote_backend {
        let request = serde_json::json!({ "actor_id": user.id, "community_id": community_id });
        return match backend.call("memberships/create", &request).await {
            Ok(membership) => Ok(membership),
            Err(error) if error.code() == Some("not_found") => {
                Err(MembershipError::Rejected("unknown_community".to_string()))
            }
            Err(error) if error.code() == Some("join_not_open") => {
                Err(MembershipError::JoinNotOpen)
            }
            Err(error) if error.code() == Some("trial_writes_full") => {
                Err(crate::sync::events::RecordError::TrialWritesFull.into())
            }
            Err(error) => Err(error.into()),
        };
    }
    let mut tx = deployment.begin().await?;
    let membership = create_in(&mut tx, deployment.role, user, community_id).await?;
    tx.commit().await?;
    Ok(membership)
}

/// Leaves the community, taking the user's own posts there along.
pub async fn delete(
    deployment: &Deployment,
    user: &User,
    community_id: Uuid,
) -> Result<(), MembershipError> {
    #[cfg(feature = "remote-backend")]
    if let Some(backend) = &deployment.remote_backend {
        let request = serde_json::json!({ "actor_id": user.id, "community_id": community_id });
        return match backend
            .call::<_, serde_json::Value>("memberships/delete", &request)
            .await
        {
            Ok(_) => Ok(()),
            Err(error) if error.code() == Some("not_found") => {
                Err(MembershipError::NotFound { community_id })
            }
            Err(error) if error.code() == Some("permission_missing") => {
                Err(MembershipError::PermissionMissing)
            }
            Err(error) if error.code() == Some("last_admin") => Err(MembershipError::LastAdmin),
            Err(error) if error.code() == Some("trial_writes_full") => {
                Err(crate::sync::events::RecordError::TrialWritesFull.into())
            }
            Err(error) => Err(error.into()),
        };
    }
    let mut tx = deployment.begin().await?;
    delete_in(&mut tx, deployment.role, user, community_id).await?;
    tx.commit().await?;
    Ok(())
}

/// Gives a membership another role: an admin's change, or an admin's own
/// step down. Online on a device, since the server keeps the community
/// from losing its last admin.
pub async fn update(
    deployment: &Deployment,
    user: &User,
    id: Uuid,
    role: &str,
) -> Result<Membership, MembershipError> {
    #[cfg(feature = "remote-backend")]
    if let Some(backend) = &deployment.remote_backend {
        let request = serde_json::json!({ "actor_id": user.id, "id": id, "role": role });
        return Ok(backend.call("memberships/update", &request).await?);
    }
    let applies_here = online_writes::applies_here(deployment).await?;
    let mut tx = deployment.begin().await?;
    let membership = match get_in(&mut tx, id).await? {
        Some(membership) if membership.deleted_at.is_none() => membership,
        _ => return Err(MembershipError::Rejected("unknown_membership".to_string())),
    };
    let event = role_event(&membership, role);
    if !applies_here {
        tx.commit().await?;
        let row = online_writes::send(deployment, user, event)
            .await?
            .ok_or_else(|| MembershipError::Invalid(format!("no row in the answer for {id}")))?;
        return Ok(serde_json::from_value(row.row)?);
    }
    let membership = apply_in(&mut tx, deployment.role, user, &event)
        .await?
        .membership()?;
    tx.commit().await?;
    Ok(membership)
}

/// Before the user's account is deleted with nobody to ask, from the
/// server's command line: in each community where they are the last
/// admin with other members, the oldest other member becomes an admin,
/// so the community keeps one.
pub(crate) async fn promote_successors_in(
    tx: &mut Transaction,
    role: Role,
    user: &User,
    source: &EventSource,
) -> Result<(), MembershipError> {
    for membership in
        app_users_communities::list(&mut *tx, app_users_communities::Filter::User(user.id)).await?
    {
        if membership.role != ROLE_ADMIN || !is_last_admin(tx, &membership).await? {
            continue;
        }
        let members = app_users_communities::list(
            &mut *tx,
            app_users_communities::Filter::Community(membership.community_id),
        )
        .await?;
        let Some(oldest) = members
            .into_iter()
            .find(|member| member.id != membership.id)
        else {
            continue;
        };
        let event = role_event(&oldest, ROLE_ADMIN).with_source(source);
        apply_in(tx, role, user, &event).await?.membership()?;
    }
    Ok(())
}

fn role_event(membership: &Membership, role: &str) -> Event {
    Event::update(
        TABLE,
        membership.id,
        membership.version,
        json::object_fields(json!({ "role": membership.role })),
        json::object_fields(json!({ "role": role })),
        now(),
    )
}

/// Applies an event of the user's to their membership and answers it.
pub async fn apply_event(
    deployment: &Deployment,
    user: &User,
    event: &Event,
) -> Result<Answer, MembershipError> {
    let mut tx = deployment.begin().await?;
    let applied = apply_in(&mut tx, deployment.role, user, event).await?;
    tx.commit().await?;
    Ok(applied.answer)
}

pub fn table_row(membership: &Membership) -> Result<TableRow, MembershipError> {
    Ok(TableRow {
        table: TABLE.to_string(),
        row: serde_json::to_value(membership)?,
    })
}

pub(crate) async fn create_in(
    tx: &mut Transaction,
    role: Role,
    user: &User,
    community_id: Uuid,
) -> Result<Membership, MembershipError> {
    let event = match app_users_communities::replication::get_by_user_and_community(
        &mut *tx,
        user.id,
        community_id,
    )
    .await?
    {
        None => Event::create(
            TABLE,
            Uuid::now_v7(),
            json::object_fields(
                json!({ "user_id": user.id, "community_id": community_id, "role": ROLE_MEMBER }),
            ),
            now(),
        ),
        Some(membership) if membership.deleted_at.is_none() => return Ok(membership),
        Some(left) => Event::update(
            TABLE,
            left.id,
            left.version,
            json::object_fields(json!({ "deleted_at": left.deleted_at })),
            json::object_fields(json!({ "deleted_at": null })),
            now(),
        ),
    };
    apply_in(tx, role, user, &event).await?.membership()
}

pub(crate) async fn delete_in(
    tx: &mut Transaction,
    role: Role,
    user: &User,
    community_id: Uuid,
) -> Result<Membership, MembershipError> {
    let Some(membership) = get_live_in(tx, user.id, community_id).await? else {
        return Err(MembershipError::NotFound { community_id });
    };
    let event = Event::update(
        TABLE,
        membership.id,
        membership.version,
        json::object_fields(json!({ "deleted_at": null })),
        json::object_fields(json!({ "deleted_at": now() })),
        now(),
    );
    apply_in(tx, role, user, &event).await?.membership()
}

/// The user's live membership in the community, if any.
pub(crate) async fn get_live_in(
    tx: &mut Transaction,
    user_id: Uuid,
    community_id: Uuid,
) -> Result<Option<Membership>, MembershipError> {
    Ok(app_users_communities::get(tx, user_id, community_id).await?)
}

pub(crate) async fn get_in(
    tx: &mut Transaction,
    id: Uuid,
) -> Result<Option<Membership>, MembershipError> {
    Ok(app_users_communities::replication::get(tx, id).await?)
}

/// Writes the server's row over the device's, unless an event of the
/// device's for it is still pending; true when it was written.
pub(crate) async fn apply_server_row(
    tx: &mut Transaction,
    row: &Value,
) -> Result<bool, MembershipError> {
    let membership: Membership = serde_json::from_value(row.clone())?;
    if app_events::has_pending(tx, TABLE, membership.id).await? {
        return Ok(false);
    }
    app_users_communities::replication::upsert(&mut *tx, &membership).await?;
    Ok(true)
}

pub(crate) async fn delete_row(tx: &mut Transaction, id: Uuid) -> Result<(), MembershipError> {
    Ok(app_users_communities::maintenance::delete(tx, id).await?)
}

pub(crate) async fn list_synced_after(
    tx: &mut Transaction,
    user: &User,
    range: &VersionRange,
    limit: usize,
) -> Result<Vec<Membership>, MembershipError> {
    Ok(app_users_communities::replication::list_synced_after(tx, user.id, range, limit).await?)
}

struct Applied {
    answer: Answer,
    membership: Option<Membership>,
}

impl Applied {
    fn membership(self) -> Result<Membership, MembershipError> {
        match (self.answer.status, self.membership) {
            (AnswerStatus::Rejected, _) => Err(refused(
                self.answer.reason.unwrap_or_else(|| "rejected".to_string()),
            )),
            (_, Some(membership)) => Ok(membership),
            (_, None) => Err(MembershipError::Invalid("no membership".to_string())),
        }
    }
}

/// Applies the event in the transaction, as what the person meant: a
/// create is a join, an update of `deleted_at` is a leave or a rejoin,
/// whatever the server already holds for the pair. Only the user's own
/// membership, in a community that exists.
async fn apply_in(
    tx: &mut Transaction,
    role: Role,
    user: &User,
    event: &Event,
) -> Result<Applied, MembershipError> {
    if role == Role::Server
        && let Some(recorded) = app_events::get(tx, event.id).await?
    {
        let membership = get_in(tx, event.row_id).await?;
        let server = membership.as_ref().map(table_row).transpose()?;
        return Ok(Applied {
            answer: recorded.answer(server),
            membership,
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
        let membership = get_in(tx, event.row_id).await?;
        return rejected(event, reason, membership);
    }

    let membership = match event.kind {
        EventKind::Create => {
            let user_id = id_field(&event.changes, "user_id");
            let community_id = id_field(&event.changes, "community_id");
            if user_id != Some(user.id) {
                return rejected(event, "not_own_membership", None);
            }
            let Some(community_id) = community_id else {
                return rejected(event, "unknown_community", None);
            };
            let community = match app_communities::replication::get(&mut *tx, community_id).await? {
                Some(community) if community.deleted_at.is_none() => community,
                _ => return rejected(event, "unknown_community", None),
            };
            // A trial user and anyone else are never in one community
            if trial_users::join_is_walled_off(&mut *tx, user.id, community_id).await? {
                return rejected(event, "unknown_community", None);
            }
            match app_users_communities::replication::get_by_user_and_community(
                &mut *tx,
                user.id,
                community_id,
            )
            .await?
            {
                Some(existing) if existing.deleted_at.is_none() => existing,
                Some(left) => {
                    if !may_join(tx, user, &community).await? {
                        return rejected(event, "join_not_open", Some(left));
                    }
                    revive(tx, role, left).await?
                }
                None => {
                    if !may_join(tx, user, &community).await? {
                        return rejected(event, "join_not_open", None);
                    }
                    if let Some(existing) = get_in(tx, event.row_id).await? {
                        return rejected(event, "exists", Some(existing));
                    }
                    let now = now();
                    let version = match role {
                        Role::Server => 1,
                        Role::Device => 0,
                    };
                    let membership = Membership {
                        id: event.row_id,
                        user_id: user.id,
                        community_id,
                        role: joining_role(tx, community_id).await?.to_string(),
                        inserted_at: event.row_inserted_at(now),
                        updated_at: now,
                        version,
                        global_sync_version: None,
                        deleted_at: None,
                        deleted_by_id: None,
                    };
                    app_users_communities::create(&mut *tx, role, membership).await?
                }
            }
        }
        EventKind::Update => {
            let Some(membership) = get_in(tx, event.row_id).await? else {
                return rejected(event, "unknown_membership", None);
            };
            if event.changes.contains_key("role") {
                if event.changes.contains_key("deleted_at") || membership.deleted_at.is_some() {
                    return rejected(event, "unknown_membership", Some(membership));
                }
                let new_role = match event.changes.get("role").and_then(Value::as_str) {
                    Some(new_role) if permissions::community_role_exists(new_role) => new_role,
                    _ => return rejected(event, "unknown_role", Some(membership)),
                };
                if event.source.is_user()
                    && let Some(reason) =
                        role_change_refusal(tx, user, &membership, new_role).await?
                {
                    return rejected(event, reason, Some(membership));
                }
                change_role(tx, role, membership, new_role).await?
            } else {
                if event.source.is_user() && membership.user_id != user.id {
                    return rejected(event, "not_own_membership", Some(membership));
                }
                let deleted_at: Option<DateTime<Utc>> = match event.changes.get("deleted_at") {
                    Some(value) => match serde_json::from_value(value.clone()) {
                        Ok(deleted_at) => deleted_at,
                        Err(error) => {
                            return rejected(event, format!("invalid: {error}"), Some(membership));
                        }
                    },
                    None => membership.deleted_at,
                };
                match (membership.deleted_at, deleted_at) {
                    (Some(_), None) => {
                        let community = match app_communities::replication::get(
                            &mut *tx,
                            membership.community_id,
                        )
                        .await?
                        {
                            Some(community) if community.deleted_at.is_none() => community,
                            _ => return rejected(event, "unknown_community", Some(membership)),
                        };
                        if !event.source.is_user() {
                            // Staff or the server bring it back as it was
                            revive_with_its_role(tx, role, membership).await?
                        } else if may_join(tx, user, &community).await? {
                            revive(tx, role, membership).await?
                        } else {
                            return rejected(event, "join_not_open", Some(membership));
                        }
                    }
                    (None, Some(at)) => {
                        if event.source.is_user()
                            && let Some(reason) = leave_refusal(tx, user, &membership).await?
                        {
                            return rejected(event, reason, Some(membership));
                        }
                        leave_at(tx, role, user, membership, at).await?
                    }
                    _ => membership,
                }
            }
        }
    };
    let answer = Answer::applied(
        event.id,
        membership.version,
        Conflicts::new(),
        table_row(&membership)?,
    );
    match role {
        Role::Server => events::record(tx, user.id, event, &answer).await?,
        Role::Device => events::queue(tx, user.id, event).await?,
    }
    Ok(Applied {
        answer,
        membership: Some(membership),
    })
}

/// Whether the user joins the community now: an open one, one with no
/// live member yet, whose first member creates it, one whose invite they
/// are accepting, see `invites::accept`, or one whose admin is approving
/// their request, see `join_requests::approve`. See
/// `docs/design/communities-visibility-and-joining.md`.
async fn may_join(
    tx: &mut Transaction,
    user: &User,
    community: &Community,
) -> Result<bool, MembershipError> {
    if community.join_policy == app_communities::JOIN_POLICY_OPEN
        || app_invites::is_being_accepted_by(&mut *tx, user.id, community.id).await?
        || app_join_requests::is_being_approved_for(&mut *tx, user.id, community.id).await?
    {
        return Ok(true);
    }
    let members = app_users_communities::list(
        &mut *tx,
        app_users_communities::Filter::Community(community.id),
    )
    .await?;
    Ok(members.is_empty())
}

/// The role of someone joining the community now: `admin` for its first
/// live member, `member` after.
async fn joining_role(
    tx: &mut Transaction,
    community_id: Uuid,
) -> Result<&'static str, MembershipError> {
    let members = app_users_communities::list(
        &mut *tx,
        app_users_communities::Filter::Community(community_id),
    )
    .await?;
    Ok(if members.is_empty() {
        ROLE_ADMIN
    } else {
        ROLE_MEMBER
    })
}

/// Whether the live membership is its community's only admin.
pub(crate) async fn is_last_admin(
    tx: &mut Transaction,
    membership: &Membership,
) -> Result<bool, MembershipError> {
    let members = app_users_communities::list(
        &mut *tx,
        app_users_communities::Filter::Community(membership.community_id),
    )
    .await?;
    Ok(membership.role == ROLE_ADMIN
        && !members
            .iter()
            .any(|member| member.id != membership.id && member.role == ROLE_ADMIN))
}

/// Whether the user may give the membership another role: their own
/// takes `app:memberships:update`, another's
/// `app:memberships:update:community`.
fn may_change_role(access: &Access, user: &User, membership: &Membership) -> bool {
    let permission = if membership.user_id == user.id {
        "app:memberships:update"
    } else {
        "app:memberships:update:community"
    };
    permissions::enabled(access, membership.community_id, permission)
}

/// Why the user may not give the membership the role, if they may not:
/// their own takes `app:memberships:update`, another's
/// `app:memberships:update:community`, and the last admin stays one.
async fn role_change_refusal(
    tx: &mut Transaction,
    user: &User,
    membership: &Membership,
    new_role: &str,
) -> Result<Option<&'static str>, MembershipError> {
    let access = permissions::of_user_in(tx, user).await?;
    if !may_change_role(&access, user, membership) {
        return Ok(Some("permission_missing"));
    }
    if new_role != ROLE_ADMIN && is_last_admin(tx, membership).await? {
        return Ok(Some("last_admin"));
    }
    Ok(None)
}

/// Why the user may not leave, if they may not: leaving takes
/// `app:memberships:delete`, and the last admin stays while others
/// remain.
async fn leave_refusal(
    tx: &mut Transaction,
    user: &User,
    membership: &Membership,
) -> Result<Option<&'static str>, MembershipError> {
    let access = permissions::of_user_in(tx, user).await?;
    if !permissions::enabled(&access, membership.community_id, "app:memberships:delete") {
        return Ok(Some("permission_missing"));
    }
    let members = app_users_communities::list(
        &mut *tx,
        app_users_communities::Filter::Community(membership.community_id),
    )
    .await?;
    let others_remain = members.iter().any(|member| member.id != membership.id);
    if others_remain && is_last_admin(tx, membership).await? {
        return Ok(Some("last_admin"));
    }
    Ok(None)
}

async fn change_role(
    tx: &mut Transaction,
    role: Role,
    mut membership: Membership,
    new_role: &str,
) -> Result<Membership, MembershipError> {
    if membership.role != new_role {
        membership.role = new_role.to_string();
        write_changed(tx, role, &mut membership).await?;
    }
    Ok(membership)
}

/// Leaves the membership at `at` in the user's name, with the source: an
/// account delete or a suspension, see `accounts::user_content`.
pub(crate) async fn leave_in(
    tx: &mut Transaction,
    role: Role,
    user: &User,
    membership: &Membership,
    at: DateTime<Utc>,
    source: &EventSource,
) -> Result<Membership, MembershipError> {
    let event = deleted_at_event(
        membership,
        json!({ "deleted_at": null }),
        json!({ "deleted_at": at }),
        at,
    )
    .with_source(source);
    apply_in(tx, role, user, &event).await?.membership()
}

fn deleted_at_event(
    membership: &Membership,
    base: Value,
    changes: Value,
    made_at: DateTime<Utc>,
) -> Event {
    Event::update(
        TABLE,
        membership.id,
        membership.version,
        json::object_fields(base),
        json::object_fields(changes),
        made_at,
    )
}

/// Soft-deletes the membership at the moment, and every live row under
/// it at the same moment.
async fn leave_at(
    tx: &mut Transaction,
    role: Role,
    user: &User,
    mut membership: Membership,
    at: DateTime<Utc>,
) -> Result<Membership, MembershipError> {
    membership.deleted_at = Some(at);
    membership.deleted_by_id = Some(user.id);
    write_changed(tx, role, &mut membership).await?;
    delete_rows_with(tx, role, &membership).await?;
    Ok(membership)
}

/// Soft-deletes every live membership in the deleted community at the
/// community's moment, and every live row under them; copied down, not
/// logged, as every delete with a parent is.
pub(crate) async fn delete_with_community(
    tx: &mut Transaction,
    role: Role,
    community: &Community,
) -> Result<(), MembershipError> {
    for mut membership in app_users_communities::list(
        &mut *tx,
        app_users_communities::Filter::Community(community.id),
    )
    .await?
    {
        membership.deleted_at = community.deleted_at;
        membership.deleted_by_id = community.deleted_by_id;
        write_changed(tx, role, &mut membership).await?;
        delete_rows_with(tx, role, &membership).await?;
    }
    Ok(())
}

/// Clears the membership's delete, and the delete of every row that
/// left with it. The role is the one a join gets now, never the one it
/// left with.
async fn revive(
    tx: &mut Transaction,
    role: Role,
    mut membership: Membership,
) -> Result<Membership, MembershipError> {
    membership.role = joining_role(tx, membership.community_id).await?.to_string();
    revive_with_its_role(tx, role, membership).await
}

/// Revives the user's memberships deleted at `at`, in communities still
/// live, each with the role it had, as events with the source: a
/// suspension lifted, see `accounts::user_content`.
pub(crate) async fn revive_of_user(
    tx: &mut Transaction,
    role: Role,
    user: &User,
    at: DateTime<Utc>,
    source: &EventSource,
) -> Result<(), MembershipError> {
    for membership in
        app_users_communities::replication::list_of_user_deleted_at(&mut *tx, user.id, at).await?
    {
        let community =
            app_communities::replication::get(&mut *tx, membership.community_id).await?;
        if community.is_some_and(|community| community.deleted_at.is_none()) {
            let event = deleted_at_event(
                &membership,
                json!({ "deleted_at": at }),
                json!({ "deleted_at": null }),
                now(),
            )
            .with_source(source);
            apply_in(tx, role, user, &event).await?.membership()?;
        }
    }
    Ok(())
}

/// Revives the memberships deleted with the community at `deleted_at`,
/// each with the role it had.
pub(crate) async fn revive_with_community(
    tx: &mut Transaction,
    role: Role,
    community: &Community,
    deleted_at: DateTime<Utc>,
) -> Result<(), MembershipError> {
    for membership in app_users_communities::replication::list_of_community_deleted_at(
        &mut *tx,
        community.id,
        deleted_at,
    )
    .await?
    {
        revive_with_its_role(tx, role, membership).await?;
    }
    Ok(())
}

/// Clears the membership's delete, and the delete of every row that
/// left with it, keeping its role.
async fn revive_with_its_role(
    tx: &mut Transaction,
    role: Role,
    mut membership: Membership,
) -> Result<Membership, MembershipError> {
    let Some(left_at) = membership.deleted_at else {
        return Ok(membership);
    };
    membership.deleted_at = None;
    membership.deleted_by_id = None;
    write_changed(tx, role, &mut membership).await?;
    for table in tables::list_event_tables() {
        table
            .revive_with_membership(tx, role, &membership, left_at)
            .await?;
    }
    Ok(membership)
}

/// Deletes every table's rows under the membership, children first.
async fn delete_rows_with(
    tx: &mut Transaction,
    role: Role,
    membership: &Membership,
) -> Result<(), MembershipError> {
    for table in tables::list_event_tables().iter().rev() {
        table.delete_with_membership(tx, role, membership).await?;
    }
    Ok(())
}

/// Writes the membership over its row as the role does: the server
/// increments the version and sets the sync time.
async fn write_changed(
    tx: &mut Transaction,
    role: Role,
    membership: &mut Membership,
) -> Result<(), MembershipError> {
    let now = now();
    membership.updated_at = now;
    if role == Role::Server {
        membership.version += 1;
    }
    *membership = app_users_communities::update(&mut *tx, role, membership.clone()).await?;
    Ok(())
}

fn rejected(
    event: &Event,
    reason: impl Into<String>,
    membership: Option<Membership>,
) -> Result<Applied, MembershipError> {
    let server = membership.as_ref().map(table_row).transpose()?;
    Ok(Applied {
        answer: Answer::rejected(event.id, reason, server),
        membership,
    })
}

pub(crate) fn id_field(fields: &Fields, name: &str) -> Option<Uuid> {
    fields
        .get(name)
        .and_then(Value::as_str)
        .and_then(|id| Uuid::parse_str(id).ok())
}

/// Memberships as a synced table, see `synced_tables`.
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
}

#[async_trait]
impl SyncedTable for Synced {
    fn foreign_keys(&self) -> &'static [(&'static str, &'static str)] {
        &[
            ("user_id", "app_users"),
            ("community_id", "app_communities"),
        ]
    }

    fn server(&self) -> Option<&dyn SyncedTableServer> {
        Some(self)
    }

    fn maker_column(&self) -> Option<&'static str> {
        Some("user_id")
    }

    /// A live membership of the device's user that the device did not
    /// have, or had left, records its grant to backfill.
    async fn apply_server_row(
        &self,
        tx: &mut Transaction,
        user: &User,
        row: &TableRow,
    ) -> Result<bool, TableError> {
        let incoming: Membership = serde_json::from_value(row.row.clone())?;
        let joined = incoming.user_id == user.id
            && incoming.deleted_at.is_none()
            && get_in(tx, incoming.id).await?.is_none_or(|had| {
                had.deleted_at.is_some()
                    || had.global_sync_version.is_none()
                    || incoming.version > had.version
            });
        let written = apply_server_row(tx, &row.row).await?;
        if written && joined {
            let grant = Grant::Membership {
                community_id: incoming.community_id,
            };
            app_sync_backfills::create(&mut *tx, grant).await?;
        }
        Ok(written)
    }

    async fn delete_row(&self, tx: &mut Transaction, id: Uuid) -> Result<(), TableError> {
        Ok(delete_row(tx, id).await?)
    }

    async fn local_user_creates(
        &self,
        tx: &mut Transaction,
        user: &User,
    ) -> Result<Vec<LocalCreate>, TableError> {
        let memberships =
            app_users_communities::list(&mut *tx, app_users_communities::Filter::User(user.id))
                .await?;
        Ok(memberships
            .into_iter()
            .map(|membership| LocalCreate {
                id: membership.id,
                inserted_at: membership.inserted_at,
                parents: vec![membership.community_id],
                changes: json::object_fields(json!({
                    "user_id": user.id,
                    "community_id": membership.community_id,
                    "role": membership.role,
                })),
            })
            .collect())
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
        let memberships = list_synced_after(tx, user, range, limit).await?;
        Ok(memberships
            .iter()
            .map(table_row)
            .collect::<Result<_, _>>()?)
    }

    async fn parents(
        &self,
        tx: &mut Transaction,
        row: &TableRow,
    ) -> Result<Vec<TableRow>, TableError> {
        let membership: Membership = serde_json::from_value(row.row.clone())?;
        let mut parents = Vec::new();
        if let Some(user) = users::get_in(tx, membership.user_id).await? {
            parents.push(users::table_row(&user)?);
        }
        if let Some(community) = communities::get_in(tx, membership.community_id).await? {
            parents.push(communities::table_row(&community)?);
        }
        Ok(parents)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{communities, users};
    use crate::database::{Database, with_each_database};
    use crate::sync::test_notes;

    fn server(database: Database) -> Deployment {
        Deployment::new(database, Role::Server)
    }

    async fn note_bodies(deployment: &Deployment, user: &User) -> Vec<String> {
        test_notes::list(deployment, user)
            .await
            .expect("the notes")
            .into_iter()
            .map(|note| note.body)
            .collect()
    }

    #[tokio::test]
    async fn memberships_the_first_member_is_an_admin_and_the_last_admin_stays_one() {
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
            let alices = list_mine(&deployment, &alice)
                .await
                .expect("memberships")
                .into_iter()
                .find(|membership| membership.community_id == gardening.id)
                .expect("joined");
            assert_eq!(alices.role, ROLE_ADMIN);
            let bobs = create(&deployment, &bob, gardening.id)
                .await
                .expect("joined");
            assert_eq!(bobs.role, ROLE_MEMBER);

            let error = update(&deployment, &bob, bobs.id, ROLE_ADMIN)
                .await
                .expect_err("a member makes no one an admin");
            assert!(matches!(error, MembershipError::PermissionMissing));
            let error = update(&deployment, &bob, alices.id, ROLE_MEMBER)
                .await
                .expect_err("nor anyone a member");
            assert!(matches!(error, MembershipError::PermissionMissing));
            let error = update(&deployment, &alice, alices.id, ROLE_MEMBER)
                .await
                .expect_err("the last admin stays one");
            assert!(matches!(error, MembershipError::LastAdmin));
            let error = update(&deployment, &alice, bobs.id, "owner")
                .await
                .expect_err("a role the file lacks");
            assert!(matches!(error, MembershipError::Rejected(reason) if reason == "unknown_role"));
            let error = delete(&deployment, &alice, gardening.id)
                .await
                .expect_err("the last admin stays while bob is there");
            assert!(matches!(error, MembershipError::LastAdmin));

            let bobs = update(&deployment, &alice, bobs.id, ROLE_ADMIN)
                .await
                .expect("made an admin");
            assert_eq!(bobs.role, ROLE_ADMIN);
            update(&deployment, &alice, alices.id, ROLE_MEMBER)
                .await
                .expect("stepped down, bob is an admin");
            delete(&deployment, &alice, gardening.id)
                .await
                .expect("left");
            let rejoined = create(&deployment, &alice, gardening.id)
                .await
                .expect("rejoined");
            assert_eq!(rejoined.role, ROLE_MEMBER, "a rejoin is a join");

            delete(&deployment, &alice, gardening.id)
                .await
                .expect("left again");
            delete(&deployment, &bob, gardening.id)
                .await
                .expect("the last admin leaves when no one is left");
            let rejoined = create(&deployment, &alice, gardening.id)
                .await
                .expect("rejoined");
            assert_eq!(rejoined.role, ROLE_ADMIN, "the first member again");
        })
        .await;
    }

    #[tokio::test]
    async fn memberships_list_of_community_shows_the_members_and_whose_role_an_admin_changes() {
        with_each_database(|database| async move {
            let deployment = server(database);
            let alice = users::create(&deployment, "alice@example.com", "Alice")
                .await
                .expect("a user");
            let bob = users::create(&deployment, "bob@example.com", "Bob")
                .await
                .expect("a user");
            let carol = users::create(&deployment, "carol@example.com", "Carol")
                .await
                .expect("a user");
            let gardening = communities::create(
                &deployment,
                &alice,
                &communities::CommunityNew::public_open("Gardening"),
            )
            .await
            .expect("a community");
            let bobs = create(&deployment, &bob, gardening.id)
                .await
                .expect("joined");

            let rows = list_of_community(&deployment, &alice, gardening.id)
                .await
                .expect("the members");
            let names: Vec<&str> = rows.iter().map(|row| row.user.name.as_str()).collect();
            assert_eq!(names, ["Alice", "Bob"], "oldest first");
            let alices = rows[0].membership.id;
            let permitted = permitted_ids(&alice, &rows);
            assert!(permitted.contains("update", bobs.id));
            assert!(permitted.contains("update", alices), "her own step down");
            let permitted = permitted_ids(&bob, &rows);
            assert!(
                !permitted.contains("update", bobs.id),
                "a member's role is no one's own choice"
            );
            assert!(!permitted.contains("update", alices));

            let error = list_of_community(&deployment, &carol, gardening.id)
                .await
                .expect_err("carol is no member");
            assert!(matches!(error, MembershipError::NotFound { .. }));
        })
        .await;
    }

    #[tokio::test]
    async fn memberships_delete_takes_the_members_rows_along_and_create_brings_back_what_left() {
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
            let bobs = create(&deployment, &bob, gardening.id)
                .await
                .expect("joined");
            // Alice leaves below, so the community needs another admin
            update(
                &deployment,
                &alice,
                bobs.id,
                crate::data::app_users_communities::ROLE_ADMIN,
            )
            .await
            .expect("made an admin");
            let roses = test_notes::create(&deployment, &alice, "roses", Some(gardening.id))
                .await
                .expect("a note");
            let weeds = test_notes::create(&deployment, &alice, "weeds", Some(gardening.id))
                .await
                .expect("a note");
            test_notes::create(&deployment, &bob, "bob's", Some(gardening.id))
                .await
                .expect("a note");
            test_notes::update_community(&deployment, &alice, weeds.id, None)
                .await
                .expect("taken out on purpose");
            assert_eq!(note_bodies(&deployment, &bob).await, vec!["bob's", "roses"]);

            let membership = list_mine(&deployment, &alice)
                .await
                .expect("memberships")
                .remove(0);
            delete(&deployment, &alice, gardening.id)
                .await
                .expect("left");
            assert_eq!(note_bodies(&deployment, &bob).await, vec!["bob's"]);
            assert_eq!(
                note_bodies(&deployment, &alice).await,
                vec!["weeds"],
                "roses left with her, weeds was taken out before"
            );
            let mut tx = deployment.begin().await.expect("a transaction");
            let left = get_in(&mut tx, membership.id)
                .await
                .expect("the row")
                .expect("kept");
            let roses = test_notes::get_in(&mut tx, roses.id)
                .await
                .expect("the note")
                .expect("kept");
            assert_eq!(roses.deleted_at, left.deleted_at, "the one moment");
            tx.commit().await.expect("committed");

            let rejoined = create(&deployment, &alice, gardening.id)
                .await
                .expect("rejoined");
            assert_eq!(rejoined.id, membership.id, "the same row");
            assert_eq!(
                note_bodies(&deployment, &bob).await,
                vec!["bob's", "roses"],
                "exactly what left with her came back"
            );
        })
        .await;
    }

    #[tokio::test]
    async fn memberships_create_needs_a_community() {
        with_each_database(|database| async move {
            let deployment = server(database);
            let alice = users::create(&deployment, "alice@example.com", "Alice")
                .await
                .expect("a user");
            let error = create(&deployment, &alice, Uuid::now_v7())
                .await
                .expect_err("no such community");
            assert!(
                matches!(error, MembershipError::Rejected(reason) if reason == "unknown_community")
            );
        })
        .await;
    }

    #[tokio::test]
    async fn memberships_apply_event_refuses_someone_elses_membership() {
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
            let alices = list_mine(&deployment, &alice)
                .await
                .expect("memberships")
                .remove(0);

            let event = Event::create(
                TABLE,
                Uuid::now_v7(),
                json::object_fields(
                    json!({ "user_id": alice.id, "community_id": gardening.id, "role": "member" }),
                ),
                now(),
            );
            let answer = apply_event(&deployment, &bob, &event)
                .await
                .expect("answered");
            assert_eq!(answer.status, AnswerStatus::Rejected);
            assert_eq!(answer.reason.as_deref(), Some("not_own_membership"));

            let event = Event::update(
                TABLE,
                alices.id,
                alices.version,
                json::object_fields(json!({ "deleted_at": null })),
                json::object_fields(json!({ "deleted_at": now() })),
                now(),
            );
            let answer = apply_event(&deployment, &bob, &event)
                .await
                .expect("answered");
            assert_eq!(answer.status, AnswerStatus::Rejected);
            assert_eq!(answer.reason.as_deref(), Some("not_own_membership"));
            assert_eq!(
                list_mine(&deployment, &alice)
                    .await
                    .expect("still in")
                    .len(),
                1
            );
        })
        .await;
    }
}
