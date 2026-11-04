-- Allow the three public job-board connectors in `sources.type`.
--
-- SQLite cannot ALTER a CHECK constraint, so the table is rebuilt the same way
-- as 0020. Nothing references `sources` with a foreign key; row data and both
-- indexes are carried over verbatim.
--
-- No rows are seeded. These are new choices on the Sources page, not sources
-- that begin fetching without the reader asking.

PRAGMA foreign_keys = OFF;

CREATE TABLE sources_new (
    id                   TEXT    PRIMARY KEY,
    type                 TEXT    NOT NULL
                             CHECK (type IN ('github','leetcode','picoctf','ctftime','rss','scrape','import','ats','simplifyjobs','unstop','devfolio','devpost','mlh','internshala','remotive','arbeitnow','remoteok','resourify')),
    name                 TEXT    NOT NULL,
    enabled              INTEGER NOT NULL DEFAULT 0 CHECK (enabled IN (0, 1)),
    schedule             TEXT    NOT NULL,
    config               TEXT    NOT NULL DEFAULT '{}',
    last_run_at          TEXT,
    last_success_at      TEXT,
    last_error           TEXT,
    consecutive_failures INTEGER NOT NULL DEFAULT 0,
    created_at           TEXT    NOT NULL,
    updated_at           TEXT    NOT NULL
);

INSERT INTO sources_new (
    id, type, name, enabled, schedule, config, last_run_at, last_success_at,
    last_error, consecutive_failures, created_at, updated_at
)
SELECT id, type, name, enabled, schedule, config, last_run_at, last_success_at,
       last_error, consecutive_failures, created_at, updated_at
FROM sources;

DROP TABLE sources;
ALTER TABLE sources_new RENAME TO sources;

CREATE UNIQUE INDEX IF NOT EXISTS idx_sources_name ON sources (name);
CREATE INDEX IF NOT EXISTS idx_sources_enabled ON sources (enabled);

PRAGMA foreign_keys = ON;
