//! Durable Copilot memories (the reader-visible notes, not a chat transcript).

use chrono::{DateTime, Utc};
use sqlx::SqlitePool;

use career_os_core::agent::memory::{AgentMemory, MemoryKind};
use career_os_core::ids::AgentMemoryId;

use crate::error::{DbError, Result};
use crate::row::{decode, opt_string, string, wire_instant};

const COLUMNS: &str = "id, kind, content, source_run_id, created_at, updated_at";

pub struct SqliteMemoryRepo {
    pool: SqlitePool,
}

impl SqliteMemoryRepo {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    /// Newest first. The brief takes the first twelve; the settings page can ask
    /// for more without changing the prompt.
    pub async fn list(&self, limit: u32) -> Result<Vec<AgentMemory>> {
        let rows = sqlx::query(&format!(
            "SELECT {COLUMNS} FROM agent_memories ORDER BY updated_at DESC, rowid DESC LIMIT ?"
        ))
        .bind(limit.clamp(1, 100))
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(map_memory).collect()
    }

    /// A LIKE scan is deliberate: memories are tens of rows, and an embedding
    /// index would be a second thing to keep in sync for no measured gain.
    pub async fn search(&self, query: &str, limit: u32) -> Result<Vec<AgentMemory>> {
        let pattern = format!("%{}%", escape_like(query.trim()));
        let rows = sqlx::query(&format!(
            "SELECT {COLUMNS} FROM agent_memories
              WHERE content LIKE ? ESCAPE '\\'
              ORDER BY updated_at DESC, rowid DESC LIMIT ?"
        ))
        .bind(pattern)
        .bind(limit.clamp(1, 50))
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(map_memory).collect()
    }

    pub async fn get(&self, id: AgentMemoryId) -> Result<AgentMemory> {
        let row = sqlx::query(&format!(
            "SELECT {COLUMNS} FROM agent_memories WHERE id = ?"
        ))
        .bind(id.to_string())
        .fetch_optional(&self.pool)
        .await?
        .ok_or_else(|| DbError::from(career_os_core::error::Error::not_found("memory", id)))?;
        map_memory(&row)
    }

    /// Creates one note, or returns the existing row when the text is identical.
    /// The bool says whether a row was inserted.
    pub async fn create(
        &self,
        kind: MemoryKind,
        content: &str,
        source_run_id: Option<&str>,
        now: DateTime<Utc>,
    ) -> Result<(AgentMemory, bool)> {
        let content = content.trim();
        if content.is_empty() {
            return Err(DbError::validation(
                "memory",
                "content",
                "must not be empty",
            ));
        }
        let count = content.chars().count();
        if count > career_os_core::agent::memory::MAX_MEMORY_CHARS {
            return Err(DbError::validation(
                "memory",
                "content",
                "is longer than 500 characters",
            ));
        }

        if career_os_core::agent::memory::contains_secret(content) {
            return Err(DbError::validation(
                "memory",
                "content",
                "looks like a credential; never store passwords, keys or tokens",
            ));
        }

        if let Some(existing) = self.find_by_content(content).await? {
            return Ok((existing, false));
        }

        let id = AgentMemoryId::new();
        let stamp = wire_instant(now);
        sqlx::query(
            "INSERT INTO agent_memories
                (id, kind, content, source_run_id, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(id.to_string())
        .bind(kind.as_str())
        .bind(content)
        .bind(source_run_id)
        .bind(&stamp)
        .bind(&stamp)
        .execute(&self.pool)
        .await?;

        Ok((self.get(id).await?, true))
    }

    pub async fn delete(&self, id: AgentMemoryId) -> Result<bool> {
        let result = sqlx::query("DELETE FROM agent_memories WHERE id = ?")
            .bind(id.to_string())
            .execute(&self.pool)
            .await?;
        Ok(result.rows_affected() > 0)
    }

    async fn find_by_content(&self, content: &str) -> Result<Option<AgentMemory>> {
        let row = sqlx::query(&format!(
            "SELECT {COLUMNS} FROM agent_memories WHERE content = ? LIMIT 1"
        ))
        .bind(content)
        .fetch_optional(&self.pool)
        .await?;
        row.as_ref().map(map_memory).transpose()
    }
}

fn escape_like(term: &str) -> String {
    term.replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}

fn map_memory(row: &sqlx::sqlite::SqliteRow) -> Result<AgentMemory> {
    const E: &str = "agent_memories";
    Ok(AgentMemory {
        id: AgentMemoryId::parse(&string(row, "id")).unwrap_or_else(|_| AgentMemoryId::new()),
        kind: decode(E, "kind", &string(row, "kind"), MemoryKind::parse)?,
        content: string(row, "content"),
        source_run_id: opt_string(row, "source_run_id"),
        created_at: string(row, "created_at"),
        updated_at: string(row, "updated_at"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pool::open_in_memory;

    async fn repo() -> SqliteMemoryRepo {
        SqliteMemoryRepo::new(open_in_memory().await.expect("in-memory db"))
    }

    #[tokio::test]
    async fn a_memory_round_trips_and_duplicate_text_is_a_no_op() {
        let repo = repo().await;
        let now = Utc::now();
        let (first, created) = repo
            .create(MemoryKind::Preference, "Prefers remote roles", None, now)
            .await
            .expect("create");
        assert!(created);
        assert_eq!(first.content, "Prefers remote roles");

        let (second, created) = repo
            .create(MemoryKind::Fact, "Prefers remote roles", None, now)
            .await
            .expect("dedupe");
        assert!(!created);
        assert_eq!(second.id, first.id);
        assert_eq!(repo.list(20).await.expect("list").len(), 1);
    }

    #[tokio::test]
    async fn search_is_parameterised_and_delete_removes_the_row() {
        let repo = repo().await;
        let now = Utc::now();
        repo.create(MemoryKind::Focus, "Prepare for interviews", None, now)
            .await
            .expect("create");
        let found = repo.search("interview", 10).await.expect("search");
        assert_eq!(found.len(), 1);

        assert!(repo.delete(found[0].id).await.expect("delete"));
        assert!(!repo.delete(found[0].id).await.expect("delete again"));
        assert!(repo.list(20).await.expect("list").is_empty());
    }

    #[tokio::test]
    async fn credentials_are_refused() {
        let repo = repo().await;
        let error = repo
            .create(MemoryKind::Fact, "api_key=sk-test", None, Utc::now())
            .await
            .expect_err("secret");
        assert!(error.to_string().contains("credential"));
    }

    #[tokio::test]
    async fn content_is_bounded() {
        let repo = repo().await;
        let long = "x".repeat(career_os_core::agent::memory::MAX_MEMORY_CHARS + 1);
        let error = repo
            .create(MemoryKind::Fact, &long, None, Utc::now())
            .await
            .expect_err("too long");
        assert!(error.to_string().contains("500"));
    }
}
