-- Roadmap: editable milestones, the thing the mission and the gap analyzer both
-- read from.
--
-- Why a table rather than a column on `skills`: a milestone is a stage of a
-- plan ("Ship one deployed project"), and a skill is a capability ("Docker").
-- A stage can cover several skills, and a skill can sit inside several stages.
-- Forcing that into one table would mean either duplicating the skill or
-- inventing a join, and the brief asks for a milestone to be able to *link*
-- to a skill -- so the link is a real table.
--
-- `week_start` is nullable rather than a pair of ints because a template the
-- reader has copied but not scheduled yet has no week. An honest "not
-- scheduled" beats a fabricated "week 1".
--
-- `definition_of_done` is NOT NULL. A milestone you cannot tell you have
-- finished is a wish; the brief asks for one on every milestone, and making it
-- required in the schema means no code path can create the wish-shaped row.
--
-- `evidence_url` is nullable because most work has none, and an empty string
-- would be a URL that resolves to nothing.

CREATE TABLE milestones (
    id                    TEXT PRIMARY KEY,
    position              INTEGER NOT NULL,
    title                 TEXT NOT NULL,
    description           TEXT NOT NULL,
    tag                   TEXT NOT NULL,
    week_start            INTEGER,
    week_end              INTEGER,
    status                TEXT NOT NULL DEFAULT 'todo',
    definition_of_done    TEXT NOT NULL,
    evidence_url          TEXT,
    skill_id              TEXT REFERENCES skills(id) ON DELETE SET NULL,
    -- Stamped on the transition INTO done and cleared when it leaves, so it is
    -- a fact about WHEN rather than a flag that can disagree with `status`. A
    -- milestone marked done with no date cannot be placed on a timeline.
    completed_at          TEXT,
    created_at            TEXT NOT NULL,
    updated_at            TEXT NOT NULL
);

-- Position is the ordering the reader sees, so it has to be readable in order
-- without a sort on every read, and it has to be unique so two milestones can
-- never silently share a slot.
CREATE UNIQUE INDEX idx_milestones_position ON milestones(position);

-- One index per lookup the app actually does: the list in order, and "which
-- milestones does this skill belong to" when a skill is marked done.
CREATE INDEX idx_milestones_skill ON milestones(skill_id);
CREATE INDEX idx_milestones_status ON milestones(status);