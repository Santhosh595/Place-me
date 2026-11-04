-- Widen `sources.type` to accept the six India-first connectors.
--
-- The enum in `crates/core/src/enums.rs` grew `simplifyjobs`, `unstop`,
-- `devfolio`, `devpost`, `mlh` and `internshala`, but this CHECK constraint
-- still listed only the original eight. The result was a split brain: the Rust
-- enum parsed the new type fine, `career-os-connectors` built a connector for
-- it, and then the INSERT failed at the database. Enabling any of the six
-- sources was impossible, so the connectors I shipped could not actually run.
--
-- Verified before writing this: inserting `type = 'unstop'` returned
--   CHECK constraint failed: type IN ('github','leetcode','picoctf','ctftime',
--   'rss','scrape','import','ats')
--
-- SQLite cannot ALTER a CHECK constraint, so the table is rebuilt. The
-- standard 12-step procedure: create the new shape, copy every row, drop the
-- old table, rename. `PRAGMA foreign_keys` is off by default in a migration
-- transaction and no table references `sources`, so nothing needs the
-- deferred-FK dance that a self-referencing table would.
--
-- Row data is preserved with an explicit column list rather than `SELECT *`:
-- a bare `SELECT *` silently reorders or drops columns if the two definitions
-- ever drift, which is exactly the failure this migration is fixing.

PRAGMA foreign_keys = OFF;

CREATE TABLE sources_new (
    id                   TEXT    PRIMARY KEY,
    type                 TEXT    NOT NULL
                             CHECK (type IN ('github','leetcode','picoctf','ctftime','rss',
                                             'scrape','import','ats','simplifyjobs','unstop',
                                             'devfolio','devpost','mlh','internshala')),
    name                 TEXT    NOT NULL,
    enabled              INTEGER NOT NULL DEFAULT 0 CHECK (enabled IN (0, 1)),
    -- Cron expression, interpreted in the user's timezone (F-13).
    schedule             TEXT    NOT NULL,
    config               TEXT    NOT NULL DEFAULT '{}',
    last_run_at          TEXT,
    last_success_at      TEXT,
    last_error           TEXT,
    consecutive_failures INTEGER NOT NULL DEFAULT 0,
    created_at           TEXT    NOT NULL,
    updated_at           TEXT    NOT NULL
);

INSERT INTO sources_new (id, type, name, enabled, schedule, config,
                         last_run_at, last_success_at, last_error,
                         consecutive_failures, created_at, updated_at)
SELECT id, type, name, enabled, schedule, config,
       last_run_at, last_success_at, last_error,
       consecutive_failures, created_at, updated_at
FROM sources;

DROP TABLE sources;

ALTER TABLE sources_new RENAME TO sources;

-- Recreated because DROP TABLE took the indexes with it. Both definitions are
-- copied verbatim from 0001; omitting them would silently lose the uniqueness
-- guarantee on `name` and every scheduled run would enqueue duplicates.
CREATE UNIQUE INDEX idx_sources_name ON sources (name);
CREATE INDEX idx_sources_enabled ON sources (enabled);