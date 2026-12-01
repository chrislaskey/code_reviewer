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

use crate::app::users::UserError;
use crate::data::app_users::User;
use crate::database::Transaction;
use crate::helpers::field_errors::FieldErrors;
use crate::helpers::search::{self, Before};
use crate::sync::online_reads::OnlineReadError;
use crate::sync::synced_table::TableError;

/// The items a page holds when the filter names no limit.
pub const DEFAULT_LIMIT: u32 = 50;

/// One kind of item in a community's feed, read from its resource's own
/// tables: a post put in the community, a reaction given there. Several
/// may share a name, as the reactions to two resources do.
#[async_trait]
pub trait CommunityFeedKind: Send + Sync {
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
    /// Who did it; none when the device does not hold them.
    pub user: Option<User>,
    pub about: Option<FeedAbout>,
    /// What else its kind tells.
    pub fields: Map<String, Value>,
    /// The items of its kind about the same thing just after it, newest
    /// first, shown with it, when its kind is grouped.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub grouped: Vec<FeedItem>,
}

impl FeedItem {
    /// The item and those grouped with it, each on its own.
    pub fn ungrouped(mut self) -> Vec<FeedItem> {
        let grouped = std::mem::take(&mut self.grouped);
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
pub fn checked_filter(
    filter: &FeedFilter,
    kinds: &[&'static dyn CommunityFeedKind],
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
    items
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
            user: None,
            about: None,
            fields: Map::new(),
            grouped: Vec::new(),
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
