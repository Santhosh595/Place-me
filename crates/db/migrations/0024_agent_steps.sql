-- The agent loop's transcript, as one JSON array per run.
--
-- One column rather than a table with its own ids: a task is at most two dozen
-- steps, every read is whole-transcript, and the array is append-only until the
-- final write. The run row already owns its lifetime, so this keeps the delete
-- cascade and the ordering in one place.
ALTER TABLE agent_runs ADD COLUMN steps_json TEXT NOT NULL DEFAULT '[]';
