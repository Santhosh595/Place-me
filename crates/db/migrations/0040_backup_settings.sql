-- Cloud backup settings (Settings -> Backup).
-- Sealed JSON object (secret_box) holding the Google OAuth client
-- credentials, refresh token, Drive folder id, cadence and last-run
-- markers; only derived state (connected? last backup when?) is ever
-- returned by the API. Nullable: NULL means "never configured".
ALTER TABLE user_preferences ADD COLUMN backup_settings TEXT;
