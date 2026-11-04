-- A5: the `activity` and `applications` tables had no `is_seed`/`is_test` flags,
-- which is why A3 missed them entirely.
--
-- What A3 fixed was the tables I audited by hand. This migration exists because
-- the audit was a list of tables I remembered to check, and the two I forgot were
-- exactly the two a person would notice in the UI:
--
--   - `activity` held 42 rows from `career-os seed`. The counts were `(day % 3) + 1`
--     per source, which renders as a perfectly regular 3/2/1 bar pattern and a
--     21-day streak, on a database where every connector was disabled and
--     `last_success_at` was null. The dashboard was reporting the user's
--     productivity from demo data.
--   - `applications` held one seeded row: Vercel / Full-Stack Engineer, status `oa`.
--     `oa` is a legitimate value in the CHECK list, so nothing flagged it as odd --
--     it simply looked like a real application the user had made.
--
-- Same reasoning as 0005 and 0007, applied to the tables that were missed: an
-- INSERT that does not name these columns is real user data, so the default stays
-- 0 and the direction to be wrong in is "show the user's own row".
--
-- Deliberately NOT deleting these rows in the migration. The A3 purge was a
-- separate, backed-up step with the data inspected first; doing that inside a
-- migration means no chance to look at what is about to go. The A5 cleanup is the
-- same shape: migrate, verify, then remove under backup.

ALTER TABLE activity ADD COLUMN is_seed INTEGER NOT NULL DEFAULT 0
    CHECK (is_seed IN (0, 1));
ALTER TABLE activity ADD COLUMN is_test INTEGER NOT NULL DEFAULT 0
    CHECK (is_test IN (0, 1));

ALTER TABLE applications ADD COLUMN is_seed INTEGER NOT NULL DEFAULT 0
    CHECK (is_seed IN (0, 1));
ALTER TABLE applications ADD COLUMN is_test INTEGER NOT NULL DEFAULT 0
    CHECK (is_test IN (0, 1));

-- Backfill. Readable predicates rather than a bulk UPDATE someone has to trust.
--
-- For `activity` the giveaway is structural, not textual: seed writes the same
-- count for github and leetcode on the same day, and leaves `details` NULL. A real
-- github commit count and a real leetcode submission count agreeing exactly, on
-- every one of 21 days, is not something two independent APIs do.
UPDATE activity
   SET is_seed = 1
 WHERE details IS NULL
   AND date >= date('now', '-30 days')
   AND EXISTS (
       SELECT 1 FROM activity a2
        WHERE a2.date = activity.date
          AND a2.source <> activity.source
          AND a2.count = activity.count
   );

-- No second clause. There was going to be one -- "the seeder's counts are only ever
-- 1, 2 or 3", as a cheap catch-all -- and checking it on a copy first showed the
-- reasoning was wrong: the 21 rows are `(day % 3) + 1` where `day` counts *back*
-- from today, so they land on all seven weekdays, not three. The counts really are
-- 1..3, but they are the *ordinary* values for a day's activity, so a predicate on
-- them alone would flag a real quiet day. The mirrored-count condition above is
-- the discriminator, and it is the one that survives scrutiny.

-- One thing the dry run did settle: the 30-day window is doing real work, not
-- decoration. A same-count github/leetcode pair on an older date is left alone,
-- because that is a plausible coincidence. Windowing trades a little recall for
-- not hiding a user's own history, which is the right way round for a filter whose
-- failure mode is hiding real data.

-- The seeded application. Keyed on the company *and* role, because "Vercel" alone
-- could be a real row the user added -- they may well have applied to Vercel. The
-- pair, with no application the user made, is the demo row.
UPDATE applications
   SET is_seed = 1
 WHERE company = 'Vercel'
   AND role = 'Full-Stack Engineer'
   AND next_step = 'Follow up with the recruiter';

-- Partial indexes for the common "real rows only" read, as in 0005 and 0007.
CREATE INDEX idx_activity_real
    ON activity (source, date)
    WHERE is_seed = 0 AND is_test = 0;
CREATE INDEX idx_applications_real
    ON applications (status, updated_at)
    WHERE is_seed = 0 AND is_test = 0;

-- One flag definition, four tables, now.
--
-- The export reads `activity` and `applications` too. `export_all()` in
-- `crates/api/src/cache.rs` already filters opportunities, skills and resources;
-- A5 extends the same split there -- filtered for the user-facing export,
-- unfiltered for the maintenance backup.
