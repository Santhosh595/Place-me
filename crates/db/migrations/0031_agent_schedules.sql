CREATE TABLE agent_schedules (
    id            TEXT PRIMARY KEY NOT NULL,
    name          TEXT NOT NULL,
    prompt        TEXT NOT NULL,
    cron          TEXT NOT NULL,
    enabled       INTEGER NOT NULL DEFAULT 1,
    exclude_json  TEXT NOT NULL DEFAULT '[]',
    next_run_at   TEXT,
    last_run_at   TEXT,
    last_run_id   TEXT REFERENCES agent_runs (id) ON DELETE SET NULL,
    last_error    TEXT,
    created_at    TEXT NOT NULL,
    updated_at    TEXT NOT NULL
);

CREATE INDEX agent_schedules_due ON agent_schedules (enabled, next_run_at);
