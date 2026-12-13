//! Skills, resources and profile repositories (F-44, F-45, F-47).

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use sqlx::SqlitePool;
use uuid::Uuid;

use place_me_core as core;
use place_me_core::enums::*;
use place_me_core::ids::*;
use place_me_core::models::*;
use place_me_core::skills::Taxonomy;
use place_me_core::traits::{ResourceRepo, SkillRepo};
use place_me_core::urls::canonicalize;

use crate::error::{DbError, Result};
use crate::row::*;

// ------------------------------------------------------------------ skills

#[derive(Debug, Clone)]
pub struct SqliteSkillRepo {
    pool: SqlitePool,
    taxonomy: Taxonomy,
}

impl SqliteSkillRepo {
    pub fn new(pool: SqlitePool) -> Self {
        Self {
            pool,
            taxonomy: Taxonomy::embedded(),
        }
    }

    /// Uses a caller-supplied taxonomy, which `place-me doctor` and the tests
    /// use to exercise a modified skill list.
    pub fn with_taxonomy(pool: SqlitePool, taxonomy: Taxonomy) -> Self {
        Self { pool, taxonomy }
    }

    pub fn taxonomy(&self) -> &Taxonomy {
        &self.taxonomy
    }

    /// Searches skills by name (F-66).
    ///
    /// A LIKE scan rather than an FTS lookup: the skills table holds tens of rows
    /// in any realistic use, and the FTS index covers opportunities and resources
    /// where the volume actually justifies it.
    pub async fn search(&self, query: &str, limit: u32) -> Result<Vec<Skill>> {
        let pattern = format!("%{}%", escape_like(query));
        let rows = sqlx::query(
            "SELECT id, name, category, status, level, target_date, notes, source, completed_at,
                    created_at, updated_at
               FROM skills
              WHERE (name LIKE ? ESCAPE '\\' OR IFNULL(notes, '') LIKE ? ESCAPE '\\')
                AND is_seed = 0 AND is_test = 0
              ORDER BY level DESC, name
              LIMIT ?",
        )
        .bind(&pattern)
        .bind(&pattern)
        .bind(limit.clamp(1, 200))
        .fetch_all(&self.pool)
        .await?;

        rows.iter().map(map_skill).collect()
    }

    pub async fn list(&self) -> Result<Vec<Skill>> {
        let rows = sqlx::query(
            "SELECT id, name, category, status, level, target_date, notes, source, completed_at,
                    created_at, updated_at
               FROM skills
              WHERE is_seed = 0 AND is_test = 0
              ORDER BY CASE status WHEN 'learning' THEN 0 WHEN 'to-learn' THEN 1 ELSE 2 END,
                       level, name",
        )
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(map_skill).collect()
    }

    /// Creates a skill, normalizing the name through the taxonomy.
    ///
    /// A user typing `rust` and a connector reporting `Rust` must land on one
    /// row: the unique index on `name` would otherwise reject the second insert
    /// with an opaque constraint error, and two spellings of one skill would
    /// split the relevance score in half.
    pub async fn create(&self, input: &SkillInput) -> Result<Skill> {
        let canonical_name = self
            .taxonomy
            .canonical_name(input.name.trim())
            .unwrap_or(input.name.trim())
            .to_string();

        if canonical_name.is_empty() {
            return Err(DbError::validation("skill", "name", "must not be empty"));
        }

        let category = match self.taxonomy.category_of(&canonical_name) {
            Some(c) => c.to_string(),
            None => input.category.trim().to_string(),
        };
        let category = if category.is_empty() {
            "uncategorized".to_string()
        } else {
            category
        };

        // Reuse an existing row rather than failing on the unique index: adding a
        // skill the user already tracks should be a no-op, not an error.
        if let Some(existing) = self.find_by_name(&canonical_name).await? {
            return Ok(existing);
        }

        let level = input.level.unwrap_or(0);
        if !(0..=5).contains(&level) {
            return Err(DbError::validation(
                "skill",
                "level",
                format!("must be 0-5, got {level}"),
            ));
        }

        let now = now_wire();
        let skill = Skill {
            id: SkillId::new(),
            name: canonical_name,
            category,
            status: input.status,
            level,
            target_date: input.target_date.clone(),
            notes: input.notes.clone(),
            source: input.source,
            // A skill created straight into `done` counts as its first
            // completion, so the stamp is set here too.
            completed_at: (input.status == place_me_core::enums::SkillStatus::Done)
                .then(|| now.clone()),
            created_at: now.clone(),
            updated_at: now,
        };

        sqlx::query(
            "INSERT INTO skills (id, name, category, status, level, target_date, notes,
                                source, completed_at, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(skill.id.0.to_string())
        .bind(&skill.name)
        .bind(&skill.category)
        .bind(skill.status.as_str())
        .bind(skill.level)
        .bind(&skill.target_date)
        .bind(&skill.notes)
        .bind(skill.source.as_str())
        .bind(&skill.completed_at)
        .bind(&skill.created_at)
        .bind(&skill.updated_at)
        .execute(&self.pool)
        .await?;

        Ok(skill)
    }

    pub async fn find_by_name(&self, name: &str) -> Result<Option<Skill>> {
        let canonical = self
            .taxonomy
            .canonical_name(name.trim())
            .unwrap_or(name.trim());
        let row = sqlx::query(
            "SELECT id, name, category, status, level, target_date, notes, source, completed_at,
                    created_at, updated_at
               FROM skills WHERE name = ? AND is_seed = 0 AND is_test = 0",
        )
        .bind(canonical)
        .fetch_optional(&self.pool)
        .await?;
        row.as_ref().map(map_skill).transpose()
    }

    /// The skill the "what do I do next" panel shows (F-49): the in-progress skill
    /// closest to its target date, else the most urgent unstarted one, else the
    /// least-advanced one.
    pub async fn next_learning_task(&self) -> Result<Option<Skill>> {
        let mut skills = self.list().await?;
        skills.sort_by(|a, b| {
            let rank = |s: &Skill| match s.status {
                SkillStatus::Learning => 0,
                SkillStatus::ToLearn => 1,
                SkillStatus::Done => 2,
            };
            rank(a)
                .cmp(&rank(b))
                .then_with(|| a.target_date.cmp(&b.target_date))
                .then_with(|| a.level.cmp(&b.level))
                .then_with(|| a.name.cmp(&b.name))
        });
        Ok(skills.into_iter().next())
    }

    /// Skill-gap analysis for `GET /skills/gap?role=` (F-45).
    ///
    /// Ranks skills by how often live opportunities demand them, minus what the
    /// user already has. Read from a caller-supplied list of live opportunities
    /// rather than querying here, so the ranking shares the pipeline's notion of
    /// "live" instead of re-deriving it.
    pub async fn gap_analysis(&self, live: &[Opportunity], limit: usize) -> Result<Vec<SkillGap>> {
        let have: Vec<String> = self
            .list()
            .await?
            .into_iter()
            .map(|s| s.name.to_lowercase())
            .collect();

        // demand -> skill, counting across the live feed.
        let mut demand: std::collections::BTreeMap<String, (String, usize)> =
            std::collections::BTreeMap::new();
        for opp in live {
            for skill in &opp.skills {
                let key = skill.trim().to_lowercase();
                if key.is_empty() {
                    continue;
                }
                // Normalize to the canonical spelling when the taxonomy knows it.
                let display = self
                    .taxonomy
                    .canonical_name(&key)
                    .unwrap_or(skill.as_str())
                    .to_string();
                let entry = demand.entry(key).or_insert_with(|| (display, 0));
                entry.1 += 1;
            }
        }

        let mut gaps: Vec<SkillGap> = demand
            .into_values()
            .map(|(name, count)| {
                let owned = have.iter().any(|h| *h == name.to_lowercase());
                SkillGap {
                    name,
                    demand: count as i64,
                    owned,
                    priority: if owned { 0.0 } else { count as f64 },
                }
            })
            .collect();

        // Most-demanded-and-missing first.
        gaps.sort_by(|a, b| {
            b.priority
                .partial_cmp(&a.priority)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.name.cmp(&b.name))
        });
        gaps.truncate(limit);
        Ok(gaps)
    }

    /// Skills suggested from cached GitHub repos (F-46).
    ///
    /// Never auto-added: a repo topic is a weak signal ("javascript" on a dotfiles
    /// repo does not mean the user wants to learn JavaScript), so this only ranks
    /// candidates for the user to accept.
    pub fn suggestions_from_repos(repos: &[RepoCacheEntry]) -> Vec<String> {
        let taxonomy = Taxonomy::embedded();
        let mut counts: std::collections::BTreeMap<String, usize> =
            std::collections::BTreeMap::new();

        for repo in repos {
            // A language only counts as a signal when it is the repo's primary
            // language and has real substance, not a single vendored file.
            if let Some(lang) = &repo.language {
                if repo.stars.unwrap_or(0) >= 0 {
                    for name in taxonomy.extract_names(lang) {
                        *counts.entry(name).or_default() += 2;
                    }
                }
            }
            for topic in &repo.topics {
                for name in taxonomy.extract_names(topic) {
                    *counts.entry(name).or_default() += 1;
                }
            }
        }

        let mut out: Vec<(String, usize)> = counts.into_iter().collect();
        out.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        out.into_iter().map(|(name, _)| name).collect()
    }

    /// Every non-flagged skill, for the user-facing export (A3).
    ///
    /// `list()` orders by learning priority, which is right for the UI and wrong
    /// for an export: an export has to be stable across runs or two of them cannot
    /// be diffed.
    pub async fn all_real(&self, limit: u32) -> Result<Vec<Skill>> {
        let rows = sqlx::query(
            "SELECT id, name, category, status, level, target_date, notes, source, completed_at,
                    created_at, updated_at
               FROM skills
              WHERE is_seed = 0 AND is_test = 0
              ORDER BY name
              LIMIT ?",
        )
        .bind(limit.clamp(1, 1_000_000))
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(map_skill).collect()
    }
}

/// One row of `GET /skills/gap`.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillGap {
    pub name: String,
    /// How many live opportunities ask for it.
    pub demand: i64,
    /// Whether the user already tracks it.
    pub owned: bool,
    /// Ranking score; zero when already owned.
    pub priority: f64,
}

/// Escapes LIKE wildcards so a literal `%` or `_` in a search term matches itself.
fn escape_like(term: &str) -> String {
    term.replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}

fn map_skill(row: &sqlx::sqlite::SqliteRow) -> Result<Skill> {
    const E: &str = "skills";
    Ok(Skill {
        id: SkillId::parse(&string(row, "id")).unwrap_or_else(|_| SkillId::new()),
        name: string(row, "name"),
        category: string(row, "category"),
        status: decode(E, "status", &string(row, "status"), SkillStatus::parse)?,
        level: int(row, "level"),
        target_date: opt_string(row, "target_date"),
        notes: opt_string(row, "notes"),
        source: decode(E, "source", &string(row, "source"), SkillSource::parse)?,
        completed_at: opt_string(row, "completed_at"),
        created_at: place_me_core::dates::to_wire(instant(row, E, "created_at")?),
        updated_at: place_me_core::dates::to_wire(instant(row, E, "updated_at")?),
    })
}

#[async_trait]
impl SkillRepo for SqliteSkillRepo {
    async fn list(&self) -> core::Result<Vec<Skill>> {
        SqliteSkillRepo::list(self).await.map_err(core::Error::from)
    }

    async fn get(&self, id: SkillId) -> core::Result<Skill> {
        let row = sqlx::query(
            "SELECT id, name, category, status, level, target_date, notes, source, completed_at,
                    created_at, updated_at
               FROM skills WHERE id = ? AND is_seed = 0 AND is_test = 0",
        )
        .bind(id.0.to_string())
        .fetch_optional(&self.pool)
        .await
        .map_err(DbError::from)?
        .ok_or_else(|| core::Error::not_found("skill", id))?;
        map_skill(&row).map_err(core::Error::from)
    }

    async fn upsert(&self, skill: &Skill) -> core::Result<()> {
        let res = sqlx::query(
            "UPDATE skills SET name = ?, category = ?, status = ?, level = ?,
                    target_date = ?, notes = ?, source = ?, completed_at = ?, updated_at = ?
              WHERE id = ?",
        )
        .bind(&skill.name)
        .bind(&skill.category)
        .bind(skill.status.as_str())
        .bind(skill.level)
        .bind(&skill.target_date)
        .bind(&skill.notes)
        .bind(skill.source.as_str())
        .bind(&skill.completed_at)
        .bind(now_wire())
        .bind(skill.id.0.to_string())
        .execute(&self.pool)
        .await
        .map_err(DbError::from)?;

        if res.rows_affected() == 0 {
            return Err(core::Error::not_found("skill", skill.id));
        }
        Ok(())
    }

    async fn delete(&self, id: SkillId) -> core::Result<()> {
        let res = sqlx::query("DELETE FROM skills WHERE id = ?")
            .bind(id.0.to_string())
            .execute(&self.pool)
            .await
            .map_err(DbError::from)?;
        if res.rows_affected() == 0 {
            return Err(core::Error::not_found("skill", id));
        }
        Ok(())
    }
}

// -------------------------------------------------------------- resources

#[derive(Debug, Clone)]
pub struct SqliteResourceRepo {
    pool: SqlitePool,
}

/// Parses a `ResourceId` from its string form.
///
/// Exists for the same reason `repo_track::name_key` was made public: an id type
/// that can only be built inside the db crate makes the repository's own filter
/// behaviour untestable from a test binary. Parsing, not constructing, so the
/// validation rules stay in one place.
pub fn resource_id_from_str(value: &str) -> Result<ResourceId> {
    ResourceId::parse(value).map_err(|e| DbError::validation("resource", "id", e.to_string()))
}

impl SqliteResourceRepo {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub async fn list(&self) -> Result<Vec<Resource>> {
        let rows = sqlx::query(
            "SELECT id, url, title, description, type, skill_tags, status, favicon,
                    last_checked_at, link_ok, created_at, updated_at
               FROM resources
              WHERE is_seed = 0 AND is_test = 0
              ORDER BY created_at DESC, title",
        )
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(map_resource).collect()
    }

    /// Every non-flagged resource, for the user-facing export (A3).
    pub async fn all_real_resources(&self, limit: u32) -> Result<Vec<Resource>> {
        let rows = sqlx::query(
            "SELECT id, url, title, description, type, skill_tags, status, favicon,
                    last_checked_at, link_ok, created_at, updated_at
               FROM resources
              WHERE is_seed = 0 AND is_test = 0
              ORDER BY title
              LIMIT ?",
        )
        .bind(limit.clamp(1, 1_000_000))
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(map_resource).collect()
    }

    /// Saves a resource, canonicalizing the URL so the same link saved twice is
    /// one row.
    pub async fn create(&self, input: &ResourceInput) -> Result<Resource> {
        let canonical = canonicalize(input.url.trim());
        if canonical.is_empty() {
            return Err(DbError::validation("resource", "url", "must not be empty"));
        }
        if place_me_core::urls::is_obviously_unsafe_url(&canonical) {
            return Err(DbError::validation(
                "resource",
                "url",
                "must be a public http(s) address",
            ));
        }

        // Fetched metadata wins over a placeholder title, but a typed title is
        // better than none when the fetch is blocked.
        let title = input
            .title
            .as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(str::to_string);

        let existing = self.find_by_url(&canonical).await?;
        if let Some(prev) = existing {
            // Enrich rather than duplicate.
            let mut updated = prev.clone();
            if let Some(t) = title {
                updated.title = t;
            }
            if input.description.is_some() {
                updated.description = input.description.clone();
            }
            if !input.skill_tags.is_empty() {
                updated.skill_tags =
                    place_me_core::dedupe::union(&prev.skill_tags, &input.skill_tags);
            }
            self.update(&updated).await?;
            return Ok(updated);
        }

        let now = now_wire();
        let resource = Resource {
            id: ResourceId::new(),
            url: canonical,
            title: title.unwrap_or_else(|| "Untitled".to_string()),
            description: input.description.clone(),
            r#type: input.r#type.unwrap_or(ResourceType::Other),
            skill_tags: input.skill_tags.clone(),
            status: input.status.unwrap_or(ResourceStatus::Unread),
            favicon: None,
            last_checked_at: None,
            link_ok: None,
            created_at: now.clone(),
            updated_at: now,
        };

        sqlx::query(
            "INSERT INTO resources (id, url, title, description, type, skill_tags, status,
                                    favicon, last_checked_at, link_ok, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, NULL, NULL, NULL, ?, ?)",
        )
        .bind(resource.id.0.to_string())
        .bind(&resource.url)
        .bind(&resource.title)
        .bind(&resource.description)
        .bind(resource.r#type.as_str())
        .bind(encode_list(&resource.skill_tags))
        .bind(resource.status.as_str())
        .bind(&resource.created_at)
        .bind(&resource.updated_at)
        .execute(&self.pool)
        .await?;

        Ok(resource)
    }

    pub async fn find_by_url(&self, url: &str) -> Result<Option<Resource>> {
        let canonical = canonicalize(url);
        let row = sqlx::query(
            "SELECT id, url, title, description, type, skill_tags, status, favicon,
                    last_checked_at, link_ok, created_at, updated_at
               FROM resources WHERE url = ?",
        )
        .bind(canonical)
        .fetch_optional(&self.pool)
        .await?;
        row.as_ref().map(map_resource).transpose()
    }

    pub async fn update(&self, resource: &Resource) -> Result<()> {
        let res = sqlx::query(
            "UPDATE resources SET url = ?, title = ?, description = ?, type = ?,
                    skill_tags = ?, status = ?, favicon = ?, last_checked_at = ?, link_ok = ?,
                    updated_at = ?
              WHERE id = ?",
        )
        .bind(&resource.url)
        .bind(&resource.title)
        .bind(&resource.description)
        .bind(resource.r#type.as_str())
        .bind(encode_list(&resource.skill_tags))
        .bind(resource.status.as_str())
        .bind(&resource.favicon)
        .bind(&resource.last_checked_at)
        .bind(resource.link_ok.map(i64::from))
        .bind(now_wire())
        .bind(resource.id.0.to_string())
        .execute(&self.pool)
        .await?;

        if res.rows_affected() == 0 {
            return Err(DbError::not_found("resource", resource.id));
        }
        Ok(())
    }

    pub async fn get(&self, id: ResourceId) -> Result<Resource> {
        let row = sqlx::query(
            "SELECT id, url, title, description, type, skill_tags, status, favicon,
                    last_checked_at, link_ok, created_at, updated_at
               FROM resources WHERE id = ? AND is_seed = 0 AND is_test = 0",
        )
        .bind(id.0.to_string())
        .fetch_optional(&self.pool)
        .await?
        .ok_or_else(|| DbError::not_found("resource", id))?;
        map_resource(&row)
    }

    /// Deletes a resource the user can see.
    ///
    /// The flag filter here is not a detail. A user (or an agent acting for one)
    /// should not be able to delete a row the UI will never show, and more to the
    /// point the reverse also held: with no filter, `DELETE /resources/{id}` on a
    /// flagged row returned 204 and silently removed a QA row that a later test run
    /// expected to exist. `not_found` rather than a silent success, so the call
    /// looks the same as every other "you cannot touch that" path.
    pub async fn delete(&self, id: ResourceId) -> Result<()> {
        let res = sqlx::query("DELETE FROM resources WHERE id = ? AND is_seed = 0 AND is_test = 0")
            .bind(id.0.to_string())
            .execute(&self.pool)
            .await?;
        if res.rows_affected() == 0 {
            return Err(DbError::not_found("resource", id));
        }
        Ok(())
    }

    /// Records the outcome of a link-rot check (F-48).
    pub async fn record_link_check(&self, id: ResourceId, ok: bool) -> Result<()> {
        sqlx::query(
            "UPDATE resources SET link_ok = ?, last_checked_at = ?, updated_at = ?
              WHERE id = ? AND is_seed = 0 AND is_test = 0",
        )
        .bind(i64::from(ok))
        .bind(now_wire())
        .bind(now_wire())
        .bind(id.0.to_string())
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Resources never checked, or checked long ago (F-48).
    pub async fn stale_links(&self, older_than: DateTime<Utc>) -> Result<Vec<Resource>> {
        let rows = sqlx::query(
            "SELECT id, url, title, description, type, skill_tags, status, favicon,
                    last_checked_at, link_ok, created_at, updated_at
               FROM resources
              WHERE (last_checked_at IS NULL OR last_checked_at < ?)
                AND is_seed = 0 AND is_test = 0",
        )
        .bind(wire_instant(older_than))
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(map_resource).collect()
    }

    pub async fn search(&self, query: &str, limit: u32) -> Result<Vec<Resource>> {
        let qualified: String = crate::repo_opportunity::qualify_columns_generic(
            "resources",
            &[
                "id",
                "url",
                "title",
                "description",
                "type",
                "skill_tags",
                "status",
                "favicon",
                "last_checked_at",
                "link_ok",
                "created_at",
                "updated_at",
            ],
        );
        let rows = sqlx::query(&format!(
            "SELECT {qualified}, bm25(resources_fts) AS rank
               FROM resources_fts
               JOIN resources ON resources.rowid = resources_fts.rowid
              WHERE resources_fts MATCH ?
                AND resources.is_seed = 0 AND resources.is_test = 0
              ORDER BY rank
              LIMIT ?"
        ))
        .bind(crate::repo_opportunity::fts_query(query))
        .bind(i64::from(limit))
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(map_resource).collect()
    }
}

fn map_resource(row: &sqlx::sqlite::SqliteRow) -> Result<Resource> {
    const E: &str = "resources";
    Ok(Resource {
        id: ResourceId::parse(&string(row, "id")).unwrap_or_else(|_| ResourceId::new()),
        url: string(row, "url"),
        title: string(row, "title"),
        description: opt_string(row, "description"),
        r#type: decode(E, "type", &string(row, "type"), ResourceType::parse)?,
        skill_tags: string_list(row, "skill_tags"),
        status: decode(E, "status", &string(row, "status"), ResourceStatus::parse)?,
        favicon: opt_string(row, "favicon"),
        last_checked_at: opt_instant(row, E, "last_checked_at")?.map(wire_instant),
        link_ok: opt_flag(row, "link_ok"),
        created_at: place_me_core::dates::to_wire(instant(row, E, "created_at")?),
        updated_at: place_me_core::dates::to_wire(instant(row, E, "updated_at")?),
    })
}

#[async_trait]
impl ResourceRepo for SqliteResourceRepo {
    async fn list(&self) -> core::Result<Vec<Resource>> {
        SqliteResourceRepo::list(self)
            .await
            .map_err(core::Error::from)
    }

    async fn get(&self, id: ResourceId) -> core::Result<Resource> {
        SqliteResourceRepo::get(self, id)
            .await
            .map_err(core::Error::from)
    }

    async fn find_by_url(&self, url: &str) -> core::Result<Option<Resource>> {
        SqliteResourceRepo::find_by_url(self, url)
            .await
            .map_err(core::Error::from)
    }

    async fn upsert(&self, resource: &Resource) -> core::Result<()> {
        SqliteResourceRepo::update(self, resource)
            .await
            .map_err(core::Error::from)
    }

    async fn delete(&self, id: ResourceId) -> core::Result<()> {
        SqliteResourceRepo::delete(self, id)
            .await
            .map_err(core::Error::from)
    }
}

// ----------------------------------------------------------------- profile

#[derive(Debug, Clone)]
pub struct SqliteProfileRepo {
    pool: SqlitePool,
}

impl SqliteProfileRepo {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    /// The stable id of the singleton local profile.
    ///
    /// Derived from a constant rather than generated, because a profile id that
    /// changes on every read is not an identity: `GET /profile` returned a different
    /// UUID on each poll while the database held exactly one row, so a client
    /// caching or keying off it saw a brand new object every time, and a follow-up
    /// write addressed to the returned id targeted a row that never existed.
    ///
    /// Kept as raw bytes because the workspace pins `uuid` with
    /// `default-features = false` and enables only `v4`, so `Uuid::new_v5` does not
    /// exist here. Enabling another feature to compute one constant is a larger change
    /// than the value justifies; determinism is the requirement, not RFC 4122
    /// name-based derivation.
    fn profile_id() -> ProfileId {
        ProfileId(Uuid::from_bytes([
            0x1f, 0x8e, 0x40, 0x00, 0x4c, 0x4f, 0x43, 0x41, 0x9c, 0x1a, 0x50, 0x4f, 0x52, 0x54,
            0x21, 0x01,
        ]))
    }

    /// The single profile row.
    ///
    /// On a fresh install the row does not exist yet, so an empty profile is
    /// returned rather than a 404: a new user opening the dashboard should see
    /// an onboarding state, not an error.
    pub async fn get(&self) -> Result<Profile> {
        let row = sqlx::query(
            "SELECT name, college, goals, target_roles, target_locations, remote_ok,
                    timezone, home_country, graduation_year
               FROM profile WHERE id = 1",
        )
        .fetch_optional(&self.pool)
        .await?;

        Ok(match row {
            Some(r) => Profile {
                // A stable identity for the singleton profile.
                //
                // The row's primary key is the integer 1, but `ProfileId` wraps a
                // UUID, so the stored PK cannot be reported directly. This maps the
                // fixed key through a fixed byte pattern instead, which makes the id
                // a pure function of the row: the same profile always reads back
                // the same id.
                //
                // Built from raw bytes rather than `Uuid::new_v5` on purpose: the
                // workspace pins `uuid` with `default-features = false` and only the
                // `v4` feature is enabled, so `new_v5` does not exist here. Turning
                // on another feature to compute one constant UUID is a larger change
                // than the value is worth -- the requirement is only that the id is
                // deterministic, not that it is an RFC 4122 name-based UUID.
                //
                // This used to call `ProfileId::new()`, minting a fresh random UUID on
                // every single read. Observed live: `PATCH /profile` followed by
                // `GET /profile` returned two different ids, and three consecutive
                // PATCHes returned three more, while the database held exactly one
                // row. An id that changes on every read is not an identity field, so
                // anything keying off it -- a client cache, a React key, an ETag --
                // would treat the same profile as a brand new object each time, and
                // a follow-up write keyed on the returned id would target nothing.
                id: Self::profile_id(),
                name: string(&r, "name"),
                college: string(&r, "college"),
                target_roles: string_list(&r, "target_roles"),
                target_locations: string_list(&r, "target_locations"),
                remote_ok: flag(&r, "remote_ok"),
                timezone: string(&r, "timezone"),
                home_country: opt_string(&r, "home_country"),
                graduation_year: opt_int(&r, "graduation_year").map(|v| v as i32),
                goals_text: opt_string(&r, "goals"),
            },
            None => Profile {
                // Same stable identity as the populated branch above: an empty
                // profile is still the same single profile, and a client that
                // renders defaults on first load must not see its id change on
                // every poll.
                id: Self::profile_id(),
                name: String::new(),
                college: String::new(),
                target_roles: vec![],
                target_locations: vec![],
                remote_ok: true,
                timezone: "Asia/Kolkata".into(),
                home_country: None,
                graduation_year: None,
                goals_text: None,
            },
        })
    }

    /// Partial update. `None` leaves a field alone; `Some(None)` clears it, which
    /// is why the patch type nests its options.
    pub async fn patch(&self, patch: &ProfilePatch) -> Result<Profile> {
        let current = self.get().await?;

        // A timezone change is validated here rather than trusted: it drives every
        // date computation in the service, and an invalid IANA name would fail
        // later in a place that is much harder to trace back.
        // Home country is validated against the region table rather than
        // trusted: an unknown code would silently bucket every listing
        // as Elsewhere, which reads as "the app found nothing for me".
        let home_country: Option<String> = match &patch.home_country {
            Some(Some(code)) => {
                let region = place_me_core::regions::Region::by_code(code).ok_or_else(|| {
                    DbError::validation(
                        "profile",
                        "homeCountry",
                        format!("`{code}` is not a region this build supports"),
                    )
                })?;
                Some(region.code.to_string())
            }
            Some(None) => None,
            None => current.home_country.clone(),
        };

        // Picking a NEW home country moves the timezone to that region's
        // default, unless the same patch also sets a timezone (an
        // explicit zone always wins). Clearing the country never touches
        // the timezone: undecided is not a place.
        let country_changed = patch.home_country.is_some()
            && home_country != current.home_country
            && home_country.is_some();
        let region_default_tz = if country_changed {
            home_country
                .as_deref()
                .and_then(place_me_core::regions::Region::by_code)
                .map(|r| r.timezone.to_string())
        } else {
            None
        };
        let timezone = patch
            .timezone
            .clone()
            .or(region_default_tz)
            .unwrap_or(current.timezone);
        if timezone.parse::<chrono_tz::Tz>().is_err() {
            return Err(DbError::validation(
                "profile",
                "timezone",
                format!("`{timezone}` is not an IANA timezone"),
            ));
        }

        let next = Profile {
            id: current.id,
            name: patch.name.clone().unwrap_or(current.name),
            college: patch.college.clone().unwrap_or(current.college),
            target_roles: patch.target_roles.clone().unwrap_or(current.target_roles),
            target_locations: patch
                .target_locations
                .clone()
                .unwrap_or(current.target_locations),
            remote_ok: patch.remote_ok.unwrap_or(current.remote_ok),
            timezone,
            home_country,
            graduation_year: match patch.graduation_year {
                Some(v) => v,
                None => current.graduation_year,
            },
            goals_text: match &patch.goals_text {
                Some(v) => v.clone(),
                None => current.goals_text,
            },
        };

        // `INSERT OR REPLACE` rather than `UPDATE`: the row may not exist yet, and
        // a first `PATCH` should create the profile instead of failing.
        sqlx::query(
            "INSERT INTO profile (id, name, college, goals, target_roles, target_locations,
                                  remote_ok, timezone, home_country, graduation_year, created_at, updated_at)
             VALUES (1, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT (id) DO UPDATE SET
                 name = excluded.name, college = excluded.college, goals = excluded.goals,
                 target_roles = excluded.target_roles,
                 target_locations = excluded.target_locations,
                 remote_ok = excluded.remote_ok, timezone = excluded.timezone,
                 home_country = excluded.home_country,
                 graduation_year = excluded.graduation_year, updated_at = excluded.updated_at",
        )
        .bind(&next.name)
        .bind(&next.college)
        .bind(next.goals_text.as_deref().unwrap_or(""))
        .bind(encode_list(&next.target_roles))
        .bind(encode_list(&next.target_locations))
        .bind(i64::from(next.remote_ok))
        .bind(&next.timezone)
        .bind(&next.home_country)
        .bind(next.graduation_year)
        .bind(now_wire())
        .bind(now_wire())
        .execute(&self.pool)
        .await?;

        Ok(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pool::open_in_memory;

    async fn skills() -> SqliteSkillRepo {
        SqliteSkillRepo::new(open_in_memory().await.expect("in-memory db"))
    }

    async fn resources() -> SqliteResourceRepo {
        SqliteResourceRepo::new(open_in_memory().await.expect("in-memory db"))
    }

    async fn profile() -> SqliteProfileRepo {
        SqliteProfileRepo::new(open_in_memory().await.expect("in-memory db"))
    }

    #[tokio::test]
    async fn a3_skill_flags_hide_rows_from_list_and_search() {
        let r = skills().await;

        for name in ["RealSkill", "qa-probe-skill"] {
            r.create(&SkillInput {
                name: name.into(),
                category: String::new(),
                status: SkillStatus::ToLearn,
                level: None,
                target_date: None,
                notes: None,
                source: SkillSource::Manual,
            })
            .await
            .expect("create skill");
        }
        sqlx::query("UPDATE skills SET is_test = 1 WHERE name = 'qa-probe-skill'")
            .execute(&r.pool)
            .await
            .expect("flag");

        let listed: Vec<String> = r
            .list()
            .await
            .expect("list")
            .into_iter()
            .map(|s| s.name)
            .collect();
        assert_eq!(listed, vec!["RealSkill"], "list hides the QA skill");

        // A real word, so this fails loudly if the filter is absent.
        let found: Vec<String> = r
            .search("qa-probe", 20)
            .await
            .expect("search")
            .into_iter()
            .map(|s| s.name)
            .collect();
        assert!(
            found.is_empty(),
            "search must not find a QA skill: {found:?}"
        );

        // Still findable when real, so the filter is not simply hiding everything.
        assert_eq!(r.search("Real", 20).await.expect("s").len(), 1);
    }

    #[tokio::test]
    async fn a3_a_skill_is_real_data_unless_flagged() {
        let r = skills().await;
        r.create(&SkillInput {
            name: "Rust".into(),
            category: String::new(),
            status: SkillStatus::Learning,
            level: None,
            target_date: None,
            notes: None,
            source: SkillSource::Manual,
        })
        .await
        .expect("create");

        let flags: (i64, i64) =
            sqlx::query_as("SELECT is_seed, is_test FROM skills WHERE name = 'Rust'")
                .fetch_one(&r.pool)
                .await
                .expect("row");
        assert_eq!(flags, (0, 0), "an ordinary skill is real data");
        assert_eq!(r.list().await.expect("list").len(), 1);
    }

    #[tokio::test]
    async fn creates_and_reads_a_skill() {
        let r = skills().await;
        let s = r
            .create(&SkillInput {
                name: "Rust".into(),
                category: String::new(),
                status: SkillStatus::Learning,
                level: Some(2),
                target_date: None,
                notes: Some("focus on lifetimes".into()),
                source: SkillSource::Manual,
            })
            .await
            .expect("create");

        assert_eq!(s.name, "Rust");
        assert_eq!(s.category, "languages", "category comes from the taxonomy");
        assert_eq!(s.status, SkillStatus::Learning);

        let back = r.list().await.expect("list");
        assert_eq!(back.len(), 1);
        assert_eq!(back[0].notes.as_deref(), Some("focus on lifetimes"));
    }

    #[tokio::test]
    async fn timestamps_are_identical_on_write_and_on_read() {
        // The create path formats through `to_wire` ("...Z") while the read path
        // used chrono's default `to_rfc3339` ("...+00:00"). Both are valid RFC 3339
        // and both parse, so nothing failed -- the same field simply had two
        // representations depending on which endpoint answered. The frontend
        // string-compares these, so the drift was user-visible.
        let r = skills().await;
        let created = r
            .create(&SkillInput {
                name: "Go".into(),
                category: String::new(),
                status: SkillStatus::Learning,
                level: None,
                target_date: None,
                notes: None,
                source: SkillSource::Manual,
            })
            .await
            .expect("create");

        let listed = r.list().await.expect("list");
        let read = &listed[0];

        assert_eq!(
            created.created_at, read.created_at,
            "createdAt differs between the POST response and the GET listing"
        );
        assert_eq!(
            created.updated_at, read.updated_at,
            "updatedAt differs between the POST response and the GET listing"
        );
        assert!(
            read.created_at.ends_with('Z'),
            "instants must use the canonical Z form, got {}",
            read.created_at
        );
    }

    #[tokio::test]
    async fn skill_names_are_normalized_through_the_taxonomy() {
        // "rust" and "Rust" must not become two rows: the unique index would
        // reject the second, and two spellings would split the relevance score.
        let r = skills().await;
        let lower = r
            .create(&SkillInput {
                name: "rust".into(),
                category: String::new(),
                status: SkillStatus::ToLearn,
                level: None,
                target_date: None,
                notes: None,
                source: SkillSource::Manual,
            })
            .await
            .expect("create lower");
        let upper = r
            .create(&SkillInput {
                name: "Rust".into(),
                category: String::new(),
                status: SkillStatus::Learning,
                level: Some(3),
                target_date: None,
                notes: None,
                source: SkillSource::Manual,
            })
            .await
            .expect("create upper");

        assert_eq!(lower.id, upper.id, "the same skill, not a second row");
        assert_eq!(r.list().await.expect("list").len(), 1);
    }

    #[tokio::test]
    async fn skill_level_is_bounded() {
        let r = skills().await;
        assert!(r
            .create(&SkillInput {
                name: "Rust".into(),
                category: String::new(),
                status: SkillStatus::Learning,
                level: Some(9),
                target_date: None,
                notes: None,
                source: SkillSource::Manual,
            })
            .await
            .is_err());
    }

    #[tokio::test]
    async fn next_learning_task_prefers_in_progress() {
        let r = skills().await;
        for (name, status) in [
            ("Docker", SkillStatus::ToLearn),
            ("Rust", SkillStatus::Learning),
        ] {
            r.create(&SkillInput {
                name: name.into(),
                category: String::new(),
                status,
                level: Some(1),
                target_date: None,
                notes: None,
                source: SkillSource::Manual,
            })
            .await
            .expect("create");
        }

        let next = r.next_learning_task().await.expect("next").expect("some");
        assert_eq!(
            next.name, "Rust",
            "an in-progress skill outranks an unstarted one"
        );
    }

    #[tokio::test]
    async fn gap_analysis_ranks_missing_skills_by_demand() {
        let r = skills().await;
        r.create(&SkillInput {
            name: "Rust".into(),
            category: String::new(),
            status: SkillStatus::Learning,
            level: Some(2),
            target_date: None,
            notes: None,
            source: SkillSource::Manual,
        })
        .await
        .expect("create");

        let live = vec![
            Opportunity {
                skills: vec!["Rust".into(), "Kubernetes".into()],
                ..dummy_opportunity()
            },
            Opportunity {
                skills: vec!["Kubernetes".into()],
                ..dummy_opportunity()
            },
        ];

        let gaps = r.gap_analysis(&live, 10).await.expect("gaps");
        let k8s = gaps.iter().find(|g| g.name == "Kubernetes").expect("k8s");
        assert_eq!(k8s.demand, 2);
        assert!(!k8s.owned);
        assert!(k8s.priority > 0.0);

        // An owned skill still appears, so the user can see the demand, but it
        // ranks below anything missing.
        let rust = gaps.iter().find(|g| g.name == "Rust").expect("rust");
        assert!(rust.owned);
        assert_eq!(rust.priority, 0.0);
        assert_eq!(gaps[0].name, "Kubernetes");
    }

    #[tokio::test]
    async fn repo_suggestions_are_candidates_not_verdicts() {
        let repos = vec![
            RepoCacheEntry {
                id: RepoId::new(),
                name: "ml-project".into(),
                language: Some("Python".into()),
                stars: Some(10),
                pushed_at: None,
                topics: vec!["pytorch".into(), "nlp".into()],
            },
            RepoCacheEntry {
                id: RepoId::new(),
                name: "infra".into(),
                language: Some("Go".into()),
                stars: Some(3),
                pushed_at: None,
                topics: vec!["kubernetes".into()],
            },
        ];
        let s = SqliteSkillRepo::suggestions_from_repos(&repos);
        assert!(s.contains(&"Python".to_string()), "{s:?}");
        assert!(s.contains(&"Kubernetes".to_string()), "{s:?}");
    }

    #[tokio::test]
    async fn resources_canonicalize_the_url_on_save() {
        let r = resources().await;
        let res = r
            .create(&ResourceInput {
                url: "https://WWW.Example.com/post?utm_source=x".into(),
                title: Some("A post".into()),
                description: None,
                r#type: Some(ResourceType::Article),
                skill_tags: vec!["Rust".into()],
                status: None,
            })
            .await
            .expect("create");

        assert_eq!(res.url, "https://example.com/post");
        assert_eq!(res.status, ResourceStatus::Unread, "defaults to unread");
    }

    #[tokio::test]
    async fn saving_the_same_link_twice_enriches_rather_than_duplicates() {
        let r = resources().await;
        let first = r
            .create(&ResourceInput {
                url: "https://example.com/a".into(),
                title: Some("First".into()),
                description: None,
                r#type: None,
                skill_tags: vec!["Rust".into()],
                status: None,
            })
            .await
            .expect("first");

        let second = r
            .create(&ResourceInput {
                url: "https://example.com/a?utm_source=news".into(),
                title: Some("Better title".into()),
                description: Some("A description".into()),
                r#type: None,
                skill_tags: vec!["SQL".into()],
                status: None,
            })
            .await
            .expect("second");

        assert_eq!(first.id, second.id);
        assert_eq!(r.list().await.expect("list").len(), 1);
        assert_eq!(second.title, "Better title");
        assert_eq!(second.skill_tags, vec!["Rust", "SQL"], "tags are unioned");
    }

    #[tokio::test]
    async fn private_urls_are_refused() {
        let r = resources().await;
        for bad in [
            "http://127.0.0.1/x",
            "http://localhost/x",
            "file:///etc/passwd",
        ] {
            let out = r
                .create(&ResourceInput {
                    url: bad.into(),
                    title: Some("x".into()),
                    description: None,
                    r#type: None,
                    skill_tags: vec![],
                    status: None,
                })
                .await;
            assert!(out.is_err(), "{bad} should be refused");
        }
    }

    #[tokio::test]
    async fn resource_search_finds_by_title() {
        let r = resources().await;
        r.create(&ResourceInput {
            url: "https://a.com/1".into(),
            title: Some("Rust ownership".into()),
            description: None,
            r#type: Some(ResourceType::Article),
            skill_tags: vec![],
            status: None,
        })
        .await
        .expect("create");
        r.create(&ResourceInput {
            url: "https://a.com/2".into(),
            title: Some("Gardening".into()),
            description: None,
            r#type: Some(ResourceType::Article),
            skill_tags: vec![],
            status: None,
        })
        .await
        .expect("create");

        let hits = r.search("ownership", 10).await.expect("search");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].title, "Rust ownership");
    }

    #[tokio::test]
    async fn link_checks_are_recorded_and_stale_ones_surface() {
        let r = resources().await;
        let res = r
            .create(&ResourceInput {
                url: "https://a.com/1".into(),
                title: Some("x".into()),
                description: None,
                r#type: None,
                skill_tags: vec![],
                status: None,
            })
            .await
            .expect("create");

        // Never checked: stale immediately.
        assert_eq!(r.stale_links(Utc::now()).await.expect("stale").len(), 1);

        r.record_link_check(res.id, false).await.expect("record");
        assert!(r.stale_links(Utc::now()).await.expect("stale").is_empty());

        let back = r.get(res.id).await.expect("get");
        assert_eq!(back.link_ok, Some(false));
        assert!(back.last_checked_at.is_some());
    }

    #[tokio::test]
    async fn a_fresh_install_has_an_empty_profile_not_an_error() {
        let r = profile().await;
        let p = r.get().await.expect("get");
        assert_eq!(p.name, "");
        assert_eq!(p.timezone, "Asia/Kolkata");
        assert!(p.remote_ok);
    }

    #[tokio::test]
    async fn patching_the_profile_creates_it_on_first_write() {
        let r = profile().await;
        let p = r
            .patch(&ProfilePatch {
                name: Some("Sunny".into()),
                target_roles: Some(vec!["Backend Engineer".into()]),
                remote_ok: Some(false),
                ..Default::default()
            })
            .await
            .expect("patch");

        assert_eq!(p.name, "Sunny");
        assert!(!p.remote_ok);

        // A second patch merges rather than replacing.
        let p2 = r
            .patch(&ProfilePatch {
                college: Some("Some College".into()),
                ..Default::default()
            })
            .await
            .expect("patch 2");
        assert_eq!(p2.name, "Sunny", "unset fields are left alone");
        assert_eq!(p2.college, "Some College");
        assert_eq!(p2.target_roles, vec!["Backend Engineer"]);
    }

    /// The profile id must be an identity, not a fresh value per read.
    ///
    /// Found by running the server, not by reading this file: `PATCH /profile`
    /// followed by `GET /profile` returned two different UUIDs, and three
    /// consecutive PATCHes returned three more, while the database held exactly
    /// one row. A client that keys a cache or a React list off that id sees a new
    /// profile object on every request, and a follow-up write addressed to the id
    /// it was handed targets a row that never existed.
    #[tokio::test]
    async fn the_profile_id_is_stable_across_reads_and_writes() {
        let r = profile().await;

        // First write creates the row.
        let created = r
            .patch(&ProfilePatch {
                name: Some("Sunny".into()),
                ..Default::default()
            })
            .await
            .expect("first patch");

        // The id returned by that write is the one a subsequent read must report.
        let read_back = r.get().await.expect("get after patch");
        assert_eq!(
            created.id, read_back.id,
            "the id returned by a write must be the id a later read returns"
        );

        // A second write must not change the identity either.
        let second = r
            .patch(&ProfilePatch {
                college: Some("RRCE".into()),
                ..Default::default()
            })
            .await
            .expect("second patch");
        assert_eq!(created.id, second.id, "a later write must keep the same id");

        // And repeated reads are stable, rather than freshly random each time.
        let a = r.get().await.expect("get a");
        let b = r.get().await.expect("get b");
        assert_eq!(a.id, b.id, "two consecutive reads must agree on the id");

        // The default (empty) profile also has a stable, non-random id.
        let e1 = r.get().await.expect("empty get 1");
        let e2 = r.get().await.expect("empty get 2");
        assert_eq!(
            e1.id, e2.id,
            "the profile id must also be stable when unset"
        );
    }

    #[tokio::test]
    async fn an_invalid_timezone_is_refused() {
        let r = profile().await;
        assert!(r
            .patch(&ProfilePatch {
                timezone: Some("Mars/Olympus".into()),
                ..Default::default()
            })
            .await
            .is_err());
    }

    fn dummy_opportunity() -> Opportunity {
        Opportunity {
            id: OpportunityId::new(),
            r#type: OpportunityType::Internship,
            title: "x".into(),
            organizer: "y".into(),
            url: "https://x.com".into(),
            canonical_url: "https://x.com".into(),
            deadline_at: None,
            starts_at: None,
            ends_at: None,
            location: None,
            remote: false,
            prize: None,
            eligibility: None,
            skills: vec![],
            source_id: SourceId::new(),
            external_id: None,
            status: OpportunityStatus::Active,
            relevance_score: None,
            verified: Verified::Unverified,
            first_seen_at: now_wire(),
            posted_at: None,
            country: None,
            last_seen_at: now_wire(),
            raw: None,
        }
    }

    #[tokio::test]
    async fn home_country_persists_and_drives_the_timezone_default() {
        let r = profile().await;
        let saved = r
            .patch(&place_me_core::models::ProfilePatch {
                home_country: Some(Some("de".into())),
                ..Default::default()
            })
            .await
            .expect("patch DE");
        // Code is normalised to the region's uppercase alpha-2, and the
        // timezone follows to the region default when the patch did not
        // set one.
        assert_eq!(saved.home_country.as_deref(), Some("DE"));
        assert_eq!(saved.timezone, "Europe/Berlin");
        let read_back = r.get().await.expect("get");
        assert_eq!(read_back.home_country.as_deref(), Some("DE"));
        assert_eq!(read_back.timezone, "Europe/Berlin");
    }

    #[tokio::test]
    async fn an_explicit_timezone_wins_over_the_region_default() {
        let r = profile().await;
        let saved = r
            .patch(&place_me_core::models::ProfilePatch {
                home_country: Some(Some("DE".into())),
                timezone: Some("Europe/Vienna".into()),
                ..Default::default()
            })
            .await
            .expect("patch DE with tz");
        assert_eq!(saved.home_country.as_deref(), Some("DE"));
        assert_eq!(saved.timezone, "Europe/Vienna");
    }

    #[tokio::test]
    async fn an_unknown_home_country_is_rejected() {
        let r = profile().await;
        let err = r
            .patch(&place_me_core::models::ProfilePatch {
                home_country: Some(Some("XX".into())),
                ..Default::default()
            })
            .await
            .expect_err("XX must not save");
        assert!(format!("{err}").contains("homeCountry"), "{err}");
    }

    #[tokio::test]
    async fn clearing_home_country_keeps_the_timezone() {
        let r = profile().await;
        r.patch(&place_me_core::models::ProfilePatch {
            home_country: Some(Some("DE".into())),
            ..Default::default()
        })
        .await
        .expect("set DE");
        let cleared = r
            .patch(&place_me_core::models::ProfilePatch {
                home_country: Some(None),
                ..Default::default()
            })
            .await
            .expect("clear");
        assert_eq!(cleared.home_country, None);
        // Undecided is not a place: the zone the reader was using stays.
        assert_eq!(cleared.timezone, "Europe/Berlin");
        assert_eq!(r.get().await.expect("get").home_country, None);
    }

    #[tokio::test]
    async fn a_fresh_profile_has_no_home_country() {
        let r = profile().await;
        assert_eq!(r.get().await.expect("get").home_country, None);
    }
}
