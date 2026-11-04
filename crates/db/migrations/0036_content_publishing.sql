ALTER TABLE content_posts ADD COLUMN media_url TEXT;
ALTER TABLE content_posts ADD COLUMN media_path TEXT;
ALTER TABLE content_posts ADD COLUMN media_kind TEXT;
ALTER TABLE content_posts ADD COLUMN media_name TEXT;
ALTER TABLE content_posts ADD COLUMN publish_attempts INTEGER NOT NULL DEFAULT 0;
