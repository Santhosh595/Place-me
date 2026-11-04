-- The workspace: a student's own documents, in folders of their own making.
--
-- Separate from the opportunity feed and from the resume, which are both
-- generated or curated. This is a filing cabinet for things the reader
-- brought: an offer letter, a certificate, a project writeup, a transcript.
--
-- Folders are the reader's own; they are not a taxonomy the app invents. A
-- fixed folder list would put the app's idea of a category ahead of the reader's
-- actual work, and the first thing anyone does with a real filing cabinet is
-- ignore the labels that came with it.

CREATE TABLE workspace_folders (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    -- Set when this is a folder the app created rather than the reader. An app
    -- folder is deletable, but it is not deleted silently: removing it would take
    -- the reader's documents with it, so it is only offered when it is empty.
    builtin INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL
);

CREATE INDEX workspace_folders_created ON workspace_folders (created_at);

CREATE TABLE workspace_docs (
    id TEXT PRIMARY KEY NOT NULL,
    folder_id TEXT REFERENCES workspace_folders (id) ON DELETE SET NULL,
    title TEXT NOT NULL,
    -- The publisher or issuer, when there is one: a university, a company, a
    -- committer. Absent for things the reader wrote themselves, and NULL rather
    -- than "unknown" -- an empty organisation is not a fact about a document.
    organization TEXT,
    -- Where the text actually lives. The database holds the metadata and a
    -- pointer, never the bytes: a SQLite file with 40 MB of PDFs in it is a
    -- database that cannot be backed up, and the resume in this app already
    -- stores uploads this way.
    storage_path TEXT NOT NULL,
    -- What kind of document this is, as the reader selected it when uploading:
    -- pdf, image, docx, transcript, certificate, other. Kept as the reader's
    -- word rather than a MIME sniff, because a reader who says "transcript" wants
    -- it filed as a transcript and a sniffer would call it a PDF.
    doc_kind TEXT NOT NULL DEFAULT 'other',
    bytes INTEGER NOT NULL DEFAULT 0,
    -- Extracted text, when extraction succeeded. This is what the JD-to-evidence
    -- work searches. NULL when the file was stored but not read -- an image, or a
    -- PDF with no text layer -- and the app must not imply it read something it
    -- did not.
    extracted_text TEXT,
    extracted_len INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    -- A document a reader is still working on is not one the evidence matcher
    -- should cite. `ready = 0` keeps it listed but out of the search.
    ready INTEGER NOT NULL DEFAULT 1
);

CREATE INDEX workspace_docs_folder ON workspace_docs (folder_id, created_at DESC);

-- The reader's own document, in the reader's own folder. Nullable so a document
-- at the top level is a document without a folder rather than an error.
