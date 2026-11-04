-- Phase 3: the four learning rules, ported from the Python prototype.
--
-- 1. `skills.completed_at` — stamped on the FIRST transition to done, cleared
--    on un-mark. A fact about when something happened, not a counter, so it
--    is nullable and is never rewritten while the skill stays done.
-- 2. `events` — the append-only history behind rules 2 and 3 (one stable
--    event per completion; events survive the row they refer to). Separate
--    from `activity`, which is connector-authored and read by the Progress
--    streak, so the two can never double-count the same thing.
-- 3. `applications.forced` — a forced transition is marked on the row and in
--    the event rather than looking like an ordinary step of the pipeline.

ALTER TABLE skills ADD COLUMN completed_at TEXT;

ALTER TABLE applications ADD COLUMN forced INTEGER NOT NULL DEFAULT 0
    CHECK (forced IN (0, 1));

CREATE TABLE IF NOT EXISTS events (
    id           TEXT PRIMARY KEY,
    kind         TEXT NOT NULL,     -- skill_done | skill_undone | application_status
    ref_id       TEXT,               -- the skill/application the event is about
    summary      TEXT NOT NULL,
    happened_at  TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_events_kind_ref ON events (kind, ref_id);
CREATE INDEX IF NOT EXISTS idx_events_happened ON events (happened_at);
