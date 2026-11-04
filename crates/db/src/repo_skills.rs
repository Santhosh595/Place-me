//! Custom skills the reader added, and the merged taxonomy they produce.
//!
//! The shipped dictionary is a fixed data file. This is where a reader puts a
//! skill it does not have. Both feed the SAME matcher, so a custom skill is
//! matched with the same word-boundary and longest-match rules as a built-in
//! one -- a custom entry must not be easier to match by accident, or the
//! "unrecognized terms" panel would quietly go blind to typos in it.

use chrono::{DateTime, Utc};
use sqlx::SqlitePool;

use career_os_core::skills::Taxonomy;

use crate::error::{DbError, Result};
use crate::row::{string, wire_instant};

/// One reader-defined skill.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomSkill {
    pub id: String,
    pub canonical: String,
    pub aliases: Vec<String>,
}

/// Serialise aliases for the single TEXT column.
fn pack(aliases: &[String]) -> String {
    aliases.join("\n")
}

fn unpack(raw: &str) -> Vec<String> {
    raw.lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

#[derive(Debug, Clone)]
pub struct SqliteCustomSkillRepo {
    pool: SqlitePool,
}

impl SqliteCustomSkillRepo {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub async fn list(&self) -> Result<Vec<CustomSkill>> {
        let rows =
            sqlx::query("SELECT id, canonical, aliases FROM custom_skills ORDER BY canonical ASC")
                .fetch_all(&self.pool)
                .await?;
        Ok(rows
            .iter()
            .map(|r| CustomSkill {
                id: string(r, "id"),
                canonical: string(r, "canonical"),
                aliases: unpack(&string(r, "aliases")),
            })
            .collect())
    }

    /// Add one. `canonical` is lowercased before it is stored.
    ///
    /// Lowercasing here rather than at match time is deliberate: the matcher
    /// works in lowercase, so a stored "Kubernetes" that is never lowercased
    /// simply never matches, and the reader would have no way to see why.
    pub async fn add(
        &self,
        now: DateTime<Utc>,
        canonical: &str,
        aliases: &[String],
    ) -> Result<CustomSkill> {
        let name = canonical.trim().to_lowercase();
        if name.is_empty() {
            return Err(DbError::from(career_os_core::error::Error::validation(
                "custom_skill",
                "canonical",
                "a custom skill needs a name",
            )));
        }
        // Aliases cannot be the name itself: the taxonomy parser inserts the
        // canonical name as its own pattern, and a duplicate alias would make
        // `dedup_by` drop one of the two and, depending on order, relabel it.
        let cleaned: Vec<String> = aliases
            .iter()
            .map(|a| a.trim().to_lowercase())
            .filter(|a| !a.is_empty() && *a != name)
            .collect();

        let id = uuid::Uuid::new_v4().to_string();
        sqlx::query(
            "INSERT INTO custom_skills (id, canonical, aliases, created_at) VALUES (?, ?, ?, ?)",
        )
        .bind(&id)
        .bind(&name)
        .bind(pack(&cleaned))
        .bind(wire_instant(now))
        .execute(&self.pool)
        .await
        .map_err(|e| {
            // The UNIQUE index is the real guard against a double-added skill.
            if e.to_string().contains("UNIQUE") {
                DbError::from(career_os_core::error::Error::Conflict(format!(
                    "{name} is already in your custom skills"
                )))
            } else {
                DbError::from(e)
            }
        })?;

        Ok(CustomSkill {
            id,
            canonical: name,
            aliases: cleaned,
        })
    }

    pub async fn delete(&self, id: &str) -> Result<bool> {
        let out = sqlx::query("DELETE FROM custom_skills WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(out.rows_affected() > 0)
    }

    /// The shipped dictionary with the reader's skills merged in.
    ///
    /// A parse failure falls back to the embedded dictionary rather than
    /// failing the request: a custom skill the reader typed badly must not take
    /// the whole analyzer down.
    pub async fn merged_taxonomy(&self) -> Taxonomy {
        let Ok(custom) = self.list().await else {
            return Taxonomy::embedded();
        };
        if custom.is_empty() {
            return Taxonomy::embedded();
        }
        let merged = merge_into_embedded(&custom);
        merged.unwrap_or_else(|_| Taxonomy::embedded())
    }
}

/// Build a taxonomy from the shipped file plus custom entries.
///
/// The shipped file is re-serialised and re-parsed rather than patched into the
/// compiled automaton, because the automaton has no supported way to add a
/// pattern after construction. Re-parsing a ~100-entry dictionary is
/// microseconds and it means there is exactly one code path that turns data
/// into a matcher.
pub fn merge_into_embedded(custom: &[CustomSkill]) -> Result<Taxonomy> {
    #[derive(serde::Deserialize, serde::Serialize)]
    struct TaxonomyFile {
        version: u32,
        categories: std::collections::BTreeMap<String, Vec<Entry>>,
    }
    #[derive(serde::Deserialize, serde::Serialize)]
    struct Entry {
        name: String,
        #[serde(default)]
        aliases: Vec<String>,
    }

    let mut file: TaxonomyFile = serde_json::from_str(career_os_core::skills::SKILLS_JSON)
        .map_err(|e| {
            DbError::from(career_os_core::error::Error::Validation {
                entity: "skills",
                field: "data/skills.json",
                reason: e.to_string(),
            })
        })?;

    // The names already present, checked before the mutable borrow below --
    // holding `entry()` across the loop would keep the map borrowed and the
    // membership check could not read it.
    let existing: std::collections::BTreeSet<String> = file
        .categories
        .values()
        .flatten()
        .map(|e| e.name.to_lowercase())
        .collect();

    // A category of the reader's own, so a custom skill is visibly not part of
    // the shipped taxonomy in `category_of`.
    let bucket = file.categories.entry("custom".to_string()).or_default();
    for c in custom {
        if existing.contains(&c.canonical) {
            // Already in the shipped file. Adding it again would make the
            // analyzer report it twice.
            continue;
        }
        bucket.push(Entry {
            name: c.canonical.clone(),
            aliases: c.aliases.clone(),
        });
    }

    let json = serde_json::to_string(&file).map_err(|e| {
        DbError::from(career_os_core::error::Error::Validation {
            entity: "skills",
            field: "custom skills",
            reason: e.to_string(),
        })
    })?;
    Taxonomy::parse(&json).map_err(|e| {
        DbError::from(career_os_core::error::Error::Validation {
            entity: "skills",
            field: "custom skills",
            reason: e.to_string(),
        })
    })
}
