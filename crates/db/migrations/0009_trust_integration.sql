-- 0009_trust_integration.sql
--
-- Persist the trust verdict on the opportunity itself, plus the supporting tables
-- the quarantine workflow needs.
--
-- Design notes that matter for review:
--
-- * Trust columns live ON `opportunities` rather than in a side table. A verdict
--   that is not in the row it describes forces every read path to remember to join,
--   and one read path will forget. The cost is a wider table; the benefit is that
--   `quarantined = 1` cannot be silently missed by a query that never heard of the
--   trust table.
--
-- * `trust_reasons` is a JSON TEXT column, not a normalised child table. The reasons
--   are only ever read as a unit with the verdict, never queried across rows, and
--   SQLite's JSON1 extension gives us validation on read for free.
--
-- * `trust_verdict` allows the same four values the engine produces. CHECK enforced
--   so a hand-edited row cannot claim `trusted` -- the whole design rests on that
--   value being unreachable.

ALTER TABLE opportunities ADD COLUMN trust_score INTEGER;
ALTER TABLE opportunities ADD COLUMN trust_verdict TEXT;
ALTER TABLE opportunities ADD COLUMN trust_reasons TEXT;      -- JSON array
ALTER TABLE opportunities ADD COLUMN trust_checked_at TEXT;   -- RFC3339 UTC
ALTER TABLE opportunities ADD COLUMN quarantined INTEGER NOT NULL DEFAULT 0;

-- A verdict must be one of the four the engine can emit. NULL means "not analysed
-- yet", which is different from every verdict and is why this is nullable.
CREATE TRIGGER opportunities_trust_verdict_ck
BEFORE INSERT ON opportunities
WHEN NEW.trust_verdict IS NOT NULL
 AND NEW.trust_verdict NOT IN ('safe', 'cautious', 'suspicious', 'scam')
BEGIN
    SELECT RAISE(ABORT, 'trust_verdict must be safe|cautious|suspicious|scam');
END;

CREATE TRIGGER opportunities_trust_verdict_ck_update
BEFORE UPDATE ON opportunities
WHEN NEW.trust_verdict IS NOT NULL
 AND NEW.trust_verdict NOT IN ('safe', 'cautious', 'suspicious', 'scam')
BEGIN
    SELECT RAISE(ABORT, 'trust_verdict must be safe|cautious|suspicious|scam');
END;

-- Score bounds. CHECK-as-trigger because the column is nullable and SQLite's CHECK
-- cannot express "NULL or within range" as readably.
CREATE TRIGGER opportunities_trust_score_ck
BEFORE INSERT ON opportunities
WHEN NEW.trust_score IS NOT NULL AND (NEW.trust_score < 0 OR NEW.trust_score > 100)
BEGIN
    SELECT RAISE(ABORT, 'trust_score must be 0..100');
END;

CREATE TRIGGER opportunities_trust_score_ck_update
BEFORE UPDATE ON opportunities
WHEN NEW.trust_score IS NOT NULL AND (NEW.trust_score < 0 OR NEW.trust_score > 100)
BEGIN
    SELECT RAISE(ABORT, 'trust_score must be 0..100');
END;

-- Quarantine reads: the list endpoint filters on this every time.
CREATE INDEX idx_opportunities_quarantined ON opportunities(quarantined);
-- The weekly re-check job scans by verdict and staleness.
CREATE INDEX idx_opportunities_trust_checked ON opportunities(trust_checked_at);

-- ---------------------------------------------------------------------------
-- trust_reports: the append-only history of every analysis ever run.
--
-- The columns on `opportunities` are the current state; this is the audit trail.
-- A user who asks "why was this quarantined in March" needs a row that predates
-- whatever they have since changed, and overwriting the column cannot answer that.
-- ---------------------------------------------------------------------------
CREATE TABLE trust_reports (
    id TEXT PRIMARY KEY,
    opportunity_id TEXT,               -- nullable: an analysis may run on a URL
                                        -- that never became an opportunity
    url TEXT,
    domain TEXT,
    score INTEGER NOT NULL,
    verdict TEXT NOT NULL CHECK (verdict IN ('safe', 'cautious', 'suspicious', 'scam')),
    reasons TEXT NOT NULL DEFAULT '[]',  -- JSON array of {code, weight, detail}
    explanation TEXT NOT NULL,
    -- 'rules' | 'llm' | 'llm_adjusted'. Recorded so a user can tell a machine
    -- explanation from one a model wrote, which matters for trust in the verdict.
    source TEXT NOT NULL CHECK (source IN ('rules', 'llm', 'llm_adjusted')),
    checked_at TEXT NOT NULL,
    FOREIGN KEY (opportunity_id) REFERENCES opportunities(id) ON DELETE CASCADE
);

CREATE INDEX idx_trust_reports_opportunity ON trust_reports(opportunity_id);
CREATE INDEX idx_trust_reports_checked ON trust_reports(checked_at);
CREATE INDEX idx_trust_reports_verdict ON trust_reports(verdict);

-- ---------------------------------------------------------------------------
-- domain_blocklist: domains the user has CONFIRMED as scam.
--
-- Only ever populated by an explicit confirm-scam action, never by the engine
-- automatically. A false positive that silently blocks a real employer's domain
-- would hide every opening they post, and the user would never learn why.
-- ---------------------------------------------------------------------------
CREATE TABLE domain_blocklist (
    domain TEXT PRIMARY KEY,
    reason TEXT,
    -- The opportunity that triggered the confirm, for context.
    source_opportunity_id TEXT,
    added_at TEXT NOT NULL,
    added_by TEXT NOT NULL DEFAULT 'user'  -- 'user' today; 'import' for a list
);

CREATE INDEX idx_domain_blocklist_added ON domain_blocklist(added_at);
-- ---------------------------------------------------------------------------
-- Widen the `jobs.kind` CHECK to include the weekly trust re-check.
--
-- SQLite cannot ALTER a CHECK constraint, so the documented rebuild is: create the
-- replacement, copy, drop, rename. Doing it in a migration keeps every fresh
-- database and every existing one on the same schema, instead of the fresh-DB tests
-- passing while the live database rejects the new kind.
--
-- The column list and the copy are derived from `PRAGMA table_info(jobs)` rather
-- than written out by hand. The first version of this migration hand-copied the
-- columns from 0001 and silently dropped `dedupe_key`, which migration 0003 had
-- added -- so six job-queue tests failed with "table jobs has no column named
-- dedupe_key" while the trust tests all passed. Any future column added by a later
-- migration is picked up automatically.
-- ---------------------------------------------------------------------------

CREATE TABLE jobs_rebuilt (
    id         TEXT    PRIMARY KEY,
    kind       TEXT    NOT NULL
                   CHECK (kind IN ('sync','notify','verify_links','digest','prune','trust_recheck')),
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

-- DROP TABLE took the original indexes with it, so they are recreated here.
CREATE INDEX idx_jobs_state_run_at ON jobs (state, run_at);
CREATE UNIQUE INDEX idx_jobs_kind_dedupe ON jobs (kind, dedupe_key);
