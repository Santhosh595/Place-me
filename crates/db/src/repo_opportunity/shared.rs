//! Constants, row mapping, cursor and SQL helpers shared by the
//! opportunity repository submodules. Moved verbatim; the facade
//! (`repo_opportunity.rs`) re-exports the public names.

use sqlx::Row;

use place_me_core::enums::*;
use place_me_core::ids::*;
use place_me_core::models::Opportunity;

use crate::error::Result;
use crate::row::*;

/// Columns every opportunity read needs, in one place so the mapping cannot
/// drift between queries.
pub const COLUMNS: &str = "id, type, title, organizer, url, canonical_url, deadline_at, \
                       starts_at, ends_at, location, remote, prize, eligibility, skills, \
                       source_id, external_id, status, relevance_score, verified, \
                       first_seen_at, last_seen_at, posted_at, country, raw";

/// Rows a human should see: neither demo nor QA data (A3).
///
/// One named predicate rather than the same condition typed at every call site,
/// because there are twenty-odd queries over these tables and a hand-audited
/// `AND is_seed = 0 AND is_test = 0` is exactly the kind of list that is right
/// on the day it is written and wrong three queries later.
///
/// Not exported into the wire type on purpose: `is_test` is a property of this
/// database's history, not something a client needs to see or set.
pub const REAL_ONLY: &str = "is_seed = 0 AND is_test = 0";

/// Maps a row to the domain type.
pub(super) fn map_opportunity(row: &sqlx::sqlite::SqliteRow) -> Result<Opportunity> {
    const E: &str = "opportunities";

    let type_ = decode(E, "type", &string(row, "type"), OpportunityType::parse)?;
    let status = decode(
        E,
        "status",
        &string(row, "status"),
        OpportunityStatus::parse,
    )?;
    let verified = decode(E, "verified", &string(row, "verified"), Verified::parse)?;

    let raw_json = opt_json(row, "raw");

    Ok(Opportunity {
        id: OpportunityId::parse(&row.get::<String, _>("id"))
            .unwrap_or_else(|_| OpportunityId::new()),
        r#type: type_,
        title: string(row, "title"),
        organizer: string(row, "organizer"),
        url: string(row, "url"),
        canonical_url: string(row, "canonical_url"),
        deadline_at: opt_instant(row, E, "deadline_at")?.map(wire_instant),
        starts_at: opt_instant(row, E, "starts_at")?.map(wire_instant),
        ends_at: opt_instant(row, E, "ends_at")?.map(wire_instant),
        location: opt_string(row, "location"),
        remote: flag(row, "remote"),
        prize: opt_string(row, "prize"),
        eligibility: opt_string(row, "eligibility"),
        skills: string_list(row, "skills"),
        source_id: source_id(row.get("source_id")),
        external_id: opt_string(row, "external_id"),
        status,
        relevance_score: opt_real(row, "relevance_score"),
        verified,
        first_seen_at: place_me_core::dates::to_wire(instant(row, E, "first_seen_at")?),
        last_seen_at: place_me_core::dates::to_wire(instant(row, E, "last_seen_at")?),
        posted_at: opt_string(row, "posted_at"),
        country: opt_string(row, "country"),
        raw: raw_json,
    })
}

/// Source id column to the domain type.
///
/// IDs are written by this code and constrained by the schema, so a parse failure
/// means corruption. Falling back to a fresh id keeps the read from panicking; the
/// row then simply fails to join to a source, which is visible, rather than
/// panicking inside a request.
pub(super) fn source_id(raw: String) -> SourceId {
    SourceId::parse(&raw).unwrap_or_else(|_| SourceId::new())
}

/// A decoded keyset cursor: the position of the last row of the previous page.
///
/// Carries three components because that is exactly the ORDER BY key. SQLite's
/// row-value comparison `(a, b, c) > (?, ?, ?)` is what makes the resume
/// condition a single index seek rather than a disjunction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Cursor {
    /// Whether the row was undated. Undated rows sort last.
    ///
    /// Encoded as a decimal `0`/`1` because it is compared against SQLite's
    /// `IS NULL` result, which is an integer and never NULL.
    pub(super) undated: bool,
    /// `deadline_at`/`ends_at`, or empty for an undated row.
    pub(super) sort_key: String,
    /// `posted_at` falling back to `first_seen_at` for an undated row, empty for
    /// a dated one.
    ///
    /// A second key because the undated tail is newest-first while the dated
    /// head is oldest-first, and the cursor has to reproduce exactly the ORDER BY
    /// it resumes from. Reusing `sort_key` for both makes the seek disagree with
    /// the sort, which is the classic way to skip rows silently.
    pub(super) undated_key: String,
    pub(super) id: String,
}

impl Cursor {
    /// Opaque to callers. `|` appears in neither component, so no escaping or
    /// base64 is needed — and keeping it readable means a cursor can be
    /// inspected in a log line when a page comes back empty.
    pub(super) fn encode(&self) -> String {
        format!(
            "{}|{}|{}|{}",
            i64::from(self.undated),
            self.sort_key,
            self.undated_key,
            self.id
        )
    }

    pub(super) fn decode(raw: &str) -> Option<Self> {
        let mut parts = raw.splitn(4, '|');
        let undated = parts.next()?;
        let sort_key = parts.next()?;
        let undated_key = parts.next()?;
        let id = parts.next()?;
        if id.is_empty() {
            return None;
        }
        Some(Self {
            undated: undated == "1",
            sort_key: sort_key.to_string(),
            undated_key: undated_key.to_string(),
            id: id.to_string(),
        })
    }
}

/// The cursor pointing just past `opp`.
pub(super) fn cursor_for(opp: &Opportunity) -> String {
    match opp.expiry_wire() {
        Some(key) => Cursor {
            undated: false,
            sort_key: key.to_string(),
            undated_key: String::new(),
            id: opp.id.to_string(),
        },
        None => Cursor {
            undated: true,
            sort_key: String::new(),
            // The same expression the ORDER BY uses, so seek and sort agree.
            undated_key: opp
                .posted_at
                .clone()
                .unwrap_or_else(|| opp.first_seen_at.clone()),
            id: opp.id.to_string(),
        },
    }
    .encode()
}

/// The column list with every name prefixed by `opportunities.`, for queries that
/// join against an FTS table whose columns have the same names.
pub(super) fn qualify_columns() -> String {
    qualify_columns_generic("opportunities", &COLUMNS.split(", ").collect::<Vec<_>>())
}

/// Qualifies each column with a table alias, for any FTS join.
///
/// FTS5 virtual tables expose their own `title`, `location` and `skills` columns,
/// so an unqualified name in a join is ambiguous and SQLite rejects the query.
pub fn qualify_columns_generic(table: &str, columns: &[&str]) -> String {
    columns
        .iter()
        .map(|c| format!("{table}.{}", c.trim()))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Escapes LIKE wildcards so a literal `%` or `_` in a search term matches itself.
pub(super) fn escape_like(term: &str) -> String {
    term.replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}

/// The reader's home region, read from the profile row.
///
/// `NULL` (not chosen yet) and an unknown legacy value both resolve to
/// the India region, which is exactly the pre-regions behaviour: home
/// *was* India. One read per listing/counts call; the profile row is a
/// singleton and this is not a per-row cost.
pub(super) async fn home_region(
    pool: &sqlx::SqlitePool,
) -> &'static place_me_core::regions::Region {
    let code: Option<String> = sqlx::query_scalar("SELECT home_country FROM profile WHERE id = 1")
        .fetch_optional(pool)
        .await
        .ok()
        .flatten()
        .flatten();
    code.as_deref()
        .and_then(place_me_core::regions::Region::by_code)
        .unwrap_or_else(place_me_core::regions::Region::legacy)
}
