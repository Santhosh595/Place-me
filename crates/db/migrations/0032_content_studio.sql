CREATE TABLE content_channels (
    platform    TEXT PRIMARY KEY NOT NULL,
    enabled     INTEGER NOT NULL DEFAULT 1,
    handle      TEXT,
    notes       TEXT,
    updated_at  TEXT NOT NULL
);

INSERT INTO content_channels (platform, enabled, handle, notes, updated_at) VALUES
    ('linkedin',     1, NULL, 'Recruiters and internships in India.',        datetime('now')),
    ('x',            1, NULL, 'Build-in-public threads for AI/security.',    datetime('now')),
    ('devto',        1, NULL, 'Technical write-ups with a canonical URL.',   datetime('now')),
    ('hashnode',     1, NULL, 'Technical write-ups with a canonical URL.',   datetime('now')),
    ('reddit',       1, NULL, 'Read each community rule before posting.',    datetime('now')),
    ('hn',           1, NULL, 'Show HN feedback; no promotional comments.',  datetime('now')),
    ('devpost',      1, NULL, 'Hackathon submission and project portfolio.', datetime('now')),
    ('producthunt',  1, NULL, 'Polished tools only, not rough prototypes.',  datetime('now')),
    ('medium',       0, NULL, 'Long-form distribution.',                    datetime('now'));

CREATE TABLE content_batches (
    id           TEXT PRIMARY KEY NOT NULL,
    week_start   TEXT NOT NULL,
    status       TEXT NOT NULL DEFAULT 'draft',
    brief        TEXT NOT NULL,
    model        TEXT,
    created_at   TEXT NOT NULL,
    approved_at  TEXT
);

CREATE INDEX content_batches_created ON content_batches (created_at DESC);

CREATE TABLE content_posts (
    id             TEXT PRIMARY KEY NOT NULL,
    batch_id       TEXT NOT NULL REFERENCES content_batches (id) ON DELETE CASCADE,
    platform       TEXT NOT NULL,
    kind           TEXT NOT NULL,
    title          TEXT NOT NULL,
    body           TEXT NOT NULL,
    media_note     TEXT,
    link           TEXT,
    scheduled_for  TEXT,
    status         TEXT NOT NULL DEFAULT 'draft',
    external_url   TEXT,
    error          TEXT,
    created_at     TEXT NOT NULL,
    updated_at     TEXT NOT NULL
);

CREATE INDEX content_posts_batch ON content_posts (batch_id, scheduled_for);

CREATE TABLE content_schedules (
    id             TEXT PRIMARY KEY NOT NULL,
    name           TEXT NOT NULL,
    brief          TEXT NOT NULL,
    cron           TEXT NOT NULL,
    enabled        INTEGER NOT NULL DEFAULT 0,
    next_run_at    TEXT,
    last_run_at    TEXT,
    last_batch_id  TEXT REFERENCES content_batches (id) ON DELETE SET NULL,
    last_error     TEXT,
    created_at     TEXT NOT NULL,
    updated_at     TEXT NOT NULL
);

CREATE INDEX content_schedules_due ON content_schedules (enabled, next_run_at);
