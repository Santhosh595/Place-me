-- Persisted auto-update preference (Settings/Updates toggle).
-- Default OFF: automatic updates run only when the user enables them in
-- the Updates page. The timer script (scripts/auto-update.sh) reads this
-- row via the settings API state; the env var remains an install-time
-- override for headless/timer setups.
ALTER TABLE user_preferences ADD COLUMN auto_update INTEGER NOT NULL DEFAULT 0 CHECK (auto_update IN (0, 1));
