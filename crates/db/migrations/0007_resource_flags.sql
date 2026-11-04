-- A3 follow-up: flags for `resources`, and the gap where a flagged row could
-- still reach an export.
--
-- `0005` added `is_seed`/`is_test` to `opportunities` and `skills` only. That was
-- a deliberate call at the time — resources had no QA rows, so two more nullable
-- columns on a third table looked like churn for nothing. Resources now need it:
-- `demo-skill-one`-style fixtures and the `DEMO` resources from the seed command
-- are the same class of row, and a harness that starts writing resources has
-- nowhere to mark them.
--
-- Deliberately `NOT NULL DEFAULT 0` again: an INSERT that does not name the column
-- is real user data. The direction to be wrong in.

ALTER TABLE resources ADD COLUMN is_seed INTEGER NOT NULL DEFAULT 0
    CHECK (is_seed IN (0, 1));
ALTER TABLE resources ADD COLUMN is_test INTEGER NOT NULL DEFAULT 0
    CHECK (is_test IN (0, 1));

-- Backfill, same audit-by-pattern approach as 0005: the shapes are readable in
-- the WHERE clause rather than hidden inside a bulk UPDATE someone has to trust.
--
-- `demo.invalid` and `seed.invalid` are reserved TLDs (RFC 2606), so a URL
-- containing one is by definition a placeholder and can never be a real row the
-- user added. That makes this the one backfill in the project that is provably
-- safe rather than pattern-matched.
UPDATE resources
   SET is_seed = 1
 WHERE url LIKE '%demo.invalid/%'
    OR url LIKE '%seed.invalid/%'
    OR title LIKE 'DEMO %'
    OR title LIKE 'Demo %'
    OR description LIKE '%demo.invalid%';

-- The QA harness resources, matching the `qa-%` / probe shapes.
UPDATE resources
   SET is_test = 1
 WHERE title LIKE 'QA %'
    OR url LIKE '%qa-%'
    OR url LIKE '%etag-probe%';

-- Same partial index treatment as 0005: the common query is "real resources",
-- and a partial index only covers the rows it names, so this is separate from the
-- default ordering index rather than a replacement.
CREATE INDEX idx_resources_real
    ON resources (status, created_at)
    WHERE is_seed = 0 AND is_test = 0;

-- One flag definition for all three tables.
--
-- `REAL_ONLY` is written per-table because SQLite cannot parameterise a table
-- name, but the *predicate* is the same two comparisons in every case. Adding a
-- fourth table means copying these two clauses and nothing else.
--
-- The export is NOT excluded from this. That is a deliberate reversal of the
-- decision made in 0005, and the reason is worth recording:
--
-- `all()` feeds the backup export, and the original argument was "a backup that
-- silently drops rows is not a backup". That argument is still correct for a
-- *backup*. But the same function also served the JSON/CSV export and the
-- calendar, which are not backups -- they are views of the user's data that the
-- user sends to a recruiter, an employer or a calendar client. Shipping a
-- `QA qa-1791136451429 A` row from a previous test run into a job application
-- export is worse than losing it.
--
-- So the two are now separated: `all()` keeps everything for the maintenance
-- backup, and `export_all()` filters, which is what the user-facing exports
-- actually want. Both behaviours are pinned by tests in
-- `crates/api/tests/seed_leakage.rs`.