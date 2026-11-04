-- Reader-added apps, and how often each one is opened.
--
-- Two tables rather than one because they answer different questions and have
-- different lifetimes. `custom_apps` is the thing the reader created; `app_opens`
-- is a log that grows forever and is the reason "frequently used" can be
-- computed from something other than a hard-coded order.
--
-- `app_opens` holds a row per OPEN, not a count. A counter column would be one
-- row per app forever, but it cannot answer "when did I last use this", which
-- is the other half of "frequently used" -- the answer needs both how often AND
-- how recently, because an app opened once a year is not frequent.
--
-- The built-in catalogue is NOT stored here. It lives in data/apps.json and is
-- read at build time, so an upgrade to the catalogue cannot be blocked by, or
-- silently diverge from, a table of copies.
--
-- `kind` is 'builtin' or 'custom' so one table can hold both for the "frequently
-- used" ranking; a custom app shadowing a built-in id is refused by UNIQUE.

CREATE TABLE app_opens (
    id          TEXT PRIMARY KEY,
    app_id      TEXT NOT NULL,
    kind        TEXT NOT NULL,
    name        TEXT NOT NULL,
    opened_at   TEXT NOT NULL,
    day         TEXT NOT NULL
);

-- The recency half of the ranking.
CREATE INDEX idx_app_opens_app ON app_opens(app_id);
CREATE INDEX idx_app_opens_day ON app_opens(day);
