//! Communities: the soft boundary inside a deployment, see
//! `docs/design/offline-sync.md`. A user joins communities, see
//! `memberships`, and an app's rows are in communities, each table by
//! its own rule. Any user creates a community and joins it as
//! they do. Who sees it and who joins is its visibility and join policy,
//! see `docs/design/communities-visibility-and-joining.md`: a public one
//! everyone sees, so a device can list it and join, a private one only
//! its members; and a trial user's nobody else sees or joins, see
//! `trial_users`. An admin renames or deletes one, as
//! `core/permissions.toml` says, see `permissions`. Nobody owns a community, so a device renames and
//! deletes one online, see `sync::online_writes`. A delete takes every
//! membership in the community along, and every table's rows in it, all
//! at the one moment, see `SyncedTable::delete_with_community`.

use crate::data::app_communities::{
    self, AcceptedCommunity, Community, JOIN_POLICY_OPEN, TABLE, VISIBILITY_PRIVATE,
    VISIBILITY_PUBLIC,
};
use crate::data::app_users_communities;
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use thiserror::Error;
use uuid::Uuid;

use crate::app::community_settings::CommunitySettings;
use crate::app::memberships::{self, MembershipError};
use crate::data::app_events::{self, Conflicts, Event, EventKind, EventSource, Fields};
use crate::data::app_users::User;
use crate::data::app_users_communities::Membership;
use crate::database::Transaction;
use crate::deployment::{Deployment, Role, now};
use crate::helpers::field_errors::FieldErrors;
use crate::helpers::json;
use crate::helpers::search::{self, Found};
use crate::permissions::{self, PermittedIds};
use crate::sync::TableRow;
use crate::sync::VersionRange;
use crate::sync::event_table::{EventTable, Mode, Owner};
use crate::sync::events::{self, Answer, AnswerStatus};
use crate::sync::online_writes::{self, OnlineWriteError};
use crate::sync::synced_table::{
    CurrentFields, LocalCreate, SyncedTable, SyncedTableServer, TableError,
};
use crate::sync::tables;

const CREATE_FIELDS: &[&str] = &["name", "visibility", "join_policy"];
pub(crate) const UPDATE_FIELDS: &[&str] = &[
    "name",
    "visibility",
    "join_policy",
    "settings",
    "deleted_at",
];

/// A community to create: its name, who sees it and how others join,
/// public and open unless chosen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommunityNew {
    pub name: String,
    #[serde(default = "visibility_public")]
    pub visibility: String,
    #[serde(default = "join_policy_open")]
    pub join_policy: String,
}

impl CommunityNew {
    /// A public community anyone joins, with the name.
    pub fn public_open(name: &str) -> CommunityNew {
        CommunityNew {
            name: name.to_string(),
            visibility: visibility_public(),
            join_policy: join_policy_open(),
        }
    }

    /// A private community only those invited join, with the name: the
    /// one a person starts with.
    pub fn private_invite(name: &str) -> CommunityNew {
        CommunityNew {
            name: name.to_string(),
            visibility: app_communities::VISIBILITY_PRIVATE.to_string(),
            join_policy: app_communities::JOIN_POLICY_INVITE.to_string(),
        }
    }
}

fn visibility_public() -> String {
    VISIBILITY_PUBLIC.to_string()
}

fn join_policy_open() -> String {
    JOIN_POLICY_OPEN.to_string()
}

/// Which communities a search finds, see `list`: those whose names
/// contain `name`, in any case, all of them or only the user's own, a
/// page of `limit` from `offset`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommunityFilter {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub membership: MembershipFilter,
    #[serde(default)]
    pub offset: u32,
    pub limit: u32,
}

/// Whether a search finds every community the user sees, or only those
/// they are a live member of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MembershipFilter {
    #[default]
    All,
    Mine,
}

/// What an admin changes of a community: each field given, the others
/// as they are.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommunityUpdate {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub visibility: Option<String>,
    #[serde(default)]
    pub join_policy: Option<String>,
}

impl CommunityUpdate {
    /// A new name, and nothing else.
    pub fn renamed(name: &str) -> CommunityUpdate {
        CommunityUpdate {
            name: Some(name.to_string()),
            ..CommunityUpdate::default()
        }
    }
}

/// A community as the pages show it: with the user's membership when
/// they are in it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommunityAndMembership {
    pub community: Community,
    pub membership: Option<Membership>,
}

#[derive(Debug, Error)]
pub enum CommunityError {
    #[error("community {id} not found")]
    NotFound { id: Uuid },
    #[error("only a member can change a community")]
    NotAMember,
    #[error("Only an admin of the community can do this")]
    PermissionMissing,
    #[error("{0}")]
    Invalid(FieldErrors),
    #[error("{0}")]
    Malformed(String),
    #[error("the change was refused: {0}")]
    Rejected(String),
    #[error(transparent)]
    Membership(#[from] MembershipError),
    #[error(transparent)]
    Record(#[from] crate::sync::events::RecordError),
    #[error(transparent)]
    OnlineWrite(OnlineWriteError),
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

impl From<OnlineWriteError> for CommunityError {
    fn from(error: OnlineWriteError) -> CommunityError {
        match error {
            OnlineWriteError::Rejected(reason) => refused(reason),
            error => CommunityError::OnlineWrite(error),
        }
    }
}

impl From<FieldErrors> for CommunityError {
    fn from(errors: FieldErrors) -> CommunityError {
        CommunityError::Invalid(errors)
    }
}

impl From<serde_json::Error> for CommunityError {
    fn from(error: serde_json::Error) -> CommunityError {
        CommunityError::Malformed(error.to_string())
    }
}

/// The communities the user sees that pass the filter, a page of them by
/// name, each with their membership when they are in it, and how many
/// pass in all, see `docs/design/search.md`. A trial user's only that
/// trial user sees, see `trial_users`.
pub async fn list(
    deployment: &Deployment,
    user: &User,
    filter: &CommunityFilter,
) -> Result<Found<CommunityAndMembership>, CommunityError> {
    search::checked_limit(filter.limit)?;
    #[cfg(feature = "remote-backend")]
    if let Some(backend) = &deployment.remote_backend {
        let request = json!({ "actor_id": user.id, "filter": filter });
        return Ok(backend.call("communities/list", &request).await?);
    }
    let mut tx = deployment.begin().await?;
    let (total, communities) = app_communities::search(
        &mut tx,
        user.id,
        &filter.name,
        filter.membership == MembershipFilter::Mine,
        i64::from(filter.offset),
        i64::from(filter.limit),
    )
    .await?;
    let rows = with_memberships(&mut tx, user, communities).await?;
    tx.commit().await?;
    Ok(Found { total, rows })
}

/// Every community the user sees, by name, each with their membership
/// when they are in it, for a test.
#[cfg(test)]
pub(crate) async fn list_all(
    deployment: &Deployment,
    user: &User,
) -> Result<Vec<CommunityAndMembership>, CommunityError> {
    let mut tx = deployment.begin().await?;
    let communities = app_communities::list(&mut tx, user.id).await?;
    let rows = with_memberships(&mut tx, user, communities).await?;
    tx.commit().await?;
    Ok(rows)
}

/// The communities, each with the user's membership when they are in it.
async fn with_memberships(
    tx: &mut Transaction,
    user: &User,
    communities: Vec<Community>,
) -> Result<Vec<CommunityAndMembership>, CommunityError> {
    let memberships =
        app_users_communities::list(tx, app_users_communities::Filter::User(user.id)).await?;
    Ok(communities
        .into_iter()
        .map(|community| CommunityAndMembership {
            membership: memberships
                .iter()
                .find(|membership| membership.community_id == community.id)
                .cloned(),
            community,
        })
        .collect())
}

/// The communities the user may act on: `update`, a rename, `delete`,
/// `invite`, an email to join, and `join_requests_list` and
/// `join_requests_update`, to see and answer requests to join, as their
/// role in each allows. Each row carries the user's
/// own membership, so their role is read from the rows.
pub fn permitted_ids(rows: &[CommunityAndMembership]) -> PermittedIds {
    let access = permissions::of_memberships(rows.iter().filter_map(|row| row.membership.as_ref()));
    let mut permitted = PermittedIds::default();
    for row in rows {
        let id = row.community.id;
        if permissions::enabled(&access, id, "app:communities:update") {
            permitted.insert("update", id);
        }
        if permissions::enabled(&access, id, "app:communities:delete") {
            permitted.insert("delete", id);
        }
        if permissions::enabled(&access, id, "app:invites:create:community") {
            permitted.insert("invite", id);
        }
        if permissions::enabled(&access, id, "app:join_requests:list:community") {
            permitted.insert("join_requests_list", id);
        }
        if permissions::enabled(&access, id, "app:join_requests:update:community") {
            permitted.insert("join_requests_update", id);
        }
    }
    permitted
}

/// One community by its id, unless deleted, with the user's membership
/// when they are in it.
pub async fn get(
    deployment: &Deployment,
    user: &User,
    id: Uuid,
) -> Result<CommunityAndMembership, CommunityError> {
    let mut tx = deployment.begin().await?;
    let community = app_communities::get(&mut tx, user.id, id)
        .await?
        .ok_or(CommunityError::NotFound { id })?;
    let membership = memberships::get_live_in(&mut tx, user.id, id).await?;
    tx.commit().await?;
    Ok(CommunityAndMembership {
        community,
        membership,
    })
}

/// Makes a community, which the user joins as its admin.
pub async fn create(
    deployment: &Deployment,
    user: &User,
    new: &CommunityNew,
) -> Result<Community, CommunityError> {
    #[cfg(feature = "remote-backend")]
    if let Some(backend) = &deployment.remote_backend {
        let request = json!({
            "actor_id": user.id,
            "name": new.name,
            "visibility": new.visibility,
            "join_policy": new.join_policy,
        });
        return Ok(backend.call("communities/create", &request).await?);
    }
    let mut tx = deployment.begin().await?;
    let community = create_in(&mut tx, deployment.role, user, new).await?;
    tx.commit().await?;
    Ok(community)
}

/// `create` in the caller's transaction, for the community a new user
/// starts with, see `accounts`.
pub(crate) async fn create_in(
    tx: &mut Transaction,
    role: Role,
    user: &User,
    new: &CommunityNew,
) -> Result<Community, CommunityError> {
    let name = app_communities::checked_name(&new.name)?;
    app_communities::check_visibility_and_join_policy(&new.visibility, &new.join_policy)?;
    let event = Event::create(
        TABLE,
        Uuid::now_v7(),
        json::object_fields(json!({
            "name": name,
            "visibility": new.visibility,
            "join_policy": new.join_policy,
        })),
        now(),
    );
    let community = apply_in(tx, role, user, &event).await?.community()?;
    memberships::create_in(tx, role, user, community.id).await?;
    Ok(community)
}

/// Writes the fields given over a community the user is an admin of: a
/// new name, who sees it and how others join. Online on a device. A
/// community that goes private leaves the devices of those not in it.
pub async fn update(
    deployment: &Deployment,
    user: &User,
    id: Uuid,
    fields: &CommunityUpdate,
) -> Result<Community, CommunityError> {
    let name = fields
        .name
        .as_deref()
        .map(app_communities::checked_name)
        .transpose()?;
    let applies_here = online_writes::applies_here(deployment).await?;
    let mut tx = deployment.begin().await?;
    let community = get_as_member(&mut tx, user, id).await?;
    let visibility = fields.visibility.as_ref().unwrap_or(&community.visibility);
    let join_policy = fields
        .join_policy
        .as_ref()
        .unwrap_or(&community.join_policy);
    app_communities::check_visibility_and_join_policy(visibility, join_policy)?;
    let mut base = Fields::new();
    let mut changes = Fields::new();
    for (field, before, after) in [
        (
            "name",
            &community.name,
            name.as_ref().unwrap_or(&community.name),
        ),
        ("visibility", &community.visibility, visibility),
        ("join_policy", &community.join_policy, join_policy),
    ] {
        if before != after {
            base.insert(field.to_string(), json!(before));
            changes.insert(field.to_string(), json!(after));
        }
    }
    if changes.is_empty() {
        return Ok(community);
    }
    let event = Event::update(TABLE, id, community.version, base, changes, now());
    if !applies_here {
        tx.commit().await?;
        let row = online_writes::send(deployment, user, event)
            .await?
            .ok_or_else(|| CommunityError::Malformed(format!("no row in the answer for {id}")))?;
        return Ok(serde_json::from_value(row.row)?);
    }
    let community = apply_in(&mut tx, deployment.role, user, &event)
        .await?
        .community()?;
    tx.commit().await?;
    Ok(community)
}

/// Writes new settings over a community the user is an admin of, as
/// `app:communities:update` allows: online on a device. The settings are
/// given whole, as JSON, and a key `CommunitySettings` lacks is refused.
pub async fn update_settings(
    deployment: &Deployment,
    user: &User,
    id: Uuid,
    settings: &Value,
) -> Result<Community, CommunityError> {
    if let Some(key) = unknown_settings_key(settings) {
        return Err(FieldErrors::one("settings", format!("has no key {key}")).into());
    }
    let settings: CommunitySettings = serde_json::from_value(settings.clone())
        .map_err(|error| FieldErrors::one("settings", error.to_string()))?;
    let settings = &settings;
    let applies_here = online_writes::applies_here(deployment).await?;
    let mut tx = deployment.begin().await?;
    let community = get_as_member(&mut tx, user, id).await?;
    if &community.settings == settings {
        return Ok(community);
    }
    let event = Event::update(
        TABLE,
        id,
        community.version,
        json::object_fields(json!({ "settings": community.settings })),
        json::object_fields(json!({ "settings": settings })),
        now(),
    );
    if !applies_here {
        tx.commit().await?;
        let row = online_writes::send(deployment, user, event)
            .await?
            .ok_or_else(|| CommunityError::Malformed(format!("no row in the answer for {id}")))?;
        return Ok(serde_json::from_value(row.row)?);
    }
    let community = apply_in(&mut tx, deployment.role, user, &event)
        .await?
        .community()?;
    tx.commit().await?;
    Ok(community)
}

/// Deletes a community the user is an admin of: a soft delete, which
/// takes every membership in it along. Online on a device.
pub async fn delete(deployment: &Deployment, user: &User, id: Uuid) -> Result<(), CommunityError> {
    let applies_here = online_writes::applies_here(deployment).await?;
    let mut tx = deployment.begin().await?;
    let community = get_as_member(&mut tx, user, id).await?;
    let event = Event::update(
        TABLE,
        id,
        community.version,
        json::object_fields(json!({ "deleted_at": null })),
        json::object_fields(json!({ "deleted_at": now() })),
        now(),
    );
    if !applies_here {
        tx.commit().await?;
        online_writes::send(deployment, user, event).await?;
        return Ok(());
    }
    apply_in(&mut tx, deployment.role, user, &event)
        .await?
        .community()?;
    tx.commit().await?;
    Ok(())
}

/// Applies an event of the user's to its community and answers it.
pub async fn apply_event(
    deployment: &Deployment,
    user: &User,
    event: &Event,
) -> Result<Answer, CommunityError> {
    let mut tx = deployment.begin().await?;
    let applied = apply_in(&mut tx, deployment.role, user, event).await?;
    tx.commit().await?;
    Ok(applied.answer)
}

/// The community as it travels on the wire.
pub fn table_row(community: &Community) -> Result<TableRow, CommunityError> {
    Ok(TableRow {
        table: TABLE.to_string(),
        row: serde_json::to_value(community)?,
    })
}

/// Writes the server's row over the device's, unless an event of the
/// device's for it is still pending; true when it was written.
pub(crate) async fn apply_server_row(
    tx: &mut Transaction,
    row: &Value,
) -> Result<bool, CommunityError> {
    let community: Community = serde_json::from_value(row.clone())?;
    if app_events::has_pending(tx, TABLE, community.id).await? {
        return Ok(false);
    }
    app_communities::replication::upsert(&mut *tx, &community).await?;
    Ok(true)
}

pub(crate) async fn delete_row(tx: &mut Transaction, id: Uuid) -> Result<(), CommunityError> {
    Ok(app_communities::maintenance::delete(tx, id).await?)
}

/// A page of the rows the server wrote after the cursor, deleted or not.
/// A community that went private after the cursor, which the user does
/// not see, comes with all but its id blanked: a device that held it
/// then removes it, see `SyncedTable::prune`.
pub(crate) async fn list_synced_after(
    tx: &mut Transaction,
    user: &User,
    range: &VersionRange,
    limit: usize,
) -> Result<Vec<Community>, CommunityError> {
    let rows = app_communities::replication::list_synced_after(tx, user.id, range, limit).await?;
    Ok(rows
        .into_iter()
        .map(|(community, seen)| if seen { community } else { blanked(community) })
        .collect())
}

/// The community with all a non-member must not see taken out: its name
/// and settings.
fn blanked(community: Community) -> Community {
    Community {
        name: String::new(),
        settings: CommunitySettings::default(),
        ..community
    }
}

pub(crate) async fn list_by_ids(
    tx: &mut Transaction,
    ids: &[Uuid],
) -> Result<Vec<Community>, CommunityError> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    Ok(app_communities::replication::list_by_ids(tx, ids).await?)
}

pub(crate) async fn get_in(
    tx: &mut Transaction,
    id: Uuid,
) -> Result<Option<Community>, CommunityError> {
    Ok(app_communities::replication::get(tx, id).await?)
}

async fn get_live(tx: &mut Transaction, id: Uuid) -> Result<Community, CommunityError> {
    match get_in(tx, id).await? {
        Some(community) if community.deleted_at.is_none() => Ok(community),
        _ => Err(CommunityError::NotFound { id }),
    }
}

/// The live community, if the user is a live member of it.
async fn get_as_member(
    tx: &mut Transaction,
    user: &User,
    id: Uuid,
) -> Result<Community, CommunityError> {
    let community = get_live(tx, id).await?;
    if memberships::get_live_in(tx, user.id, id).await?.is_none() {
        return Err(CommunityError::NotAMember);
    }
    Ok(community)
}

/// A refusal by its reason, as the server answers it.
fn refused(reason: String) -> CommunityError {
    match reason.as_str() {
        "permission_missing" => CommunityError::PermissionMissing,
        _ => CommunityError::Rejected(reason),
    }
}

/// An event applied: the answer, and the community as it now stands.
pub(crate) struct Applied {
    pub answer: Answer,
    pub community: Option<Community>,
}

impl Applied {
    fn community(self) -> Result<Community, CommunityError> {
        match (self.answer.status, self.community) {
            (AnswerStatus::Rejected, _) => Err(refused(
                self.answer.reason.unwrap_or_else(|| "rejected".to_string()),
            )),
            (_, Some(community)) => Ok(community),
            (_, None) => Err(CommunityError::NotFound { id: self.answer.id }),
        }
    }
}

/// Applies the event in the transaction: a create writes the row; an
/// update, from a member whose role holds `app:communities:update`, or
/// `app:communities:delete` for a delete, merges into the row as a post's
/// does, and a delete takes the memberships along.
pub(crate) async fn apply_in(
    tx: &mut Transaction,
    role: Role,
    user: &User,
    event: &Event,
) -> Result<Applied, CommunityError> {
    if role == Role::Server
        && let Some(recorded) = app_events::get(tx, event.id).await?
    {
        let community = get_in(tx, event.row_id).await?;
        let server = community.as_ref().map(table_row).transpose()?;
        return Ok(Applied {
            answer: recorded.answer(server),
            community,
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
        let community = get_in(tx, event.row_id).await?;
        return rejected(event, reason, community);
    }

    let now = now();
    match event.kind {
        EventKind::Create => {
            if let Some(existing) = get_in(tx, event.row_id).await? {
                return rejected(event, "exists", Some(existing));
            }
            let version = match role {
                Role::Server => 1,
                Role::Device => 0,
            };
            let blank = Community {
                id: event.row_id,
                name: String::new(),
                settings: CommunitySettings::default(),
                visibility: VISIBILITY_PUBLIC.to_string(),
                join_policy: JOIN_POLICY_OPEN.to_string(),
                made_private_global_sync_version: None,
                inserted_at: event.row_inserted_at(now),
                updated_at: now,
                version,
                global_sync_version: None,
                deleted_at: None,
                deleted_by_id: None,
            };
            let accepted = blank
                .with_fields(&event.changes)
                .and_then(|community| Ok(AcceptedCommunity::new(community)?));
            let community = match accepted {
                Ok(community) => community,
                Err(error) => return rejected(event, format!("invalid: {error}"), None),
            };
            let community = app_communities::create(&mut *tx, role, community).await?;
            finish(tx, role, user, event, Conflicts::new(), community).await
        }
        EventKind::Update => {
            let Some(community) = get_in(tx, event.row_id).await? else {
                return rejected(event, "unknown_community", None);
            };
            let permission = if event.changes.contains_key("deleted_at") {
                "app:communities:delete"
            } else {
                "app:communities:update"
            };
            // Staff or the server act for the person, past the person's checks
            if event.source.is_user() {
                let access = permissions::of_user_in(tx, user).await?;
                if !permissions::enabled(&access, community.id, permission) {
                    return rejected(event, "permission_missing", Some(community));
                }
            }
            if let Some(key) = event.changes.get("settings").and_then(unknown_settings_key) {
                return rejected(event, format!("invalid: no setting {key}"), Some(community));
            }
            let (changes, conflicts) = events::merge(
                &community.fields(UPDATE_FIELDS)?,
                community.version,
                event.base_version,
                &event.base,
                &event.changes,
            );
            if changes.is_empty() {
                return finish(tx, role, user, event, conflicts, community).await;
            }
            let mut updated = match community.with_fields(&changes) {
                Ok(updated) => updated,
                Err(error) => {
                    return rejected(event, format!("invalid: {error}"), Some(community));
                }
            };
            updated.updated_at = now;
            if changes.contains_key("deleted_at") {
                updated.deleted_by_id = updated.deleted_at.map(|_| user.id);
            }
            if role == Role::Server {
                updated.version += 1;
            }
            let updated = match AcceptedCommunity::new(updated) {
                Ok(updated) => updated,
                Err(error) => {
                    return rejected(event, format!("invalid: {error}"), Some(community));
                }
            };
            let mut updated = app_communities::update(&mut *tx, role, updated).await?;
            if community.visibility != VISIBILITY_PRIVATE
                && updated.visibility == VISIBILITY_PRIVATE
                && let Some(version) = updated.global_sync_version
            {
                app_communities::replication::update_made_private(&mut *tx, updated.id, version)
                    .await?;
                updated.made_private_global_sync_version = Some(version);
            }
            if changes.contains_key("deleted_at") {
                match (community.deleted_at, updated.deleted_at) {
                    (_, Some(_)) => delete_rows_with(tx, role, &updated).await?,
                    (Some(deleted_at), None) => {
                        revive_rows_with(tx, role, &updated, deleted_at).await?;
                    }
                    (None, None) => {}
                }
            }
            finish(tx, role, user, event, conflicts, updated).await
        }
    }
}

/// Deletes the memberships and every table's rows in the deleted
/// community, at its moment, children first.
async fn delete_rows_with(
    tx: &mut Transaction,
    role: Role,
    community: &Community,
) -> Result<(), CommunityError> {
    memberships::delete_with_community(tx, role, community).await?;
    for table in tables::list().iter().rev() {
        table.delete_with_community(tx, role, community).await?;
    }
    Ok(())
}

/// Revives the memberships and every table's rows deleted with the
/// community at `deleted_at`.
async fn revive_rows_with(
    tx: &mut Transaction,
    role: Role,
    community: &Community,
    deleted_at: DateTime<Utc>,
) -> Result<(), CommunityError> {
    memberships::revive_with_community(tx, role, community, deleted_at).await?;
    for table in tables::list() {
        table
            .revive_with_community(tx, role, community, deleted_at)
            .await?;
    }
    Ok(())
}

/// Deletes the community at `at` in the user's name, with what is in it,
/// as an admin's delete does, by an event with the source: an account
/// delete or a suspension, see `accounts::user_content`.
pub(crate) async fn delete_at_in(
    tx: &mut Transaction,
    role: Role,
    user: &User,
    community: &Community,
    at: DateTime<Utc>,
    source: &EventSource,
) -> Result<(), CommunityError> {
    let event = deleted_at_event(
        community,
        json!({ "deleted_at": null }),
        json!({ "deleted_at": at }),
        at,
    )
    .with_source(source);
    apply_in(tx, role, user, &event).await?.community()?;
    Ok(())
}

/// Revives the community deleted at `at`, with the memberships and rows
/// deleted with it, by an event with the source.
pub(crate) async fn revive_at_in(
    tx: &mut Transaction,
    role: Role,
    user: &User,
    community: &Community,
    at: DateTime<Utc>,
    source: &EventSource,
) -> Result<(), CommunityError> {
    let event = deleted_at_event(
        community,
        json!({ "deleted_at": at }),
        json!({ "deleted_at": null }),
        now(),
    )
    .with_source(source);
    apply_in(tx, role, user, &event).await?.community()?;
    Ok(())
}

fn deleted_at_event(
    community: &Community,
    base: Value,
    changes: Value,
    made_at: DateTime<Utc>,
) -> Event {
    Event::update(
        TABLE,
        community.id,
        community.version,
        json::object_fields(base),
        json::object_fields(changes),
        made_at,
    )
}

/// A key of the settings `CommunitySettings` does not have, which the
/// server refuses rather than drop. A device reads a row leniently, so
/// one built before a key was added still reads it.
fn unknown_settings_key(given: &Value) -> Option<String> {
    let known = serde_json::to_value(CommunitySettings::default()).ok()?;
    let (Value::Object(given), Value::Object(known)) = (given, &known) else {
        return Some("settings".to_string());
    };
    given.keys().find(|key| !known.contains_key(*key)).cloned()
}

/// Answers an applied event and does the role's part.
async fn finish(
    tx: &mut Transaction,
    role: Role,
    user: &User,
    event: &Event,
    conflicts: Conflicts,
    community: Community,
) -> Result<Applied, CommunityError> {
    let answer = Answer::applied(
        event.id,
        community.version,
        conflicts,
        table_row(&community)?,
    );
    match role {
        Role::Server => events::record(tx, user.id, event, &answer).await?,
        Role::Device => events::queue(tx, user.id, event).await?,
    }
    Ok(Applied {
        answer,
        community: Some(community),
    })
}

fn rejected(
    event: &Event,
    reason: impl Into<String>,
    community: Option<Community>,
) -> Result<Applied, CommunityError> {
    let server = community.as_ref().map(table_row).transpose()?;
    Ok(Applied {
        answer: Answer::rejected(event.id, reason, server),
        community,
    })
}

impl Community {
    /// The named fields as they travel on the wire.
    pub(crate) fn fields(&self, names: &[&str]) -> Result<Fields, CommunityError> {
        let mut all = json::object_fields(serde_json::to_value(self)?);
        all.retain(|name, _| names.contains(&name.as_str()));
        Ok(all)
    }

    /// The community with the fields written over it, not yet checked.
    fn with_fields(&self, changes: &Fields) -> Result<Community, CommunityError> {
        let mut all = json::object_fields(serde_json::to_value(self)?);
        for (name, value) in changes {
            all.insert(name.clone(), value.clone());
        }
        Ok(serde_json::from_value(Value::Object(all))?)
    }
}

/// Communities as a synced table, see `synced_tables`.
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
        Owner::Nobody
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
    fn server(&self) -> Option<&dyn SyncedTableServer> {
        Some(self)
    }

    fn maker_column(&self) -> Option<&'static str> {
        None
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
        Ok(delete_row(tx, id).await?)
    }

    async fn prune(&self, tx: &mut Transaction, user: &User) -> Result<u64, TableError> {
        Ok(app_communities::maintenance::prune(tx, user.id).await?)
    }

    async fn local_user_creates(
        &self,
        tx: &mut Transaction,
        user: &User,
    ) -> Result<Vec<LocalCreate>, TableError> {
        let communities = app_communities::list(&mut *tx, user.id).await?;
        Ok(communities
            .into_iter()
            .map(|community| LocalCreate {
                id: community.id,
                inserted_at: community.inserted_at,
                parents: Vec::new(),
                changes: json::object_fields(json!({
                    "name": community.name,
                    "visibility": community.visibility,
                    "join_policy": community.join_policy,
                })),
            })
            .collect())
    }

    async fn label(&self, tx: &mut Transaction, id: Uuid) -> Result<Option<String>, TableError> {
        Ok(get_in(tx, id).await?.map(|community| community.name))
    }

    async fn current_fields(
        &self,
        tx: &mut Transaction,
        id: Uuid,
    ) -> Result<Option<CurrentFields>, TableError> {
        let Some(community) = get_in(tx, id).await? else {
            return Ok(None);
        };
        if community.deleted_at.is_some() {
            return Ok(None);
        }
        Ok(Some(CurrentFields {
            version: community.version,
            fields: community.fields(UPDATE_FIELDS)?,
        }))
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
        let communities = list_synced_after(tx, user, range, limit).await?;
        Ok(communities
            .iter()
            .map(table_row)
            .collect::<Result<_, _>>()?)
    }

    async fn parents(
        &self,
        _tx: &mut Transaction,
        _row: &TableRow,
    ) -> Result<Vec<TableRow>, TableError> {
        Ok(Vec::new())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::users;
    use crate::database::{Database, with_each_database};
    use crate::sync::test_notes;

    fn server(database: Database) -> Deployment {
        Deployment::new(database, Role::Server)
    }

    async fn user(deployment: &Deployment, email: &str) -> User {
        users::create(deployment, email, email.split('@').next().unwrap_or(email))
            .await
            .expect("a user")
    }

    #[tokio::test]
    async fn communities_create_in_rolls_back_membership_and_events_with_community() {
        with_each_database(|database| async move {
            let deployment = server(database);
            let alice = user(&deployment, "alice@example.com").await;
            let mut tx = deployment.begin().await.expect("transaction");
            let before = app_events::count(&mut tx, app_events::EventStatus::Applied)
                .await
                .expect("count");
            tx.commit().await.expect("commit");
            let mut tx = deployment.begin().await.expect("transaction");
            let community = create_in(
                &mut tx,
                Role::Server,
                &alice,
                &CommunityNew::public_open("Rolled back"),
            )
            .await
            .expect("community");
            let membership = memberships::get_live_in(&mut tx, alice.id, community.id)
                .await
                .expect("read")
                .expect("membership");
            drop(tx);
            let mut tx = deployment.begin().await.expect("transaction");
            assert!(
                app_communities::replication::get(&mut tx, community.id)
                    .await
                    .expect("read")
                    .is_none()
            );
            assert!(
                app_users_communities::replication::get(&mut tx, membership.id)
                    .await
                    .expect("read")
                    .is_none()
            );
            assert_eq!(
                app_events::count(&mut tx, app_events::EventStatus::Applied)
                    .await
                    .expect("count"),
                before
            );
        })
        .await;
    }

    #[tokio::test]
    async fn communities_records_exclude_deleted_relationships_but_keep_protocol_rows() {
        with_each_database(|database| async move {
            let deployment = server(database);
            let alice = user(&deployment, "alice@example.com").await;
            let community = create(&deployment, &alice, &CommunityNew::public_open("Gardening"))
                .await
                .expect("community");
            let note = test_notes::create(&deployment, &alice, "roses", Some(community.id))
                .await
                .expect("note");
            delete(&deployment, &alice, community.id)
                .await
                .expect("delete");
            let mut tx = deployment.begin().await.expect("transaction");
            assert!(
                app_communities::get(&mut tx, alice.id, community.id)
                    .await
                    .expect("read")
                    .is_none()
            );
            assert!(
                app_users_communities::get(&mut tx, alice.id, community.id)
                    .await
                    .expect("read")
                    .is_none()
            );
            assert!(
                app_communities::replication::get(&mut tx, community.id)
                    .await
                    .expect("read")
                    .expect("tombstone")
                    .deleted_at
                    .is_some()
            );
            assert!(
                app_users_communities::replication::get_by_user_and_community(
                    &mut tx,
                    alice.id,
                    community.id
                )
                .await
                .expect("read")
                .expect("tombstone")
                .deleted_at
                .is_some()
            );
            assert!(
                test_notes::get_in(&mut tx, note.id)
                    .await
                    .expect("read")
                    .expect("tombstone")
                    .deleted_at
                    .is_some()
            );
        })
        .await;
    }

    #[tokio::test]
    async fn communities_create_joins_the_maker_and_lists_for_everyone() {
        with_each_database(|database| async move {
            let deployment = server(database);
            let alice = user(&deployment, "alice@example.com").await;
            let bob = user(&deployment, "bob@example.com").await;
            let gardening = create(&deployment, &alice, &CommunityNew::public_open(" Gardening "))
                .await
                .expect("a community");
            assert_eq!(gardening.name, "Gardening");
            assert_eq!(gardening.version, 1);

            let alices = list_all(&deployment, &alice).await.expect("the list");
            assert_eq!(alices.len(), 1);
            assert_eq!(alices[0].community, gardening);
            let membership = alices[0].membership.as_ref().expect("joined");
            assert_eq!(membership.user_id, alice.id);
            assert_eq!(membership.role, app_users_communities::ROLE_ADMIN);

            let bobs = list_all(&deployment, &bob).await.expect("the list");
            assert_eq!(bobs[0].community, gardening);
            assert!(bobs[0].membership.is_none());

            let error = create(&deployment, &alice, &CommunityNew::public_open(" ")).await.expect_err("blank");
            assert!(
                matches!(error, CommunityError::Invalid(errors) if errors == FieldErrors::one("name", "is blank"))
            );
            create(&deployment, &alice, &CommunityNew::public_open(&"é".repeat(app_communities::MAX_NAME_LENGTH)))
                .await
                .expect("the maximum, counted in characters");
            let error = create(&deployment, &alice, &CommunityNew::public_open(&"é".repeat(app_communities::MAX_NAME_LENGTH + 1)))
                .await
                .expect_err("one more");
            assert!(
                matches!(error, CommunityError::Invalid(errors) if errors == FieldErrors::one("name", "has 80 characters at most"))
            );
        })
        .await;
    }

    #[tokio::test]
    async fn communities_get_with_the_users_membership() {
        with_each_database(|database| async move {
            let deployment = server(database);
            let alice = user(&deployment, "alice@example.com").await;
            let bob = user(&deployment, "bob@example.com").await;
            let gardening = create(&deployment, &alice, &CommunityNew::public_open("Gardening"))
                .await
                .expect("a community");

            let alices = get(&deployment, &alice, gardening.id).await.expect("found");
            assert_eq!(alices.community, gardening);
            assert!(alices.membership.is_some());
            let bobs = get(&deployment, &bob, gardening.id).await.expect("found");
            assert!(bobs.membership.is_none());

            let error = get(&deployment, &alice, Uuid::now_v7())
                .await
                .expect_err("missing");
            assert!(matches!(error, CommunityError::NotFound { .. }));
        })
        .await;
    }

    #[tokio::test]
    async fn communities_private_is_seen_and_kept_by_its_members_only() {
        with_each_database(|database| async move {
            let deployment = server(database);
            let alice = user(&deployment, "alice@example.com").await;
            let bob = user(&deployment, "bob@example.com").await;
            let hidden = create(&deployment, &alice, &CommunityNew::private_invite("Hidden"))
                .await
                .expect("a community");
            assert_eq!(hidden.visibility, app_communities::VISIBILITY_PRIVATE);

            let alices = list_all(&deployment, &alice).await.expect("the list");
            assert_eq!(alices.len(), 1);
            assert!(get(&deployment, &alice, hidden.id).await.is_ok());
            assert!(
                list_all(&deployment, &bob)
                    .await
                    .expect("the list")
                    .is_empty()
            );
            let error = get(&deployment, &bob, hidden.id).await.expect_err("hidden");
            assert!(matches!(error, CommunityError::NotFound { .. }));

            let mut tx = deployment.begin().await.expect("transaction");
            let pruned = app_communities::maintenance::prune(&mut tx, alice.id)
                .await
                .expect("prune");
            assert_eq!(pruned, 0);
            let pruned = app_communities::maintenance::prune(&mut tx, bob.id)
                .await
                .expect("prune");
            assert_eq!(pruned, 1);
        })
        .await;
    }

    #[tokio::test]
    async fn communities_join_needs_an_open_community() {
        with_each_database(|database| async move {
            let deployment = server(database);
            let alice = user(&deployment, "alice@example.com").await;
            let bob = user(&deployment, "bob@example.com").await;
            let hidden = create(&deployment, &alice, &CommunityNew::private_invite("Hidden"))
                .await
                .expect("a community");
            let asking = CommunityNew {
                join_policy: app_communities::JOIN_POLICY_REQUEST.to_string(),
                ..CommunityNew::public_open("Asking")
            };
            let asking = create(&deployment, &alice, &asking)
                .await
                .expect("a community");
            let open = create(&deployment, &alice, &CommunityNew::public_open("Open"))
                .await
                .expect("a community");

            for community in [&hidden, &asking] {
                let error = memberships::create(&deployment, &bob, community.id)
                    .await
                    .expect_err("not open");
                assert!(matches!(error, MembershipError::JoinNotOpen));
            }
            memberships::create(&deployment, &bob, open.id)
                .await
                .expect("joined");
        })
        .await;
    }

    #[tokio::test]
    async fn communities_create_refuses_a_visibility_and_join_policy_nobody_joins_by() {
        with_each_database(|database| async move {
            let deployment = server(database);
            let alice = user(&deployment, "alice@example.com").await;
            let refused = [
                (app_communities::VISIBILITY_PRIVATE, app_communities::JOIN_POLICY_OPEN, "join_policy"),
                (app_communities::VISIBILITY_PRIVATE, app_communities::JOIN_POLICY_REQUEST, "join_policy"),
                (app_communities::VISIBILITY_PUBLIC, app_communities::JOIN_POLICY_INVITE, "join_policy"),
                (app_communities::VISIBILITY_PUBLIC, "anyone", "join_policy"),
                ("unlisted", app_communities::JOIN_POLICY_OPEN, "visibility"),
            ];
            for (visibility, join_policy, field) in refused {
                let new = CommunityNew {
                    name: "Gardening".to_string(),
                    visibility: visibility.to_string(),
                    join_policy: join_policy.to_string(),
                };
                let error = create(&deployment, &alice, &new).await.expect_err("refused");
                assert!(
                    matches!(&error, CommunityError::Invalid(errors) if errors.to_string().contains(field)),
                    "{visibility} {join_policy}: {error}"
                );
            }
        })
        .await;
    }

    #[tokio::test]
    async fn communities_update_changes_visibility_and_join_policy_together() {
        with_each_database(|database| async move {
            let deployment = server(database);
            let alice = user(&deployment, "alice@example.com").await;
            let gardening = create(&deployment, &alice, &CommunityNew::public_open("Gardening"))
                .await
                .expect("a community");

            let asking = CommunityUpdate {
                join_policy: Some(app_communities::JOIN_POLICY_REQUEST.to_string()),
                ..CommunityUpdate::default()
            };
            let updated = update(&deployment, &alice, gardening.id, &asking)
                .await
                .expect("takes requests");
            assert_eq!(updated.join_policy, "request");
            assert_eq!(updated.name, "Gardening", "the rest as it was");
            assert_eq!(updated.made_private_global_sync_version, None);

            let private_alone = CommunityUpdate {
                visibility: Some(app_communities::VISIBILITY_PRIVATE.to_string()),
                ..CommunityUpdate::default()
            };
            let error = update(&deployment, &alice, gardening.id, &private_alone)
                .await
                .expect_err("private takes invites");
            assert!(matches!(error, CommunityError::Invalid(_)), "{error}");
        })
        .await;
    }

    #[tokio::test]
    async fn communities_pull_blanks_one_gone_private_for_non_members_only() {
        with_each_database(|database| async move {
            let deployment = server(database);
            let alice = user(&deployment, "alice@example.com").await;
            let bob = user(&deployment, "bob@example.com").await;
            let hidden = create(&deployment, &alice, &CommunityNew::private_invite("Hidden"))
                .await
                .expect("a community");
            let gardening = create(&deployment, &alice, &CommunityNew::public_open("Gardening"))
                .await
                .expect("a community");
            let page = crate::sync::pull(&deployment, &bob, crate::sync::PullRequest::default())
                .await
                .expect("a page");
            assert!(
                !page
                    .rows
                    .iter()
                    .any(|row| row.row["id"] == json!(hidden.id)),
                "created private: never sent"
            );

            let private = CommunityUpdate {
                visibility: Some(app_communities::VISIBILITY_PRIVATE.to_string()),
                join_policy: Some(app_communities::JOIN_POLICY_INVITE.to_string()),
                ..CommunityUpdate::default()
            };
            update(&deployment, &alice, gardening.id, &private)
                .await
                .expect("made private");
            let later = crate::sync::pull(
                &deployment,
                &bob,
                crate::sync::PullRequest {
                    cursor: page.cursor,
                    ..crate::sync::PullRequest::default()
                },
            )
            .await
            .expect("a page");
            let sent: Vec<Community> = later
                .rows
                .iter()
                .filter(|row| row.table == TABLE)
                .map(|row| serde_json::from_value(row.row.clone()).expect("a community"))
                .collect();
            assert_eq!(sent.len(), 1);
            assert_eq!(sent[0].id, gardening.id);
            assert_eq!(sent[0].name, "", "blanked");
            assert_eq!(sent[0].visibility, "private");

            let alices =
                crate::sync::pull(&deployment, &alice, crate::sync::PullRequest::default())
                    .await
                    .expect("a page");
            let theirs: Community = alices
                .rows
                .iter()
                .find(|row| row.row["id"] == json!(gardening.id))
                .map(|row| serde_json::from_value(row.row.clone()).expect("a community"))
                .expect("sent");
            assert_eq!(theirs.name, "Gardening", "a member sees it whole");
        })
        .await;
    }

    fn names(found: &Found<CommunityAndMembership>) -> Vec<&str> {
        found
            .rows
            .iter()
            .map(|row| row.community.name.as_str())
            .collect()
    }

    #[tokio::test]
    async fn communities_list_finds_names_in_any_case_a_page_at_a_time() {
        with_each_database(|database| async move {
            let deployment = server(database);
            let alice = user(&deployment, "alice@example.com").await;
            let bob = user(&deployment, "bob@example.com").await;
            for name in [
                "Garden Share",
                "Rose Gardeners",
                "Chess",
                "100% Garden",
                "Tea_Room",
            ] {
                create(&deployment, &alice, &CommunityNew::public_open(name))
                    .await
                    .expect("a community");
            }
            create(
                &deployment,
                &alice,
                &CommunityNew::private_invite("Secret Garden"),
            )
            .await
            .expect("a community");

            let garden = CommunityFilter {
                name: "GARDEN".to_string(),
                limit: 2,
                ..CommunityFilter::default()
            };
            let first = list(&deployment, &bob, &garden).await.expect("found");
            assert_eq!(first.total, 3, "the private one is alice's alone");
            assert_eq!(names(&first), ["100% Garden", "Garden Share"]);
            let second = list(
                &deployment,
                &bob,
                &CommunityFilter {
                    offset: 2,
                    ..garden.clone()
                },
            )
            .await
            .expect("found");
            assert_eq!(names(&second), ["Rose Gardeners"]);

            for (typed, found) in [("%", vec!["100% Garden"]), ("_", vec!["Tea_Room"])] {
                let filter = CommunityFilter {
                    name: typed.to_string(),
                    limit: 10,
                    ..CommunityFilter::default()
                };
                let listed = list(&deployment, &bob, &filter).await.expect("found");
                assert_eq!(names(&listed), found, "{typed} is itself");
            }

            let alices = list(
                &deployment,
                &alice,
                &CommunityFilter {
                    name: "garden".to_string(),
                    limit: 10,
                    ..CommunityFilter::default()
                },
            )
            .await
            .expect("found");
            assert_eq!(alices.total, 4, "her private one too");
        })
        .await;
    }

    #[tokio::test]
    async fn communities_list_keeps_to_the_users_own_when_asked() {
        with_each_database(|database| async move {
            let deployment = server(database);
            let alice = user(&deployment, "alice@example.com").await;
            let bob = user(&deployment, "bob@example.com").await;
            let chess = create(&deployment, &alice, &CommunityNew::public_open("Chess"))
                .await
                .expect("a community");
            create(&deployment, &alice, &CommunityNew::public_open("Garden"))
                .await
                .expect("a community");
            memberships::create(&deployment, &bob, chess.id)
                .await
                .expect("joined");

            let mine = CommunityFilter {
                membership: MembershipFilter::Mine,
                limit: 10,
                ..CommunityFilter::default()
            };
            let found = list(&deployment, &bob, &mine).await.expect("found");
            assert_eq!(names(&found), ["Chess"]);
            assert!(found.rows[0].membership.is_some());
            let all = CommunityFilter {
                limit: 10,
                ..CommunityFilter::default()
            };
            let found = list(&deployment, &bob, &all).await.expect("found");
            assert_eq!(names(&found), ["Chess", "Garden"]);
            assert!(found.rows[1].membership.is_none());

            let too_many = CommunityFilter {
                limit: search::MAX_LIMIT + 1,
                ..CommunityFilter::default()
            };
            let error = list(&deployment, &bob, &too_many).await.expect_err("over");
            assert!(matches!(error, CommunityError::Invalid(_)), "{error}");
        })
        .await;
    }

    #[tokio::test]
    async fn communities_update_by_a_member_only() {
        with_each_database(|database| async move {
            let deployment = server(database);
            let alice = user(&deployment, "alice@example.com").await;
            let bob = user(&deployment, "bob@example.com").await;
            let gardening = create(&deployment, &alice, &CommunityNew::public_open("Gardening"))
                .await
                .expect("a community");

            let renamed = update(
                &deployment,
                &alice,
                gardening.id,
                &CommunityUpdate::renamed(" Weeding "),
            )
            .await
            .expect("renamed");
            assert_eq!(renamed.name, "Weeding");
            assert_eq!(renamed.version, 2);
            assert_eq!(renamed.inserted_at, gardening.inserted_at);
            let same = update(
                &deployment,
                &alice,
                gardening.id,
                &CommunityUpdate::renamed("Weeding"),
            )
            .await
            .expect("unchanged");
            assert_eq!(same.version, 2);

            let error = update(
                &deployment,
                &alice,
                gardening.id,
                &CommunityUpdate::renamed(""),
            )
            .await
            .expect_err("blank");
            assert!(matches!(error, CommunityError::Invalid(_)));
            let error = update(
                &deployment,
                &bob,
                gardening.id,
                &CommunityUpdate::renamed("Bob's"),
            )
            .await
            .expect_err("not a member");
            assert!(matches!(error, CommunityError::NotAMember));

            let bobs = memberships::create(&deployment, &bob, gardening.id)
                .await
                .expect("joined");
            assert_eq!(bobs.role, app_users_communities::ROLE_MEMBER);
            let error = update(
                &deployment,
                &bob,
                gardening.id,
                &CommunityUpdate::renamed("Bob's"),
            )
            .await
            .expect_err("a member is no admin");
            assert!(matches!(error, CommunityError::PermissionMissing));

            memberships::update(
                &deployment,
                &alice,
                bobs.id,
                app_users_communities::ROLE_ADMIN,
            )
            .await
            .expect("made an admin");
            let renamed = update(
                &deployment,
                &bob,
                gardening.id,
                &CommunityUpdate::renamed("Bob's"),
            )
            .await
            .expect("an admin renames");
            assert_eq!(renamed.name, "Bob's");
        })
        .await;
    }

    #[tokio::test]
    async fn communities_update_settings_is_an_admins_and_refuses_an_unknown_key() {
        with_each_database(|database| async move {
            let deployment = server(database);
            let alice = user(&deployment, "alice@example.com").await;
            let bob = user(&deployment, "bob@example.com").await;
            let gardening = create(&deployment, &alice, &CommunityNew::public_open("Gardening"))
                .await
                .expect("a community");
            assert_eq!(gardening.settings, CommunitySettings::default());
            memberships::create(&deployment, &bob, gardening.id)
                .await
                .expect("joined");

            let kept = update_settings(&deployment, &alice, gardening.id, &json!({}))
                .await
                .expect("the admin's");
            assert_eq!(kept.settings, CommunitySettings::default());
            let error = update_settings(&deployment, &alice, gardening.id, &json!({ "nope": true }))
                .await
                .expect_err("no such key");
            assert!(
                matches!(&error, CommunityError::Invalid(errors) if *errors == FieldErrors::one("settings", "has no key nope")),
                "{error:?}"
            );

            let event = Event::update(
                TABLE,
                gardening.id,
                gardening.version,
                json::object_fields(json!({ "settings": {} })),
                json::object_fields(json!({ "settings": { "nope": true } })),
                now(),
            );
            let answer = apply_event(&deployment, &alice, &event)
                .await
                .expect("answered");
            assert_eq!(answer.reason.as_deref(), Some("invalid: no setting nope"));
            let event = Event::update(
                TABLE,
                gardening.id,
                gardening.version,
                json::object_fields(json!({ "settings": {} })),
                json::object_fields(json!({ "settings": {} })),
                now(),
            );
            let answer = apply_event(&deployment, &bob, &event)
                .await
                .expect("answered");
            assert_eq!(answer.reason.as_deref(), Some("permission_missing"), "bob is a member");
        })
        .await;
    }

    #[tokio::test]
    async fn communities_apply_event_refuses_a_non_members_change_with_the_servers_row() {
        with_each_database(|database| async move {
            let deployment = server(database);
            let alice = user(&deployment, "alice@example.com").await;
            let bob = user(&deployment, "bob@example.com").await;
            let gardening = create(&deployment, &alice, &CommunityNew::public_open("Gardening"))
                .await
                .expect("a community");
            let event = Event::update(
                TABLE,
                gardening.id,
                1,
                json::object_fields(json!({ "name": "Gardening" })),
                json::object_fields(json!({ "name": "Weeding" })),
                now(),
            );

            let answer = apply_event(&deployment, &bob, &event)
                .await
                .expect("answered");
            assert_eq!(answer.status, AnswerStatus::Rejected);
            assert_eq!(answer.reason.as_deref(), Some("permission_missing"));
            assert_eq!(
                answer.server.expect("the row").row["name"],
                json!("Gardening")
            );

            let answer = apply_event(&deployment, &alice, &event)
                .await
                .expect("answered");
            assert_eq!(answer.status, AnswerStatus::Applied);
            let again = apply_event(&deployment, &alice, &event)
                .await
                .expect("answered again");
            assert_eq!(again.version, answer.version, "a retry applies once");
        })
        .await;
    }

    #[tokio::test]
    async fn communities_delete_takes_every_membership_and_every_row_in_it_along() {
        with_each_database(|database| async move {
            let deployment = server(database);
            let alice = user(&deployment, "alice@example.com").await;
            let bob = user(&deployment, "bob@example.com").await;
            let carol = user(&deployment, "carol@example.com").await;
            let gardening = create(&deployment, &alice, &CommunityNew::public_open("Gardening"))
                .await
                .expect("a community");
            memberships::create(&deployment, &bob, gardening.id)
                .await
                .expect("joined");
            let note = test_notes::create(&deployment, &alice, "roses", Some(gardening.id))
                .await
                .expect("a note");

            let error = delete(&deployment, &carol, gardening.id)
                .await
                .expect_err("not a member");
            assert!(matches!(error, CommunityError::NotAMember));

            let error = delete(&deployment, &bob, gardening.id)
                .await
                .expect_err("a member is no admin");
            assert!(matches!(error, CommunityError::PermissionMissing));
            delete(&deployment, &alice, gardening.id)
                .await
                .expect("deleted");
            let error = get(&deployment, &alice, gardening.id)
                .await
                .expect_err("gone");
            assert!(matches!(error, CommunityError::NotFound { .. }));
            assert!(
                list_all(&deployment, &alice)
                    .await
                    .expect("none")
                    .is_empty()
            );
            for member in [&alice, &bob] {
                assert!(
                    test_notes::list(&deployment, member)
                        .await
                        .expect("the notes")
                        .is_empty(),
                    "the note went with the community"
                );
            }

            let mut tx = deployment.begin().await.expect("a transaction");
            let row = get_in(&mut tx, gardening.id)
                .await
                .expect("the row")
                .expect("kept");
            assert_eq!(row.deleted_by_id, Some(alice.id));
            for member in [&alice, &bob] {
                let membership = app_users_communities::replication::get_by_user_and_community(
                    &mut tx,
                    member.id,
                    gardening.id,
                )
                .await
                .expect("the row")
                .expect("kept");
                assert_eq!(membership.deleted_at, row.deleted_at, "the one moment");
                assert_eq!(membership.deleted_by_id, Some(alice.id));
            }
            let note = test_notes::get_in(&mut tx, note.id)
                .await
                .expect("the note")
                .expect("kept");
            assert_eq!(note.deleted_at, row.deleted_at, "the one moment");
            assert_eq!(note.deleted_by_id, Some(alice.id));
            tx.commit().await.expect("committed");

            let error = memberships::create(&deployment, &alice, gardening.id)
                .await
                .expect_err("nothing to rejoin");
            assert!(
                matches!(error, MembershipError::Rejected(reason) if reason == "unknown_community")
            );
        })
        .await;
    }
}
