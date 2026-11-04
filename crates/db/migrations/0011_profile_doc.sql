-- Phase 5: the profile document and its uploads.
--
-- `profile_doc` is ONE row holding one schema-versioned JSON document rather
-- than eight section tables. The sections are heterogeneous lists of short
-- entries and every operation on them (add, edit, delete, include, reorder) is
-- identical, so eight tables would buy eight migrations and eight repos to
-- express one shape. `schema_version` lets an old document be migrated rather
-- than silently misread.
--
-- `uploads` stores certificate and photo files. `stored_name` is random and
-- bears no relation to `original_name`, and the files are written under the
-- data directory in `uploads/` -- never under a public folder, so an upload can
-- never be served by the static file handler by guessing a name.

CREATE TABLE IF NOT EXISTS profile_doc (
    id            INTEGER PRIMARY KEY CHECK (id = 1),
    schema_version INTEGER NOT NULL,
    doc_json      TEXT NOT NULL,
    created_at    TEXT NOT NULL,
    updated_at    TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS uploads (
    id             TEXT PRIMARY KEY,
    original_name  TEXT NOT NULL,
    stored_name    TEXT NOT NULL,
    mime           TEXT NOT NULL,
    size_bytes     INTEGER NOT NULL,
    created_at     TEXT NOT NULL
);
