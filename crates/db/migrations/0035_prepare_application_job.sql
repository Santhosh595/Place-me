-- Widen the `jobs.kind` CHECK to include background application preparation.
--
-- SQLite cannot ALTER a CHECK constraint, so this uses the same documented
-- rebuild as 0009. The column list is the current schema, including `dedupe_key`
-- added by 0003.
CREATE TABLE jobs_rebuilt (
    id         TEXT    PRIMARY KEY,
    kind       TEXT    NOT NULL
                   CHECK (kind IN ('sync','notify','verify_links','digest','prune','trust_recheck','prepare_application')),
    payload    TEXT    NOT NULL DEFAULT '{}',
    state      TEXT    NOT NULL DEFAULT 'queued'
                   CHECK (state IN ('queued','running','done','failed')),
    run_at     TEXT    NOT NULL,
    attempts   INTEGER NOT NULL DEFAULT 0,
    last_error TEXT,
    locked_at  TEXT,
    created_at TEXT    NOT NULL,
    dedupe_key TEXT    NOT NULL DEFAULT ''
);

INSERT INTO jobs_rebuilt
    SELECT id, kind, payload, state, run_at, attempts, last_error, locked_at,
           created_at, dedupe_key
    FROM jobs;

DROP TABLE jobs;
ALTER TABLE jobs_rebuilt RENAME TO jobs;

CREATE INDEX idx_jobs_state_run_at ON jobs (state, run_at);
-- 0017 replaced the unconditional unique index with this partial one. Dedupe
-- only applies while a job is queued; finished and failed rows may share a key.
CREATE UNIQUE INDEX idx_jobs_pending_unique
    ON jobs (kind, dedupe_key)
    WHERE state = 'queued';
