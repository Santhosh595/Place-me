-- The reader's hackathon history.
--
-- Separate from `opportunities`: the feed holds events they could enter, while
-- this table holds the ones they did enter. Deleting a stale feed item must not
-- delete the project, repo and result the reader recorded.
--
-- Dates are ISO `YYYY-MM-DD` or NULL. The CHECK is the same rule the UI shows:
-- an end before a start is a typo, not a range. `start_date IS NULL OR ...` is
-- deliberate so a one-day event with only an end date remains representable.

CREATE TABLE hackathons (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'planned'
        CHECK (status IN ('planned', 'participating', 'completed')),
    mode TEXT NOT NULL DEFAULT 'virtual'
        CHECK (mode IN ('in-person', 'virtual', 'hybrid')),
    location TEXT,
    start_date TEXT,
    end_date TEXT,
    role TEXT,
    project_name TEXT,
    repo_url TEXT,
    demo_url TEXT,
    tech_stack TEXT,
    team TEXT,
    outcome TEXT,
    summary TEXT,
    highlights TEXT,
    -- The profile entry this row last wrote. Null until the reader explicitly
    -- adds it to the resume; a hackathon is not silently put on a resume.
    resume_entry_id TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    CHECK (
        start_date IS NULL
        OR end_date IS NULL
        OR date(end_date) >= date(start_date)
    )
);

CREATE INDEX hackathons_start ON hackathons (start_date DESC, created_at DESC);
CREATE INDEX hackathons_status ON hackathons (status, start_date DESC);
