-- The two agents' storage: provider configuration, one settings row, and the
-- runs and messages they produce.
--
-- Three things are deliberately separate here.
--
-- 1. Providers are rows, not a single "the LLM" setting. A reader who tries
--    Groq on Friday and a local Ollama model on Saturday should not have to
--    retype the first one's key to switch back, and a preset plus an edited
--    base URL is not the same provider as the preset it started from. Each row
--    is one endpoint the reader configured.
--
-- 2. The key lives in this table and nowhere else. It is written once and never
--    read back to a client: every API response carries `hasKey`, not the value,
--    and errors and logs redact it. The database file is local and the server
--    binds to loopback by default, so the protection is the filesystem plus the
--    API never echoing it.
--
-- 3. A run is a record, not a cache. When a generation fails, the failure is
--    stored with the provider and model that produced it, so a "why is this
--    empty" answer is a row rather than a guess. An empty result is never
--    written as a successful one.

CREATE TABLE agent_providers (
    id         TEXT PRIMARY KEY NOT NULL,
    -- The preset this row started from: groq, gemini, openrouter, cerebras,
    -- mistral, together, huggingface, github, ollama, lmstudio, llamacpp, vllm,
    -- or custom. Kept so the picker can show the family even after the base URL
    -- was edited, and so a value that is not a known preset is visibly custom
    -- rather than silently mislabelled.
    preset     TEXT NOT NULL,
    -- The reader's own name for it. "Groq (work key)" is a real distinction once
    -- there is more than one row.
    label      TEXT NOT NULL,
    base_url   TEXT NOT NULL,
    -- NULL, not the empty string. A local server commonly needs no key at all,
    -- and "no key" is a state the request builder has to see -- an empty key
    -- that happens to be sent as `Authorization: Bearer ` is a different bug.
    api_key    TEXT,
    model      TEXT NOT NULL DEFAULT '',
    -- Whether this endpoint is on this machine. Drives the consent gate: sending
    -- a resume to 127.0.0.1 is not the same act as sending it to a hosted API,
    -- and the app asks separately for the second.
    is_local   INTEGER NOT NULL DEFAULT 0,
    enabled    INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

-- One row, keyed by the same fixed user id the preferences row uses, so the
-- settings are as stable as everything else on this single-user install.
CREATE TABLE agent_settings (
    user_id            TEXT PRIMARY KEY NOT NULL,
    -- NULL when nothing is selected, which is distinct from "selected a row that
    -- was deleted": the foreign key turns the second case into the first rather
    -- than leaving a dangling id.
    active_provider_id TEXT REFERENCES agent_providers (id) ON DELETE SET NULL,
    -- Off by default. A reader who pastes a key has said "this provider may be
    -- called"; they have not said "send my resume to it". The second is asked
    -- for separately and remembered here.
    external_consent   INTEGER NOT NULL DEFAULT 0,
    -- Per-request ceiling. A hosted model can take far longer than the 30s the
    -- general HTTP client uses, and a shorter value is the reader's choice on a
    -- slow connection.
    timeout_secs       INTEGER NOT NULL DEFAULT 60,
    updated_at         TEXT NOT NULL
);

CREATE TABLE agent_runs (
    id          TEXT PRIMARY KEY NOT NULL,
    -- doctor | copilot. Two agents, one table: they share the lifecycle and the
    -- provider plumbing, and splitting them would duplicate that for no gain.
    agent       TEXT NOT NULL,
    -- What was asked for: doctor-chat, daily-plan, goals, opportunities,
    -- roadmap, resume, perks, copilot-chat.
    kind        TEXT NOT NULL,
    -- queued | running | done | error. A row is inserted as `running` and
    -- updated once; there is no silent success.
    status      TEXT NOT NULL,
    provider_id TEXT REFERENCES agent_providers (id) ON DELETE SET NULL,
    model       TEXT,
    -- The request the run was built from, with secret-shaped fields already
    -- removed. Kept so a surprising answer can be traced to its inputs.
    input_json  TEXT,
    -- Parsed, schema-validated output. NULL until the run is `done`.
    output_json TEXT,
    -- The provider's own message on failure, redacted. NULL on success.
    error       TEXT,
    created_at  TEXT NOT NULL,
    finished_at TEXT
);

CREATE INDEX agent_runs_agent_created ON agent_runs (agent, created_at DESC);

CREATE TABLE agent_messages (
    id         TEXT PRIMARY KEY NOT NULL,
    agent      TEXT NOT NULL,
    -- Which conversation. A fixed default today; a column rather than a constant
    -- so a second thread does not need a migration.
    thread     TEXT NOT NULL DEFAULT 'default',
    role       TEXT NOT NULL,
    content    TEXT NOT NULL,
    run_id     TEXT REFERENCES agent_runs (id) ON DELETE SET NULL,
    created_at TEXT NOT NULL
);

CREATE INDEX agent_messages_thread ON agent_messages (agent, thread, created_at);
