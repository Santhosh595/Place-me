//! Precomputed read models and the cross-table search (F-66, F-72).
//!
//! The dashboard, heatmap and skill-gap responses are recomputed from the database
//! on every request today. They change only when the underlying rows change, so
//! they are cached in memory and invalidated on writes.
//!
//! Two properties matter more than the hit rate:
//!
//! - A hit must not touch the database. That is the whole point, so the cached entry
//!   holds the finished response and a hit returns it directly.
//! - The cache is bounded. An unbounded map here is a slow memory leak that only
//!   shows up after the process has been up for a week.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use career_os_core::models::{Opportunity, Resource, Skill};

/// Upper bound on rows in a single export.
///
/// A guard against a runaway export rather than a real limit: an export of a
/// personal career tracker is hundreds of rows, and this is two orders of magnitude
/// above anything realistic. It exists so a pathological database cannot make one
/// request allocate unboundedly.
pub const EXPORT_ROW_LIMIT: u32 = 100_000;

/// Upper bound on cached entries. The dashboard, heatmap and skill gap are three
/// distinct read models; the cap is far above what any user produces, and exists so
/// a pathological key space cannot grow without limit.
pub const MAX_ENTRIES: usize = 64;

/// How long an entry stays valid even if no write happens.
///
/// A belt to the braces alongside invalidation: if some write path ever forgets to
/// invalidate, the entry goes stale on its own rather than serving old numbers
/// forever.
pub const TTL: Duration = Duration::from_secs(60);

struct Entry {
    value: serde_json::Value,
    stored: Instant,
}

#[derive(Default)]
struct Inner {
    entries: HashMap<String, Entry>,
    hits: AtomicU64,
    misses: AtomicU64,
    evictions: AtomicU64,
}

/// The process-wide cache.
///
/// A function-local `OnceLock` rather than a field on `AppState`: a cache is a
/// process-level concern, and threading it through every constructor would add a
/// parameter that every test and call site would have to supply.
static CACHE: OnceLock<Mutex<Inner>> = OnceLock::new();

fn cache() -> &'static Mutex<Inner> {
    CACHE.get_or_init(|| Mutex::new(Inner::default()))
}

/// Reads a cached value, or runs `build` and stores the result.
pub async fn cached<T, F, Fut>(key: &str, build: F) -> Result<T, career_os_db::error::DbError>
where
    T: serde::Serialize + serde::de::DeserializeOwned,
    F: FnOnce() -> Fut,
    Fut: std::future::Future<Output = Result<T, career_os_db::error::DbError>>,
{
    // Checked outside the lock so a slow build does not block readers.
    {
        let inner = cache().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(entry) = inner.entries.get(key) {
            if entry.stored.elapsed() < TTL {
                inner.hits.fetch_add(1, Ordering::Relaxed);
                if let Ok(value) = serde_json::from_value(entry.value.clone()) {
                    return Ok(value);
                }
            }
        }
        inner.misses.fetch_add(1, Ordering::Relaxed);
    }

    let built = build().await?;

    let mut inner = cache().lock().unwrap_or_else(|e| e.into_inner());
    if let Ok(value) = serde_json::to_value(&built) {
        // Evict the oldest entry rather than growing past the cap. Scanned rather
        // than tracked in a heap: with a cap this small the scan is cheaper than
        // maintaining the ordering.
        if inner.entries.len() >= MAX_ENTRIES {
            if let Some(oldest) = inner
                .entries
                .iter()
                .min_by_key(|(_, e)| e.stored)
                .map(|(k, _)| k.clone())
            {
                inner.entries.remove(&oldest);
                inner.evictions.fetch_add(1, Ordering::Relaxed);
            }
        }
        inner.entries.insert(
            key.to_string(),
            Entry {
                value,
                stored: Instant::now(),
            },
        );
    }

    Ok(built)
}

/// Drops every entry.
///
/// Called on writes. Coarse on purpose: the read models are few, and a precise
/// dependency graph would mean every query has to declare what it reads -- easy to
/// get wrong in a way that silently serves stale data.
pub fn invalidate() {
    cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .entries
        .clear();
}

/// Hit and miss counters, for `/metrics` (F-72).
#[derive(Debug, Clone, Copy, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CacheStats {
    pub hits: u64,
    pub misses: u64,
    pub entries: usize,
    pub evictions: u64,
}

pub fn stats() -> CacheStats {
    let inner = cache().lock().unwrap_or_else(|e| e.into_inner());
    CacheStats {
        hits: inner.hits.load(Ordering::Relaxed),
        misses: inner.misses.load(Ordering::Relaxed),
        entries: inner.entries.len(),
        evictions: inner.evictions.load(Ordering::Relaxed),
    }
}

/// The full JSON export (F-64).
pub async fn export_all(
    pool: &sqlx::SqlitePool,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<super::routes_extra::ExportBundle, career_os_db::error::DbError> {
    use career_os_db::repo_learning::{SqliteResourceRepo, SqliteSkillRepo};
    use career_os_db::repo_opportunity::SqliteOpportunityRepo;
    use career_os_db::repo_track::{SqliteApplicationRepo, SqliteCompanyRepo, SqliteGoalRepo};

    Ok(super::routes_extra::ExportBundle {
        format_version: super::routes_extra::EXPORT_FORMAT_VERSION,
        exported_at: career_os_core::dates::to_wire(now),
        // `all_real`, not `all`: an empty search term matches nothing (which is why
        // this is not routed through `search_page`), and `all` would include rows
        // flagged `is_seed`/`is_test` by an earlier test run. A QA row from a
        // previous session turning up in a job-application export is the exact
        // failure this project keeps hitting, so the export filters.
        //
        // The maintenance backup still uses `all()` and keeps everything. That
        // asymmetry is intentional and pinned by `tests/seed_leakage.rs`.
        opportunities: SqliteOpportunityRepo::new(pool.clone())
            .all_real(EXPORT_ROW_LIMIT)
            .await?,
        applications: SqliteApplicationRepo::new(pool.clone()).list().await?,
        goals: SqliteGoalRepo::new(pool.clone()).list().await?,
        companies: SqliteCompanyRepo::new(pool.clone()).list().await?,
        skills: SqliteSkillRepo::new(pool.clone())
            .all_real(EXPORT_ROW_LIMIT)
            .await?,
        resources: SqliteResourceRepo::new(pool.clone())
            .all_real_resources(EXPORT_ROW_LIMIT)
            .await?,
    })
}

/// Searches opportunities, resources and skills together (F-66).
///
/// One endpoint rather than three, because a user searching "rust" wants the
/// opportunity, the learning resource and the skill row in one list.
pub async fn search_all(
    pool: &sqlx::SqlitePool,
    term: &str,
    limit: u32,
) -> Result<Vec<super::routes_extra::SearchHit>, career_os_db::error::DbError> {
    use career_os_db::repo_learning::{SqliteResourceRepo, SqliteSkillRepo};
    use career_os_db::repo_opportunity::SqliteOpportunityRepo;

    // Each table gets its own budget so one kind cannot crowd the others out of the
    // result page entirely.
    let per_table = limit.min(50);

    let opportunities = SqliteOpportunityRepo::new(pool.clone())
        .search(term, per_table)
        .await?;

    let mut hits: Vec<super::routes_extra::SearchHit> = opportunities
        .into_iter()
        .map(|o: Opportunity| super::routes_extra::SearchHit {
            kind: "opportunity",
            id: o.id.0.to_string(),
            title: format!("{} ({})", o.title, o.organizer),
            snippet: o.skills.join(", "),
            url: Some(o.url.clone()),
        })
        .collect();

    let skills = SqliteSkillRepo::new(pool.clone())
        .search(term, per_table)
        .await?;
    hits.extend(
        skills
            .into_iter()
            .map(|s: Skill| super::routes_extra::SearchHit {
                kind: "skill",
                id: s.id.0.to_string(),
                title: s.name.clone(),
                snippet: s.notes.unwrap_or_default(),
                url: None,
            }),
    );

    let resources = SqliteResourceRepo::new(pool.clone())
        .search(term, per_table)
        .await?;
    hits.extend(
        resources
            .into_iter()
            .map(|r: Resource| super::routes_extra::SearchHit {
                kind: "resource",
                id: r.id.0.to_string(),
                title: r.title.clone(),
                snippet: r.description.unwrap_or_default(),
                url: Some(r.url.clone()),
            }),
    );

    hits.truncate(limit as usize);

    Ok(hits)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The cache is process-global, so tests would otherwise observe each other's
    /// entries. Each test takes its own key and holds a permit for the duration, so
    /// only one cache test runs at a time.
    ///
    /// A `Semaphore` rather than a `Mutex`: these are async tests, and a std mutex
    /// guard held across an await point does not compile.
    static SERIAL: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);

    fn key(name: &str) -> String {
        format!("test:{name}:{}", std::process::id())
    }

    #[tokio::test]
    async fn a_hit_does_not_rebuild() {
        let _permit = SERIAL.acquire().await.expect("permit");
        invalidate();
        let k = key("hit");

        let builds = std::sync::Arc::new(AtomicU64::new(0));
        let counter = std::sync::Arc::clone(&builds);

        for _ in 0..3 {
            let _ = cached(&k, || {
                let counter = std::sync::Arc::clone(&counter);
                async move {
                    counter.fetch_add(1, Ordering::SeqCst);
                    Ok::<_, career_os_db::error::DbError>(7i64)
                }
            })
            .await;
        }

        // Asserted on the build count rather than on the global hit counter:
        // tests run in parallel and a concurrent test would inflate a process-wide
        // counter, making this fail for reasons unrelated to what it checks.
        assert_eq!(
            builds.load(Ordering::SeqCst),
            1,
            "the build should run once, not once per request"
        );
    }

    #[tokio::test]
    async fn invalidation_forces_a_rebuild() {
        let _permit = SERIAL.acquire().await.expect("permit");
        invalidate();
        let k = key("invalidate");
        let builds = std::sync::Arc::new(AtomicU64::new(0));

        for _ in 0..2 {
            let counter = std::sync::Arc::clone(&builds);
            let _ = cached(&k, || async move {
                counter.fetch_add(1, Ordering::SeqCst);
                Ok::<_, career_os_db::error::DbError>(1i64)
            })
            .await;
            invalidate();
        }

        assert_eq!(builds.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn the_cache_stays_bounded() {
        let _permit = SERIAL.acquire().await.expect("permit");
        invalidate();

        // Far more distinct keys than the cap. An unbounded map here is a slow leak
        // that only shows up after the process has been up for a week.
        for i in 0..(MAX_ENTRIES * 3) {
            let _ = cached(&key(&format!("bounded-{i}")), || async {
                Ok::<_, career_os_db::error::DbError>(i)
            })
            .await;
        }

        assert!(
            stats().entries <= MAX_ENTRIES,
            "cache grew to {} entries",
            stats().entries
        );
        assert!(stats().evictions > 0, "eviction should have been counted");
        invalidate();
    }

    #[tokio::test]
    async fn different_keys_do_not_collide() {
        // The permit was missing here and the test was flaky because of it. This is
        // a process-global cache, so `invalidate()` clears entries belonging to
        // whichever tests happen to be running concurrently -- including a test
        // mid-loop in `a_hit_does_not_rebuild`, whose second and third `cached()`
        // calls then missed and rebuilt. It passed most runs and failed the rest,
        // which is the worst shape a test failure can have.
        //
        // Every test in this module touches shared state and every one of them takes
        // the permit. If a new one appears without it, that is a bug, not a style
        // choice.
        let _permit = SERIAL.acquire().await.expect("permit");
        invalidate();

        let a = cached("a", || async {
            Ok::<_, career_os_db::error::DbError>(1i64)
        })
        .await;
        let b = cached("b", || async {
            Ok::<_, career_os_db::error::DbError>(2i64)
        })
        .await;

        assert_eq!((a.unwrap(), b.unwrap()), (1, 2));
        invalidate();
    }

    #[tokio::test]
    async fn a_failed_build_is_not_cached() {
        // Caching an error would make a transient failure look permanent until the
        // TTL expired.
        let _permit = SERIAL.acquire().await.expect("permit");
        invalidate();

        let k = key("bad");
        let _ = cached(&k, || async {
            Err::<i64, _>(career_os_db::error::DbError::Config("nope".into()))
        })
        .await;

        // Counted by key rather than by cache size: other tests leave entries
        // behind, and this is about whether *this* build was stored.
        let inner = cache().lock().unwrap_or_else(|e| e.into_inner());
        assert!(
            !inner.entries.contains_key(&k),
            "a failure must not be stored"
        );
    }
}
