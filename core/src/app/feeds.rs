//! What every feed shares, see `docs/design/feeds.md`: an item, the
//! filter of a page, the page, the kinds of item a community's feed
//! reads, and the merge of each kind's newest rows into one page, newest
//! first. Each kind is a resource's, listed in `app::feeds_kinds`; each
//! feed keeps its own reads, as `communities_feed` does.

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use thiserror::Error;
use uuid::Uuid;

use crate::app::users::{self, UserError};
use crate::data::app_communities;
use crate::data::app_users::User;
use crate::database::Transaction;
use crate::deployment::{Deployment, Role};
use crate::helpers::field_errors::FieldErrors;
use crate::helpers::search::{self, Before};
use crate::sync::online_reads::{self, OnlineReadError};
use crate::sync::synced_table::TableError;

/// The items a page holds when the filter names no limit.
pub const DEFAULT_LIMIT: u32 = 50;

/// The most unseen items a count reaches; the pages show one more than
/// it can say as "9+".
pub const UNSEEN_LIMIT: u32 = 10;

/// One kind of item in a feed, read from its resource's own tables: a
/// post put in a community, a reaction given there. Several may share a
/// name, as the reactions to two resources do.
pub trait FeedKind: Send + Sync {
    /// The kind's name, as an item and a filter carry it.
    fn kind(&self) -> &'static str;

    /// Whether its rows are on the server alone, an `online` table's,
    /// so a device asks the server for them.
    fn online(&self) -> bool {
        false
    }

    /// Whether its items next to each other about the same thing show
    /// as one, as several reactions to one post do.
    fn grouped(&self) -> bool {
        false
    }
}

/// A kind of item in a community's feed, listed in
/// `feeds_kinds::community_list`.
#[async_trait]
pub trait CommunityFeedKind: FeedKind {
    /// Its newest live rows in the community before the cursor, at most
    /// `limit`, newest first.
    async fn list_in_community_before(
        &self,
        tx: &mut Transaction,
        community_id: Uuid,
        before: Option<Before>,
        limit: usize,
    ) -> Result<Vec<FeedRow>, TableError>;
}

/// A kind of item in the personal feed, what others did with what the
/// user made, listed in `feeds_kinds::personal_list`.
#[async_trait]
pub trait PersonalFeedKind: FeedKind {
    /// Its newest live rows of others' about what the user made, in the
    /// communities the user is a live member of, before the cursor, at
    /// most `limit`, newest first.
    async fn list_of_user_before(
        &self,
        tx: &mut Transaction,
        user_id: Uuid,
        before: Option<Before>,
        limit: usize,
    ) -> Result<Vec<FeedRow>, TableError>;
}

/// Every kind a community's feed reads: the app's, and in tests the
/// framework's own test notes.
#[cfg(not(test))]
pub fn community_kinds() -> Vec<&'static dyn CommunityFeedKind> {
    crate::app::feeds_kinds::community_list().to_vec()
}

/// Every kind a community's feed reads, the test notes last.
#[cfg(test)]
pub fn community_kinds() -> Vec<&'static dyn CommunityFeedKind> {
    let mut kinds = crate::app::feeds_kinds::community_list().to_vec();
    kinds.extend(crate::sync::test_notes::COMMUNITY_FEED_KINDS);
    kinds
}

/// Every kind the personal feed reads: the app's, and in tests the
/// framework's own test notes.
#[cfg(not(test))]
pub fn personal_kinds() -> Vec<&'static dyn PersonalFeedKind> {
    crate::app::feeds_kinds::personal_list().to_vec()
}

/// Every kind the personal feed reads, the test notes last.
#[cfg(test)]
pub fn personal_kinds() -> Vec<&'static dyn PersonalFeedKind> {
    let mut kinds = crate::app::feeds_kinds::personal_list().to_vec();
    kinds.extend(crate::sync::test_notes::PERSONAL_FEED_KINDS);
    kinds
}

/// What an item is about: a post, a file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedAbout {
    /// What it is, as `post`.
    pub kind: String,
    pub id: Uuid,
    /// Its name or text, none when it is gone.
    pub label: Option<String>,
}

/// One item as its kind reads it, with the id of who did it.
#[derive(Clone, Debug, PartialEq)]
pub struct FeedRow {
    /// The id of the row it was read from, unique across kinds.
    pub id: Uuid,
    /// When it happened: the row's `inserted_at`.
    pub at: DateTime<Utc>,
    /// The community it happened in.
    pub community_id: Uuid,
    pub user_id: Uuid,
    pub about: Option<FeedAbout>,
    /// What else the kind tells, as a reaction's emoji.
    pub fields: Map<String, Value>,
}

/// One row of a feed: what happened, when, where and by whom.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FeedItem {
    pub kind: String,
    /// The id of the row it was read from.
    pub id: Uuid,
    /// When it happened.
    pub at: DateTime<Utc>,
    pub community_id: Uuid,
    /// The community's name; none when the device does not hold it.
    #[serde(default)]
    pub community_name: Option<String>,
    /// Who did it; none when the device does not hold them.
    pub user: Option<User>,
    pub about: Option<FeedAbout>,
    /// What else its kind tells.
    pub fields: Map<String, Value>,
    /// The items of its kind about the same thing just after it, newest
    /// first, shown with it, when its kind is grouped.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub grouped: Vec<FeedItem>,
    /// How many people besides its own did the items grouped with it.
    #[serde(default)]
    pub others_count: usize,
    /// Whether it is after the feed's marker, so the person has not seen
    /// it; never before their first view.
    #[serde(default)]
    pub unseen: bool,
}

impl FeedItem {
    /// The item and those grouped with it, each on its own.
    pub fn ungrouped(mut self) -> Vec<FeedItem> {
        let grouped = std::mem::take(&mut self.grouped);
        self.others_count = 0;
        let mut items = vec![self];
        items.extend(grouped.into_iter().flat_map(FeedItem::ungrouped));
        items
    }

    /// The cursor of the page after this item.
    pub fn before(&self) -> Before {
        Before {
            at: self.at,
            id: self.id,
        }
    }
}

/// Which page of a feed to read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedFilter {
    /// The items before this one; none for the newest.
    pub before: Option<Before>,
    /// The kinds to read; none for every kind.
    pub kinds: Vec<String>,
    pub limit: u32,
}

impl Default for FeedFilter {
    fn default() -> FeedFilter {
        FeedFilter {
            before: None,
            kinds: Vec::new(),
            limit: DEFAULT_LIMIT,
        }
    }
}

impl FeedFilter {
    /// Whether the filter reads the kind.
    pub fn reads(&self, kind: &str) -> bool {
        self.kinds.is_empty() || self.kinds.iter().any(|name| name == kind)
    }
}

/// Refuses a page of no items or more than `search::MAX_LIMIT`, or a
/// kind none of `kinds` has.
pub fn checked_filter<Kind: FeedKind + ?Sized>(
    filter: &FeedFilter,
    kinds: &[&Kind],
) -> Result<(), FieldErrors> {
    if filter.limit == 0 {
        return Err(FieldErrors::one("limit", "at least 1".to_string()));
    }
    search::checked_limit(filter.limit)?;
    if let Some(unknown) = filter
        .kinds
        .iter()
        .find(|name| !kinds.iter().any(|kind| kind.kind() == name.as_str()))
    {
        return Err(FieldErrors::one("kinds", format!("no kind {unknown}")));
    }
    Ok(())
}

/// A page of a feed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FeedPage {
    /// Newest first.
    pub rows: Vec<FeedItem>,
    /// How far the person had seen the feed; none before their first
    /// view.
    pub viewed_until: Option<DateTime<Utc>>,
    /// The cursor of the next page; none when this is the last.
    pub next: Option<Before>,
}

/// How many of a feed's items the person has not seen, up to
/// `UNSEEN_LIMIT`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedUnseen {
    pub count: u32,
}

/// The filter of the page an unseen count reads: the newest items, as
/// many as a count reaches.
pub fn unseen_filter() -> FeedFilter {
    FeedFilter {
        limit: UNSEEN_LIMIT,
        ..FeedFilter::default()
    }
}

/// The items of the feed's newest page after its marker, a group as one.
/// None before the person's first view: a first look is not a page of new
/// items.
pub fn unseen(page: &FeedPage) -> FeedUnseen {
    let count = page.rows.iter().filter(|row| row.unseen).count();
    FeedUnseen {
        count: u32::try_from(count)
            .unwrap_or(UNSEEN_LIMIT)
            .min(UNSEEN_LIMIT),
    }
}

#[derive(Debug, Error)]
pub enum FeedError {
    #[error("not a member of community {community_id}")]
    NotAMember { community_id: Uuid },
    #[error("{0}")]
    Invalid(FieldErrors),
    /// A kind's read failed.
    #[error("{0}")]
    Kind(TableError),
    #[error(transparent)]
    User(#[from] UserError),
    #[error(transparent)]
    OnlineRead(#[from] OnlineReadError),
    /// The remote backend failed, or answered what this error has no
    /// variant for.
    #[cfg(feature = "remote-backend")]
    #[error(transparent)]
    Backend(#[from] crate::services::backend::BackendError),
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
}

impl From<FieldErrors> for FeedError {
    fn from(errors: FieldErrors) -> FeedError {
        FeedError::Invalid(errors)
    }
}

/// The kinds the filter reads, split: those read from this deployment's
/// database, and the names of those a device asks the server for, its
/// online ones.
pub fn split<Kind: FeedKind + ?Sized>(
    kinds: Vec<&'static Kind>,
    filter: &FeedFilter,
    role: Role,
) -> (Vec<&'static Kind>, Vec<String>) {
    let (from_server, here): (Vec<_>, Vec<_>) = kinds
        .into_iter()
        .filter(|kind| filter.reads(kind.kind()))
        .partition(|kind| role == Role::Device && kind.online());
    let mut names: Vec<String> = from_server
        .iter()
        .map(|kind| kind.kind().to_string())
        .collect();
    names.sort();
    names.dedup();
    (here, names)
}

/// The names of the kinds whose items are grouped.
pub fn grouped_names<Kind: FeedKind + ?Sized>(kinds: &[&Kind]) -> Vec<&'static str> {
    kinds
        .iter()
        .filter(|kind| kind.grouped())
        .map(|kind| kind.kind())
        .collect()
}

/// The page read up to one more than its limit for each kind, so the
/// merge knows whether more follow.
pub fn limit_with_one_more(filter: &FeedFilter) -> usize {
    usize::try_from(filter.limit)
        .unwrap_or(usize::MAX)
        .saturating_add(1)
}

/// Each kind's rows as items, with who did each and where.
pub async fn items_with_users_and_communities(
    tx: &mut Transaction,
    rows: Vec<(&'static str, FeedRow)>,
) -> Result<Vec<FeedItem>, FeedError> {
    let mut user_ids: Vec<Uuid> = rows.iter().map(|(_, row)| row.user_id).collect();
    user_ids.sort();
    user_ids.dedup();
    let users = users::list_by_ids(tx, &user_ids).await?;
    let mut community_ids: Vec<Uuid> = rows.iter().map(|(_, row)| row.community_id).collect();
    community_ids.sort();
    community_ids.dedup();
    let communities = if community_ids.is_empty() {
        Vec::new()
    } else {
        app_communities::replication::list_by_ids(tx, &community_ids).await?
    };
    Ok(rows
        .into_iter()
        .map(|(kind, row)| FeedItem {
            kind: kind.to_string(),
            id: row.id,
            at: row.at,
            community_id: row.community_id,
            community_name: communities
                .iter()
                .find(|community| community.id == row.community_id)
                .map(|community| community.name.clone()),
            user: users.iter().find(|user| user.id == row.user_id).cloned(),
            about: row.about,
            fields: row.fields,
            grouped: Vec::new(),
            others_count: 0,
            unseen: false,
        })
        .collect())
}

/// The page of the rows read here and, on a device, the kinds asked of
/// the server at `path`, the feed's route: merged, newest first, and
/// grouped. Offline, or for a local user with no server, the page has
/// the rest.
pub async fn page(
    deployment: &Deployment,
    mut rows: Vec<FeedItem>,
    path: &str,
    from_server: Vec<String>,
    filter: &FeedFilter,
    grouped_kinds: &[&str],
    viewed_until: Option<DateTime<Utc>>,
) -> Result<FeedPage, FeedError> {
    let mut more_on_server = false;
    if !from_server.is_empty() {
        let asked = FeedFilter {
            kinds: from_server,
            ..filter.clone()
        };
        let path = format!("{path}?{}", query_string(&asked));
        match online_reads::get::<FeedPage>(deployment, &path).await {
            Ok(page) => {
                more_on_server = page.next.is_some();
                rows.extend(page.rows.into_iter().flat_map(FeedItem::ungrouped));
            }
            Err(OnlineReadError::NotConnected) => {}
            Err(error) => return Err(error.into()),
        }
    }
    let limit = usize::try_from(filter.limit).unwrap_or(usize::MAX);
    let (rows, next) = merged(rows, limit, more_on_server);
    let rows = grouped(rows, grouped_kinds)
        .into_iter()
        .map(|row| FeedItem {
            unseen: viewed_until.is_some_and(|viewed_until| row.at > viewed_until),
            ..row
        })
        .collect();
    Ok(FeedPage {
        rows,
        viewed_until,
        next,
    })
}

/// Each kind's newest items merged into one page of `limit`, newest
/// first, with the id breaking ties. Each kind read up to `limit + 1`,
/// so a page with more behind it has more than `limit` here;
/// `more_elsewhere` says a kind read elsewhere had more.
pub fn merged(
    mut rows: Vec<FeedItem>,
    limit: usize,
    more_elsewhere: bool,
) -> (Vec<FeedItem>, Option<Before>) {
    rows.sort_by(|a, b| b.at.cmp(&a.at).then(b.id.cmp(&a.id)));
    let more = rows.len() > limit || more_elsewhere;
    rows.truncate(limit);
    let next = if more {
        rows.last().map(FeedItem::before)
    } else {
        None
    };
    (rows, next)
}

/// A page's items with each run of a grouped kind's items about the
/// same thing as one: the newest, with the others in its `grouped`.
pub fn grouped(rows: Vec<FeedItem>, grouped_kinds: &[&str]) -> Vec<FeedItem> {
    let mut items: Vec<FeedItem> = Vec::new();
    for row in rows {
        let joins_last = items.last().is_some_and(|last| {
            last.kind == row.kind
                && grouped_kinds.contains(&row.kind.as_str())
                && row.about.is_some()
                && last.about.as_ref().map(|about| (&about.kind, about.id))
                    == row.about.as_ref().map(|about| (&about.kind, about.id))
        });
        match items.last_mut() {
            Some(last) if joins_last => last.grouped.push(row),
            _ => items.push(row),
        }
    }
    for item in &mut items {
        item.others_count = others_count(item);
    }
    items
}

/// The people besides the item's own among those grouped with it, each
/// counted once, one not held counted as one more.
fn others_count(item: &FeedItem) -> usize {
    let own_id = item.user.as_ref().map(|user| user.id);
    let mut other_ids: Vec<Option<Uuid>> = item
        .grouped
        .iter()
        .map(|grouped| grouped.user.as_ref().map(|user| user.id))
        .filter(|user_id| *user_id != own_id)
        .collect();
    other_ids.sort();
    other_ids.dedup();
    other_ids.len()
}

/// The query string of a page's filter, for a device asking the server.
pub fn query_string(filter: &FeedFilter) -> String {
    let mut parts = vec![format!("limit={}", filter.limit)];
    if !filter.kinds.is_empty() {
        parts.push(format!("kinds={}", filter.kinds.join(",")));
    }
    if let Some(before) = filter.before {
        let at = before
            .at
            .to_rfc3339_opts(chrono::SecondsFormat::Micros, true);
        parts.push(format!("before_at={at}"));
        parts.push(format!("before_id={}", before.id));
    }
    parts.join("&")
}

/// What the feeds' tests share: the server's feed routes as a device
/// reaches them, and test notes made at a time.
#[cfg(test)]
pub(crate) mod test_support {
    use async_trait::async_trait;
    use chrono::{DateTime, Utc};
    use serde_json::{Value, json};
    use uuid::Uuid;

    use crate::app::feeds::FeedFilter;
    use crate::app::{communities_feed, personal_feed, users};
    use crate::data::app_events::Event;
    use crate::data::app_users::User;
    use crate::deployment::Deployment;
    use crate::helpers::json;
    use crate::helpers::search::Before;
    use crate::services::web_server::OnlineRequests;
    use crate::sync::test_notes::{self, Note};
    use crate::sync::{self, SyncError};

    /// The server in this process with the feed routes a device reads,
    /// as the web server answers them.
    pub(crate) struct ServerWithFeedRoutes(pub(crate) Deployment);

    #[async_trait]
    impl OnlineRequests for ServerWithFeedRoutes {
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
            let malformed = |error: String| SyncError::Malformed(error);
            let (path, query) = path.split_once('?').unwrap_or((path, ""));
            let mut filter = FeedFilter::default();
            let mut before_at = None;
            let mut before_id = None;
            for pair in query.split('&').filter(|pair| !pair.is_empty()) {
                let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
                match name {
                    "limit" => filter.limit = value.parse().map_err(|_| malformed(pair.into()))?,
                    "kinds" => filter.kinds = value.split(',').map(str::to_string).collect(),
                    "before_at" => {
                        let at = DateTime::parse_from_rfc3339(value)
                            .map_err(|error| malformed(error.to_string()))?;
                        before_at = Some(at.with_timezone(&Utc));
                    }
                    "before_id" => {
                        let id =
                            Uuid::parse_str(value).map_err(|error| malformed(error.to_string()))?;
                        before_id = Some(id);
                    }
                    _ => return Err(malformed(pair.into())),
                }
            }
            filter.before = before_at.zip(before_id).map(|(at, id)| Before { at, id });
            let parts: Vec<&str> = path.trim_start_matches('/').split('/').collect();
            let page = match parts.as_slice() {
                ["api", "communities", community_id, "feed"] => {
                    let community_id = Uuid::parse_str(community_id)
                        .map_err(|error| malformed(error.to_string()))?;
                    communities_feed::get(server, &user, community_id, &filter).await
                }
                ["api", "users", "current", "feed"] => {
                    personal_feed::get(server, &user, &filter).await
                }
                _ => return Err(SyncError::Transport(format!("no route {path}"))),
            }
            .map_err(|error| SyncError::Refused(error.to_string()))?;
            serde_json::to_value(page).map_err(|error| malformed(error.to_string()))
        }
    }

    /// A note of the user's in the community, made at the time.
    pub(crate) async fn note_at(
        server: &Deployment,
        user: &User,
        community_id: Uuid,
        body: &str,
        at: DateTime<Utc>,
    ) -> Note {
        let event = Event::create(
            test_notes::TABLE,
            Uuid::now_v7(),
            json::object_fields(json!({ "body": body, "community_id": community_id })),
            at,
        );
        let answer = test_notes::apply_event(server, user, &event)
            .await
            .expect("answered");
        serde_json::from_value(answer.server.expect("its row").row).expect("a note")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;

    fn item(at: DateTime<Utc>, id: Uuid) -> FeedItem {
        FeedItem {
            kind: "note".to_string(),
            id,
            at,
            community_id: Uuid::nil(),
            community_name: None,
            user: None,
            about: None,
            fields: Map::new(),
            grouped: Vec::new(),
            others_count: 0,
            unseen: false,
        }
    }

    fn reaction_to(post_id: Uuid, at: DateTime<Utc>) -> FeedItem {
        FeedItem {
            kind: "reaction".to_string(),
            about: Some(FeedAbout {
                kind: "post".to_string(),
                id: post_id,
                label: None,
            }),
            ..item(at, Uuid::now_v7())
        }
    }

    fn ids(items: &[FeedItem]) -> Vec<Uuid> {
        items.iter().map(|item| item.id).collect()
    }

    fn by(user: &User, item: FeedItem) -> FeedItem {
        FeedItem {
            user: Some(user.clone()),
            ..item
        }
    }

    fn user_named(name: &str) -> User {
        let now = crate::deployment::now();
        User {
            id: Uuid::now_v7(),
            name: name.to_string(),
            inserted_at: now,
            updated_at: now,
            version: 1,
            global_sync_version: None,
            deleted_at: None,
            deleted_by_id: None,
            avatar_url: None,
        }
    }

    #[test]
    fn feeds_grouped_counts_each_other_person_once() {
        let now = crate::deployment::now();
        let roses = Uuid::now_v7();
        let at = |minutes| now - Duration::minutes(minutes);
        let (alice, bob) = (user_named("Alice"), user_named("Bob"));
        let rows = vec![
            by(&alice, reaction_to(roses, at(1))),
            by(&alice, reaction_to(roses, at(2))),
            by(&alice, reaction_to(roses, at(3))),
        ];
        let items = grouped(rows.clone(), &["reaction"]);
        assert_eq!(items[0].grouped.len(), 2);
        assert_eq!(items[0].others_count, 0, "one person's three reactions");

        let mut rows = rows;
        rows.push(by(&bob, reaction_to(roses, at(4))));
        rows.push(by(&bob, reaction_to(roses, at(5))));
        let items = grouped(rows.clone(), &["reaction"]);
        assert_eq!(items[0].others_count, 1, "Bob, once");
        let back: Vec<FeedItem> = items.into_iter().flat_map(FeedItem::ungrouped).collect();
        assert_eq!(back, rows, "ungrouped as read");
    }

    #[test]
    fn feeds_grouped_joins_a_run_of_a_grouped_kind_about_one_thing() {
        let now = crate::deployment::now();
        let (roses, tulips) = (Uuid::now_v7(), Uuid::now_v7());
        let at = |minutes| now - Duration::minutes(minutes);
        let rows = vec![
            reaction_to(roses, at(1)),
            reaction_to(roses, at(2)),
            reaction_to(roses, at(3)),
            reaction_to(tulips, at(4)),
            item(at(5), Uuid::now_v7()),
            reaction_to(tulips, at(6)),
        ];
        let items = grouped(rows.clone(), &["reaction"]);
        assert_eq!(items.len(), 4);
        assert_eq!(items[0].id, rows[0].id, "the newest leads");
        assert_eq!(ids(&items[0].grouped), ids(&rows[1..3]));
        assert!(items[1].grouped.is_empty(), "another post");
        assert!(items[3].grouped.is_empty(), "not next to the others");
        let back: Vec<FeedItem> = items.into_iter().flat_map(FeedItem::ungrouped).collect();
        assert_eq!(back, rows, "ungrouped as read");

        assert_eq!(grouped(rows.clone(), &[]), rows, "a kind not grouped");
        let notes = vec![item(at(1), Uuid::now_v7()), item(at(2), Uuid::now_v7())];
        assert_eq!(grouped(notes.clone(), &["note"]), notes, "about nothing");
    }

    #[test]
    fn feeds_unseen_counts_the_items_marked_unseen() {
        let now = crate::deployment::now();
        let rows: Vec<FeedItem> = [true, false, true]
            .into_iter()
            .map(|unseen| FeedItem {
                unseen,
                ..item(now, Uuid::now_v7())
            })
            .collect();
        let page = FeedPage {
            rows,
            viewed_until: Some(now),
            next: None,
        };
        assert_eq!(unseen(&page).count, 2);
    }

    #[test]
    fn feeds_item_with_nothing_grouped_serializes_without_the_field() {
        let row = item(crate::deployment::now(), Uuid::now_v7());
        let value = serde_json::to_value(&row).expect("json");
        assert!(value.get("grouped").is_none());
        let back: FeedItem = serde_json::from_value(value).expect("read back");
        assert_eq!(back, row);
    }

    #[test]
    fn feeds_merged_orders_newest_first_with_the_id_breaking_ties() {
        let now = crate::deployment::now();
        let (low, high) = {
            let a = Uuid::now_v7();
            let b = Uuid::now_v7();
            (a.min(b), a.max(b))
        };
        let older = item(now - Duration::minutes(1), Uuid::now_v7());
        let rows = vec![older.clone(), item(now, low), item(now, high)];
        let (page, next) = merged(rows, 2, false);
        assert_eq!(
            page.iter().map(|row| row.id).collect::<Vec<_>>(),
            vec![high, low]
        );
        assert_eq!(next, Some(Before { at: now, id: low }));

        let (page, next) = merged(vec![older.clone()], 2, false);
        assert_eq!(page.len(), 1);
        assert_eq!(next, None, "the last page");
        let (_, next) = merged(vec![older.clone()], 2, true);
        assert_eq!(next, Some(older.before()), "more read elsewhere");
    }

    #[test]
    fn feeds_checked_filter_refuses_no_items_too_many_or_an_unknown_kind() {
        let kinds = community_kinds();
        let mut filter = FeedFilter::default();
        assert!(checked_filter(&filter, &kinds).is_ok());
        filter.limit = 0;
        assert!(checked_filter(&filter, &kinds).is_err());
        filter.limit = search::MAX_LIMIT + 1;
        assert!(checked_filter(&filter, &kinds).is_err());
        filter.limit = DEFAULT_LIMIT;
        filter.kinds = vec!["note".to_string()];
        assert!(checked_filter(&filter, &kinds).is_ok());
        filter.kinds = vec!["poem".to_string()];
        assert!(checked_filter(&filter, &kinds).is_err());
    }

    #[test]
    fn feeds_query_string_carries_the_filter() {
        let at = DateTime::parse_from_rfc3339("2026-12-01T10:00:00.5Z")
            .expect("a time")
            .with_timezone(&Utc);
        let id = Uuid::nil();
        let filter = FeedFilter {
            before: Some(Before { at, id }),
            kinds: vec!["note".to_string()],
            limit: 20,
        };
        assert_eq!(
            query_string(&filter),
            format!("limit=20&kinds=note&before_at=2026-12-01T10:00:00.500000Z&before_id={id}")
        );
    }
}
