-- College records extracted from a transcript or marksheet.
--
-- The source document is a workspace document, so the original bytes live in
-- exactly one place and the college page can link to the reader instead of
-- keeping a second copy. A deleted workspace document leaves the record and its
-- raw extraction intact; only the link becomes NULL.
--
-- Scalar fields keep both the parsed value and the reader's current value.
-- `corrected` is set when they differ, so a hand edit never erases the evidence
-- of what the parser read. Subject rows keep the parsed JSON row for the same
-- reason.

CREATE TABLE college_records (
    id TEXT PRIMARY KEY NOT NULL,
    source_doc_id TEXT REFERENCES workspace_docs (id) ON DELETE SET NULL,
    source_title TEXT,
    -- text-layer | ocr | none
    extraction_method TEXT NOT NULL DEFAULT 'none',
    extraction_note TEXT,
    raw_text TEXT,
    raw_text_chars INTEGER NOT NULL DEFAULT 0,
    -- The profile education entry this record last wrote. NULL until the reader
    -- explicitly asks for it.
    resume_entry_id TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX college_records_created ON college_records (created_at DESC);

CREATE TABLE college_fields (
    record_id TEXT NOT NULL REFERENCES college_records (id) ON DELETE CASCADE,
    field TEXT NOT NULL,
    -- What the parser found. NULL means the document did not state it.
    extracted_value TEXT,
    -- What the reader wants. Usually equal to extracted_value; editable.
    value TEXT,
    -- The source line, kept beside the value so a correction can be checked.
    evidence TEXT,
    corrected INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (record_id, field)
);

CREATE TABLE college_subjects (
    id TEXT PRIMARY KEY NOT NULL,
    record_id TEXT NOT NULL REFERENCES college_records (id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    semester TEXT,
    code TEXT,
    name TEXT,
    attendance TEXT,
    internal_marks TEXT,
    external_marks TEXT,
    total_marks TEXT,
    max_marks TEXT,
    grade TEXT,
    credits TEXT,
    evidence TEXT,
    -- The parsed row as JSON, before any edit. NULL for a reader-added row.
    extracted_json TEXT,
    corrected INTEGER NOT NULL DEFAULT 0
);

CREATE INDEX college_subjects_record ON college_subjects (record_id, position);
