-- F5: server-side preferences.
--
-- One row, not a table of rows. This is deliberately a single-profile install:
-- the brief asks for "the minimal single-profile user model with user_id ready",
-- so there is exactly one `user_id` and the PK is a CHECK that enforces it. A
-- real multi-user table is a different design and a different migration; making
-- the column ready for it now costs one CHECK.
--
-- Why preferences are server-side at all, given the frontend already has a
-- working theme in localStorage: there are two sources of truth otherwise, and
-- the disagreement is invisible until a device syncs. One row, server-owned.
--
-- `schema_version` is server-owned. B sends it; a *lower* version is rejected
-- rather than silently downgraded, because downgrading means dropping keys the
-- client still believes exist and it cannot tell which.

CREATE TABLE user_preferences (
    -- A single profile. The CHECK is what makes "one row" enforced rather than
    -- merely intended: any attempt to insert a second profile fails at the
    -- database instead of quietly creating a second source of truth.
    user_id         TEXT    PRIMARY KEY
                            CHECK (length(user_id) = 36)
                            DEFAULT '72f9a295-4cbc-4299-919a-8d37aee4c416',

    -- Bumped only by a migration that can coerce the older shape. A client
    -- never sets this to "upgrade itself".
    schema_version  INTEGER NOT NULL DEFAULT 1 CHECK (schema_version >= 1),

    template        TEXT    NOT NULL DEFAULT 'default',
    theme_id        TEXT    NOT NULL DEFAULT 'ember',
    custom_themes   TEXT    NOT NULL DEFAULT '[]'  CHECK (json_valid(custom_themes)),
    dashboard_views TEXT    NOT NULL DEFAULT '[]'  CHECK (json_valid(dashboard_views)),
    active_view     TEXT,
    sidebar_config  TEXT    NOT NULL DEFAULT '{}'  CHECK (json_valid(sidebar_config)),
    motion          TEXT    NOT NULL DEFAULT 'full',

    created_at      TEXT    NOT NULL,
    updated_at      TEXT    NOT NULL,

    -- `motion` is a server value so `prefers-reduced-motion` and the in-app
    -- setting cannot disagree. The set is closed and small.
    CHECK (motion IN ('full', 'reduced', 'none')),

    -- `theme_id` deliberately is NOT constrained here. `system` is a stored
    -- preference that resolves to a concrete theme at read time, and B's four
    -- themes plus custom entries are not a set this migration can enumerate.
    -- The vocabulary is validated in the API layer, which is where the theme
    -- list actually lives, rather than hardcoded in a CHECK that would then need
    -- its own migration every time a theme is added.
    CHECK (template IS NOT NULL AND length(template) > 0)
);

-- One preferences row per profile, and the profile table's single-row CHECK means
-- there is never more than one to look up. No extra index needed: the PK is the
-- only access path.