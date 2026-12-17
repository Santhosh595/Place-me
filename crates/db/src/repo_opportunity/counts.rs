//! Extracted verbatim from `repo_opportunity.rs` (same impl block, split
//! only for navigability; behaviour unchanged).

use chrono::{DateTime, Utc};

use crate::error::Result;

use super::shared::REAL_ONLY;
use super::types::FeedCounts;
use super::SqliteOpportunityRepo;

impl SqliteOpportunityRepo {
    /**
     * The numbers the /opportunities tabs are labelled with, in one round trip.
     *
     * Counts are per bucket, per type and per source, and they are all computed
     * from the SAME rows the feed is built from -- the default listing, after
     * the sweeps -- rather than from a separate "stats" query that could drift.
     *
     * The bucket predicate is the generated one, for the same reason the filter
     * uses it: the number on the Home tab and the rows behind it come from
     * one rule, so "the counts sum to the total" is a property rather than a
     * hope.
     */
    pub async fn feed_counts(&self, now: DateTime<Utc>) -> Result<FeedCounts> {
        self.archive_expired_at(now).await?;
        self.archive_for_disabled_sources(now).await?;

        let region = super::shared::home_region(&self.pool).await;
        let bucket_expr = place_me_core::location::bucket_predicate_sql_for(
            region, "remote", "country", "location",
        );
        // `REAL_ONLY` excludes seed and test fixtures; it does NOT filter by
        // status. The counts therefore need the feed's own status predicate as
        // well, or an archived row is counted and the tabs over-report. This was
        // caught by `the_bucket_counts_sum_to_the_total`, whose disabled-source
        // row is archived by the sweep immediately above and then counted
        // anyway.
        let real = format!("{REAL_ONLY} AND status NOT IN ('archived', 'dismissed')");

        let rows: Vec<(String, i64)> = sqlx::query_as(&format!(
            "SELECT bucket, COUNT(*) FROM (\
                 SELECT {bucket_expr} AS bucket FROM opportunities o WHERE {real}\
             ) GROUP BY bucket"
        ))
        .fetch_all(&self.pool)
        .await?;

        let mut home = 0;
        let mut remote = 0;
        let mut elsewhere = 0;
        for (bucket, n) in rows {
            match bucket.as_str() {
                "home" => home = n,
                "remote" => remote = n,
                _ => elsewhere = n,
            }
        }

        let by_type: Vec<(String, i64)> = sqlx::query_as(&format!(
            "SELECT type, COUNT(*) FROM opportunities WHERE {real} GROUP BY type ORDER BY 2 DESC"
        ))
        .fetch_all(&self.pool)
        .await?;

        let by_source: Vec<(String, i64)> = sqlx::query_as(&format!(
            "SELECT s.name, COUNT(*) FROM opportunities o \
             JOIN sources s ON s.id = o.source_id WHERE {real} \
             GROUP BY s.id ORDER BY 2 DESC"
        ))
        .fetch_all(&self.pool)
        .await?;

        // Freshness. `last_success_at` rather than `last_run_at`: a source that
        // ran and failed has told us nothing about how current the feed is, and
        // "last synced" that silently means "last attempted" is a lie a reader
        // cannot check.
        let (last_synced, enabled_count) = sqlx::query_as::<_, (Option<String>, i64)>(
            "SELECT MAX(last_success_at), COUNT(*) FROM sources WHERE enabled = 1",
        )
        .fetch_one(&self.pool)
        .await?;

        // Per-course, over the same rows as everything else above.
        //
        // One query PER PRESET rather than one six-column query. The single
        // wide version was written first and hardcoded `(i64, i64, i64, i64,
        // i64, i64)`: adding a seventh preset would then have needed the type
        // widened in the same edit, and `sqlx::query_as` would have failed to
        // compile rather than misread — but a count endpoint that stops
        // building when someone adds a course is a bad trade for saving six
        // local queries.
        let mut by_course: Vec<(String, i64)> = Vec::new();
        for p in place_me_core::courses::COURSE_PRESETS {
            let sql = format!(
                "SELECT COUNT(*) FROM ({prefix}) WHERE {real} AND {m}",
                prefix = place_me_core::courses::haystack_select_prefix("title", "skills"),
                real = real,
                m = place_me_core::courses::matches_hay_sql(p),
            );
            match sqlx::query_as::<_, (i64,)>(&sql)
                .fetch_one(&self.pool)
                .await
            {
                Ok(row) => by_course.push((p.id.to_string(), row.0)),
                // Degrade to no course counts rather than 500 the whole counts
                // endpoint, which would take the tab bar down with it.
                Err(e) => {
                    tracing::warn!(error = %e, preset = p.id, "course count unavailable");
                    by_course.clear();
                    break;
                }
            }
        }

        Ok(FeedCounts {
            all: home + remote + elsewhere,
            home,
            // Legacy spellings carry the same numbers for clients built
            // before home countries existed; see `FeedCounts`.
            india: home,
            remote,
            elsewhere,
            international: elsewhere,
            home_label: region.label.to_string(),
            by_type: by_type.into_iter().map(|(k, v)| (k, v as u32)).collect(),
            by_source: by_source.into_iter().map(|(k, v)| (k, v as u32)).collect(),
            by_course: by_course.into_iter().map(|(k, v)| (k, v as u32)).collect(),
            last_synced_at: last_synced,
            enabled_sources: enabled_count as u32,
        })
    }
}
