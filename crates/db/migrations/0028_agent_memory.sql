-- Long-term notes the reader chose to keep for future Copilot tasks.
-- The table is local-only. There is no embedding and no hidden profile: the
-- reader can list, add and delete every row from Settings.
CREATE TABLE agent_memories (
    id            TEXT PRIMARY KEY,
    kind          TEXT NOT NULL
                      CHECK (kind IN ('preference','fact','decision','focus','follow_up')),
    content       TEXT NOT NULL,
    source_run_id TEXT,
    created_at    TEXT NOT NULL,
    updated_at    TEXT NOT NULL
);

-- Exact duplicates are a no-op rather than a second note the reader has to
-- clean up. The repository trims before it writes.
CREATE UNIQUE INDEX idx_agent_memories_content ON agent_memories (content);
CREATE INDEX idx_agent_memories_updated ON agent_memories (updated_at);
