-- A3: mark demo/QA rows so they can be excluded everywhere.
--
-- Two distinct kinds of non-user data end up in this database and conflating them
-- is how a test row ends up in a weekly report:
--
--   is_seed  demo data from `career-os seed-demo`. Legitimate to keep: it is how
--             a new install shows something, and it is what the screenshots show.
--             It must never reach a real report or a real user's counts.
--   is_test  rows created by QA harnesses and probes. Never legitimate. These are
--             my own leftovers: `QA qa-1791136451429 …` opportunities and an
--             `etag-probe-skill` row were found in the live DB on 2026-10-05.
--
-- Default 0 so every existing row and every future INSERT that does not name the
-- column is treated as real user data. The safe direction to be wrong in.
--
-- SQLite has no boolean type; 0/1 integers with a CHECK, matching how `remote`
-- is already stored in this schema.
--
-- Only opportunities and skills carry the flags. Resources have no QA rows today
-- (verified: 0), and adding two nullable columns to three tables for rows that
-- do not exist would be schema churn with no benefit. If a harness starts
-- writing resources, add the column then — with a test that fails first.

ALTER TABLE opportunities ADD COLUMN is_seed INTEGER NOT NULL DEFAULT 0
    CHECK (is_seed IN (0, 1));
ALTER TABLE opportunities ADD COLUMN is_test INTEGER NOT NULL DEFAULT 0
    CHECK (is_test IN (0, 1));

ALTER TABLE skills ADD COLUMN is_seed INTEGER NOT NULL DEFAULT 0
    CHECK (is_seed IN (0, 1));
ALTER TABLE skills ADD COLUMN is_test INTEGER NOT NULL DEFAULT 0
    CHECK (is_test IN (0, 1));

-- Backfill `is_test` on rows this project already knows are its own.
--
-- Deliberately pattern-based rather than a blanket flag: these are the exact
-- shapes my own harnesses write, so the classification is auditable by reading
-- the patterns instead of trusting a bulk UPDATE that could catch a real row.
--
-- `QA %` matches the `QA qa-<epoch-ms> <label>` rows from the QA harnesses.
-- `etag-probe-skill` is a literal, because it is one specific row and pretending
-- it is a pattern would be inventing coverage.
--
-- These rows are flagged, not deleted. Deleting is a separate, reviewed step:
-- `DELETE FROM opportunities WHERE is_test = 1` is one line, but it is
-- irreversible and these are the user's database rows, however worthless. The
-- flag makes them invisible to every query and lets the delete be deliberate.
--
-- Deliberately NOT writing to `rejects`. That table is a user-facing list of
-- upstream records the pipeline refused, and these rows were not refused by an
-- upstream -- they are leftovers I created. Filing them under `malformed_record`
-- would assert something false to make the migration look tidy.
UPDATE opportunities
   SET is_test = 1
 WHERE title LIKE 'QA %'
    OR url LIKE '%qa-%';

UPDATE skills
   SET is_test = 1
 WHERE name LIKE 'qa-%'
    OR name LIKE 'etag-probe%'
    OR name LIKE '%etag-probe%';

-- Tag the demo rows the seed command created, so `is_seed` is not a column
-- nothing ever writes. Scoped to the URLs the seeder uses, which are stable and
-- identifiable, rather than to every row in the table.
UPDATE opportunities
   SET is_seed = 1
 WHERE url LIKE 'https://demo.invalid/%'
    OR url LIKE 'https://seed.invalid/%'
    OR organizer = 'Demo Corp';

UPDATE skills
   SET is_seed = 1
 WHERE name IN ('demo-skill-one', 'demo-skill-two', 'demo-skill-three')
    OR name LIKE 'demo-%';

-- A partial index so the exclusion predicate is cheap. Queries that always carry
-- the filter get an index scan instead of a table scan plus a filter.
--
-- Kept separate from the default index on purpose: this one serves "give me real
-- rows", which is the overwhelmingly common query, and partial indexes only
-- cover the rows they name.
CREATE INDEX idx_opportunities_real
    ON opportunities (status, deadline_at)
    WHERE is_seed = 0 AND is_test = 0;

CREATE INDEX idx_skills_real
    ON skills (name)
    WHERE is_seed = 0 AND is_test = 0;