-- Let a source sync more than once.
--
-- Migration 0003 created the correct constraint and explained why in its own
-- comment: "Partial on `state = 'queued'` deliberately. A completed or failed
-- job must not block the next one for the same source, or a source that has run
-- once could never be scheduled again."
--
-- That reasoning was correct, and then migration 0009 rebuilt the `jobs` table
-- (it had to -- 0001 created it without `dedupe_key`, and 0009 was restoring
-- columns earlier migrations added) and declared:
--
--     CREATE UNIQUE INDEX idx_jobs_kind_dedupe ON jobs (kind, dedupe_key);
--
-- with no `WHERE state = 'queued'`. That index is not partial, so it is NOT the
-- constraint 0003 described: it covers finished jobs too. Once any job exists
-- for a (kind, source) pair, no further job for that source can ever be
-- inserted, in any state, for the life of the database.
--
-- Measured on the demo database: SimplifyJobs synced once at 07:50, and every
-- later `POST /sources/{id}/sync` and every `sync-all` was silently dropped by
-- `ON CONFLICT DO NOTHING`. The endpoint still answered `202` with a job id
-- that was never persisted, so a reader pressing "Refresh live data" saw a
-- success and no data. The whole live-ingest path is dead after one run.
--
-- The fix is to restore the constraint 0003 meant to install. The partial index
-- goes back under its original name; the non-partial one goes away.
--
-- Dropping an index cannot lose data: `dedupe_key` is still NOT NULL and still
-- indexed by the partial index below.

DROP INDEX IF EXISTS idx_jobs_kind_dedupe;

-- Re-created with the same name 0003 used, so anything referencing it by name
-- keeps working. `IF NOT EXISTS` because an install that never ran 0003 through
-- 0009 in this order may still have it.
CREATE UNIQUE INDEX IF NOT EXISTS idx_jobs_pending_unique
    ON jobs (kind, dedupe_key)
    WHERE state = 'queued';
