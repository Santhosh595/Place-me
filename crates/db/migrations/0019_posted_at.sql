-- When the source says the listing was posted.
--
-- The feed is built around `deadline_at`, and SimplifyJobs publishes ~4,700 open
-- listings of which not one carries a deadline. Without a second date the app
-- cannot say how old anything is, cannot order the undated half of the feed, and
-- cannot age anything out.
--
-- NULL means the source gave nothing usable, and the UI falls back to
-- `first_seen_at` and says so. It is never backfilled from `first_seen_at`:
-- filling it would make every existing row claim to have been posted the day we
-- first noticed it, which is a fabricated date under a real column name.
ALTER TABLE opportunities ADD COLUMN posted_at TEXT;

-- The undated half of the feed is ordered by this, newest first.
CREATE INDEX idx_opportunities_posted_at ON opportunities (posted_at DESC);
