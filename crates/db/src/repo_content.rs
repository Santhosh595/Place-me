use chrono::{DateTime, Utc};
use sqlx::sqlite::SqliteRow;
use sqlx::SqlitePool;

use career_os_core::content::{
    ContentBatch, ContentChannel, ContentPost, ContentSchedule, GeneratedPost, NewContentPost,
    MANUAL_BRIEF,
};
use career_os_core::ids::{ContentBatchId, ContentPostId, ContentScheduleId};

use crate::error::{DbError, Result};
use crate::row::{flag, int, opt_string, string, wire_instant};

pub struct SqliteContentRepo {
    pool: SqlitePool,
}

impl SqliteContentRepo {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub async fn list_channels(&self) -> Result<Vec<ContentChannel>> {
        let rows = sqlx::query(
            "SELECT platform, enabled, handle, notes, updated_at
               FROM content_channels ORDER BY platform",
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.iter().map(map_channel).collect())
    }

    pub async fn update_channel(
        &self,
        platform: &str,
        enabled: bool,
        handle: Option<&str>,
        notes: Option<&str>,
        now: DateTime<Utc>,
    ) -> Result<Option<ContentChannel>> {
        let result = sqlx::query(
            "UPDATE content_channels
                SET enabled = ?, handle = ?, notes = ?, updated_at = ?
              WHERE platform = ?",
        )
        .bind(if enabled { 1 } else { 0 })
        .bind(handle)
        .bind(notes)
        .bind(wire_instant(now))
        .bind(platform)
        .execute(&self.pool)
        .await?;
        if result.rows_affected() == 0 {
            return Ok(None);
        }
        let row = sqlx::query(
            "SELECT platform, enabled, handle, notes, updated_at
               FROM content_channels WHERE platform = ?",
        )
        .bind(platform)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.as_ref().map(map_channel))
    }

    pub async fn create_batch(
        &self,
        week_start: &str,
        brief: &str,
        model: Option<&str>,
        posts: &[GeneratedPost],
        now: DateTime<Utc>,
    ) -> Result<ContentBatch> {
        let id = ContentBatchId::new();
        let stamp = wire_instant(now);
        let mut tx = self.pool.begin().await?;
        sqlx::query(
            "INSERT INTO content_batches (id, week_start, status, brief, model, created_at)
             VALUES (?, ?, 'draft', ?, ?, ?)",
        )
        .bind(id.to_string())
        .bind(week_start)
        .bind(brief)
        .bind(model)
        .bind(&stamp)
        .execute(&mut *tx)
        .await?;
        for post in posts {
            let post_id = ContentPostId::new();
            sqlx::query(
                "INSERT INTO content_posts
                    (id, batch_id, platform, kind, title, body, media_note, link,
                     scheduled_for, status, created_at, updated_at)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, 'draft', ?, ?)",
            )
            .bind(post_id.to_string())
            .bind(id.to_string())
            .bind(&post.platform)
            .bind(&post.kind)
            .bind(&post.title)
            .bind(&post.body)
            .bind(&post.media_note)
            .bind(&post.link)
            .bind(&post.scheduled_for)
            .bind(&stamp)
            .bind(&stamp)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        self.get_batch(id)
            .await?
            .ok_or_else(|| DbError::corrupt("content_batch", "id", id.to_string()))
    }

    pub async fn list_batches(&self, limit: i64) -> Result<Vec<ContentBatch>> {
        let rows = sqlx::query(
            "SELECT id, week_start, status, brief, model, created_at, approved_at
               FROM content_batches ORDER BY created_at DESC LIMIT ?",
        )
        .bind(limit.clamp(1, 40))
        .fetch_all(&self.pool)
        .await?;
        let mut out = Vec::with_capacity(rows.len());
        for row in &rows {
            let id = ContentBatchId::parse(&string(row, "id"))
                .map_err(|e| DbError::corrupt("content_batch", "id", e))?;
            out.push(self.batch_from_row(row, id).await?);
        }
        Ok(out)
    }

    pub async fn get_batch(&self, id: ContentBatchId) -> Result<Option<ContentBatch>> {
        let row = sqlx::query(
            "SELECT id, week_start, status, brief, model, created_at, approved_at
               FROM content_batches WHERE id = ?",
        )
        .bind(id.to_string())
        .fetch_optional(&self.pool)
        .await?;
        match row {
            Some(row) => Ok(Some(self.batch_from_row(&row, id).await?)),
            None => Ok(None),
        }
    }

    async fn batch_from_row(&self, row: &SqliteRow, id: ContentBatchId) -> Result<ContentBatch> {
        let posts = sqlx::query(
            "SELECT id, batch_id, platform, kind, title, body, media_note,
                    media_url, media_path, media_kind, media_name, link,
                    scheduled_for, status, external_url, error, publish_attempts,
                    created_at, updated_at
               FROM content_posts WHERE batch_id = ?
              ORDER BY scheduled_for IS NULL, scheduled_for ASC, platform ASC",
        )
        .bind(id.to_string())
        .fetch_all(&self.pool)
        .await?;
        Ok(ContentBatch {
            id: id.to_string(),
            week_start: string(row, "week_start"),
            status: string(row, "status"),
            brief: string(row, "brief"),
            model: opt_string(row, "model"),
            manual: string(row, "brief") == MANUAL_BRIEF,
            created_at: string(row, "created_at"),
            approved_at: opt_string(row, "approved_at"),
            posts: posts.iter().map(map_post).collect::<Result<Vec<_>>>()?,
        })
    }

    pub async fn approve_batch(
        &self,
        id: ContentBatchId,
        now: DateTime<Utc>,
    ) -> Result<Option<ContentBatch>> {
        let stamp = wire_instant(now);
        let mut tx = self.pool.begin().await?;
        let result = sqlx::query(
            "UPDATE content_batches SET status = 'approved', approved_at = ?
              WHERE id = ? AND status = 'draft'",
        )
        .bind(&stamp)
        .bind(id.to_string())
        .execute(&mut *tx)
        .await?;
        if result.rows_affected() == 0 {
            return self.get_batch(id).await;
        }
        sqlx::query(
            "UPDATE content_posts SET status = 'approved', updated_at = ?
              WHERE batch_id = ? AND status = 'draft'",
        )
        .bind(&stamp)
        .bind(id.to_string())
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        self.get_batch(id).await
    }

    pub async fn get_post(&self, id: ContentPostId) -> Result<Option<ContentPost>> {
        let row = sqlx::query(
            "SELECT id, batch_id, platform, kind, title, body, media_note,
                    media_url, media_path, media_kind, media_name, link,
                    scheduled_for, status, external_url, error, publish_attempts,
                    created_at, updated_at
               FROM content_posts WHERE id = ?",
        )
        .bind(id.to_string())
        .fetch_optional(&self.pool)
        .await?;
        row.as_ref().map(map_post).transpose()
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn update_post(
        &self,
        id: ContentPostId,
        title: &str,
        body: &str,
        media_note: Option<&str>,
        media_url: Option<&str>,
        media_path: Option<&str>,
        media_kind: Option<&str>,
        media_name: Option<&str>,
        link: Option<&str>,
        scheduled_for: Option<&str>,
        status: &str,
        now: DateTime<Utc>,
    ) -> Result<Option<ContentPost>> {
        let result = sqlx::query(
            "UPDATE content_posts
                SET title = ?, body = ?, media_note = ?, media_url = ?, media_path = ?,
                    media_kind = ?, media_name = ?, link = ?, scheduled_for = ?,
                    status = ?, error = NULL, updated_at = ?
              WHERE id = ?",
        )
        .bind(title)
        .bind(body)
        .bind(media_note)
        .bind(media_url)
        .bind(media_path)
        .bind(media_kind)
        .bind(media_name)
        .bind(link)
        .bind(scheduled_for)
        .bind(status)
        .bind(wire_instant(now))
        .bind(id.to_string())
        .execute(&self.pool)
        .await?;
        if result.rows_affected() == 0 {
            return Ok(None);
        }
        self.get_post(id).await
    }

    pub async fn mark_published(
        &self,
        id: ContentPostId,
        url: Option<&str>,
        now: DateTime<Utc>,
    ) -> Result<Option<ContentPost>> {
        sqlx::query(
            "UPDATE content_posts
                SET status = 'published', external_url = COALESCE(?, external_url),
                    error = NULL, updated_at = ?
              WHERE id = ?",
        )
        .bind(url)
        .bind(wire_instant(now))
        .bind(id.to_string())
        .execute(&self.pool)
        .await?;
        self.get_post(id).await
    }

    pub async fn mark_error(
        &self,
        id: ContentPostId,
        error: &str,
        now: DateTime<Utc>,
    ) -> Result<()> {
        sqlx::query("UPDATE content_posts SET error = ?, updated_at = ? WHERE id = ?")
            .bind(error)
            .bind(wire_instant(now))
            .bind(id.to_string())
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn create_manual_post(
        &self,
        post: &NewContentPost,
        week_start: &str,
        now: DateTime<Utc>,
    ) -> Result<ContentPost> {
        let batch_id = ContentBatchId::new();
        let post_id = ContentPostId::new();
        let stamp = wire_instant(now);
        let mut tx = self.pool.begin().await?;
        sqlx::query(
            "INSERT INTO content_batches
                (id, week_start, status, brief, model, created_at, approved_at)
             VALUES (?, ?, 'approved', ?, NULL, ?, ?)",
        )
        .bind(batch_id.to_string())
        .bind(week_start)
        .bind(MANUAL_BRIEF)
        .bind(&stamp)
        .bind(&stamp)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "INSERT INTO content_posts
                (id, batch_id, platform, kind, title, body, media_note, media_url,
                 media_path, media_kind, media_name, link, scheduled_for, status,
                 created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(post_id.to_string())
        .bind(batch_id.to_string())
        .bind(&post.platform)
        .bind(&post.kind)
        .bind(&post.title)
        .bind(&post.body)
        .bind(&post.media_note)
        .bind(&post.media_url)
        .bind(&post.media_path)
        .bind(&post.media_kind)
        .bind(&post.media_name)
        .bind(&post.link)
        .bind(&post.scheduled_for)
        .bind(&post.status)
        .bind(&stamp)
        .bind(&stamp)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        self.get_post(post_id)
            .await?
            .ok_or_else(|| DbError::corrupt("content_post", "id", post_id.to_string()))
    }

    pub async fn list_queue(&self, limit: i64) -> Result<Vec<ContentPost>> {
        let rows = sqlx::query(
            "SELECT id, batch_id, platform, kind, title, body, media_note,
                    media_url, media_path, media_kind, media_name, link,
                    scheduled_for, status, external_url, error, publish_attempts,
                    created_at, updated_at
               FROM content_posts
              WHERE status IN ('draft', 'approved', 'failed')
              ORDER BY scheduled_for IS NULL, scheduled_for ASC, created_at DESC
              LIMIT ?",
        )
        .bind(limit.clamp(1, 100))
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(map_post).collect()
    }

    pub async fn due_posts(&self, now: DateTime<Utc>, limit: i64) -> Result<Vec<ContentPost>> {
        let rows = sqlx::query(
            "SELECT id, batch_id, platform, kind, title, body, media_note,
                    media_url, media_path, media_kind, media_name, link,
                    scheduled_for, status, external_url, error, publish_attempts,
                    created_at, updated_at
               FROM content_posts
              WHERE status = 'approved' AND scheduled_for IS NOT NULL AND scheduled_for <= ?
              ORDER BY scheduled_for ASC LIMIT ?",
        )
        .bind(wire_instant(now))
        .bind(limit.clamp(1, 20))
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(map_post).collect()
    }

    pub async fn fail_post(
        &self,
        id: ContentPostId,
        error: &str,
        now: DateTime<Utc>,
    ) -> Result<Option<ContentPost>> {
        sqlx::query(
            "UPDATE content_posts
                SET status = 'failed', error = ?, publish_attempts = publish_attempts + 1,
                    updated_at = ?
              WHERE id = ?",
        )
        .bind(error)
        .bind(wire_instant(now))
        .bind(id.to_string())
        .execute(&self.pool)
        .await?;
        self.get_post(id).await
    }

    pub async fn retry_post(
        &self,
        id: ContentPostId,
        now: DateTime<Utc>,
    ) -> Result<Option<ContentPost>> {
        sqlx::query(
            "UPDATE content_posts SET status = 'approved', error = NULL, updated_at = ?
              WHERE id = ? AND status = 'failed'",
        )
        .bind(wire_instant(now))
        .bind(id.to_string())
        .execute(&self.pool)
        .await?;
        self.get_post(id).await
    }

    pub async fn list_schedules(&self) -> Result<Vec<ContentSchedule>> {
        let rows = sqlx::query(SCHEDULE_SELECT).fetch_all(&self.pool).await?;
        Ok(rows.iter().map(map_schedule).collect())
    }

    pub async fn get_schedule(&self, id: ContentScheduleId) -> Result<Option<ContentSchedule>> {
        let row = sqlx::query(&format!("{SCHEDULE_SELECT} WHERE id = ?"))
            .bind(id.to_string())
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.as_ref().map(map_schedule))
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn create_schedule(
        &self,
        name: &str,
        brief: &str,
        cron: &str,
        enabled: bool,
        next_run_at: Option<DateTime<Utc>>,
        now: DateTime<Utc>,
    ) -> Result<ContentSchedule> {
        let id = ContentScheduleId::new();
        let stamp = wire_instant(now);
        sqlx::query(
            "INSERT INTO content_schedules
                (id, name, brief, cron, enabled, next_run_at, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(id.to_string())
        .bind(name)
        .bind(brief)
        .bind(cron)
        .bind(if enabled { 1 } else { 0 })
        .bind(next_run_at.map(wire_instant))
        .bind(&stamp)
        .bind(&stamp)
        .execute(&self.pool)
        .await?;
        self.get_schedule(id)
            .await?
            .ok_or_else(|| DbError::corrupt("content_schedule", "id", id.to_string()))
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn update_schedule(
        &self,
        id: ContentScheduleId,
        name: &str,
        brief: &str,
        cron: &str,
        enabled: bool,
        next_run_at: Option<DateTime<Utc>>,
        now: DateTime<Utc>,
    ) -> Result<Option<ContentSchedule>> {
        let result = sqlx::query(
            "UPDATE content_schedules
                SET name = ?, brief = ?, cron = ?, enabled = ?, next_run_at = ?,
                    updated_at = ?
              WHERE id = ?",
        )
        .bind(name)
        .bind(brief)
        .bind(cron)
        .bind(if enabled { 1 } else { 0 })
        .bind(next_run_at.map(wire_instant))
        .bind(wire_instant(now))
        .bind(id.to_string())
        .execute(&self.pool)
        .await?;
        if result.rows_affected() == 0 {
            return Ok(None);
        }
        self.get_schedule(id).await
    }

    pub async fn delete_schedule(&self, id: ContentScheduleId) -> Result<bool> {
        let result = sqlx::query("DELETE FROM content_schedules WHERE id = ?")
            .bind(id.to_string())
            .execute(&self.pool)
            .await?;
        Ok(result.rows_affected() > 0)
    }

    pub async fn due_schedules(
        &self,
        now: DateTime<Utc>,
        limit: i64,
    ) -> Result<Vec<ContentSchedule>> {
        let rows = sqlx::query(&format!(
            "{SCHEDULE_SELECT}
              WHERE enabled = 1 AND next_run_at IS NOT NULL AND next_run_at <= ?
              ORDER BY next_run_at ASC LIMIT ?"
        ))
        .bind(wire_instant(now))
        .bind(limit.clamp(1, 10))
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.iter().map(map_schedule).collect())
    }

    pub async fn claim_schedule(
        &self,
        id: ContentScheduleId,
        expected_next: &str,
        next_run_at: Option<DateTime<Utc>>,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        let result = sqlx::query(
            "UPDATE content_schedules
                SET next_run_at = ?, updated_at = ?
              WHERE id = ? AND enabled = 1 AND next_run_at = ?",
        )
        .bind(next_run_at.map(wire_instant))
        .bind(wire_instant(now))
        .bind(id.to_string())
        .bind(expected_next)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() == 1)
    }

    pub async fn record_schedule_run(
        &self,
        id: ContentScheduleId,
        batch_id: &str,
        now: DateTime<Utc>,
    ) -> Result<()> {
        sqlx::query(
            "UPDATE content_schedules
                SET last_run_at = ?, last_batch_id = ?, last_error = NULL, updated_at = ?
              WHERE id = ?",
        )
        .bind(wire_instant(now))
        .bind(batch_id)
        .bind(wire_instant(now))
        .bind(id.to_string())
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn record_schedule_error(
        &self,
        id: ContentScheduleId,
        error: &str,
        now: DateTime<Utc>,
    ) -> Result<()> {
        sqlx::query(
            "UPDATE content_schedules
                SET last_run_at = ?, last_error = ?, updated_at = ?
              WHERE id = ?",
        )
        .bind(wire_instant(now))
        .bind(error)
        .bind(wire_instant(now))
        .bind(id.to_string())
        .execute(&self.pool)
        .await?;
        Ok(())
    }
}

const SCHEDULE_SELECT: &str = "SELECT id, name, brief, cron, enabled, next_run_at,
       last_run_at, last_batch_id, last_error, created_at, updated_at
  FROM content_schedules";

fn map_channel(row: &SqliteRow) -> ContentChannel {
    ContentChannel {
        platform: string(row, "platform"),
        enabled: flag(row, "enabled"),
        handle: opt_string(row, "handle"),
        notes: opt_string(row, "notes"),
        updated_at: string(row, "updated_at"),
    }
}

fn map_post(row: &SqliteRow) -> Result<ContentPost> {
    Ok(ContentPost {
        id: ContentPostId::parse(&string(row, "id"))
            .map_err(|e| DbError::corrupt("content_post", "id", e))?
            .to_string(),
        batch_id: string(row, "batch_id"),
        platform: string(row, "platform"),
        kind: string(row, "kind"),
        title: string(row, "title"),
        body: string(row, "body"),
        media_note: opt_string(row, "media_note"),
        media_url: opt_string(row, "media_url"),
        media_path: opt_string(row, "media_path"),
        media_kind: opt_string(row, "media_kind"),
        media_name: opt_string(row, "media_name"),
        link: opt_string(row, "link"),
        scheduled_for: opt_string(row, "scheduled_for"),
        status: string(row, "status"),
        external_url: opt_string(row, "external_url"),
        error: opt_string(row, "error"),
        publish_attempts: int(row, "publish_attempts"),
        created_at: string(row, "created_at"),
        updated_at: string(row, "updated_at"),
    })
}

fn map_schedule(row: &SqliteRow) -> ContentSchedule {
    ContentSchedule {
        id: string(row, "id"),
        name: string(row, "name"),
        brief: string(row, "brief"),
        cron: string(row, "cron"),
        enabled: flag(row, "enabled"),
        next_run_at: opt_string(row, "next_run_at"),
        last_run_at: opt_string(row, "last_run_at"),
        last_batch_id: opt_string(row, "last_batch_id"),
        last_error: opt_string(row, "last_error"),
        created_at: string(row, "created_at"),
        updated_at: string(row, "updated_at"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pool::open_in_memory;
    use chrono::TimeZone;

    fn manual_post(status: &str, scheduled_for: Option<&str>) -> NewContentPost {
        NewContentPost {
            platform: "linkedin".into(),
            kind: "post".into(),
            title: "A measured update".into(),
            body: "What changed and what is still unproven.".into(),
            media_note: None,
            media_url: None,
            media_path: None,
            media_kind: None,
            media_name: None,
            link: None,
            scheduled_for: scheduled_for.map(str::to_string),
            status: status.into(),
        }
    }

    #[tokio::test]
    async fn a_manual_post_is_approved_and_queued() {
        let repo = SqliteContentRepo::new(open_in_memory().await.expect("db"));
        let now = Utc.with_ymd_and_hms(2026, 10, 26, 9, 0, 0).unwrap();
        let post = repo
            .create_manual_post(
                &manual_post("approved", Some("2026-10-26T09:00:00Z")),
                "2026-10-26",
                now,
            )
            .await
            .unwrap();
        assert_eq!(post.status, "approved");
        assert_eq!(post.publish_attempts, 0);
        let queue = repo.list_queue(10).await.unwrap();
        assert_eq!(queue.len(), 1);
        let batch = repo
            .get_batch(ContentBatchId::parse(&post.batch_id).unwrap())
            .await
            .unwrap()
            .unwrap();
        assert!(batch.manual);
    }

    #[tokio::test]
    async fn only_approved_due_posts_are_due_and_a_failure_can_be_retried() {
        let repo = SqliteContentRepo::new(open_in_memory().await.expect("db"));
        let now = Utc.with_ymd_and_hms(2026, 10, 26, 9, 0, 0).unwrap();
        let due = repo
            .create_manual_post(
                &manual_post("approved", Some("2026-10-26T08:00:00Z")),
                "2026-10-26",
                now,
            )
            .await
            .unwrap();
        repo.create_manual_post(
            &manual_post("draft", Some("2026-10-26T08:00:00Z")),
            "2026-10-26",
            now,
        )
        .await
        .unwrap();
        repo.create_manual_post(
            &manual_post("approved", Some("2026-10-26T10:00:00Z")),
            "2026-10-26",
            now,
        )
        .await
        .unwrap();
        let rows = repo.due_posts(now, 10).await.unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, due.id);

        let id = ContentPostId::parse(&due.id).unwrap();
        let failed = repo
            .fail_post(id, "LinkedIn refused the post", now)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(failed.status, "failed");
        assert_eq!(failed.publish_attempts, 1);
        assert!(repo.due_posts(now, 10).await.unwrap().is_empty());

        let retried = repo.retry_post(id, now).await.unwrap().unwrap();
        assert_eq!(retried.status, "approved");
        assert!(retried.error.is_none());
        assert_eq!(repo.due_posts(now, 10).await.unwrap().len(), 1);
    }
}
