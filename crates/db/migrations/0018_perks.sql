-- Student perks.
--
-- Not opportunities. A perk is not something you apply to and can be rejected
-- from, so putting one in `opportunities` would put "free ChatGPT for 3
-- months" in a feed whose every other row is measured by days-to-deadline and
-- relevance score. It would then be sorted among roles, counted in the
-- closing-soon tile, and archived on a schedule that means nothing to it.
--
-- The source is Resourify, which publishes schema.org `SoftwareApplication`
-- records for student discounts, trials, credits and freebies. Only what that
-- markup states is stored: a missing field stays NULL rather than being filled
-- with a plausible value. A perk whose value we did not read is shown without a
-- value, not with a guess.

CREATE TABLE perks (
    id            TEXT PRIMARY KEY,
    source_id     TEXT NOT NULL,
    -- Resourify's own slug, used for dedupe on re-sync.
    external_id   TEXT NOT NULL,
    title         TEXT NOT NULL,
    -- The description as published. Verbatim, so a claim we would not repeat
    -- ourselves is still attributable to the publisher.
    description   TEXT NOT NULL DEFAULT '',
    -- Resourify's category: trials, credits, discounts, freebies, promo-codes.
    category      TEXT NOT NULL DEFAULT '',
    -- Where the offer is actually redeemed. NOT resourify's own page: that page
    -- is a description of an offer, and sending a reader to it as though it were
    -- the offer is the difference between a link and a dead end.
    offer_url     TEXT NOT NULL,
    -- The page we read it from, kept so a reader can audit the summary.
    source_url    TEXT NOT NULL,
    -- ISO date from `datePublished`, or NULL when the publisher gave none.
    posted_at     TEXT,
    is_student    INTEGER NOT NULL DEFAULT 0,
    first_seen_at TEXT NOT NULL,
    last_seen_at  TEXT NOT NULL
);

-- Re-sync dedupes on the publisher's slug, not on our row id.
CREATE UNIQUE INDEX idx_perks_external ON perks(source_id, external_id);

-- The "perks for you" list is ordered by recency.
CREATE INDEX idx_perks_posted ON perks(posted_at DESC);
