//! Custom apps, and the open log that makes "frequently used" mean something.
//!
//! The built-in catalogue is not stored. It is read from `data/apps.json` at
//! build time, so the catalogue and this table cannot drift: upgrading the
//! catalogue is a file change, not a migration that has to remember to copy it.

use chrono::{DateTime, Utc};
use sqlx::Row;
use sqlx::SqlitePool;

use career_os_core::apps::AppCategory;

use crate::error::{DbError, Result};
use crate::row::{opt_string, string, wire_date, wire_instant};

/// A reader-added app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomApp {
    pub id: String,
    pub name: String,
    pub category: AppCategory,
    pub web_url: String,
    pub app_scheme: Option<String>,
    pub icon: String,
    pub created_at: String,
}

/// One entry of the "frequently used" ranking.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Usage {
    pub app_id: String,
    pub kind: String,
    pub name: String,
    /// Opens in the trailing window.
    pub opens: i64,
    /// `YYYY-MM-DD` of the most recent open, or `None` if never opened.
    pub last_opened: Option<String>,
}

#[derive(Debug, Clone)]
pub struct SqliteAppRepo {
    pool: SqlitePool,
}

impl SqliteAppRepo {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub async fn list_custom(&self) -> Result<Vec<CustomApp>> {
        let rows = sqlx::query(
            "SELECT id, name, category, web_url, app_scheme, icon, created_at
               FROM custom_apps ORDER BY name ASC",
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .iter()
            .map(|r| {
                CustomApp {
                    id: string(r, "id"),
                    name: string(r, "name"),
                    // An unknown category in a row this build cannot read is
                    // shown as Developer rather than dropped; losing an app the
                    // reader added is worse than filing it somewhere slightly
                    // wrong.
                    category: AppCategory::parse(&string(r, "category"))
                        .unwrap_or(AppCategory::Developer),
                    web_url: string(r, "web_url"),
                    app_scheme: opt_string(r, "app_scheme"),
                    icon: string(r, "icon"),
                    created_at: string(r, "created_at"),
                }
            })
            .collect())
    }

    pub async fn add_custom(
        &self,
        now: DateTime<Utc>,
        name: &str,
        category: AppCategory,
        web_url: &str,
        app_scheme: Option<&str>,
        icon: &str,
    ) -> Result<CustomApp> {
        let id = uuid::Uuid::new_v4().to_string();
        sqlx::query(
            "INSERT INTO custom_apps (id, name, category, web_url, app_scheme, icon, created_at)
             VALUES (?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&id)
        .bind(name.trim())
        .bind(match category {
            AppCategory::Developer => "developer",
            AppCategory::Student => "student",
            AppCategory::Employee => "employee",
        })
        .bind(web_url.trim())
        .bind(app_scheme.map(str::trim).filter(|s| !s.is_empty()))
        .bind(icon)
        .bind(wire_instant(now))
        .execute(&self.pool)
        .await
        .map_err(|e| {
            if e.to_string().contains("UNIQUE") {
                DbError::from(career_os_core::error::Error::Conflict(
                    "an app with that name already exists".into(),
                ))
            } else {
                DbError::from(e)
            }
        })?;
        Ok(CustomApp {
            id,
            name: name.trim().to_string(),
            category,
            web_url: web_url.trim().to_string(),
            app_scheme: app_scheme
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string),
            icon: icon.to_string(),
            created_at: wire_instant(now),
        })
    }

    pub async fn delete_custom(&self, id: &str) -> Result<bool> {
        // The opens go in the same transaction as the app. `app_opens` has no
        // foreign key to `custom_apps` -- it deliberately does not, because it
        // also holds rows for built-ins, which are not in any table -- so nothing
        // would clean these up on its own. Left behind, a deleted app keeps
        // appearing in "frequently used" as a ghost the reader cannot remove,
        // which is worse than having no ranking at all.
        let mut tx = self.pool.begin().await?;
        let out = sqlx::query("DELETE FROM custom_apps WHERE id = ?")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM app_opens WHERE app_id = ? AND kind = 'custom'")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(out.rows_affected() > 0)
    }

    /// Record one open. `day` is stored alongside the instant so "opened in the
    /// last 30 days" is a string comparison rather than a date function --
    /// `day` is zero-padded `YYYY-MM-DD`, so lexicographic order IS chronological
    /// order, and that is what makes the index usable.
    pub async fn record_open(
        &self,
        now: DateTime<Utc>,
        app_id: &str,
        kind: &str,
        name: &str,
    ) -> Result<()> {
        sqlx::query(
            "INSERT INTO app_opens (id, app_id, kind, name, opened_at, day) VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(uuid::Uuid::new_v4().to_string())
        .bind(app_id)
        .bind(kind)
        .bind(name)
        .bind(wire_instant(now))
        .bind(wire_date(now.date_naive()))
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// The most-used apps, by opens in the window and then by recency.
    ///
    /// Ordered by opens DESC then last_opened DESC, so an app used often and
    /// recently beats one used often and not since March. Ties break on name so
    /// the section does not reshuffle between requests.
    pub async fn frequent(
        &self,
        now: DateTime<Utc>,
        window_days: i64,
        limit: u32,
    ) -> Result<Vec<Usage>> {
        let from = now.date_naive() - chrono::Duration::days(window_days);
        // Custom rows are joined rather than filtered afterwards, so a deleted
        // app cannot surface in the ranking even if its opens somehow survive --
        // the write path clears them, and this makes the read path independent of
        // that. Two mechanisms for one rule is not redundant here: the join is
        // what keeps the ranking correct, the delete is what keeps the table from
        // growing without bound.
        let rows = sqlx::query(
            "SELECT o.app_id, o.kind, o.name, COUNT(*) AS opens, MAX(o.day) AS last_day
               FROM app_opens o
               LEFT JOIN custom_apps c
                 ON o.kind = 'custom' AND c.id = o.app_id
              WHERE o.day >= ?
                AND (o.kind <> 'custom' OR c.id IS NOT NULL)
              GROUP BY o.app_id, o.kind, o.name
              ORDER BY opens DESC, last_day DESC, o.name ASC
              LIMIT ?",
        )
        .bind(wire_date(from))
        .bind(i64::from(limit))
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .iter()
            .map(|r| Usage {
                app_id: string(r, "app_id"),
                kind: string(r, "kind"),
                name: string(r, "name"),
                opens: r.try_get("opens").unwrap_or(0),
                last_opened: opt_string(r, "last_day"),
            })
            .collect())
    }

    /// Total opens, for the section's count line.
    pub async fn total_opens(&self) -> Result<i64> {
        Ok(sqlx::query_scalar("SELECT COUNT(*) FROM app_opens")
            .fetch_one(&self.pool)
            .await?)
    }
}
