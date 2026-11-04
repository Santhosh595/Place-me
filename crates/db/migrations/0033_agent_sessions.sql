-- Copilot sessions: more than one saved conversation.
--
-- A run already stores its full transcript. A session is the durable thread
-- around one or more runs, so the console can list "Backend plan", "Resume
-- review" and "Interview prep" separately instead of one flat run history.
--
-- Existing copilot runs are backfilled one session each. That keeps every
-- transcript reachable after the migration and gives the console a title from
-- the original message. Doctor runs are not sessions and keep session_id NULL.

CREATE TABLE agent_sessions (
    id         TEXT PRIMARY KEY NOT NULL,
    agent      TEXT NOT NULL,
    title      TEXT NOT NULL CHECK (length(title) BETWEEN 1 AND 120),
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX agent_sessions_agent_updated
    ON agent_sessions (agent, updated_at DESC);

ALTER TABLE agent_runs
    ADD COLUMN session_id TEXT REFERENCES agent_sessions (id) ON DELETE CASCADE;

CREATE INDEX agent_runs_session_created
    ON agent_runs (session_id, created_at DESC);

INSERT INTO agent_sessions (id, agent, title, created_at, updated_at)
SELECT id,
       agent,
       substr(
           COALESCE(
               NULLIF(TRIM(REPLACE(json_extract(input_json, '$.message'), char(10), ' ')), ''),
               'Saved copilot task'
           ),
           1,
           120
       ),
       created_at,
       COALESCE(finished_at, created_at)
  FROM agent_runs
 WHERE agent = 'copilot';

UPDATE agent_runs
   SET session_id = id
 WHERE agent = 'copilot';
