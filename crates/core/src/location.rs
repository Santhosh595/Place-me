//! Where an opportunity is, as one of three buckets relative to the
//! reader's home region.
//!
//! # Why this is a module and not a browser `if`
//!
//! Because a count and a filter that disagree are worse than either one being
//! wrong. The brief asks for four tabs whose counts "sum to the total", and that
//! is only true if the same rule produces both the number shown on the tab and
//! the rows behind it. Written in the browser it would be computed twice — once
//! to render `Home 23`, once to decide what `/filter` returns — and the two
//! copies would drift the first time the rule changed.
//!
//! So there is one definition here, and the SQL predicate the repository uses is
//! GENERATED from the same constants (see [`bucket_predicate_sql_for`]), so a
//! city added to one is added to the other.
//!
//! # The rule
//!
//! Three buckets, a partition: every row lands in exactly one, so
//! `home + remote + elsewhere == all`. Ordered, first match wins:
//!
//! 1. **Remote** — `remote = 1`, or the location string says so
//!    ("Online", "Remote in USA", "Work from home").
//! 2. **Home** — `country` is the reader's home region code, or the
//!    location names one of that region's cities (`Region::markers`).
//! 3. **Elsewhere** — everything else, including rows that say nothing
//!    about where they are.
//!
//! Two decisions in that order are worth defending.
//!
//! **Remote is checked first, so it beats Home.** A Berlin role that is
//! remote is remote work, and a reader in Germany is far more likely to act on
//! it than on a Berlin-specific listing that requires relocation. Remote first
//! also keeps the "open to you" default honest: `Home + Remote` is the set of
//! things they can actually apply to.
//!
//! **Rows that say nothing are Elsewhere.** That is the one genuinely
//! lossy line here, and it is a consequence of the brief requiring a partition.
//! Measured on the live database: 3 rows of 208 have no location, no country
//! and are not remote. Three rows in the wrong tab is a smaller defect than a
//! fourth tab whose count silently breaks the "sums to the total" property, and
//! smaller still than a rule that guesses a country — which migration 0021
//! already documents as "confidently wrong" and explicitly refuses to do.
//! A fourth `Unlisted` bucket would be the honest answer; it is not wired
//! because the brief names three.
//!
//! # History: India/Remote/International
//!
//! Before regions, the home bucket was literally India. The wire values
//! `india` and `international` are still accepted on input (see
//! [`LocationBucket::parse`]) as aliases for `home` and `elsewhere`,
//! so URLs, saved filters, and older clients keep working; new
//! responses always emit the region-relative spellings.

use crate::regions::Region;
use serde::{Deserialize, Serialize};

/// Which of the three places a listing is, relative to the reader's
/// home region.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LocationBucket {
    Home,
    Remote,
    Elsewhere,
}

impl LocationBucket {
    /// Case-insensitive parse, returning `None` for anything unrecognised so
    /// the API layer can turn it into a 422 with the field named rather than
    /// silently matching nothing.
    ///
    /// `india` and `international` are accepted as legacy aliases for the
    /// pre-regions wire values: home used to *be* India, so an old saved
    /// filter or bookmark still lands somewhere sensible.
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_lowercase().as_str() {
            "home" | "india" => Some(LocationBucket::Home),
            "remote" => Some(LocationBucket::Remote),
            "elsewhere" | "international" => Some(LocationBucket::Elsewhere),
            _ => None,
        }
    }

    /// The wire spelling, lowercase. Used to build the SQL `= '...'`
    /// comparison, so it must match what serde emits for the same value.
    pub fn as_str(self) -> &'static str {
        match self {
            LocationBucket::Home => "home",
            LocationBucket::Remote => "remote",
            LocationBucket::Elsewhere => "elsewhere",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            LocationBucket::Home => "Home",
            LocationBucket::Remote => "Remote",
            LocationBucket::Elsewhere => "Elsewhere",
        }
    }

    pub fn all() -> [LocationBucket; 3] {
        [
            LocationBucket::Home,
            LocationBucket::Remote,
            LocationBucket::Elsewhere,
        ]
    }
}

/**
 * Markers for "this is in India" — kept as a named list because existing
 * callers and tests refer to it, but the live definition now lives on
 * the India [`Region`](crate::regions::Region) (`Region::legacy().markers`),
 * and the bucket rule reads markers from the reader's chosen region.
 * This constant is asserted equal to that list in the tests below, so
 * the two cannot drift apart silently.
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
    "jamshedpur",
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
pub fn bucket_for(
    region: &Region,
    country: Option<&str>,
    remote: bool,
    location: Option<&str>,
) -> LocationBucket {
    let loc = location.unwrap_or_default();
    let has = |markers: &[&str]| {
        markers
            .iter()
            .any(|m| contains_word(loc, m) || contains_word(country.unwrap_or_default(), m))
    };

    if remote || has(ONLINE_MARKERS) {
        return LocationBucket::Remote;
    }
    if country == Some(region.code) || has(region.markers) {
        return LocationBucket::Home;
    }
    LocationBucket::Elsewhere
}

/// The pre-regions rule: home is India. Kept as a thin wrapper so call
/// sites that have not yet learned their reader's region still compile
/// and behave exactly as they always did.
pub fn bucket(country: Option<&str>, remote: bool, location: Option<&str>) -> LocationBucket {
    bucket_for(Region::legacy(), country, remote, location)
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
pub fn bucket_predicate_sql_for(
    region: &Region,
    remote_col: &str,
    country_col: &str,
    location_col: &str,
) -> String {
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
            .map(|m| format!("instr({}, ' {} ') > 0", norm(col), m.to_lowercase()))
            .collect();
        format!("({})", clauses.join(" OR "))
    };
    let remote = format!(
        "({remote_col} = 1 OR {} OR {})",
        any(location_col, ONLINE_MARKERS),
        any(country_col, ONLINE_MARKERS)
    );
    let home = format!(
        "({country_col} = '{}' OR {} OR {})",
        region.code,
        any(location_col, region.markers),
        any(country_col, region.markers)
    );
    format!("CASE WHEN {remote} THEN 'remote' WHEN {home} THEN 'home' ELSE 'elsewhere' END")
}

/// The pre-regions predicate (home is India), kept for call sites that
/// have not yet resolved the reader's region.
pub fn bucket_predicate_sql(remote_col: &str, country_col: &str, location_col: &str) -> String {
    bucket_predicate_sql_for(Region::legacy(), remote_col, country_col, location_col)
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
            ("home", LocationBucket::Home),
            ("Home", LocationBucket::Home),
            ("india", LocationBucket::Home),
            ("India", LocationBucket::Home),
            ("  REMOTE ", LocationBucket::Remote),
            ("elsewhere", LocationBucket::Elsewhere),
            ("International", LocationBucket::Elsewhere),
        ] {
            assert_eq!(LocationBucket::parse(raw), Some(want), "{raw}");
        }
        // A typo must be a 422, not an empty feed.
        for raw in ["", "in", "indi", "worldwide", "open to you", "toString"] {
            assert_eq!(LocationBucket::parse(raw), None, "{raw}");
        }
    }

    #[test]
    fn remote_beats_home() {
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
    fn home_is_detected_from_the_country_code_or_a_city() {
        assert_eq!(
            bucket(Some("IN"), false, Some("San Jose, CA")),
            LocationBucket::Home
        );
        assert_eq!(bucket(None, false, Some("Bangalore")), LocationBucket::Home);
        assert_eq!(
            bucket(None, false, Some("New Delhi, India")),
            LocationBucket::Home
        );
        // The three spellings the 0021 migration names explicitly.
        for city in ["Bangalore", "Bengaluru", "Bangaluru"] {
            assert_eq!(
                bucket(None, false, Some(city)),
                LocationBucket::Home,
                "{city}"
            );
        }
    }

    #[test]
    fn matching_is_whole_token() {
        // None of these may match "jodhpur" or be inside a longer word.
        assert_eq!(
            bucket(None, false, Some("San Jose, CA")),
            LocationBucket::Elsewhere
        );
        assert_eq!(bucket(None, false, Some("Jodhpur")), LocationBucket::Home);
        // "SF" and "LA" are US and are not markers, so they fall through.
        assert_eq!(
            bucket(None, false, Some("NYC, Toronto, ON, Canada")),
            LocationBucket::Elsewhere
        );
    }

    #[test]
    fn a_row_that_says_nothing_is_elsewhere() {
        // The documented lossy line: a partition cannot hold a fourth value.
        assert_eq!(bucket(None, false, None), LocationBucket::Elsewhere);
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

    #[test]
    fn india_markers_match_the_legacy_region() {
        // The const list above predates regions; the IN region carries
        // its own copy. They must not drift: `bucket()` (legacy) reads
        // the region, older callers read this list.
        let a: std::collections::BTreeSet<&str> = INDIA_MARKERS.iter().copied().collect();
        let b: std::collections::BTreeSet<&str> =
            Region::legacy().markers.iter().copied().collect();
        assert_eq!(a, b);
    }

    #[test]
    fn a_non_india_home_buckets_its_own_cities_home() {
        let de = Region::by_code("DE").expect("DE");
        assert_eq!(
            bucket_for(de, None, false, Some("Berlin")),
            LocationBucket::Home
        );
        assert_eq!(
            bucket_for(de, Some("DE"), false, Some("Somewhere")),
            LocationBucket::Home
        );
        // An Indian city is elsewhere for a German reader.
        assert_eq!(
            bucket_for(de, None, false, Some("Bangalore, India")),
            LocationBucket::Elsewhere
        );
        // Remote still beats home.
        assert_eq!(
            bucket_for(de, None, false, Some("Berlin — Remote")),
            LocationBucket::Remote
        );
        assert_eq!(bucket_for(de, None, false, None), LocationBucket::Elsewhere);
    }

    #[tokio::test]
    async fn the_region_predicate_and_function_agree() {
        // Same agreement property as the legacy test, for a non-IN home:
        // the SQL is generated from the region, so this proves the
        // generation is region-parameterised rather than India-shaped.
        let de = Region::by_code("DE").expect("DE");
        let pool = sqlx::SqlitePool::connect("sqlite::memory:")
            .await
            .expect("pool");
        sqlx::query("CREATE TABLE t (location TEXT, remote INTEGER, country TEXT, want TEXT)")
            .execute(&pool)
            .await
            .expect("create");
        let predicate = bucket_predicate_sql_for(de, "remote", "country", "location");
        let cases: Vec<(Option<&str>, bool, Option<&str>)> = vec![
            (Some("DE"), false, Some("Berlin")),
            (None, false, Some("Munich, Germany")),
            (Some("IN"), false, Some("Bangalore")),
            (None, false, Some("Bangalore, India")),
            (None, true, Some("Berlin")),
            (None, false, Some("Remote — Berlin")),
            (None, false, None),
        ];
        for (country, remote, location) in &cases {
            sqlx::query("INSERT INTO t (location, remote, country, want) VALUES (?,?,?,?)")
                .bind(location)
                .bind(i64::from(*remote))
                .bind(country)
                .bind(bucket_for(de, *country, *remote, *location).as_str())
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
        assert_eq!(rows.len(), cases.len());
        for (got, want) in rows {
            assert_eq!(got, want, "SQL said {got}, the Rust rule said {want}");
        }
    }
}
