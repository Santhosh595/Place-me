-- Personal details stay out of agent prompts by default.
--
-- The reader can opt in when a task genuinely needs them (for example, a
-- resume review that must reproduce a name). Skills, goals, roadmap items and
-- application counts are unaffected.
ALTER TABLE agent_settings ADD COLUMN share_personal_details INTEGER NOT NULL DEFAULT 0;
