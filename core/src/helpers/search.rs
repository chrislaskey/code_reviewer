//! What every resource's search shares, see `docs/design/search.md`: the
//! answer, a page of rows and how many pass in all; the most rows a page
//! holds; and the name match, one macro per database. Each resource keeps
//! its own filter and its own SQL.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::helpers::field_errors::FieldErrors;

/// The most rows one page of a search holds.
pub const MAX_LIMIT: u32 = 500;

/// A page of a search: how many rows pass the filter in all, and the
/// rows asked for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Found<Row> {
    pub total: u64,
    pub rows: Vec<Row>,
}

/// Where a page newest first starts: the rows before this time, and at
/// this time those before this id. A feed's cursor, see
/// `docs/design/feeds.md`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Before {
    pub at: DateTime<Utc>,
    pub id: Uuid,
}

/// Refuses a page of more than `MAX_LIMIT` rows.
pub fn checked_limit(limit: u32) -> Result<(), FieldErrors> {
    if limit > MAX_LIMIT {
        return Err(FieldErrors::one(
            "limit",
            format!("at most {MAX_LIMIT} at once"),
        ));
    }
    Ok(())
}

/// SQLite's condition that the column contains the parameter, in any
/// case of ASCII letters, with no wildcards: `instr` looks for the text
/// as it is.
macro_rules! name_contains_sqlite {
    ($column:literal, $parameter:literal) => {
        concat!("instr(lower(", $column, "), lower(", $parameter, ")) > 0")
    };
}
pub(crate) use name_contains_sqlite;

/// Postgres's condition that the column contains the parameter, in any
/// case, with no wildcards: `strpos` looks for the text as it is.
#[cfg(feature = "postgres")]
macro_rules! name_contains_postgres {
    ($column:literal, $parameter:literal) => {
        concat!("strpos(lower(", $column, "), lower(", $parameter, ")) > 0")
    };
}
#[cfg(feature = "postgres")]
pub(crate) use name_contains_postgres;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_checked_limit_refuses_over_the_maximum() {
        assert!(checked_limit(MAX_LIMIT).is_ok());
        assert_eq!(
            checked_limit(MAX_LIMIT + 1),
            Err(FieldErrors::one("limit", "at most 500 at once"))
        );
    }

    #[test]
    fn search_name_contains_is_the_same_condition_for_any_column() {
        assert_eq!(
            name_contains_sqlite!("name", "$2"),
            "instr(lower(name), lower($2)) > 0"
        );
    }
}
