//! Shared types and pure helpers for the opportunity repository.

use place_me_core::models::Opportunity;
use place_me_core::urls::canonicalize;

/// What a batch upsert did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UpsertOutcome {
    pub inserted: u64,
    pub updated: u64,
}

/// Builds an FTS5 MATCH expression from raw user input.
///
/// Every term is quoted, which makes FTS5 treat it as a literal string rather
/// than syntax. Without this, a search for `C++` or `data OR science` is a parse
/// error, and a search for `rust*` silently means something else.
pub fn fts_query(input: &str) -> String {
    let terms: Vec<String> = input
        .split(|c: char| !c.is_alphanumeric() && c != '+' && c != '#' && c != '.')
        .filter(|t| !t.is_empty())
        .map(|t| format!("\"{}\"", t.replace('"', "")))
        .collect();

    if terms.is_empty() {
        // A query of only punctuation would otherwise become an empty MATCH,
        // which FTS5 rejects with "fts5: syntax error".
        return "\"\"".to_string();
    }

    let last = terms.len() - 1;
    let mut parts: Vec<String> = Vec::with_capacity(terms.len());
    for (i, t) in terms.into_iter().enumerate() {
        if i == last {
            // Prefix-match the final term so search-as-you-type narrows.
            parts.push(format!("{t}*"));
        } else {
            parts.push(t);
        }
    }
    // Implicit AND: every term must appear, which is what a user expects from a
    // search box.
    parts.join(" ")
}

/// Canonicalizes an opportunity's URL before storage.
pub fn canonical_for(opp: &Opportunity) -> String {
    let c = canonicalize(&opp.url);
    if c.is_empty() {
        // A row with an empty canonical URL would collide with every other such
        // row under the unique index. Falling back to the raw URL keeps it
        // unique-ish and lets the rejects table record the real problem.
        opp.url.clone()
    } else {
        c
    }
}

/// What the tabs are labelled with. See `feed_counts`.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FeedCounts {
    /// `home + remote + elsewhere`, asserted by `the_bucket_counts_sum_to_the_total`.
    pub all: i64,
    pub home: i64,
    /// Pre-regions spelling of `home`, kept on the wire for clients
    /// built before home countries existed. Same number, under both
    /// keys; drop once no shipped client reads it.
    pub india: i64,
    pub remote: i64,
    pub elsewhere: i64,
    /// Pre-regions spelling of `elsewhere`; same reasoning as `india`.
    pub international: i64,
    /// Display label for the home bucket ("India", or the chosen
    /// region's label), so the tab reads "Home (Germany)" without the
    /// client re-deriving the country name.
    pub home_label: String,
    pub by_type: Vec<(String, u32)>,
    pub by_source: Vec<(String, u32)>,
    /// Per course preset, from the same sweep. See `place_me_core::courses`
    /// for why these used to be counted in the browser and what that cost.
    pub by_course: Vec<(String, u32)>,
    /// `MAX(last_success_at)` across ENABLED sources. Null until one succeeds.
    pub last_synced_at: Option<String>,
    pub enabled_sources: u32,
}
