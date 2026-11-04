-- Reader-added apps.
--
-- Split out from 0015 rather than added to it: 0015 had already been applied, and
-- editing an applied migration changes its checksum, which makes sqlx refuse to
-- run against an existing database. A new file is the only safe way to add a
-- table to an install that has already migrated.
--
-- The BUILT-IN catalogue is deliberately not stored here. It lives in
-- data/apps.json and is read at build time, so upgrading the catalogue is a
-- file change rather than a migration that has to remember to copy it -- and
-- there is no second copy to drift.
--
-- `name` is UNIQUE because the reader identifies their apps by name, and two
-- entries called "Portal" is a duplicate they cannot tell apart or delete
-- individually.

CREATE TABLE custom_apps (
    id          TEXT PRIMARY KEY,
    name        TEXT NOT NULL UNIQUE,
    category    TEXT NOT NULL,
    web_url     TEXT NOT NULL,
    app_scheme  TEXT,
    icon        TEXT NOT NULL DEFAULT 'globe',
    created_at  TEXT NOT NULL
);

-- The section groups by category, so that is the read it is written for.
CREATE INDEX idx_custom_apps_category ON custom_apps(category);
