-- The provider setup card: a spend ceiling, ordered fallback models, and a
-- last-four hint so the UI can say which key is stored without ever receiving it.

ALTER TABLE agent_settings ADD COLUMN daily_call_cap INTEGER NOT NULL DEFAULT 50;

ALTER TABLE agent_providers ADD COLUMN fallback_models TEXT NOT NULL DEFAULT '[]';
-- Last four characters of the key. NULL when there is no key. The key itself is
-- never selected by a list query.
ALTER TABLE agent_providers ADD COLUMN key_hint TEXT;

CREATE TABLE agent_usage (
    day        TEXT PRIMARY KEY NOT NULL,
    calls      INTEGER NOT NULL DEFAULT 0,
    updated_at TEXT NOT NULL
);
