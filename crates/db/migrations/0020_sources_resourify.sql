-- Allow `resourify` in `sources.type`.
--
-- The CHECK constraint is the database's own list of what a source row may be,
-- and it was written before Resourify existed. A new connector that is not in
-- it cannot be created at all: `POST /sources` fails with
--
--     CHECK constraint failed: type IN ('github', ... 'internshala')
--
-- SQLite cannot ALTER a CHECK in place, so the table is rebuilt. That is safe
-- here specifically because nothing declares a FOREIGN KEY onto `sources` --
-- verified by grepping the migrations for `REFERENCES sources`, which returns
-- nothing. `opportunities.source_id` and `perks.source_id` are plain TEXT with
-- no constraint, so dropping and recreating the table cannot orphan or break a
-- reference.
--
-- `foreign_keys` is switched off for the rebuild because the pool sets it on
-- globally and a DROP inside a transaction with FK enforcement on would be
-- refused. It is restored at the end.
--
-- Every column, constraint and index is carried over verbatim. The only
-- difference is one more allowed value.

PRAGMA foreign_keys = OFF;

CREATE TABLE sources_new (
    id                   TEXT    PRIMARY KEY,
    type                 TEXT    NOT NULL
                             CHECK (type IN ('github','leetcode','picoctf','ctftime','rss','scrape','import','ats','simplifyjobs','unstop','devfolio','devpost','mlh','internshala','resourify')),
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
