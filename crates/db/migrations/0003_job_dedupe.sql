-- `dedupe_key` identifies what a job is for: the source id for a scheduled sync,
-- and a per-job unique value for work that does not dedupe. Dedupe has to be
-- opt-in -- a shared default key would make unrelated jobs collide with each other.
ALTER TABLE jobs ADD COLUMN dedupe_key TEXT NOT NULL DEFAULT '';

-- Deduplicate queued work.
--
-- The runner enqueues a source whenever its cron schedule comes due, which happens
-- on every tick until the job finishes. Without a constraint the queue accumulated
-- one job per tick per due source: three ticks produced three identical jobs, and a
-- source scheduled every minute would grow the queue without bound.
--
-- Partial on `state = 'queued'` deliberately. A completed or failed job must not
-- block the next one for the same source, or a source that has run once could never
-- be scheduled again. Dedupe applies only to work that is still waiting.
CREATE UNIQUE INDEX IF NOT EXISTS idx_jobs_pending_unique
    ON jobs (kind, dedupe_key)
    WHERE state = 'queued';

