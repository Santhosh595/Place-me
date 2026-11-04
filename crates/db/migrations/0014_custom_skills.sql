-- Skills the reader adds themselves.
--
-- Why this is a table and not a field on the profile: the skill dictionary in
-- data/skills.json is a fixed, shared, editable-by-the-repo list, and a reader
-- who needs a skill it does not have ("Internal Pager API") needs somewhere to
-- put it that does not fork the shipped file.
--
-- `canonical` is the display name and `aliases` are the spellings that should
-- resolve to it. Both are lowercased on the way in by the handler, because the
-- matcher works in lowercase and a capitalised alias that silently never
-- matches is worse than one that was rejected.
--
-- UNIQUE on canonical so the same skill cannot be added twice under two
-- spellings -- which would make the analysis count it twice.

CREATE TABLE custom_skills (
    id          TEXT PRIMARY KEY,
    canonical   TEXT NOT NULL UNIQUE,
    aliases     TEXT NOT NULL DEFAULT '',
    created_at  TEXT NOT NULL
);