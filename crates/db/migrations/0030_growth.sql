-- Career growth workspace.
--
-- One row is one thing the reader chose to record: a brag entry, a STAR story,
-- a contact, an offer, a learning task, and so on. The `kind` column is the
-- feature; the structured detail lives in `data` as a JSON object. Keeping the
-- shared columns explicit (title, status, due date, company, role, url) lets the
-- list, the calendar and the overview query without opening every JSON payload.
--
-- `data` is constrained to a JSON object: an array or scalar would make the
-- per-kind field definitions meaningless. SQLite's json_valid is available in
-- the bundled build.

CREATE TABLE growth_items (
    id          TEXT PRIMARY KEY,
    kind        TEXT NOT NULL,
    title       TEXT NOT NULL,
    status      TEXT NOT NULL DEFAULT 'open'
                    CHECK (status IN ('open', 'active', 'done', 'archived')),
    due_date    TEXT,
    company     TEXT,
    role        TEXT,
    url         TEXT,
    tags        TEXT NOT NULL DEFAULT '[]',
    data        TEXT NOT NULL DEFAULT '{}'
                    CHECK (json_valid(data) AND json_type(data) = 'object'),
    created_at  TEXT NOT NULL,
    updated_at  TEXT NOT NULL
);

CREATE INDEX idx_growth_kind ON growth_items (kind, status);
CREATE INDEX idx_growth_due ON growth_items (due_date);
CREATE INDEX idx_growth_status ON growth_items (status);

-- Applications gain the two facts the conversion view needs: where the lead
-- came from, and which resume variant went out. Both are optional; an older row
-- is not guessed into either.
ALTER TABLE applications ADD COLUMN source TEXT;
ALTER TABLE applications ADD COLUMN resume_variant_id TEXT;

CREATE INDEX idx_applications_source ON applications (source);
