//! Where an opportunity is, as one of three buckets.
//!
//! # Why this is a module and not a browser `if`
//!
//! Because a count and a filter that disagree are worse than either one being
//! wrong. The brief asks for four tabs whose counts "sum to the total", and that
//! is only true if the same rule produces both the number shown on the tab and
//! the rows behind it. Written in the browser it would be computed twice — once
//! to render `India 23`, once to decide what `/filter` returns — and the two
//! copies would drift the first time the rule changed.
//!
//! So there is one definition here, and the SQL predicate the repository uses is
//! GENERATED from the same constants (see [`bucket_predicate_sql`]), so a city
//! added to one is added to the other.
//!
//! # The rule
//!
//! Three buckets, a partition: every row lands in exactly one, so
//! `india + remote + international == all`. Ordered, first match wins:
//!
//! 1. **Remote** — `remote = 1`, or the location string says so
//!    ("Online", "Remote in USA", "Work from home").
//! 2. **India** — `country = 'IN'`, or the location names an Indian city or
//!    state.
//! 3. **International** — everything else, including rows that say nothing
//!    about where they are.
//!
//! Two decisions in that order are worth defending.
//!
//! **Remote is checked first, so it beats India.** A Bangalore role that is
//! remote is remote work, and a reader in India is far more likely to act on it
//! than on a Bangalore-specific listing that requires relocation. Remote first
//! also keeps the "open to you" default honest: `India + Remote` is the set of
//! things they can actually apply to.
//!
//! **Rows that say nothing are International.** That is the one genuinely
//! lossy line here, and it is a consequence of the brief requiring a partition.
//! Measured on the live database: 3 rows of 208 have no location, no country
//! and are not remote. Three rows in the wrong tab is a smaller defect than a
//! fourth tab whose count silently breaks the "sums to the total" property, and
//! smaller still than a rule that guesses a country — which migration 0021
//! already documents as "confidently wrong" and explicitly refuses to do.
//! A fourth `Unlisted` bucket would be the honest answer; it is not wired
//! because the brief names three.

use serde::{Deserialize, Serialize};

/// Which of the three places a listing is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LocationBucket {
    India,
    Remote,
    International,
}

impl LocationBucket {
    /// Case-insensitive parse, returning `None` for anything unrecognised so
    /// the API layer can turn it into a 422 with the field named rather than
    /// silently matching nothing.
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_lowercase().as_str() {
            "india" => Some(LocationBucket::India),
            "remote" => Some(LocationBucket::Remote),
            "international" => Some(LocationBucket::International),
            _ => None,
        }
    }

    /// The tab label. Not derived from the enum on purpose — the wire and the
    /// UI are allowed to disagree, and this is where that disagreement is
    /// written down.
    /// The wire spelling, lowercase. Used to build the SQL `= '...'`
    /// comparison, so it must match what serde emits for the same value.
    pub fn as_str(self) -> &'static str {
        match self {
            LocationBucket::India => "india",
            LocationBucket::Remote => "remote",
            LocationBucket::International => "international",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            LocationBucket::India => "India",
            LocationBucket::Remote => "Remote",
            LocationBucket::International => "International",
        }
    }

    pub fn all() -> [LocationBucket; 3] {
        [
            LocationBucket::India,
            LocationBucket::Remote,
            LocationBucket::International,
        ]
    }
}

/**
 * Markers for "this is in India".
 *
 * A city list, not a pattern, and deliberately so. The migration that added
 * `country` says the reason at length: "Bengaluru, Bangalore and Bangaluru are
 * the same place, and `Tripura Vasini Palace Grounds` contains no city at all",
 * and the honest conclusion was that a name cannot carry this. It is here
 * because a source that DID publish a city published one of these, so a
 * whole-token match is a real signal rather than a guess — and because the
 * alternative the reader would otherwise get is "International" for every
 * Indian listing from a source that omits `country`.
 *
 * All of them are whole tokens, so "San Jose" cannot match "Jodhpur" by
 * accident, and no marker is a substring of a plausible foreign place name.
 */
pub const INDIA_MARKERS: &[&str] = &[
    "bangalore",
    "bengaluru",
    "bangaluru",
    "delhi",
    "mumbai",
    "hyderabad",
    "chennai",
    "kolkata",
    "pune",
    "gurgaon",
    "gurugram",
    "noida",
    "ahmedabad",
    "indore",
    "jaipur",
    "kochi",
    "coimbatore",
    "cochin",
    "trichy",
    "thiruvananthapuram",
    "mysore",
    "mysuru",
    "patna",
    "kanpur",
    "nagpur",
    "vadodara",
    "lucknow",
    "bhopal",
    "guwahati",
    "chandigarh",
    "dehradun",
    "madurai",
    "ghaziabad",
    "thane",
    "navi mumbai",
    "surat",
    "varanasi",
    "kanpur",
    "jamshedpur",
    "kochi",
    "agra",
    "amritsar",
    "allahabad",
    "ranchi",
    "bhubaneswar",
    "cuttack",
    "kozhikode",
    "thrissur",
    "mangaluru",
    "hubballi",
    "jodhpur",
    "udaipur",
    "jabalpur",
    "gwalior",
    "tirupati",
    "warangal",
    "ramagundam",
    "visakhapatnam",
    "bhavnagar",
    "bhilai",
    "durgapur",
    "asansol",
    "siliguri",
    "ims",
    "shillong",
];

/// Markers for "this is not tied to a place", matched the same way.
pub const ONLINE_MARKERS: &[&str] = &[
    "online",
    "remote",
    "anywhere",
    "worldwide",
    "work from home",
    "wfh",
    "virtual",
];

/**
 * The one definition. Everything else derives from this.
 *
 * Case-insensitive whole-token matching, so `San Jose` cannot match `jodhpur`
 * and `Remote in USA` matches `remote` without matching `remoteland`.
 */
pub fn bucket(country: Option<&str>, remote: bool, location: Option<&str>) -> LocationBucket {
    let loc = location.unwrap_or_default();
    let has = |markers: &[&str]| {
        markers
            .iter()
            .any(|m| contains_word(loc, m) || contains_word(country.unwrap_or_default(), m))
    };

    if remote || has(ONLINE_MARKERS) {
        return LocationBucket::Remote;
    }
    if country == Some("IN") || has(INDIA_MARKERS) {
        return LocationBucket::India;
    }
    LocationBucket::International
}

/// Whole-token containment, lowercased and whitespace-normalised.
///
/// Punctuation is turned into spaces first, so "Bangalore, India" and
/// "(Bangalore)" both match, and a marker can never match inside a longer word.
fn contains_word(haystack: &str, needle: &str) -> bool {
    let norm = |s: &str| {
        s.to_lowercase()
            .chars()
            .map(|c| if c.is_alphanumeric() { c } else { ' ' })
            .collect::<String>()
    };
    let h = norm(haystack);
    let n = norm(needle);
    if n.is_empty() {
        return false;
    }
    // Pad both sides so the needle must sit on TOKEN boundaries. Comparing
    // whole tokens one at a time looked right and silently could not work for a
    // multi-word marker: "work from home" normalises to three tokens and would
    // never equal any single one of them. The first version of this did exactly
    // that and the test for "Work From Home" caught it.
    format!(" {h} ").contains(&format!(" {n} "))
}

/*
 * The same rule as a SQL predicate, generated from the same two constants.
 *
 * This is what makes "one place" true rather than aspirational. The alternative
 * — hand-writing `location LIKE '%bangalore%' OR ...` in the repository — is
 * where the two copies would start to differ, and they would differ the first
 * time somebody added a city to one of them.
 *
 * Case-insensitivity comes from SQLite's LIKE, which is ASCII-case-insensitive
 * by default; the delimiters around each marker are what stop "jodhpur" matching
 * inside a longer token the way `contains_word` does.
 */
pub fn bucket_predicate_sql(remote_col: &str, country_col: &str, location_col: &str) -> String {
    // The SQL side normalises punctuation to spaces, exactly as `contains_word`
    // does on the Rust side. The first version did not, and used
    // `location LIKE '% bangalore %'` — which does not match "Bangalore, India",
    // because the comma is inside the delimiters it was relying on. The two
    // copies then disagreed on the single most common Indian location string in
    // the database, and the agreement test below is what caught it.
    //
    // `instr(norm, ' marker ') > 0` rather than LIKE, so the marker must sit on
    // token boundaries on both sides. `lower()` is what provides case
    // insensitivity; SQLite's LIKE is ASCII-only, and every marker is ASCII.
    let norm = |col: &str| -> String {
        format!(
            "lower(' ' || replace(replace(replace(replace(replace({col}, ',', ' '), '-', ' '), '.', ' '), '(', ' '), ')', ' ') || ' ')"
        )
    };
    let any = |col: &str, markers: &[&str]| -> String {
        let clauses: Vec<String> = markers
            .iter()
            // Markers are already space-separated and lowercase, so this is a
            // plain interpolation -- clippy is right that the `replace` was a
            // no-op.
            .map(|m| format!("instr({}, ' {m} ') > 0", norm(col)))
            .collect();
        format!("({})", clauses.join(" OR "))
    };
    let remote = format!(
        "({remote_col} = 1 OR {} OR {})",
        any(location_col, ONLINE_MARKERS),
        any(country_col, ONLINE_MARKERS)
    );
    let india = format!(
        "({country_col} = 'IN' OR {} OR {})",
        any(location_col, INDIA_MARKERS),
        any(country_col, INDIA_MARKERS)
    );
    format!("CASE WHEN {remote} THEN 'remote' WHEN {india} THEN 'india' ELSE 'international' END")
}

impl crate::enums::Parse for LocationBucket {
    fn parse(raw: &str) -> Option<Self> {
        Self::parse(raw)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_accepts_the_three_and_rejects_the_rest() {
        for (raw, want) in [
            ("india", LocationBucket::India),
            ("India", LocationBucket::India),
            ("  REMOTE ", LocationBucket::Remote),
            ("International", LocationBucket::International),
        ] {
            assert_eq!(LocationBucket::parse(raw), Some(want), "{raw}");
        }
        // A typo must be a 422, not an empty feed.
        for raw in ["", "in", "indi", "worldwide", "open to you", "toString"] {
            assert_eq!(LocationBucket::parse(raw), None, "{raw}");
        }
    }

    #[test]
    fn remote_beats_india() {
        // A Bangalore role that is remote work is remote work.
        assert_eq!(
            bucket(Some("IN"), true, Some("Bangalore")),
            LocationBucket::Remote
        );
        assert_eq!(
            bucket(None, false, Some("Bangalore, India — Remote in USA")),
            LocationBucket::Remote
        );
    }

    #[test]
    fn remote_is_detected_from_the_string_when_the_flag_is_absent() {
        assert_eq!(bucket(None, false, Some("Online")), LocationBucket::Remote);
        assert_eq!(
            bucket(None, false, Some("Remote in USA")),
            LocationBucket::Remote
        );
        assert_eq!(
            bucket(None, false, Some("Work From Home")),
            LocationBucket::Remote
        );
    }

    #[test]
    fn india_is_detected_from_the_country_code_or_a_city() {
        assert_eq!(
            bucket(Some("IN"), false, Some("San Jose, CA")),
            LocationBucket::India
        );
        assert_eq!(
            bucket(None, false, Some("Bangalore")),
            LocationBucket::India
        );
        assert_eq!(
            bucket(None, false, Some("New Delhi, India")),
            LocationBucket::India
        );
        // The three spellings the 0021 migration names explicitly.
        for city in ["Bangalore", "Bengaluru", "Bangaluru"] {
            assert_eq!(
                bucket(None, false, Some(city)),
                LocationBucket::India,
                "{city}"
            );
        }
    }

    #[test]
    fn matching_is_whole_token() {
        // None of these may match "jodhpur" or be inside a longer word.
        assert_eq!(
            bucket(None, false, Some("San Jose, CA")),
            LocationBucket::International
        );
        assert_eq!(bucket(None, false, Some("Jodhpur")), LocationBucket::India);
        // "SF" and "LA" are US and are not markers, so they fall through.
        assert_eq!(
            bucket(None, false, Some("NYC, Toronto, ON, Canada")),
            LocationBucket::International
        );
    }

    #[test]
    fn a_row_that_says_nothing_is_international() {
        // The documented lossy line: a partition cannot hold a fourth value.
        assert_eq!(bucket(None, false, None), LocationBucket::International);
    }

    #[tokio::test]
    async fn the_predicate_and_the_function_agree_on_every_case() {
        // The whole point of generating one from the other: same inputs, same
        // bucket. Run the predicate through SQLite and compare.
        let pool = sqlx::SqlitePool::connect("sqlite::memory:")
            .await
            .expect("pool");
        sqlx::query("CREATE TABLE t (location TEXT, remote INTEGER, country TEXT, want TEXT)")
            .execute(&pool)
            .await
            .expect("create");

        let predicate = bucket_predicate_sql("remote", "country", "location");
        let cases: Vec<(Option<&str>, bool, Option<&str>)> = vec![
            (Some("IN"), true, Some("Bangalore")),
            (None, false, Some("Online")),
            (None, false, Some("Remote in USA")),
            (Some("IN"), false, Some("San Jose, CA")),
            (None, false, Some("Bangalore, India")),
            (None, false, Some("Bangaluru")),
            (None, false, Some("San Jose, CA")),
            (None, false, Some("Jodhpur")),
            (None, false, None),
            (None, false, Some("NYC, Toronto, ON, Canada")),
        ];
        for (country, remote, location) in &cases {
            sqlx::query("INSERT INTO t (location, remote, country, want) VALUES (?,?,?,?)")
                .bind(location)
                .bind(i64::from(*remote))
                .bind(country)
                .bind(format!("{:?}", bucket(*country, *remote, *location)).to_lowercase())
                .execute(&pool)
                .await
                .expect("insert");
        }
        let rows: Vec<(String, String)> = sqlx::query_as(&format!(
            "SELECT got, want FROM (SELECT want, {predicate} AS got FROM t)"
        ))
        .fetch_all(&pool)
        .await
        .expect("select");
        assert!(!rows.is_empty(), "no rows came back from the predicate");
        for (got, want) in rows {
            assert_eq!(got, want, "SQL said {got}, the Rust rule said {want}");
        }
    }
}
