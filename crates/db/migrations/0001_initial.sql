-- Career OS initial schema.
--
-- Conventions
--   * Columns are snake_case. JSON output is camelCase, mapped explicitly in
--     `row.rs` rather than by derive, so a column rename can never silently
--     change the API contract.
--   * Dates are `YYYY-MM-DD`, instants are RFC-3339 UTC with a trailing `Z`.
--     Both are `TEXT`: SQLite has no date type, and text compares
--     lexicographically in exactly the order we need.
--   * List-valued columns hold JSON arrays.
--   * Booleans are `INTEGER` 0/1 with a CHECK, so a bad write fails at the
--     boundary rather than being silently truthy.

CREATE TABLE profile (
    id               INTEGER PRIMARY KEY CHECK (id = 1),
    name             TEXT    NOT NULL DEFAULT '',
    college          TEXT    NOT NULL DEFAULT '',
    goals            TEXT    NOT NULL DEFAULT '',
    target_roles     TEXT    NOT NULL DEFAULT '[]',
    target_locations TEXT    NOT NULL DEFAULT '[]',
    remote_ok        INTEGER NOT NULL DEFAULT 1 CHECK (remote_ok IN (0, 1)),
    timezone         TEXT    NOT NULL DEFAULT 'Asia/Kolkata',
    graduation_year  INTEGER,
    created_at       TEXT    NOT NULL,
    updated_at       TEXT    NOT NULL
);

CREATE TABLE skills (
    id          TEXT    PRIMARY KEY,
    name        TEXT    NOT NULL,
    -- Canonical taxonomy spelling. Uniqueness is case-sensitive on purpose:
    -- `Rust` and `rust` are the same skill and must not become two rows, so the
    -- repository normalizes through the taxonomy before writing (F-40).
    category    TEXT    NOT NULL DEFAULT 'uncategorized',
    status      TEXT    NOT NULL CHECK (status IN ('to-learn', 'learning', 'done')),
    level       INTEGER NOT NULL DEFAULT 0 CHECK (level BETWEEN 0 AND 5),
    target_date TEXT,
    notes       TEXT,
    source      TEXT    NOT NULL DEFAULT 'manual'
                    CHECK (source IN ('manual', 'github', 'inferred')),
    created_at  TEXT    NOT NULL,
    updated_at  TEXT    NOT NULL
);

-- The same skill twice is a data-entry mistake, not two skills.
CREATE UNIQUE INDEX idx_skills_name ON skills (name);
CREATE INDEX idx_skills_status ON skills (status);

CREATE TABLE resources (
    id              TEXT    PRIMARY KEY,
    -- Canonicalized, so the same saved link twice is one row.
    url             TEXT    NOT NULL,
    title           TEXT    NOT NULL,
    description     TEXT,
    type            TEXT    NOT NULL DEFAULT 'other'
                        CHECK (type IN ('course', 'article', 'video', 'repo', 'book', 'other')),
    skill_tags      TEXT    NOT NULL DEFAULT '[]',
    status          TEXT    NOT NULL DEFAULT 'unread'
                        CHECK (status IN ('unread', 'reading', 'done')),
    favicon         TEXT,
    last_checked_at TEXT,
    link_ok         INTEGER CHECK (link_ok IN (0, 1)),
    created_at      TEXT    NOT NULL,
    updated_at      TEXT    NOT NULL
);

CREATE UNIQUE INDEX idx_resources_url ON resources (url);
CREATE INDEX idx_resources_status ON resources (status);

CREATE TABLE opportunities (
    id              TEXT    PRIMARY KEY,
    type            TEXT    NOT NULL
                        CHECK (type IN ('internship','job','hackathon','ctf','event','summit','perk','contest')),
    title           TEXT    NOT NULL,
    organizer       TEXT    NOT NULL DEFAULT '',
    url             TEXT    NOT NULL,
    -- Dedupe key. UNIQUE, and this is the only thing that stops a collector
    -- re-inserting the same listing on every sync (D-07).
    canonical_url   TEXT    NOT NULL,
    deadline_at     TEXT,
    starts_at       TEXT,
    ends_at         TEXT,
    location        TEXT,
    remote          INTEGER NOT NULL DEFAULT 0 CHECK (remote IN (0, 1)),
    prize           TEXT,
    eligibility     TEXT,
    skills          TEXT    NOT NULL DEFAULT '[]',
    source_id       TEXT    NOT NULL,
    external_id     TEXT,
    status          TEXT    NOT NULL DEFAULT 'active'
                        CHECK (status IN ('active','archived','needs_date','applied','saved','dismissed')),
    relevance_score REAL,
    verified        TEXT    NOT NULL DEFAULT 'unverified'
                        CHECK (verified IN ('unverified', 'ok', 'dead')),
    first_seen_at   TEXT    NOT NULL,
    last_seen_at    TEXT    NOT NULL,
    raw             TEXT
);

CREATE UNIQUE INDEX idx_opportunities_canonical ON opportunities (canonical_url);
-- PRD §7 requires (status, deadline_at) and (type, status); both are served by
-- the live-feed query, which filters status and orders by deadline.
CREATE INDEX idx_opportunities_status_deadline ON opportunities (status, deadline_at);
CREATE INDEX idx_opportunities_type_status ON opportunities (type, status);
CREATE INDEX idx_opportunities_source_external ON opportunities (source_id, external_id);
CREATE INDEX idx_opportunities_relevance ON opportunities (relevance_score DESC);

CREATE TABLE activity (
    id      TEXT    PRIMARY KEY,
    source  TEXT    NOT NULL
                CHECK (source IN ('github','leetcode','picoctf','manual')),
    date    TEXT    NOT NULL,
    count   INTEGER NOT NULL DEFAULT 0,
    details TEXT
);

-- PRD §7: unique on (source, date). This is what makes a second collector run
-- on the same day *correct the count* instead of double-counting the streak.
CREATE UNIQUE INDEX idx_activity_source_date ON activity (source, date);
CREATE INDEX idx_activity_date ON activity (date);

CREATE TABLE repos_cache (
    id         TEXT    PRIMARY KEY,
    name       TEXT    NOT NULL,
    language   TEXT,
    stars      INTEGER,
    pushed_at  TEXT,
    topics     TEXT    NOT NULL DEFAULT '[]',
    updated_at TEXT    NOT NULL,
    UNIQUE (name)
);

CREATE TABLE reminders (
    id           TEXT    PRIMARY KEY,
    target_type  TEXT    NOT NULL
                     CHECK (target_type IN ('opportunity','skill','habit','application','goal')),
    target_id    TEXT    NOT NULL,
    due_at       TEXT    NOT NULL,
    channel      TEXT    NOT NULL
                     CHECK (channel IN ('email','telegram','discord','ntfy','webhook','in_app')),
    status       TEXT    NOT NULL DEFAULT 'queued'
                     CHECK (status IN ('queued','sent','failed','cancelled')),
    attempts     INTEGER NOT NULL DEFAULT 0,
    last_error   TEXT,
    -- Makes reminder generation idempotent (F-54): re-running the generator
    -- after a restart must not stack a second "7d" reminder for the same
    -- opportunity.
    dedupe_key   TEXT    NOT NULL,
    created_at   TEXT    NOT NULL,
    updated_at   TEXT    NOT NULL
);

CREATE UNIQUE INDEX idx_reminders_dedupe ON reminders (dedupe_key);
CREATE INDEX idx_reminders_due ON reminders (status, due_at);

CREATE TABLE applications (
    id             TEXT    PRIMARY KEY,
    opportunity_id TEXT REFERENCES opportunities (id) ON DELETE SET NULL,
    company        TEXT    NOT NULL,
    role           TEXT    NOT NULL,
    status         TEXT    NOT NULL DEFAULT 'wishlist'
                       CHECK (status IN ('wishlist','applied','oa','interview','offer','rejected','withdrawn')),
    applied_at     TEXT,
    next_step      TEXT,
    next_step_at   TEXT,
    notes          TEXT,
    links          TEXT    NOT NULL DEFAULT '[]',
    created_at     TEXT    NOT NULL,
    updated_at     TEXT    NOT NULL
);

CREATE INDEX idx_applications_status ON applications (status);
CREATE INDEX idx_applications_next_step ON applications (next_step_at);

-- A company the user is tracking applications with. `name_key` is the
-- lowercased name, so "Acme Corp" and "acme  corp" are one row instead of two
-- that each show a partial application count.
CREATE TABLE companies (
    id            TEXT    PRIMARY KEY,
    name          TEXT    NOT NULL,
    name_key      TEXT    NOT NULL,
    website       TEXT,
    notes         TEXT,
    tier          TEXT    CHECK (tier IN ('dream','target','opportunistic','unreviewed')),
    -- Recomputed from the applications join; never incremented by hand.
    applied_count INTEGER NOT NULL DEFAULT 0,
    created_at    TEXT    NOT NULL,
    updated_at    TEXT    NOT NULL
);

CREATE UNIQUE INDEX idx_companies_name_key ON companies (name_key);

-- A careers page to poll, paired with the ATS that renders it. Distinct from
-- `companies`: this is configuration for the connector, not a tracked outcome.
CREATE TABLE target_companies (
    id           TEXT    PRIMARY KEY,
    name         TEXT    NOT NULL,
    careers_url  TEXT    NOT NULL,
    ats          TEXT    NOT NULL
                     CHECK (ats IN ('greenhouse','lever','ashby','workable','custom')),
    board_token  TEXT,
    keywords     TEXT    NOT NULL DEFAULT '[]',
    enabled      INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    created_at   TEXT    NOT NULL
);

CREATE UNIQUE INDEX idx_target_companies_name ON target_companies (name);

CREATE TABLE goals (
    id           TEXT    PRIMARY KEY,
    title        TEXT    NOT NULL,
    -- leetcode_solves | github_commits | applications | manual
    metric       TEXT    NOT NULL,
    target       REAL    NOT NULL CHECK (target > 0),
    period_start TEXT    NOT NULL,
    period_end   TEXT    NOT NULL,
    progress     REAL    NOT NULL DEFAULT 0,
    created_at   TEXT    NOT NULL,
    updated_at   TEXT    NOT NULL
);

CREATE TABLE sources (
    id                   TEXT    PRIMARY KEY,
    type                 TEXT    NOT NULL
                             CHECK (type IN ('github','leetcode','picoctf','ctftime','rss','scrape','import','ats')),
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

CREATE UNIQUE INDEX idx_sources_name ON sources (name);
CREATE INDEX idx_sources_enabled ON sources (enabled);

CREATE TABLE jobs (
    id         TEXT    PRIMARY KEY,
    kind       TEXT    NOT NULL
                   CHECK (kind IN ('sync','notify','verify_links','digest','prune')),
    payload    TEXT    NOT NULL DEFAULT '{}',
    state      TEXT    NOT NULL DEFAULT 'queued'
                   CHECK (state IN ('queued','running','done','failed')),
    run_at     TEXT    NOT NULL,
    attempts   INTEGER NOT NULL DEFAULT 0,
    last_error TEXT,
    -- Set while a worker holds the job. A row whose lock is older than the stale
    -- threshold is reclaimed on boot (F-12).
    locked_at  TEXT,
    created_at TEXT    NOT NULL
);

-- The queue's hot query is "due jobs, oldest first", which this serves.
CREATE INDEX idx_jobs_state_run_at ON jobs (state, run_at);

CREATE TABLE deliveries (
    id           TEXT    PRIMARY KEY,
    channel      TEXT    NOT NULL
                     CHECK (channel IN ('email','telegram','discord','ntfy','webhook','in_app')),
    kind         TEXT    NOT NULL,
    -- Hash of the semantic content, so an identical digest inside the dedupe
    -- window is not sent twice (F-61).
    payload_hash TEXT    NOT NULL,
    status       TEXT    NOT NULL DEFAULT 'pending'
                     CHECK (status IN ('pending','sent','failed','deduped')),
    error        TEXT,
    sent_at      TEXT,
    created_at   TEXT    NOT NULL
);

CREATE INDEX idx_deliveries_created ON deliveries (created_at);
CREATE INDEX idx_deliveries_hash ON deliveries (payload_hash, created_at);

CREATE TABLE rejects (
    id        TEXT    PRIMARY KEY,
    source_id TEXT    NOT NULL,
    reason    TEXT    NOT NULL
                  CHECK (reason IN ('missing_title','missing_url','unparseable_date','ambiguous_date',
                                    'invalid_type','invalid_status','duplicate','blocked_source','malformed_record')),
    detail    TEXT,
    raw       TEXT    NOT NULL,
    at        TEXT    NOT NULL
);

CREATE INDEX idx_rejects_source ON rejects (source_id, at);

CREATE TABLE audit_log (
    id        INTEGER PRIMARY KEY AUTOINCREMENT,
    at        TEXT    NOT NULL,
    actor     TEXT    NOT NULL,
    action    TEXT    NOT NULL,
    entity    TEXT    NOT NULL,
    entity_id TEXT    NOT NULL,
    diff      TEXT
);

CREATE INDEX idx_audit_entity ON audit_log (entity, entity_id);
CREATE INDEX idx_audit_at ON audit_log (at);