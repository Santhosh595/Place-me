//! Opportunity repository.
//!
//! This is the hot path in PRD \u00a73 (`GET /opportunities`, p95 < 20 ms on 10k
//! rows), so two things are deliberate:
//!
//!  * **Keyset pagination, never `OFFSET`.** `LIMIT/OFFSET` makes the database
//!    walk and discard every skipped row, so page 500 costs 500x page 1 and the
//!    p99 blows up exactly when a user is scrolling. The cursor is the sort key
//!    itself, which also makes the index do the work.
//!  * **No `SELECT *` in a loop.** Every list query streams from a single
//!    statement; nothing loads a whole table to filter in Rust.
//!
//! Implementation is split by seam into submodules (shared row/cursor helpers,
//! lifecycle sweeps, feed reads, writes/upserts, trait adapters) — moved
//! verbatim, behaviour unchanged. This file is the public facade: it owns the
//! repository struct and re-exports every name callers already use.

mod counts;
mod feeds;
mod lifecycle;
mod reads;
mod shared;
mod trait_adapters;
mod types;
mod writes;

use sqlx::SqlitePool;

pub use shared::{qualify_columns_generic, COLUMNS, REAL_ONLY};
pub use trait_adapters::today_utc;
pub use types::{canonical_for, fts_query, FeedCounts, UpsertOutcome};

/// SQLite implementation of [`place_me_core::traits::OpportunityRepo`].
#[derive(Debug, Clone)]
pub struct SqliteOpportunityRepo {
    pub(super) pool: SqlitePool,
}

impl SqliteOpportunityRepo {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub fn pool(&self) -> &SqlitePool {
        &self.pool
    }
}

#[cfg(test)]
mod tests {
    use super::shared::Cursor;
    use super::*;
    use crate::pool::open_in_memory;
    use crate::row::wire_instant;
    use chrono::{NaiveDate, Utc};
    use place_me_core::enums::*;
    use place_me_core::ids::*;
    use place_me_core::models::{Opportunity, OpportunityFilter};
    use place_me_core::traits::OpportunityRepo;
    use place_me_core::urls::canonicalize;

    /// Builds a one-row-per-case `opportunities` table and returns the pool, so
    /// a test can ask SQL the same question the browser asks in TypeScript.
    ///
    /// The rows are INSERTed directly rather than through the repository: this
    /// is about the generated predicate, not about the write path, and going
    /// through `insert` would only add ways for the test to fail for the wrong
    /// reason.
    async fn raw_pool() -> SqlitePool {
        // `open_in_memory` runs the real migrations, so `opportunities` already
        // exists with its real columns and constraints. That is deliberate: a
        // test that builds its own simplified table is testing the simplified
        // table.
        open_in_memory().await.expect("in-memory db")
    }

    /// Inserts one fixture row.
    ///
    /// A plain `INSERT`, deliberately. This started as `INSERT OR IGNORE`, which
    /// SILENTLY dropped every row: `source_id` is NOT NULL with no default, the
    /// constraint fired, and the tests went on to assert against an empty table.
    /// The parity test passed for the wrong reason (0 = 0), and the "systems
    /// does not count everything" test failed on `0 < 0` — which is the only
    /// reason it was caught at all. An `OR IGNORE` in a fixture is a trapdoor
    /// under exactly the tests that need it to fail loudly.
    async fn seed(pool: &SqlitePool, title: &str, skills: &[&str]) {
        let json = format!(
            "[{}]",
            skills
                .iter()
                .map(|s| format!("\"{s}\""))
                .collect::<Vec<_>>()
                .join(",")
        );
        sqlx::query(
            "INSERT INTO opportunities
                (id, type, title, organizer, url, canonical_url, status, skills,
                 source_id, first_seen_at, last_seen_at)
             VALUES (?, 'internship', ?, 'Acme', ?, ?, 'active', ?,
                     'src-test', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
        )
        .bind(uuid::Uuid::new_v4().to_string())
        .bind(title)
        .bind(format!("https://example.test/{}", uuid::Uuid::new_v4()))
        .bind(format!("https://example.test/{}", uuid::Uuid::new_v4()))
        .bind(json)
        .execute(pool)
        .await
        .unwrap_or_else(|e| panic!("insert fixture row {title:?}: {e}"));
    }

    /// The rows chosen to break the SQL if it can be broken.
    ///
    /// Each one exists because it is a way the two rules could disagree:
    /// quoting (`go","rust` must not match across skills), case, the single
    /// letter `c`, an empty haystack, and punctuation that is meaningful in a
    /// title but not in a vocabulary.
    async fn parity_cases(pool: &SqlitePool) {
        seed(pool, "Backend Rust Intern", &["golang", "docker"]).await;
        seed(pool, "RUST uppercase title", &[]).await;
        seed(pool, "Cyber Security Analyst Intern", &[]).await;
        seed(pool, "Product Design Intern", &["figma"]).await;
        seed(pool, "", &[]).await;
        seed(pool, "Machine Learning Engineer", &["PyTorch", "NLP"]).await;
        seed(pool, "Data Platform Intern", &["kubernetes", "aws"]).await;
        seed(pool, "Embedded Firmware Intern", &["rtos", "c"]).await;
        seed(pool, "Go and Rust Backend", &["go", "rust"]).await;
        seed(pool, "Marketing Coordinator", &["seo"]).await;
        seed(pool, "Web / Full-stack Developer", &["react", "typescript"]).await;
        seed(pool, "Hardware Design Intern", &["vlsi", "verilog"]).await;
    }

    /// The reported bug, at the SQL boundary: a one-letter term inside ordinary
    /// words must count ZERO.
    ///
    /// The old `systems` preset carried `"c"`. Every row whose title contained
    /// the letter c matched it — measured at 50 of 50 loaded rows, which is how
    /// "Systems / Cloud" came to describe the whole feed. A length check on the
    /// term list (`no_preset_matches_on_a_single_letter`) stops that particular
    /// typo; this proves the MATCHER itself is safe, so the next short term
    /// someone adds cannot reintroduce it.
    ///
    /// The same fixtures cover `"go"` (Google) and `"r"` (React), because they
    /// are the same failure at two characters instead of one.
    #[tokio::test]
    async fn a_bare_letter_inside_ordinary_words_counts_zero() {
        let pool = raw_pool().await;
        for title in [
            "Computer Science Intern",
            "Career Fair Volunteer",
            "Cookie Marketing Intern",
            "Google Summer of Code",
            "React Developer",
            "Graduate Scheme",
        ] {
            seed(&pool, title, &[]).await;
        }
        // The control: a row where the word stands alone, so a zero cannot be
        // an artifact of a rule that never matches anything.
        seed(&pool, "C developer", &[]).await;

        let probe = place_me_core::courses::CoursePreset {
            id: "probe",
            label: "Probe",
            terms: &["c"],
        };
        let sql = format!(
            "SELECT COUNT(*) FROM opportunities WHERE {}",
            place_me_core::courses::matches_sql(&probe, "title", "skills")
        );
        let (n,): (i64,) = sqlx::query_as(&sql).fetch_one(&pool).await.expect("count");

        assert_eq!(
            n, 1,
            "a bare `c` matched {n} rows; only the standalone `C developer` is a word"
        );
    }

    /// The SQL the endpoint uses, and the Rust transcription of the browser's
    /// `contains` loop, must agree on every preset and every row.
    ///
    /// This is the whole reason the taxonomy moved into `core`. Two copies of a
    /// matching rule WILL drift — `check:forms` measured one palette under nine
    /// names — and the drift here would be a chip count that silently describes
    /// a different set of listings from the filter it sits next to.
    #[tokio::test]
    async fn course_counts_match_the_browser_rule() {
        let pool = raw_pool().await;
        parity_cases(&pool).await;

        let rows: Vec<(String, String, String)> =
            sqlx::query_as("SELECT title, skills, id FROM opportunities ORDER BY rowid")
                .fetch_all(&pool)
                .await
                .expect("read rows");
        // The fixtures must actually be in the table. Without this the whole
        // test compares 0 to 0 and passes — which is exactly what it did while
        // the fixture inserts were being silently ignored. A preset matching
        // nothing is legitimate (`cse-core` here), so the emptiness check has to
        // be on the TABLE, not on any one preset.
        assert_eq!(
            rows.len(),
            12,
            "expected 12 fixture rows, found {} -- a fixture insert is being swallowed",
            rows.len()
        );
        let any_match: i64 = rows
            .iter()
            .filter(|(title, skills, _)| {
                let list: Vec<String> =
                    serde_json::from_str::<Vec<String>>(skills).unwrap_or_default();
                place_me_core::courses::COURSE_PRESETS.iter().any(|p| {
                    place_me_core::courses::matches(
                        &place_me_core::courses::haystack(title, &list),
                        p,
                    )
                })
            })
            .count() as i64;
        assert!(
            any_match > 0,
            "no fixture row matches any preset, so the comparison would be vacuous"
        );

        for p in place_me_core::courses::COURSE_PRESETS {
            let sql = format!(
                "SELECT COUNT(*) FROM opportunities WHERE {}",
                place_me_core::courses::matches_sql(p, "title", "skills")
            );
            let from_sql: (i64,) = sqlx::query_as(&sql)
                .fetch_one(&pool)
                .await
                .expect("count via sql");

            let from_rust = rows
                .iter()
                .filter(|(title, skills, _)| {
                    let list: Vec<String> =
                        serde_json::from_str::<Vec<String>>(skills).unwrap_or_default();
                    place_me_core::courses::matches(
                        &place_me_core::courses::haystack(title, &list),
                        p,
                    )
                })
                .count() as i64;

            assert_eq!(
                from_sql.0, from_rust,
                "preset {}: SQL says {}, the browser's rule says {}",
                p.id, from_sql.0, from_rust
            );
        }
    }

    /// The fast form (a subquery exposing `hay`) and the self-contained form
    /// must agree.
    ///
    /// They are two implementations of one rule, and only one is used in
    /// production. The other exists so a caller can count without restructuring
    /// its query — which means it can rot silently. This is the check that
    /// stops that, and it runs on rows chosen to break it (quoting, case, the
    /// empty title, and the `c`-as-a-skill case).
    #[tokio::test]
    async fn the_fast_and_self_contained_course_sql_agree() {
        let pool = raw_pool().await;
        parity_cases(&pool).await;

        for p in place_me_core::courses::COURSE_PRESETS {
            let fast = format!(
                "SELECT COUNT(*) FROM ({}) WHERE {REAL_ONLY} AND {}",
                place_me_core::courses::haystack_select_prefix("title", "skills"),
                place_me_core::courses::matches_hay_sql(p),
            );
            let slow = format!(
                "SELECT COUNT(*) FROM opportunities WHERE {REAL_ONLY} AND {}",
                place_me_core::courses::matches_sql(p, "title", "skills")
            );
            let a: (i64,) = sqlx::query_as(&fast).fetch_one(&pool).await.expect("fast");
            let b: (i64,) = sqlx::query_as(&slow)
                .fetch_one(&pool)
                .await
                .expect("self-contained");
            assert_eq!(
                a.0, b.0,
                "preset {}: fast says {}, self-contained says {}",
                p.id, a.0, b.0
            );
        }
    }

    /// The subquery the fast count wraps must expose EVERY column.
    ///
    /// It selects `*` because the `WHERE` it feeds filters on `is_seed` and
    /// `is_test`. A prefix that exposed only `title` and `skills` made those
    /// predicates fail to resolve, the query errored, and `feed_counts`
    /// degraded to an empty course list — so the page looked fine and the
    /// counts were simply gone. This runs the real predicate against the real
    /// prefix, which is the only combination the endpoint uses.
    #[tokio::test]
    async fn the_fast_count_runs_the_real_feed_predicate() {
        let pool = raw_pool().await;
        parity_cases(&pool).await;
        // A seed row the real feed excludes.
        sqlx::query(
            "INSERT INTO opportunities
                (id, type, title, organizer, url, canonical_url, status, skills,
                 source_id, first_seen_at, last_seen_at, is_seed)
             VALUES ('seeded', 'internship', 'Rust Intern', 'Acme',
                     'https://example.test/seed', 'https://example.test/seed',
                     'active', '[\"rust\"]', 'src-test',
                     '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z', 1)",
        )
        .execute(&pool)
        .await
        .expect("insert seed row");

        let real = format!("{REAL_ONLY} AND status NOT IN ('archived', 'dismissed')");
        let prefix = place_me_core::courses::haystack_select_prefix("title", "skills");
        let m = place_me_core::courses::matches_hay_sql(
            place_me_core::courses::preset("systems").expect("systems"),
        );
        let sql = format!("SELECT COUNT(*) FROM ({prefix}) WHERE {real} AND {m}");
        let n: (i64,) = sqlx::query_as(&sql).fetch_one(&pool).await.expect("count");

        // The same count with the seed row REMOVED. Equality is the real
        // assertion: if `is_seed` had not been applied, the two would differ by
        // one, and asserting a literal would just encode today's fixture count.
        sqlx::query("DELETE FROM opportunities WHERE is_seed = 1")
            .execute(&pool)
            .await
            .expect("delete seed row");
        let after: (i64,) = sqlx::query_as(&sql)
            .fetch_one(&pool)
            .await
            .expect("count again");
        assert_eq!(
            n.0, after.0,
            "the seed row was counted: `is_seed` is not reaching the predicate through the prefix"
        );
        assert!(
            n.0 > 0,
            "nothing matched, so the equality above would hold vacuously"
        );
    }

    /// A row's skills are stored as a JSON array; a term must not be able to
    /// match ACROSS two of them.
    ///
    /// With `skills` left as `["go","rust"]`, the substring `go","r` is
    /// present in the column text. No term today is that string, but the shape
    /// of the bug is that a COUNT would come from a match that exists only
    /// because of a quoting character.
    #[tokio::test]
    async fn a_term_cannot_match_across_two_skills() {
        let pool = raw_pool().await;
        seed(&pool, "Backend", &["go", "rust"]).await;

        let probe = place_me_core::courses::CoursePreset {
            id: "probe",
            label: "Probe",
            terms: &["go\",\"r"],
        };
        let sql = format!(
            "SELECT COUNT(*) FROM opportunities WHERE {}",
            place_me_core::courses::matches_sql(&probe, "title", "skills")
        );
        let n: (i64,) = sqlx::query_as(&sql).fetch_one(&pool).await.expect("count");
        assert_eq!(n.0, 0, "a term matched across the JSON quoting");
    }

    /// `systems` used to carry the bare term `"c"`, which matched ANY text
    /// containing the letter c — so it counted nearly the entire feed.
    #[tokio::test]
    async fn the_systems_preset_does_not_count_every_row() {
        let pool = raw_pool().await;
        parity_cases(&pool).await;

        let p = place_me_core::courses::preset("systems").expect("systems");
        let sql = format!(
            "SELECT COUNT(*) FROM opportunities WHERE {}",
            place_me_core::courses::matches_sql(p, "title", "skills")
        );
        let n: (i64,) = sqlx::query_as(&sql).fetch_one(&pool).await.expect("count");
        let total: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM opportunities")
            .fetch_one(&pool)
            .await
            .expect("total");
        assert!(
            n.0 < total.0,
            "systems matched all {} rows — the single-letter term is back",
            total.0
        );
    }

    async fn repo() -> SqliteOpportunityRepo {
        let pool = open_in_memory().await.expect("in-memory db");
        SqliteOpportunityRepo::new(pool)
    }

    fn opp(
        title: &str,
        url: &str,
        deadline: Option<&str>,
        status: OpportunityStatus,
    ) -> Opportunity {
        opp_skills(title, url, deadline, status, "Rust")
    }

    fn opp_skills(
        title: &str,
        url: &str,
        deadline: Option<&str>,
        status: OpportunityStatus,
        skills: &str,
    ) -> Opportunity {
        Opportunity {
            id: OpportunityId::new(),
            r#type: OpportunityType::Internship,
            title: title.into(),
            organizer: "Acme".into(),
            url: url.into(),
            canonical_url: canonicalize(url),
            deadline_at: deadline.map(str::to_string),
            starts_at: None,
            ends_at: None,
            location: None,
            remote: false,
            prize: None,
            eligibility: None,
            skills: vec![skills.to_string()],
            source_id: SourceId::new(),
            external_id: None,
            status,
            relevance_score: Some(0.8),
            verified: Verified::Unverified,
            first_seen_at: wire_instant(Utc::now()),
            posted_at: None,
            country: None,
            last_seen_at: wire_instant(Utc::now()),
            raw: None,
        }
    }

    #[tokio::test]
    async fn roundtrips_an_opportunity() {
        let r = repo().await;
        let o = opp(
            "Internship",
            "https://a.com/1",
            Some("2030-01-01T00:00:00Z"),
            OpportunityStatus::Active,
        );
        let id = o.id;
        r.insert(&o).await.expect("insert");

        let back = r.get(id).await.expect("get");
        assert_eq!(back.title, "Internship");
        assert_eq!(back.skills, vec!["Rust"]);
        assert_eq!(back.status, OpportunityStatus::Active);
        assert_eq!(back.verified, Verified::Unverified);
        assert_eq!(back.relevance_score, Some(0.8));
    }

    #[tokio::test]
    async fn get_missing_is_not_found() {
        let r = repo().await;
        assert!(r.get(OpportunityId::new()).await.is_err());
    }

    /// A row the source stopped returning must retire -- this is the whole
    /// point, since `archive_expired_at` only catches rows carrying a deadline
    /// and a listing whose closing date was never published is invisible to it.
    #[tokio::test]
    async fn a_row_absent_past_the_grace_period_is_archived() {
        let r = repo().await;
        let src = SourceId::new();
        let mut o = opp(
            "Gone",
            "https://a.com/gone",
            None,
            OpportunityStatus::Active,
        );
        o.source_id = src;
        r.upsert_batch(&[o.clone()]).await.expect("seed");

        // Seen 30 days ago: inside a 90-day grace period, so it must survive.
        //
        // Stamped 30 days back rather than "now" on purpose. An earlier version
        // stamped it `now`, which passes whether or not a grace period exists
        // -- `last_seen_at < cutoff` is false either way when the two are
        // equal, so the assertion could not fail. The interesting row is one
        // that is genuinely a little stale, because that is the row a missing
        // grace period would wrongly retire.
        sqlx::query("UPDATE opportunities SET last_seen_at = ?")
            .bind(wire_instant(Utc::now() - chrono::Duration::days(30)))
            .execute(r.pool())
            .await
            .expect("backdate 30d");
        let n = r
            .archive_absent_at(&src, 90, Utc::now())
            .await
            .expect("recent");
        assert_eq!(n, 0, "a fresh sighting must not be retired");

        // Backdate it past the grace period.
        sqlx::query("UPDATE opportunities SET last_seen_at = ?")
            .bind(wire_instant(Utc::now() - chrono::Duration::days(200)))
            .execute(r.pool())
            .await
            .expect("backdate");

        let n = r
            .archive_absent_at(&src, 90, Utc::now())
            .await
            .expect("stale");
        assert_eq!(n, 1, "a 200-day-old sighting should retire");
        assert_eq!(
            r.get(o.id).await.expect("still there").status,
            OpportunityStatus::Archived
        );
    }

    /// One source going quiet must not take the others' listings with it.
    ///
    /// The archive is scoped to one source, and that scoping is the only thing
    /// separating a broken parser from a feed-wide data loss.
    #[tokio::test]
    async fn absence_is_scoped_to_one_source() {
        let r = repo().await;
        let quiet = SourceId::new();
        let loud = SourceId::new();

        let mut a = opp(
            "Quiet src",
            "https://a.com/q",
            None,
            OpportunityStatus::Active,
        );
        a.source_id = quiet;
        let mut b = opp(
            "Loud src",
            "https://a.com/l",
            None,
            OpportunityStatus::Active,
        );
        b.source_id = loud;
        r.upsert_batch(&[a.clone(), b.clone()]).await.expect("seed");

        sqlx::query("UPDATE opportunities SET last_seen_at = ?")
            .bind(wire_instant(Utc::now() - chrono::Duration::days(200)))
            .execute(r.pool())
            .await
            .expect("backdate");

        let n = r
            .archive_absent_at(&quiet, 90, Utc::now())
            .await
            .expect("run");
        assert_eq!(n, 1);
        assert_eq!(
            r.get(b.id).await.expect("still there").status,
            OpportunityStatus::Active,
            "another source's row was archived"
        );
    }

    /// Saving a listing is a statement that it should outlive the feed that
    /// found it, so `saved` survives absence the way `archived` does not.
    #[tokio::test]
    async fn a_saved_row_survives_absence() {
        let r = repo().await;
        let src = SourceId::new();
        let mut o = opp("Saved", "https://a.com/s", None, OpportunityStatus::Saved);
        o.source_id = src;
        r.upsert_batch(&[o.clone()]).await.expect("seed");

        sqlx::query("UPDATE opportunities SET last_seen_at = ?")
            .bind(wire_instant(Utc::now() - chrono::Duration::days(400)))
            .execute(r.pool())
            .await
            .expect("backdate");

        let n = r
            .archive_absent_at(&src, 90, Utc::now())
            .await
            .expect("run");
        assert_eq!(n, 0, "a saved row was retired by absence");
        assert_eq!(
            r.get(o.id).await.expect("still there").status,
            OpportunityStatus::Saved
        );
    }

    #[tokio::test]
    async fn expired_items_are_archived_and_leave_the_feed() {
        let r = repo().await;
        let past = opp(
            "Old",
            "https://a.com/old",
            Some("2020-01-01T00:00:00Z"),
            OpportunityStatus::Active,
        );
        let future = opp(
            "New",
            "https://a.com/new",
            Some("2030-01-01T00:00:00Z"),
            OpportunityStatus::Active,
        );
        r.upsert_batch(&[past.clone(), future.clone()])
            .await
            .expect("seed");

        let live = r.live(Utc::now(), 50).await.expect("live");
        assert_eq!(live.len(), 1, "only the future item is live");
        assert_eq!(live[0].title, "New");

        let archived = r.get(past.id).await.expect("get archived");
        assert_eq!(archived.status, OpportunityStatus::Archived);
    }

    #[tokio::test]
    async fn undated_items_are_routed_to_the_review_queue_not_the_live_feed() {
        let r = repo().await;
        let undated = opp(
            "Mystery",
            "https://a.com/x",
            None,
            OpportunityStatus::Active,
        );
        r.upsert_batch(std::slice::from_ref(&undated))
            .await
            .expect("seed");

        assert!(r.live(Utc::now(), 50).await.expect("live").is_empty());

        // An undated item is not "in limbo": `queue_undated` parks it so the
        // review screen can list it, and PATCHing a date moves it back to live.
        r.queue_undated().await.expect("queue");
        assert_eq!(
            r.get(undated.id).await.expect("get").status,
            OpportunityStatus::NeedsDate
        );

        let needs = r.needs_date(50).await.expect("needs_date");
        assert_eq!(needs.len(), 1);
        assert_eq!(needs[0].id, undated.id);

        // Supplying a date promotes it back into the live feed.
        let mut dated = r.get(undated.id).await.expect("get");
        dated.deadline_at = Some(wire_instant(Utc::now() + chrono::Duration::days(7)));
        dated.status = OpportunityStatus::Active;
        r.update(&dated).await.expect("update");

        let live = r.live(Utc::now(), 50).await.expect("live");
        assert_eq!(live.len(), 1, "a dated item returns to the feed");
        assert!(r.needs_date(50).await.expect("needs_date").is_empty());
    }

    #[tokio::test]
    async fn resyncing_updates_rather_than_duplicating() {
        let r = repo().await;
        let mut o = opp(
            "Event",
            "https://a.com/e",
            Some("2030-01-01T00:00:00Z"),
            OpportunityStatus::Active,
        );

        let first = r
            .upsert_batch(std::slice::from_ref(&o))
            .await
            .expect("first");
        assert_eq!(first.inserted, 1);
        assert_eq!(first.updated, 0);

        // Same canonical URL, richer data.
        o.title = "Event (renamed)".into();
        o.prize = Some("$10k".into());
        let second = r
            .upsert_batch(std::slice::from_ref(&o))
            .await
            .expect("second");
        assert_eq!(second.inserted, 0);
        assert_eq!(second.updated, 1);

        let back = r.get(o.id).await.expect("get");
        assert_eq!(back.title, "Event (renamed)");
        assert_eq!(back.prize.as_deref(), Some("$10k"));
    }

    #[tokio::test]
    async fn a_collector_cannot_resurrect_a_dismissed_item() {
        let r = repo().await;
        let mut o = opp(
            "Event",
            "https://a.com/e",
            Some("2030-01-01T00:00:00Z"),
            OpportunityStatus::Active,
        );
        r.insert(&o).await.expect("insert");

        o.status = OpportunityStatus::Dismissed;
        r.update(&o).await.expect("dismiss");

        // The next sync re-reports it as active.
        let mut refreshed = o.clone();
        refreshed.status = OpportunityStatus::Active;
        r.upsert_batch(&[refreshed]).await.expect("resync");

        let back = r.get(o.id).await.expect("get");
        assert_eq!(
            back.status,
            OpportunityStatus::Dismissed,
            "a collector must not undo a user decision"
        );
    }

    #[tokio::test]
    async fn a_later_sync_does_not_erase_a_known_deadline() {
        let r = repo().await;
        let dated = opp(
            "Event",
            "https://a.com/e",
            Some("2030-05-05T00:00:00Z"),
            OpportunityStatus::Active,
        );
        r.insert(&dated).await.expect("insert");

        // A source that no longer lists the date.
        let undated = opp("Event", "https://a.com/e", None, OpportunityStatus::Active);
        r.upsert_batch(&[undated]).await.expect("resync");

        let back = r.get(dated.id).await.expect("get");
        assert_eq!(
            back.deadline_at.as_deref(),
            Some("2030-05-05T00:00:00Z"),
            "COALESCE must keep the existing deadline"
        );
    }

    #[tokio::test]
    async fn list_paginates_with_a_keyset_cursor() {
        let r = repo().await;
        let mut batch = Vec::new();
        for i in 0..25 {
            batch.push(opp(
                &format!("Item {i:02}"),
                &format!("https://a.com/{i}"),
                Some(&format!("2030-01-{:02}T00:00:00Z", i + 1)),
                OpportunityStatus::Active,
            ));
        }
        r.upsert_batch(&batch).await.expect("seed");

        let filter = OpportunityFilter::default();
        let mut seen = Vec::new();
        let mut cursors = Vec::new();
        let mut cursor: Option<String> = None;
        // Bounded so a cursor bug cannot spin forever.
        for _ in 0..10 {
            let page = r.list(&filter, 10, cursor.as_deref()).await.expect("page");
            seen.extend(page.items.iter().map(|o| o.title.clone()));
            match page.next_cursor {
                Some(c) => {
                    // Each cursor must be new, or the pages are identical.
                    assert!(!cursors.contains(&c), "cursor repeated: {c}");
                    cursors.push(c.clone());
                    cursor = Some(c);
                }
                None => break,
            }
        }

        assert_eq!(seen.len(), 25, "every row exactly once, got {seen:?}");
        let mut sorted = seen.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted.len(), 25, "no duplicates across pages: {seen:?}");

        // And the pages must be in deadline order overall, which is what makes
        // the cursor sound.
        let deadlines: Vec<&str> = seen
            .iter()
            .map(|t| Box::leak(t.to_string().into_boxed_str()) as &str)
            .collect();
        assert!(
            deadlines.windows(2).all(|w| w[0] <= w[1]),
            "not sorted: {seen:?}"
        );
    }

    #[tokio::test]
    async fn an_undated_row_does_not_break_the_cursor() {
        // Undated rows sort after every dated row, so the cursor has to carry the
        // "is undated" component or paging across that boundary silently drops
        // the tail.
        let r = repo().await;
        r.upsert_batch(&[
            opp(
                "Dated",
                "https://a.com/1",
                Some("2030-01-01T00:00:00Z"),
                OpportunityStatus::Active,
            ),
            opp(
                "Dated2",
                "https://a.com/3",
                Some("2030-01-02T00:00:00Z"),
                OpportunityStatus::Active,
            ),
        ])
        .await
        .expect("seed");

        // A third row with no date, in the status the pipeline assigns.
        r.upsert_batch(&[opp(
            "Undated",
            "https://a.com/2",
            None,
            OpportunityStatus::NeedsDate,
        )])
        .await
        .expect("seed undated");

        let filter = OpportunityFilter {
            include_needs_date: Some(true),
            ..Default::default()
        };

        let mut seen = Vec::new();
        let mut cursor: Option<String> = None;
        for _ in 0..6 {
            let page = r.list(&filter, 1, cursor.as_deref()).await.expect("page");
            seen.extend(page.items.iter().map(|o| o.title.clone()));
            match page.next_cursor {
                Some(c) => cursor = Some(c),
                None => break,
            }
        }

        assert_eq!(
            seen.len(),
            3,
            "paging one row at a time must reach every row: {seen:?}"
        );
        assert_eq!(seen.last().map(String::as_str), Some("Undated"));
    }

    #[tokio::test]
    async fn cursor_round_trips_both_groups() {
        let dated = Cursor {
            undated: false,
            sort_key: "2030-01-01T00:00:00Z".into(),
            undated_key: String::new(),
            id: "75c91555-8589-4cef-b899-7e719046ad1c".into(),
        };
        assert_eq!(Cursor::decode(&dated.encode()), Some(dated.clone()));

        let undated = Cursor {
            undated: true,
            sort_key: String::new(),
            undated_key: "2026-01-01".into(),
            id: "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee".into(),
        };
        assert_eq!(Cursor::decode(&undated.encode()), Some(undated.clone()));

        // The flag is decimal, so it cannot collide with a `true`/`false` written
        // by a future caller.
        assert!(dated.encode().starts_with('0'));
        assert!(undated.encode().starts_with('1'));
    }

    #[tokio::test]
    async fn a_cursor_that_names_no_undated_row_never_jumps_to_the_tail() {
        // Regression guard: admitting the undated tail from every dated cursor
        // would page past dated rows entirely.
        let r = repo().await;
        r.upsert_batch(&[
            opp(
                "D1",
                "https://a.com/1",
                Some("2030-01-01T00:00:00Z"),
                OpportunityStatus::Active,
            ),
            opp(
                "D2",
                "https://a.com/2",
                Some("2030-01-02T00:00:00Z"),
                OpportunityStatus::Active,
            ),
            opp("U", "https://a.com/u", None, OpportunityStatus::NeedsDate),
        ])
        .await
        .expect("seed");

        let filter = OpportunityFilter {
            include_needs_date: Some(true),
            ..Default::default()
        };

        let page1 = r.list(&filter, 1, None).await.expect("page1");
        assert_eq!(page1.items[0].title, "D1");
        let cursor = page1.next_cursor.clone().expect("cursor");

        let page2 = r.list(&filter, 1, Some(&cursor)).await.expect("page2");
        assert_eq!(
            page2.items[0].title, "D2",
            "the second page must be the next dated row, not the undated tail"
        );
    }

    #[tokio::test]
    async fn a_malformed_cursor_is_rejected_rather_than_silently_restarting() {
        let r = repo().await;
        let err = r
            .list(&OpportunityFilter::default(), 10, Some("garbage"))
            .await
            .expect_err("must reject");
        assert!(err.to_string().contains("cursor"), "{err}");
    }

    // ---- A3: seed/test rows must be invisible to every human-facing read ----
    //
    // Deliberately one helper and one sweep rather than a test per method: the
    // failure mode being guarded against is a query site added later without
    // the filter, and a sweep makes a new leak fail the test that already exists.

    /// Flags a stored row as QA or demo data, the way the migration does.
    async fn flag(r: &SqliteOpportunityRepo, title: &str, column: &str) {
        assert!(
            ["is_seed", "is_test"].contains(&column),
            "refusing to set an unknown flag column"
        );
        let sql = format!("UPDATE opportunities SET {column} = 1 WHERE title = ?");
        sqlx::query(&sql)
            .bind(title)
            .execute(&r.pool)
            .await
            .expect("flag row");
    }

    /// Three real rows and two that must never be seen, then every read path.
    async fn seed_mixed_rows(r: &SqliteOpportunityRepo) {
        let dated = |t: &str, d: &str| {
            opp(
                t,
                &format!("https://a.com/{t}"),
                Some(d),
                OpportunityStatus::Active,
            )
        };
        r.upsert_batch(&[
            dated("Real1", "2030-01-01T00:00:00Z"),
            dated("Real2", "2030-02-01T00:00:00Z"),
            dated("Real3", "2030-03-01T00:00:00Z"),
            dated("QaRow", "2030-04-01T00:00:00Z"),
            dated("SeedRow", "2030-05-01T00:00:00Z"),
            // Undated, so the needs-date and undated paths have something to see.
            opp(
                "QaUndated",
                "https://a.com/qa-undated",
                None,
                OpportunityStatus::Active,
            ),
        ])
        .await
        .expect("seed");
        flag(r, "QaRow", "is_test").await;
        flag(r, "QaUndated", "is_test").await;
        flag(r, "SeedRow", "is_seed").await;
    }

    fn assert_no_demo_rows(rows: &[Opportunity], what: &str) {
        for o in rows {
            assert!(
                !o.title.starts_with("Qa") && !o.title.starts_with("Seed"),
                "{what} leaked a non-user row: {}",
                o.title
            );
        }
    }

    #[tokio::test]
    async fn a3_the_main_feed_hides_seed_and_test_rows() {
        let r = repo().await;
        seed_mixed_rows(&r).await;

        let page = r
            .list(&OpportunityFilter::default(), 50, None)
            .await
            .expect("list");
        assert_eq!(page.items.len(), 3, "only the three real rows");
        assert_no_demo_rows(&page.items, "list");

        let live = r.live(Utc::now(), 50).await.expect("live");
        assert_eq!(live.len(), 3, "live feed");

        assert_eq!(r.total().await.expect("total"), 3, "total badge");

        let counts = r.counts().await.expect("counts");
        let n: i64 = counts.iter().map(|(_, n)| n).sum();
        assert_eq!(n, 3, "status counts for /metrics");

        let deadlines = r.with_deadlines(50).await.expect("calendar");
        assert_eq!(deadlines.len(), 3, "calendar feed");
        assert_no_demo_rows(&deadlines, "with_deadlines");

        let closing = r
            .closing_soon(NaiveDate::from_ymd_opt(2029, 12, 25).unwrap(), 365)
            .await
            .expect("closing_soon");
        assert_eq!(closing.len(), 3, "closing-soon badge");
    }

    #[tokio::test]
    async fn a3_a_flagged_row_is_not_individually_fetchable() {
        let r = repo().await;
        seed_mixed_rows(&r).await;

        let id = r
            .list(&OpportunityFilter::default(), 50, None)
            .await
            .expect("list")
            .items
            .into_iter()
            .find(|o| o.title == "Real1")
            .expect("real row")
            .id;

        assert_eq!(
            r.get(id).await.expect("a real row must resolve").title,
            "Real1"
        );

        // A row hidden from every list must not be reachable by guessing its id,
        // or the filter is decoration rather than exclusion.
        let qa_id: String =
            sqlx::query_scalar("SELECT id FROM opportunities WHERE title = 'QaRow'")
                .fetch_one(&r.pool)
                .await
                .expect("qa id");
        let qa_id = OpportunityId::parse(&qa_id).expect("parse id");
        // `get` returns Result, so an absent row is an Err -- which is exactly
        // what the API layer turns into a 404.
        assert!(
            r.get(qa_id).await.is_err(),
            "a flagged row must 404 by id, not resolve on a known id"
        );
    }

    #[tokio::test]
    async fn a3_a_flagged_row_is_not_searchable() {
        let r = repo().await;
        seed_mixed_rows(&r).await;

        // The QA title is a real word, so this fails if the filter is absent.
        let hits = r.search("QaRow", 20).await.expect("search");
        assert!(hits.is_empty(), "search must not surface QA rows: {hits:?}");

        let real = r.search("Real", 20).await.expect("search real");
        assert_eq!(real.len(), 3, "search still finds real rows");

        let paged = r.search_page("QaRow", 20).await.expect("search_page");
        assert!(paged.is_empty(), "paged search must not surface QA rows");
    }

    #[tokio::test]
    async fn a3_undated_and_needs_date_paths_hide_flagged_rows() {
        let r = repo().await;
        seed_mixed_rows(&r).await;

        let undated = r.undated().await.expect("undated");
        assert!(
            !undated.iter().any(|o| o.title == "QaUndated"),
            "the undated sweep must not report a QA row"
        );

        r.queue_undated().await.expect("queue");
        let queued = r.needs_date(50).await.expect("needs_date");
        assert!(
            !queued.iter().any(|o| o.title == "QaUndated"),
            "a QA row must not sit in the user's review queue"
        );

        // It must not inflate the badge either.
        let flagged_needs_date: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM opportunities WHERE status = 'needs_date'")
                .fetch_one(&r.pool)
                .await
                .expect("raw count");
        assert_eq!(
            flagged_needs_date, 1,
            "the raw table does hold the QA row; only the query hides it"
        );
        assert_eq!(
            r.needs_date_count().await.expect("count"),
            0,
            "the review-queue badge counts real rows only"
        );
    }

    #[tokio::test]
    async fn a3_a_collector_sighting_clears_the_test_flag() {
        let r = repo().await;
        seed_mixed_rows(&r).await;

        // The upsert matches on canonical_url, so the collector re-finding this
        // URL updates the QA row in place rather than inserting a second one.
        // If the flag were not cleared it would stay invisible forever.
        r.upsert_batch(&[opp(
            "QaRow",
            "https://a.com/QaRow",
            Some("2030-04-01T00:00:00Z"),
            OpportunityStatus::Active,
        )])
        .await
        .expect("re-upsert");

        let rows: (i64, i64) =
            sqlx::query_as("SELECT is_test, is_seed FROM opportunities WHERE title = 'QaRow'")
                .fetch_one(&r.pool)
                .await
                .expect("row");
        assert_eq!(rows, (0, 0), "a genuine sighting promotes the row");

        let page = r
            .list(&OpportunityFilter::default(), 50, None)
            .await
            .expect("list");
        assert!(
            page.items.iter().any(|o| o.title == "QaRow"),
            "the promoted row is now visible"
        );
    }

    #[tokio::test]
    async fn a3_the_backup_export_still_contains_flagged_rows() {
        let r = repo().await;
        seed_mixed_rows(&r).await;

        // `all()` feeds the export, and a backup that silently drops rows is not a
        // backup. This is the one deliberate exception to the filter.
        let every = r.all(100).await.expect("all");
        assert_eq!(every.len(), 6, "export sees every stored row");
        assert!(
            every.iter().any(|o| o.title == "QaRow"),
            "the export must not lose flagged rows"
        );
    }

    #[tokio::test]
    async fn a3_default_rows_are_real_unless_flagged() {
        // The direction to be wrong in: an INSERT that does not name the column
        // must be treated as real data, never silently hidden.
        let r = repo().await;
        r.upsert_batch(&[opp(
            "Normal",
            "https://a.com/normal",
            Some("2030-01-01T00:00:00Z"),
            OpportunityStatus::Active,
        )])
        .await
        .expect("insert");

        let flags: (i64, i64) =
            sqlx::query_as("SELECT is_seed, is_test FROM opportunities WHERE title = 'Normal'")
                .fetch_one(&r.pool)
                .await
                .expect("row");
        assert_eq!(flags, (0, 0), "a normal insert is real data");

        assert_eq!(
            r.list(&OpportunityFilter::default(), 50, None)
                .await
                .expect("list")
                .items
                .len(),
            1
        );
    }

    #[tokio::test]
    async fn list_excludes_archived_by_default() {
        let r = repo().await;
        let mut a = opp(
            "Archived",
            "https://a.com/1",
            Some("2030-01-01T00:00:00Z"),
            OpportunityStatus::Active,
        );
        a.status = OpportunityStatus::Archived;
        r.upsert_batch(&[
            a,
            opp(
                "Live",
                "https://a.com/2",
                Some("2030-01-02T00:00:00Z"),
                OpportunityStatus::Active,
            ),
        ])
        .await
        .expect("seed");

        let page = r
            .list(&OpportunityFilter::default(), 50, None)
            .await
            .expect("page");
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].title, "Live");
    }

    #[tokio::test]
    async fn filters_narrow_the_listing() {
        let r = repo().await;
        let mut remote = opp(
            "Remote",
            "https://a.com/r",
            Some("2030-01-01T00:00:00Z"),
            OpportunityStatus::Active,
        );
        remote.remote = true;
        let onsite = opp(
            "Onsite",
            "https://a.com/o",
            Some("2030-01-02T00:00:00Z"),
            OpportunityStatus::Active,
        );
        r.upsert_batch(&[remote, onsite]).await.expect("seed");

        let filter = OpportunityFilter {
            remote_only: Some(true),
            ..Default::default()
        };
        let page = r.list(&filter, 50, None).await.expect("page");
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].title, "Remote");

        let filter = OpportunityFilter {
            r#type: Some(OpportunityType::Hackathon),
            ..Default::default()
        };
        assert!(r
            .list(&filter, 50, None)
            .await
            .expect("page")
            .items
            .is_empty());
    }

    #[tokio::test]
    async fn search_matches_titles_and_organizers() {
        let r = repo().await;
        r.upsert_batch(&[
            opp(
                "Rust Backend Intern",
                "https://a.com/1",
                Some("2030-01-01T00:00:00Z"),
                OpportunityStatus::Active,
            ),
            opp_skills(
                "Marketing Intern",
                "https://a.com/2",
                Some("2030-01-02T00:00:00Z"),
                OpportunityStatus::Active,
                "Marketing",
            ),
        ])
        .await
        .expect("seed");

        let hits = r.search("rust", 10).await.expect("search");
        assert_eq!(hits.len(), 1, "{hits:?}");
        assert_eq!(hits[0].title, "Rust Backend Intern");

        // Searching by organizer works too.
        let by_org = r.search("acme", 10).await.expect("search");
        assert_eq!(by_org.len(), 2, "{by_org:?}");

        // Archived rows are not searchable: search is a browsing surface, and an
        // expired listing resurfacing in results is confusing.
        let mut archived = opp(
            "Rust Archived Role",
            "https://a.com/3",
            Some("2020-01-01T00:00:00Z"),
            OpportunityStatus::Archived,
        );
        archived.status = OpportunityStatus::Archived;
        r.insert(&archived).await.expect("insert");
        assert!(r.search("archived", 10).await.expect("search").is_empty());
    }

    #[tokio::test]
    async fn fts_query_quotes_user_input() {
        // FTS5 operators in user input must not become syntax.
        assert_eq!(fts_query("rust"), "\"rust\"*");
        assert_eq!(fts_query("data science"), "\"data\" \"science\"*");
        assert_eq!(fts_query("C++"), "\"C++\"*");
        assert_eq!(fts_query("data OR science"), "\"data\" \"OR\" \"science\"*");
        assert_eq!(fts_query("*"), "\"\"");
        assert_eq!(fts_query("   "), "\"\"");
    }

    #[tokio::test]
    async fn search_survives_hostile_queries() {
        let r = repo().await;
        r.upsert_batch(&[opp(
            "C++ Systems Role",
            "https://a.com/1",
            Some("2030-01-01T00:00:00Z"),
            OpportunityStatus::Active,
        )])
        .await
        .expect("seed");

        // Each of these is a syntax error if the input is not quoted.
        for q in ["C++", "\"unbalanced", "NEAR(a b)", "a AND", "^", "*()"] {
            let _ = r.search(q, 10).await.unwrap_or_else(|e| {
                panic!("search({q:?}) should not error: {e}");
            });
        }
    }

    #[tokio::test]
    async fn verified_ok_survives_a_resync_reporting_dead() {
        let r = repo().await;
        let mut o = opp(
            "Event",
            "https://a.com/e",
            Some("2030-01-01T00:00:00Z"),
            OpportunityStatus::Active,
        );
        o.verified = Verified::Ok;
        r.insert(&o).await.expect("insert");

        let mut bad = o.clone();
        bad.verified = Verified::Dead;
        r.upsert_batch(&[bad]).await.expect("resync");

        assert_eq!(r.get(o.id).await.expect("get").verified, Verified::Ok);
    }

    #[tokio::test]
    async fn truth_checks_detect_inconsistent_rows() {
        let r = repo().await;
        // An expired row still marked active, as if archiving had not run.
        r.upsert_batch(&[opp(
            "Stale",
            "https://a.com/stale",
            Some("2020-01-01T00:00:00Z"),
            OpportunityStatus::Active,
        )])
        .await
        .expect("seed");

        let stale = r.expired_but_live(Utc::now()).await.expect("check");
        assert_eq!(stale.len(), 1, "the truth check must see the inconsistency");
    }

    #[tokio::test]
    async fn counts_group_by_status() {
        let r = repo().await;
        r.upsert_batch(&[
            opp(
                "A",
                "https://a.com/a",
                Some("2030-01-01T00:00:00Z"),
                OpportunityStatus::Active,
            ),
            opp(
                "B",
                "https://a.com/b",
                Some("2030-01-02T00:00:00Z"),
                OpportunityStatus::Active,
            ),
            opp("C", "https://a.com/c", None, OpportunityStatus::NeedsDate),
        ])
        .await
        .expect("seed");

        let counts = r.counts().await.expect("counts");
        let active = counts
            .iter()
            .find(|(s, _)| *s == OpportunityStatus::Active)
            .map(|(_, n)| *n)
            .unwrap_or(0);
        assert_eq!(active, 2);
    }

    /* ---------------------------------------------------- disabled sources */

    /// Seeds a `sources` row, because the sweep JOINs that table and the bug it
    /// fixes was a row surviving precisely because nothing consulted it.
    async fn seed_source(pool: &sqlx::SqlitePool, name: &str, enabled: bool) -> SourceId {
        let id = SourceId::new();
        sqlx::query(
            "INSERT INTO sources (id, type, name, enabled, schedule, config,
                                  created_at, updated_at)
             VALUES (?, 'scrape', ?, ?, '0 0 * * *', '{}', ?, ?)",
        )
        .bind(id.0.to_string())
        .bind(name)
        .bind(i64::from(enabled))
        .bind(wire_instant(Utc::now()))
        .bind(wire_instant(Utc::now()))
        .execute(pool)
        .await
        .expect("seed source");
        id
    }

    /// THE regression test. This is the defect that shipped: a source disabled,
    /// its rows still in the feed. Measured at 6 of 198 rows from Ashby boards,
    /// a source that had been off the whole time.
    #[tokio::test]
    async fn rows_from_a_disabled_source_leave_the_feed_and_stay_in_history() {
        let pool = open_in_memory().await.expect("in-memory db");
        let repo = SqliteOpportunityRepo::new(pool.clone());

        let off = seed_source(&pool, "Ashby boards", false).await;
        let on = seed_source(&pool, "SimplifyJobs", true).await;

        // A future deadline, because `live()` is not a status filter: an UNDATED
        // row is moved to `needs_date` by `queue_undated` and is not in the feed
        // for a different reason entirely. A test row with no date would have
        // passed for the wrong one.
        let future = (Utc::now() + chrono::Duration::days(14)).to_rfc3339();
        let mut from_off = opp(
            "stale listing",
            "https://ashby.co/x",
            Some(&future),
            OpportunityStatus::Active,
        );
        from_off.source_id = off;
        let mut from_on = opp(
            "live listing",
            "https://simplifyjobs.com/y",
            Some(&future),
            OpportunityStatus::Active,
        );
        from_on.source_id = on;
        repo.upsert_batch(&[from_off, from_on])
            .await
            .expect("insert");

        let archived = repo
            .archive_for_disabled_sources(Utc::now())
            .await
            .expect("sweep");
        assert_eq!(archived, 1, "exactly the disabled source's row is archived");

        // Hidden from the feed...
        let live = repo.live(Utc::now(), 100).await.expect("live");
        assert_eq!(live.len(), 1, "only the enabled source's row survives");
        assert_eq!(live[0].title, "live listing");

        // ...and KEPT, which is the half "archived" means and "deleted" does not.
        let all = repo.all(100).await.expect("all");
        assert_eq!(
            all.len(),
            2,
            "archiving must not delete: history keeps the row"
        );
        let archived_row = all
            .iter()
            .find(|o| o.title == "stale listing")
            .expect("the archived row is still readable");
        assert_eq!(archived_row.status, OpportunityStatus::Archived);
    }

    /// A `needs_date` row from an off source is archived too. This is the case
    /// the first version missed, and it is the one that was still visible in the
    /// feed after the fix shipped: 5 of Ashby's 6 rows went, and the 6th sat
    /// there because it was waiting for a date that could never arrive.
    #[tokio::test]
    async fn a_needs_date_row_from_a_disabled_source_is_archived_too() {
        let pool = open_in_memory().await.expect("in-memory db");
        let repo = SqliteOpportunityRepo::new(pool.clone());
        let off = seed_source(&pool, "off", false).await;
        let mut r = opp(
            "undated",
            "https://d.example/z",
            None,
            OpportunityStatus::NeedsDate,
        );
        r.source_id = off;
        repo.upsert_batch(&[r]).await.expect("insert");

        assert_eq!(
            repo.archive_for_disabled_sources(Utc::now()).await.unwrap(),
            1,
            "a needs_date row from a disabled source is unreachable, so it is archived"
        );
        assert_eq!(
            repo.all(100).await.unwrap()[0].status,
            OpportunityStatus::Archived
        );
    }

    /// Idempotent, because it runs on every read. A second pass must be a no-op
    /// rather than reporting rows forever.
    #[tokio::test]
    async fn the_disabled_source_sweep_is_idempotent() {
        let pool = open_in_memory().await.expect("in-memory db");
        let repo = SqliteOpportunityRepo::new(pool.clone());
        let off = seed_source(&pool, "off", false).await;
        let mut r = opp("x", "https://a.example/x", None, OpportunityStatus::Active);
        r.source_id = off;
        repo.upsert_batch(&[r]).await.expect("insert");

        assert_eq!(
            repo.archive_for_disabled_sources(Utc::now()).await.unwrap(),
            1
        );
        assert_eq!(
            repo.archive_for_disabled_sources(Utc::now()).await.unwrap(),
            0,
            "a second sweep must archive nothing"
        );
        assert_eq!(
            repo.all(100).await.unwrap().len(),
            1,
            "and still not delete"
        );
    }

    /// A reader's own decision outranks ours. `saved` survives its source being
    /// switched off, exactly as it survives expiry in `archive_absent_at`:
    /// saving a listing is a statement that it should outlive the feed.
    #[tokio::test]
    async fn a_saved_row_outlives_its_source_being_disabled() {
        let pool = open_in_memory().await.expect("in-memory db");
        let repo = SqliteOpportunityRepo::new(pool.clone());
        let off = seed_source(&pool, "off", false).await;
        let mut r = opp(
            "kept",
            "https://b.example/k",
            None,
            OpportunityStatus::Saved,
        );
        r.source_id = off;
        repo.upsert_batch(&[r]).await.expect("insert");

        assert_eq!(
            repo.archive_for_disabled_sources(Utc::now()).await.unwrap(),
            0
        );
        assert_eq!(
            repo.all(100).await.unwrap()[0].status,
            OpportunityStatus::Saved
        );
    }

    /// The AUTO-disable path must be covered too, not just a person patching
    /// `enabled`. The sweep is a JOIN rather than a hook precisely so both paths
    /// are covered; this asserts the property that makes that true.
    #[tokio::test]
    async fn auto_disabling_a_source_also_hides_its_rows() {
        let pool = open_in_memory().await.expect("in-memory db");
        let repo = SqliteOpportunityRepo::new(pool.clone());
        let id = seed_source(&pool, "flaky", true).await;
        let future = (Utc::now() + chrono::Duration::days(14)).to_rfc3339();
        let mut r = opp(
            "y",
            "https://c.example/y",
            Some(&future),
            OpportunityStatus::Active,
        );
        r.source_id = id;
        repo.upsert_batch(&[r]).await.expect("insert");

        // Asserted through `live_page`, not `live`, because `live_page` is the
        // path the API serves and the one that runs the sweeps. `live()` is a
        // raw status query and deliberately does not -- which is exactly why
        // this test goes through the page: "is the feed correct" is a question
        // about `live_page`, and asking `live()` would have asserted something
        // weaker while looking stronger.
        async fn page_len(repo: &SqliteOpportunityRepo) -> usize {
            repo.live_page(Default::default(), 10, None, Utc::now())
                .await
                .expect("page")
                .items
                .len()
        }

        assert_eq!(
            page_len(&repo).await,
            1,
            "the row is live while the source is on"
        );

        // The auto-disable writes `enabled = 0` directly -- it never goes near
        // the patch path a person uses, which is the case a hook would miss.
        sqlx::query("UPDATE sources SET enabled = 0 WHERE id = ?")
            .bind(id.0.to_string())
            .execute(&pool)
            .await
            .expect("auto-disable");

        assert_eq!(
            page_len(&repo).await,
            0,
            "and hidden once the source is off"
        );
    }

    /// THE property the brief asks for: the three tab counts sum to the total.
    ///
    /// Not arithmetic on a struct — an assertion that the SQL partition is
    /// actually a partition, over rows chosen to break it if it were not: one
    /// remote-in-India row (which must be `remote`, not `india`), one Indian
    /// city, one US city, one with nothing at all, and one row that belongs to a
    /// DISABLED source (which the sweep must have removed before counting).
    #[tokio::test]
    async fn the_bucket_counts_sum_to_the_total() {
        let pool = open_in_memory().await.expect("in-memory db");
        let repo = SqliteOpportunityRepo::new(pool.clone());
        let on = seed_source(&pool, "on", true).await;
        let off = seed_source(&pool, "off", false).await;
        let future = (Utc::now() + chrono::Duration::days(20)).to_rfc3339();

        let mut rows = Vec::new();
        let mut push = |title: &str,
                        url: &str,
                        remote: bool,
                        loc: Option<&str>,
                        country: Option<&str>,
                        sid: &SourceId| {
            let mut r = opp(title, url, Some(&future), OpportunityStatus::Active);
            r.remote = remote;
            r.location = loc.map(str::to_string);
            r.country = country.map(str::to_string);
            r.source_id = *sid;
            rows.push(r);
        };
        push(
            "remote in india",
            "https://a.example/1",
            true,
            Some("Bangalore"),
            Some("IN"),
            &on,
        );
        push(
            "plain india",
            "https://a.example/2",
            false,
            Some("Delhi"),
            None,
            &on,
        );
        push(
            "us",
            "https://a.example/3",
            false,
            Some("San Jose, CA"),
            None,
            &on,
        );
        push(
            "says nothing",
            "https://a.example/4",
            false,
            None,
            None,
            &on,
        );
        push(
            "from a disabled source",
            "https://a.example/5",
            false,
            Some("London, UK"),
            None,
            &off,
        );
        repo.upsert_batch(&rows).await.expect("insert");

        let c = repo.feed_counts(Utc::now()).await.expect("counts");

        assert_eq!(c.remote, 1, "remote beats home for a Bangalore remote role");
        // No home country chosen on this profile: home is the legacy
        // India region, so Delhi is Home and the legacy spellings carry
        // the same numbers.
        assert_eq!(c.home, 1, "Delhi");
        assert_eq!(c.india, c.home, "legacy alias mirrors home");
        // San Jose, PLUS the row that says nothing. Two, not one: the second is
        // the documented lossy line of the rule, and it is here so a future
        // change that quietly drops unknown locations has something to fail on.
        assert_eq!(c.elsewhere, 2);
        assert_eq!(
            c.international, c.elsewhere,
            "legacy alias mirrors elsewhere"
        );
        assert_eq!(c.home_label, "India");
        assert_eq!(
            c.all,
            c.home + c.remote + c.elsewhere,
            "the three tab counts must sum to the total"
        );
        assert_eq!(
            c.all, 4,
            "and the disabled source's row must not be counted"
        );
        assert_eq!(c.by_type.iter().map(|(_, n)| n).sum::<u32>(), 4);
        assert_eq!(c.by_source.len(), 1, "only the enabled source appears");
        assert_eq!(c.enabled_sources, 1);
    }

    /// With a home country chosen, Home follows the reader: Berlin is
    /// Home, Bangalore is Elsewhere, and the counts still partition.
    #[tokio::test]
    async fn home_counts_follow_the_chosen_country() {
        let pool = open_in_memory().await.expect("in-memory db");
        sqlx::query(
            "INSERT INTO profile (id, name, college, goals, target_roles, target_locations,
                                  remote_ok, timezone, home_country, graduation_year, created_at, updated_at)
             VALUES (1, '', '', '', '[]', '[]', 1, 'Europe/Berlin', 'DE', NULL, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
        )
        .execute(&pool)
        .await
        .expect("profile row");
        let repo = SqliteOpportunityRepo::new(pool.clone());
        let on = seed_source(&pool, "on", true).await;
        let future = (Utc::now() + chrono::Duration::days(20)).to_rfc3339();

        let mut rows = Vec::new();
        let mut push = |title: &str, url: &str, remote: bool, loc: Option<&str>, sid: &SourceId| {
            let mut r = opp(title, url, Some(&future), OpportunityStatus::Active);
            r.remote = remote;
            r.location = loc.map(str::to_string);
            r.source_id = *sid;
            rows.push(r);
        };
        push("berlin", "https://b.example/1", false, Some("Berlin"), &on);
        push(
            "bangalore",
            "https://b.example/2",
            false,
            Some("Bangalore, India"),
            &on,
        );
        push(
            "remote berlin",
            "https://b.example/3",
            true,
            Some("Berlin"),
            &on,
        );
        repo.upsert_batch(&rows).await.expect("insert");

        let c = repo.feed_counts(Utc::now()).await.expect("counts");
        assert_eq!(c.home, 1, "Berlin is home for a DE reader");
        assert_eq!(c.elsewhere, 1, "Bangalore is elsewhere");
        assert_eq!(c.remote, 1);
        assert_eq!(c.all, 3);
        assert_eq!(c.home_label, "Germany");
    }
}

#[cfg(test)]
mod export_tests {

    use super::*;
    use place_me_core::enums::{OpportunityStatus, OpportunityType, Verified};
    use place_me_core::ids::{OpportunityId, SourceId};
    use place_me_core::models::Opportunity;

    fn row(title: &str, status: OpportunityStatus) -> Opportunity {
        Opportunity {
            id: OpportunityId::new(),
            r#type: OpportunityType::Internship,
            title: title.into(),
            organizer: "Acme".into(),
            url: format!("https://acme.test/{}", slug(title)),
            canonical_url: format!("https://acme.test/{}", slug(title)),
            deadline_at: Some("2030-01-01T00:00:00Z".into()),
            starts_at: None,
            ends_at: None,
            location: None,
            remote: false,
            prize: None,
            eligibility: None,
            skills: vec!["Rust".into()],
            source_id: SourceId::new(),
            external_id: None,
            status,
            relevance_score: None,
            verified: Verified::Unverified,
            first_seen_at: "2026-10-01T00:00:00Z".into(),
            posted_at: None,
            country: None,
            last_seen_at: "2026-10-01T00:00:00Z".into(),
            raw: None,
        }
    }

    fn slug(title: &str) -> String {
        title.replace(' ', "-")
    }

    /// The export must include every status.
    ///
    /// Routing it through `live` or `search` would silently drop archived, saved and
    /// dismissed rows, and a backup that quietly loses rows is worse than no backup:
    /// the user would not find out until they needed the data.
    #[tokio::test]
    async fn the_export_returns_every_status() {
        let pool = crate::pool::open("sqlite::memory:", 1).await.expect("pool");
        let repo = SqliteOpportunityRepo::new(pool.clone());

        let rows: Vec<Opportunity> = [
            ("active one", OpportunityStatus::Active),
            ("archived one", OpportunityStatus::Archived),
            ("saved one", OpportunityStatus::Saved),
            ("dismissed one", OpportunityStatus::Dismissed),
            ("applied one", OpportunityStatus::Applied),
        ]
        .into_iter()
        .map(|(t, s)| row(t, s))
        .collect();

        repo.upsert_batch(&rows).await.expect("insert");

        let all = repo.all(100).await.expect("all");
        assert_eq!(all.len(), 5, "every row must be exported, got {all:#?}");

        // And confirm the status-filtered query would have dropped most of them,
        // which is the mistake this test exists to prevent.
        let live = repo.live(chrono::Utc::now(), 100).await.expect("live");
        assert!(
            live.len() < all.len(),
            "live() is status-filtered by design: {} of {}",
            live.len(),
            all.len()
        );
    }

    /// An empty table exports as an empty list, not an error.
    #[tokio::test]
    async fn the_export_of_an_empty_table_is_empty_not_an_error() {
        let pool = crate::pool::open("sqlite::memory:", 1).await.expect("pool");
        let all = SqliteOpportunityRepo::new(pool)
            .all(100)
            .await
            .expect("all");
        assert!(all.is_empty());
    }
}

#[cfg(test)]
mod undated_feed_tests {

    use super::*;
    use crate::pool::open;
    use place_me_core::enums::*;
    use place_me_core::ids::*;
    use place_me_core::models::{Opportunity, OpportunityFilter};
    use place_me_core::traits::OpportunityRepo;

    /// Self-contained on purpose: the existing helper module builds rows against
    /// a source that is not seeded, which is the very distinction these tests are
    /// about.
    /// Returns the pool and a source id.
    ///
    /// Source ids are UUIDs in this schema, so the test uses one rather than the
    /// type name -- `SourceId` refuses to parse "scrape", which is the schema
    /// doing its job rather than a test problem.
    async fn pool_with_source(kind: &str) -> (SqlitePool, String) {
        let pool = open("sqlite::memory:", 1).await.expect("pool");
        let id = "11111111-1111-4111-8111-111111111111";
        sqlx::query(
            "INSERT INTO sources (id, type, name, enabled, schedule, config, created_at, updated_at)
             VALUES (?, ?, ?, 1, '0 * * * *', '{}', '2026-01-01', '2026-01-01')",
        )
        .bind(id)
        .bind(kind.to_string())
        .bind(format!("Source {kind}"))
        .execute(&pool)
        .await
        .expect("seed source");
        (pool, id.to_string())
    }

    fn row(title: &str, url: &str, source: &str) -> Opportunity {
        Opportunity {
            id: OpportunityId::new(),
            r#type: OpportunityType::Internship,
            title: title.into(),
            organizer: "Acme".into(),
            url: url.into(),
            canonical_url: url.into(),
            deadline_at: None,
            starts_at: None,
            ends_at: None,
            location: None,
            remote: false,
            prize: None,
            eligibility: None,
            skills: Vec::new(),
            source_id: SourceId(source.parse().expect("uuid source id")),
            external_id: None,
            status: OpportunityStatus::Active,
            relevance_score: None,
            verified: Verified::Unverified,
            first_seen_at: "2026-01-01T00:00:00Z".into(),
            last_seen_at: "2026-01-01T00:00:00Z".into(),
            posted_at: None,
            country: None,
            raw: None,
        }
    }

    /// Undated rows a CONNECTOR fetched belong in the feed.
    ///
    /// This is the property the change rests on. SimplifyJobs publishes open
    /// listings and not one carries a deadline, so a feed that requires a
    /// deadline can only ever contain rows a human typed in -- which is exactly
    /// what the feed showed before.
    #[tokio::test]
    async fn undated_rows_from_a_connector_are_in_the_feed() {
        let (pool, sid) = pool_with_source("scrape").await;
        let repo = SqliteOpportunityRepo::new(pool.clone());
        repo.upsert_batch(&[row("Undated connector", "https://e.test/a", &sid)])
            .await
            .unwrap();

        let page = repo
            .list(&OpportunityFilter::default(), 50, None)
            .await
            .unwrap();
        assert!(
            page.items.iter().any(|o| o.title == "Undated connector"),
            "an undated row from a connector is missing from the feed"
        );
    }

    /// An undated row the READER added stays out.
    ///
    /// It belongs in the needs-a-date panel, which is where a date gets given.
    /// It is a different thing from a listing a source found, and merging them
    /// would put a reader's own note into a feed of other people's listings.
    #[tokio::test]
    async fn an_undated_row_the_reader_added_stays_out_of_the_feed() {
        let (pool, sid) = pool_with_source("import").await;
        let repo = SqliteOpportunityRepo::new(pool.clone());
        repo.upsert_batch(&[row("Undated manual", "https://e.test/b", &sid)])
            .await
            .unwrap();

        let page = repo
            .list(&OpportunityFilter::default(), 50, None)
            .await
            .unwrap();
        assert!(
            !page.items.iter().any(|o| o.title == "Undated manual"),
            "a hand-added undated row leaked into the live feed"
        );
    }

    /// Dated first by deadline, then undated newest-first.
    #[tokio::test]
    async fn the_feed_sorts_dated_before_undated_and_undated_newest_first() {
        let (pool, sid) = pool_with_source("scrape").await;
        let repo = SqliteOpportunityRepo::new(pool.clone());

        let mut far = row("Dated far", "https://e.test/c", &sid);
        far.deadline_at = Some("2030-06-01T00:00:00Z".into());
        let mut near = row("Dated near", "https://e.test/d", &sid);
        near.deadline_at = Some("2026-11-01T00:00:00Z".into());
        let mut undated_old = row("Undated old", "https://e.test/e", &sid);
        undated_old.posted_at = Some("2026-01-01".into());
        let mut undated_new = row("Undated new", "https://e.test/f", &sid);
        undated_new.posted_at = Some("2026-10-01".into());

        repo.upsert_batch(&[far, near, undated_old, undated_new])
            .await
            .unwrap();

        let page = repo
            .list(&OpportunityFilter::default(), 50, None)
            .await
            .unwrap();
        let order: Vec<&str> = page.items.iter().map(|o| o.title.as_str()).collect();
        let pos = |t: &str| order.iter().position(|x| *x == t).expect("in the feed");
        assert!(pos("Dated near") < pos("Dated far"), "dated: soonest first");
        assert!(
            pos("Dated far") < pos("Undated new"),
            "dated rows come before undated ones: {order:?}"
        );
        assert!(
            pos("Undated new") < pos("Undated old"),
            "the undated tail is newest first: {order:?}"
        );
    }
}
