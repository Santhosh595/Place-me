-- Notification channel settings (Settings -> Notifications).
-- Sealed JSON object (secret_box) holding per-channel values; only
-- configured/empty state is ever returned by the API.
ALTER TABLE user_preferences ADD COLUMN notification_settings TEXT;
