//! Storage for the career-growth workspace.
//!
//! The shared columns are queryable; the per-kind detail is a JSON object. The
//! repository never invents a field: blank optional input becomes NULL, and tags
//! are stored as the cleaned list the core sent.

use chrono::{DateTime, Utc};
use sqlx::SqlitePool;

use career_os_core::growth::{clean, clean_tags, GrowthInput, GrowthItem};

use crate::error::{DbError, Result};
use crate::row::{opt_string, string, wire_instant};

const COLUMNS: &str =
    "id, kind, title, status, due_date, company, role, url, tags, data, created_at, updated_at";

fn map(row: &sqlx::sqlite::SqliteRow) -> GrowthItem {
    let tags: String = string(row, "tags");
    let data: String = string(row, "data");
    GrowthItem {
        id: string(row, "id"),
        kind: string(row, "kind"),
        title: string(row, "title"),
        status: string(row, "status"),
        due_date: opt_string(row, "due_date"),
        company: opt_string(row, "company"),
        role: opt_string(row, "role"),
        url: opt_string(row, "url"),
        tags: serde_json::from_str(&tags).unwrap_or_default(),
        data: serde_json::from_str(&data).unwrap_or_else(|_| serde_json::json!({})),
        created_at: string(row, "created_at"),
        updated_at: string(row, "updated_at"),
    }
}

#[derive(Debug, Clone)]
pub struct SqliteGrowthRepo {
    pool: SqlitePool,
}

impl SqliteGrowthRepo {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub async fn list(&self, kind: Option<&str>, status: Option<&str>) -> Result<Vec<GrowthItem>> {
        let mut sql = format!("SELECT {COLUMNS} FROM growth_items WHERE 1 = 1");
        if kind.is_some() {
            sql.push_str(" AND kind = ?");
        }
        if status.is_some() {
            sql.push_str(" AND status = ?");
        }
        sql.push_str(" ORDER BY (due_date IS NULL) ASC, due_date ASC, created_at DESC");
        let mut query = sqlx::query(&sql);
        if let Some(kind) = kind {
            query = query.bind(kind);
        }
        if let Some(status) = status {
            query = query.bind(status);
        }
        let rows = query.fetch_all(&self.pool).await?;
        Ok(rows.iter().map(map).collect())
    }

    pub async fn get(&self, id: &str) -> Result<Option<GrowthItem>> {
        let row = sqlx::query(&format!("SELECT {COLUMNS} FROM growth_items WHERE id = ?"))
            .bind(id)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.as_ref().map(map))
    }

    pub async fn create(&self, now: DateTime<Utc>, input: &GrowthInput) -> Result<GrowthItem> {
        let id = uuid::Uuid::new_v4().to_string();
        let stamp = wire_instant(now);
        let status = if input.status.trim().is_empty() {
            "open"
        } else {
            input.status.trim()
        };
        let tags = serde_json::to_string(&clean_tags(&input.tags)).unwrap_or_else(|_| "[]".into());
        let data = if input.data.is_object() {
            serde_json::to_string(&input.data).unwrap_or_else(|_| "{}".into())
        } else {
            "{}".into()
        };
        sqlx::query(
            "INSERT INTO growth_items
               (id, kind, title, status, due_date, company, role, url, tags, data,
                created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&id)
        .bind(input.kind.trim())
        .bind(input.title.trim())
        .bind(status)
        .bind(clean(input.due_date.clone()))
        .bind(clean(input.company.clone()))
        .bind(clean(input.role.clone()))
        .bind(clean(input.url.clone()))
        .bind(tags)
        .bind(data)
        .bind(&stamp)
        .bind(&stamp)
        .execute(&self.pool)
        .await?;
        self.get(&id).await?.ok_or_else(|| {
            DbError::from(career_os_core::error::Error::Internal(
                "the growth record could not be read back after it was written".into(),
            ))
        })
    }

    pub async fn update(
        &self,
        now: DateTime<Utc>,
        id: &str,
        input: &GrowthInput,
    ) -> Result<Option<GrowthItem>> {
        if self.get(id).await?.is_none() {
            return Ok(None);
        }
        let status = if input.status.trim().is_empty() {
            "open"
        } else {
            input.status.trim()
        };
        let tags = serde_json::to_string(&clean_tags(&input.tags)).unwrap_or_else(|_| "[]".into());
        let data = if input.data.is_object() {
            serde_json::to_string(&input.data).unwrap_or_else(|_| "{}".into())
        } else {
            "{}".into()
        };
        sqlx::query(
            "UPDATE growth_items SET
               kind = ?, title = ?, status = ?, due_date = ?, company = ?, role = ?,
               url = ?, tags = ?, data = ?, updated_at = ?
             WHERE id = ?",
        )
        .bind(input.kind.trim())
        .bind(input.title.trim())
        .bind(status)
        .bind(clean(input.due_date.clone()))
        .bind(clean(input.company.clone()))
        .bind(clean(input.role.clone()))
        .bind(clean(input.url.clone()))
        .bind(tags)
        .bind(data)
        .bind(wire_instant(now))
        .bind(id)
        .execute(&self.pool)
        .await?;
        self.get(id).await
    }

    pub async fn delete(&self, id: &str) -> Result<bool> {
        let out = sqlx::query("DELETE FROM growth_items WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(out.rows_affected() > 0)
    }

    pub async fn counts_by_kind(&self) -> Result<Vec<(String, i64)>> {
        let rows = sqlx::query("SELECT kind, COUNT(*) AS n FROM growth_items GROUP BY kind")
            .fetch_all(&self.pool)
            .await?;
        Ok(rows
            .iter()
            .map(|row| {
                (
                    sqlx::Row::get::<String, _>(row, "kind"),
                    sqlx::Row::get::<i64, _>(row, "n"),
                )
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use career_os_core::growth::validate;
    use serde_json::json;

    async fn repo() -> SqliteGrowthRepo {
        let pool = crate::pool::open_in_memory().await.expect("db");
        SqliteGrowthRepo::new(pool)
    }

    fn input(kind: &str, title: &str) -> GrowthInput {
        GrowthInput {
            kind: kind.into(),
            title: title.into(),
            data: json!({"impact": "cut p95 latency by 40%"}),
            tags: vec!["Rust".into(), " Rust ".into()],
            ..Default::default()
        }
    }

    #[tokio::test]
    async fn a_record_round_trips_with_its_detail_and_tags() {
        let repo = repo().await;
        let item = input("brag", "Reduced p95");
        validate(&item).expect("valid");
        let created = repo.create(Utc::now(), &item).await.expect("create");
        assert_eq!(created.title, "Reduced p95");
        assert_eq!(created.status, "open");
        assert_eq!(created.tags, vec!["Rust"]);
        assert_eq!(created.data["impact"], "cut p95 latency by 40%");

        let listed = repo.list(Some("brag"), Some("open")).await.expect("list");
        assert_eq!(listed.len(), 1);
        assert!(repo
            .list(Some("offer"), None)
            .await
            .expect("list")
            .is_empty());
    }

    #[tokio::test]
    async fn an_update_replaces_fields_and_a_delete_removes_the_row() {
        let repo = repo().await;
        let created = repo
            .create(Utc::now(), &input("commitment", "Write the draft"))
            .await
            .expect("create");
        let mut changed = input("commitment", "Ship the draft");
        changed.status = "done".into();
        changed.due_date = Some("2026-11-01".into());
        let updated = repo
            .update(Utc::now(), &created.id, &changed)
            .await
            .expect("update")
            .expect("found");
        assert_eq!(updated.status, "done");
        assert_eq!(updated.due_date.as_deref(), Some("2026-11-01"));
        assert!(repo.delete(&created.id).await.expect("delete"));
        assert!(repo.get(&created.id).await.expect("get").is_none());
    }

    #[tokio::test]
    async fn missing_ids_are_not_reported_as_updated() {
        let repo = repo().await;
        assert!(repo
            .update(Utc::now(), "missing", &input("brag", "x"))
            .await
            .expect("update")
            .is_none());
        assert!(!repo.delete("missing").await.expect("delete"));
    }
}
