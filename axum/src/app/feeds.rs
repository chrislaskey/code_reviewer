//! What the feeds' routes share: a page's filter in a URL's query, see
//! `app_core::app::feeds`.

use chrono::{DateTime, Utc};
use serde::Deserialize;
use uuid::Uuid;

use app_core::app::feeds::{self, FeedFilter};
use app_core::helpers::field_errors::FieldErrors;
use app_core::helpers::search::Before;

/// `FeedFilter` in a URL's query: its kinds joined by commas, as
/// `post,comment`, and its cursor as two fields.
#[derive(Deserialize)]
pub struct FeedQuery {
    #[serde(default)]
    pub kinds: String,
    pub limit: Option<u32>,
    pub before_at: Option<DateTime<Utc>>,
    pub before_id: Option<Uuid>,
}

impl TryFrom<FeedQuery> for FeedFilter {
    type Error = FieldErrors;

    fn try_from(query: FeedQuery) -> Result<FeedFilter, FieldErrors> {
        let kinds = query
            .kinds
            .split(',')
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_string)
            .collect();
        let before = match (query.before_at, query.before_id) {
            (Some(at), Some(id)) => Some(Before { at, id }),
            (None, None) => None,
            _ => {
                return Err(FieldErrors::one(
                    "before_at",
                    "the cursor needs both before_at and before_id".to_string(),
                ));
            }
        };
        Ok(FeedFilter {
            before,
            kinds,
            limit: query.limit.unwrap_or(feeds::DEFAULT_LIMIT),
        })
    }
}
