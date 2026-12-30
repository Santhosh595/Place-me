//! Application tracker, goals and companies (F-29, F-41, F-42, F-53).

use async_trait::async_trait;
use chrono::NaiveDate;
use sqlx::{Row, SqlitePool};

use place_me_core as core;
use place_me_core::enums::*;
use place_me_core::ids::*;
use place_me_core::models::*;
use place_me_core::traits::{ApplicationRepo, GoalRepo};

use crate::error::{DbError, Result};
use crate::row::*;

// ----------------------------------------------------------- applications

#[derive(Debug, Clone)]
pub struct SqliteApplicationRepo {
    pool: SqlitePool,
}

impl SqliteApplicationRepo {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    /// Creates a *demo* application, flagged `is_seed = 1` (A5).
    ///
    /// Mirrors `repo_activity::record_demo`: the demo seeder used to call
    /// [`create`](Self::create), so a fresh `seed-demo` put a Vercel /
    /// Full-Stack Engineer row into the tracker looking exactly like something the
    /// user had done. `status: "oa"` on that row is a legitimate enum value, so
    /// nothing downstream flagged it as odd.
    pub async fn create_demo(&self, input: &ApplicationInput) -> Result<(Application, bool)> {
        let (app, created) = self.create(input).await?;
        sqlx::query("UPDATE applications SET is_seed = 1 WHERE id = ?")
            .bind(app.id.0.to_string())
            .execute(&self.pool)
            .await?;
        Ok((app, created))
    }

    /// Every application, including flagged ones.
    ///
    /// For maintenance only: `seed-demo`'s idempotence check and a backup. A
    /// human-facing read must use [`list`](Self::list), which filters. This exists
    /// because `seed-demo` guards on "is there already a Vercel row?", and with the
    /// filter in place that check could never see its own previous run and would
    /// insert a duplicate on every invocation.
    pub async fn list_all_including_flagged(&self) -> Result<Vec<Application>> {
        let rows = sqlx::query(
            "SELECT id, opportunity_id, company, role, status, applied_at, source,
                    resume_variant_id, next_step, next_step_at, notes, links,
                    created_at, updated_at
               FROM applications
              ORDER BY applied_at DESC, created_at DESC",
        )
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(map_application).collect()
    }

    pub async fn list(&self) -> Result<Vec<Application>> {
        let rows = sqlx::query(
            "SELECT id, opportunity_id, company, role, status, applied_at, source,
                    resume_variant_id, next_step, next_step_at, notes, links,
                    created_at, updated_at
               FROM applications
              WHERE is_seed = 0 AND is_test = 0
              ORDER BY applied_at DESC, created_at DESC",
        )
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(map_application).collect()
    }

    /// One application per opportunity.
    ///
    /// Applying twice is the one thing a tracker must get right: a second
    /// `POST /applications` for the same opportunity returns the existing row
    /// rather than creating a duplicate that double-counts in the pipeline
    /// metrics.
    pub async fn create(&self, input: &ApplicationInput) -> Result<(Application, bool)> {
        // Only tracked applications get the one-per-opportunity guard: a manual
        // entry has no opportunity to attach to, and refusing to record two
        // applications to the same company would be wrong.
        if let Some(opp_id) = input.opportunity_id {
            if let Some(existing) = self.find_for_opportunity(opp_id).await? {
                return Ok((existing, false));
            }
        }

        let id = ApplicationId::new();
        let now = now_wire();
        // Matches the column default. A row created without a status is a
        // wishlist entry, not a submitted application: claiming otherwise would
        // inflate the pipeline's `applied` count.
        let status = input.status.unwrap_or_default();

        // A wishlist entry may have no application time; anything else always does,
        // so default to now rather than storing NULL.
        let applied_at: Option<String> = input
            .applied_at
            .clone()
            .or_else(|| (status != ApplicationStatus::Wishlist).then(|| now.clone()));

        sqlx::query(
            "INSERT INTO applications (id, opportunity_id, status, applied_at, source,
                                       resume_variant_id, next_step, next_step_at,
                                       notes, company, role, links, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(id.0.to_string())
        .bind(input.opportunity_id.map(|o| o.0.to_string()))
        .bind(status.as_str())
        .bind(&applied_at)
        .bind(clean_opt(&input.source))
        .bind(clean_opt(&input.resume_variant_id))
        .bind(&input.next_step)
        .bind(&input.next_step_at)
        .bind(&input.notes)
        .bind(&input.company)
        .bind(&input.role)
        .bind(encode_list(&input.links))
        .bind(&now)
        .bind(&now)
        .execute(&self.pool)
        .await?;

        Ok((
            Application {
                id,
                opportunity_id: input.opportunity_id,
                status,
                applied_at,
                source: clean_opt(&input.source),
                resume_variant_id: clean_opt(&input.resume_variant_id),
                next_step: input.next_step.clone(),
                next_step_at: input.next_step_at.clone(),
                notes: input.notes.clone(),
                company: input.company.clone(),
                role: input.role.clone(),
                links: input.links.clone(),
                // A row created directly past `wishlist` was not forced: it is
                // the first write, not a move along the pipeline.
                forced: false,
                created_at: now.clone(),
                updated_at: now,
            },
            true,
        ))
    }

    pub async fn find_for_opportunity(
        &self,
        opportunity_id: OpportunityId,
    ) -> Result<Option<Application>> {
        let row = sqlx::query(
            "SELECT id, opportunity_id, status, applied_at, source, resume_variant_id,
                    next_step, next_step_at, notes, company, role, links,
                    created_at, updated_at
               FROM applications WHERE opportunity_id = ?
                 AND is_seed = 0 AND is_test = 0",
        )
        .bind(opportunity_id.0.to_string())
        .fetch_optional(&self.pool)
        .await?;
        row.as_ref().map(map_application).transpose()
    }

    pub async fn get(&self, id: ApplicationId) -> Result<Application> {
        let row = sqlx::query(
            "SELECT id, opportunity_id, company, role, status, applied_at, source,
                    resume_variant_id, next_step, next_step_at, notes, links,
                    created_at, updated_at
               FROM applications WHERE id = ?
                 AND is_seed = 0 AND is_test = 0",
        )
        .bind(id.0.to_string())
        .fetch_optional(&self.pool)
        .await?
        .ok_or_else(|| DbError::not_found("application", id))?;
        map_application(&row)
    }

    /// Moves an application to a new status and records when.
    pub async fn set_status(
        &self,
        id: ApplicationId,
        status: ApplicationStatus,
        force: bool,
    ) -> Result<Application> {
        let current = self.get(id).await?;

        // Rule 4: the transition table. Forward moves are allowed; backwards
        // moves and jumps are refused unless the caller forces them, and a
        // forced move is marked on the row and in the event log rather than
        // looking like an ordinary step of the pipeline.
        match place_me_core::learning_rules::application_transition(current.status, status, force) {
            Ok(true) => {}
            // A same-status patch is not a transition: nothing to write and no
            // event, so a client re-saving a row cannot pad the history.
            Ok(false) => return Ok(current),
            // `Validation`, not `Query`: a refused transition is the caller's
            // mistake and maps to a 4xx with the reason attached, rather than
            // paging the operator with a 500.
            Err(reason) => {
                return Err(DbError::Validation {
                    entity: "application",
                    field: "status",
                    reason,
                })
            }
        }

        let applied_at =
            (status == ApplicationStatus::Applied && current.applied_at.is_none()).then(now_wire);
        sqlx::query(
            "UPDATE applications
                SET status = ?, forced = ?, updated_at = ?,
                    applied_at = COALESCE(?, applied_at)
              WHERE id = ? AND is_seed = 0 AND is_test = 0",
        )
        .bind(status.as_str())
        .bind(i64::from(force))
        .bind(now_wire())
        .bind(&applied_at)
        .bind(id.0.to_string())
        .execute(&self.pool)
        .await?;

        // The event outlives the row and records whether the move was forced.
        let forced_marker = if force { " (forced)" } else { "" };
        crate::repo_events::SqliteEventRepo::new(self.pool.clone())
            .record(
                crate::repo_events::APPLICATION_STATUS,
                Some(&id.0.to_string()),
                &format!(
                    "{} at {}: {} -> {}{}",
                    current.role,
                    current.company,
                    current.status.as_str(),
                    status.as_str(),
                    forced_marker
                ),
            )
            .await?;

        let mut next = current;
        if let Some(stamp) = applied_at {
            next.applied_at = Some(stamp);
        }
        next.status = status;
        next.forced = force;
        next.updated_at = now_wire();
        Ok(next)
    }

    /// Partial update. `None` leaves a field alone; `Some(None)` clears it, which
    /// is why the patch type nests its options.
    pub async fn patch(&self, id: ApplicationId, patch: &ApplicationPatch) -> Result<Application> {
        let mut current = self.get(id).await?;

        if let Some(status) = patch.status {
            current = self
                .set_status(id, status, patch.force.unwrap_or(false))
                .await?;
        }

        let notes = match &patch.notes {
            Some(v) => v.clone(),
            None => current.notes.clone(),
        };
        let next_step = match &patch.next_step {
            Some(v) => v.clone(),
            None => current.next_step.clone(),
        };
        let next_step_at = match &patch.next_step_at {
            Some(v) => v.clone(),
            None => current.next_step_at.clone(),
        };
        let source = match &patch.source {
            Some(v) => clean_opt(v),
            None => current.source.clone(),
        };
        let resume_variant_id = match &patch.resume_variant_id {
            Some(v) => clean_opt(v),
            None => current.resume_variant_id.clone(),
        };
        let applied_at = match &patch.applied_at {
            Some(v) => v.clone(),
            None => current.applied_at.clone(),
        };

        sqlx::query(
            "UPDATE applications
                SET notes = ?, source = ?, resume_variant_id = ?, next_step = ?,
                    next_step_at = ?, applied_at = ?, updated_at = ?
              WHERE id = ? AND is_seed = 0 AND is_test = 0",
        )
        .bind(&notes)
        .bind(&source)
        .bind(&resume_variant_id)
        .bind(&next_step)
        .bind(&next_step_at)
        .bind(&applied_at)
        .bind(now_wire())
        .bind(id.0.to_string())
        .execute(&self.pool)
        .await?;

        current.notes = notes;
        current.source = source;
        current.resume_variant_id = resume_variant_id;
        current.next_step = next_step;
        current.next_step_at = next_step_at;
        current.applied_at = applied_at;
        current.updated_at = now_wire();
        Ok(current)
    }

    pub async fn delete(&self, id: ApplicationId) -> Result<()> {
        let res = sqlx::query("DELETE FROM applications WHERE id = ?")
            .bind(id.0.to_string())
            .execute(&self.pool)
            .await?;
        if res.rows_affected() == 0 {
            return Err(DbError::not_found("application", id));
        }
        Ok(())
    }

    /// Counts by status, for the pipeline metrics.
    pub async fn counts_by_status(&self) -> Result<Vec<(ApplicationStatus, i64)>> {
        let rows = sqlx::query("SELECT status, COUNT(*) AS n FROM applications GROUP BY status")
            .fetch_all(&self.pool)
            .await?;
        let mut out = Vec::new();
        for r in rows {
            let raw = string(&r, "status");
            // An unknown status is skipped rather than aborting the metrics: one
            // bad row should not blank the whole pipeline view.
            if let Some(s) = ApplicationStatus::parse(&raw) {
                out.push((s, int(&r, "n")));
            }
        }
        Ok(out)
    }
}

fn clean_opt(value: &Option<String>) -> Option<String> {
    value
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}

fn map_application(row: &sqlx::sqlite::SqliteRow) -> Result<Application> {
    Ok(Application {
        id: ApplicationId::parse(&string(row, "id")).unwrap_or_else(|_| ApplicationId::new()),
        // NULL for a manual entry, so this has to stay optional rather than
        // inventing an id for a row that has none.
        opportunity_id: opt_string(row, "opportunity_id")
            .and_then(|v| OpportunityId::parse(&v).ok()),
        status: decode(
            "applications",
            "status",
            &string(row, "status"),
            ApplicationStatus::parse,
        )?,
        applied_at: opt_instant(row, "applications", "applied_at")?.map(wire_instant),
        source: opt_string(row, "source"),
        resume_variant_id: opt_string(row, "resume_variant_id"),
        company: string(row, "company"),
        role: string(row, "role"),
        links: string_list(row, "links"),
        next_step: opt_string(row, "next_step"),
        next_step_at: opt_string(row, "next_step_at"),
        notes: opt_string(row, "notes"),
        forced: int(row, "forced") != 0,
        created_at: place_me_core::dates::to_wire(instant(row, "applications", "created_at")?),
        updated_at: place_me_core::dates::to_wire(instant(row, "applications", "updated_at")?),
    })
}

#[async_trait]
impl ApplicationRepo for SqliteApplicationRepo {
    async fn list(&self) -> core::Result<Vec<Application>> {
        SqliteApplicationRepo::list(self)
            .await
            .map_err(core::Error::from)
    }

    async fn create(&self, input: &ApplicationInput) -> core::Result<Application> {
        SqliteApplicationRepo::create(self, input)
            .await
            .map(|(a, _)| a)
            .map_err(core::Error::from)
    }

    async fn set_status(
        &self,
        id: ApplicationId,
        status: ApplicationStatus,
        force: bool,
    ) -> core::Result<Application> {
        SqliteApplicationRepo::set_status(self, id, status, force)
            .await
            .map_err(core::Error::from)
    }

    async fn delete(&self, id: ApplicationId) -> core::Result<()> {
        SqliteApplicationRepo::delete(self, id)
            .await
            .map_err(core::Error::from)
    }
}

// ------------------------------------------------------------------ goals

#[derive(Debug, Clone)]
pub struct SqliteGoalRepo {
    pool: SqlitePool,
}

impl SqliteGoalRepo {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub async fn list(&self) -> Result<Vec<Goal>> {
        let rows = sqlx::query(
            "SELECT id, title, metric, target, period_start, period_end, progress,
                    updated_at
               FROM goals ORDER BY period_end ASC, title",
        )
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(map_goal).collect()
    }

    pub async fn create(&self, input: &GoalInput) -> Result<Goal> {
        if input.target <= 0.0 {
            return Err(DbError::validation(
                "goal",
                "target",
                "must be greater than zero, or the percentage is undefined",
            ));
        }
        let (start, end) = (input.period_start.clone(), input.period_end.clone());
        if end <= start {
            return Err(DbError::validation(
                "goal",
                "periodEnd",
                "must be after periodStart",
            ));
        }

        let id = GoalId::new();
        let now = now_wire();
        sqlx::query(
            "INSERT INTO goals (id, title, metric, target, period_start, period_end,
                                progress, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, 0, ?, ?)",
        )
        .bind(id.0.to_string())
        .bind(&input.title)
        .bind(&input.metric)
        .bind(input.target)
        .bind(&start)
        .bind(&end)
        .bind(&now)
        .bind(&now)
        .execute(&self.pool)
        .await?;

        Ok(Goal {
            id,
            title: input.title.clone(),
            metric: input.metric.clone(),
            target: input.target,
            period_start: start,
            period_end: end,
            progress: 0.0,
            updated_at: now,
        })
    }

    pub async fn delete(&self, id: GoalId) -> Result<()> {
        let res = sqlx::query("DELETE FROM goals WHERE id = ?")
            .bind(id.0.to_string())
            .execute(&self.pool)
            .await?;
        if res.rows_affected() == 0 {
            return Err(DbError::not_found("goal", id));
        }
        Ok(())
    }

    /// Goals whose window has closed but which are not finished (F-53).
    pub async fn ended_unmet(&self, today: NaiveDate) -> Result<Vec<Goal>> {
        let goals = self.list().await?;
        Ok(goals
            .into_iter()
            .filter(|g| {
                g.period_end.as_str() <= today.format("%Y-%m-%d").to_string().as_str()
                    && core::models::percent_complete(g) < 100.0
            })
            .collect())
    }
}

fn map_goal(row: &sqlx::sqlite::SqliteRow) -> Result<Goal> {
    Ok(Goal {
        id: GoalId::parse(&string(row, "id")).unwrap_or_else(|_| GoalId::new()),
        title: string(row, "title"),
        metric: string(row, "metric"),
        target: row.get::<f64, _>("target"),
        period_start: string(row, "period_start"),
        period_end: string(row, "period_end"),
        progress: row.get::<f64, _>("progress"),
        updated_at: place_me_core::dates::to_wire(instant(row, "goals", "updated_at")?),
    })
}

#[async_trait]
impl GoalRepo for SqliteGoalRepo {
    async fn list(&self) -> core::Result<Vec<Goal>> {
        SqliteGoalRepo::list(self).await.map_err(core::Error::from)
    }

    async fn create(&self, input: &GoalInput) -> core::Result<Goal> {
        SqliteGoalRepo::create(self, input)
            .await
            .map_err(core::Error::from)
    }

    async fn delete(&self, id: GoalId) -> core::Result<()> {
        SqliteGoalRepo::delete(self, id)
            .await
            .map_err(core::Error::from)
    }
}

// -------------------------------------------------------------- companies

/// Company tracker for applications (F-41).
#[derive(Debug, Clone)]
pub struct SqliteCompanyRepo {
    pool: SqlitePool,
}

impl SqliteCompanyRepo {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub async fn list(&self) -> Result<Vec<Company>> {
        let rows = sqlx::query(
            "SELECT id, name, website, notes, tier, applied_count, created_at, updated_at
               FROM companies ORDER BY name",
        )
        .fetch_all(&self.pool)
        .await?;
        let mut companies: Vec<Company> = rows
            .iter()
            .map(map_company)
            .collect::<Result<Vec<Company>>>()?;
        // `applied_count` is derived, never stored-trusted: the stored column
        // was only ever written by `refresh_applied_counts`, which no caller
        // invoked, so every company read 0 forever. Count live here.
        // An application matches a company by its free-text `company` (manual
        // applications have no opportunity link) or by the linked
        // opportunity's organizer — both through `name_key`, so case and
        // spacing cannot split one company into a counted and an uncounted half.
        let apps = sqlx::query(
            "SELECT a.company AS company, o.organizer AS organizer
               FROM applications a
               LEFT JOIN opportunities o ON o.id = a.opportunity_id",
        )
        .fetch_all(&self.pool)
        .await?;
        // Count each application once per company: a linked application whose
        // company text and organizer agree must not count twice.
        let mut counted: Vec<std::collections::HashSet<String>> = apps
            .iter()
            .map(|_| std::collections::HashSet::new())
            .collect();
        let mut per_company: std::collections::HashMap<String, i64> =
            std::collections::HashMap::new();
        for (i, row) in apps.iter().enumerate() {
            for text in [opt_string(row, "company"), opt_string(row, "organizer")]
                .into_iter()
                .flatten()
            {
                let key = name_key(&text);
                if counted[i].insert(key.clone()) {
                    *per_company.entry(key).or_default() += 1;
                }
            }
        }
        for company in &mut companies {
            company.applied_count = per_company
                .get(&name_key(&company.name))
                .copied()
                .unwrap_or(0);
        }
        Ok(companies)
    }

    pub async fn upsert(&self, input: &CompanyInput) -> Result<Company> {
        let name = input.name.trim();
        if name.is_empty() {
            return Err(DbError::validation("company", "name", "must not be empty"));
        }

        // The key lowercases *and* collapses internal whitespace, so "Acme Corp",
        // "acme corp" and "Acme   Corp" are one row. Lowercasing alone leaves the
        // double-space variant as a separate company with its own partial count.
        let key = name_key(name);
        if let Some(existing) = self.find_by_name(&key).await? {
            let mut next = existing.clone();
            if input.website.is_some() {
                next.website = input.website.clone();
            }
            if input.tier.is_some() {
                next.tier = input.tier;
            }
            if input.notes.is_some() {
                next.notes = input.notes.clone();
            }
            self.update(&next).await?;
            return Ok(next);
        }

        let id = CompanyId::new();
        let now = now_wire();
        sqlx::query(
            "INSERT INTO companies (id, name, name_key, website, notes, tier, applied_count,
                                    created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, 0, ?, ?)",
        )
        .bind(id.0.to_string())
        .bind(name)
        .bind(&key)
        .bind(&input.website)
        .bind(&input.notes)
        .bind(input.tier.map(|t| t.as_str()))
        .bind(&now)
        .bind(&now)
        .execute(&self.pool)
        .await?;

        Ok(Company {
            id,
            name: name.to_string(),
            website: input.website.clone(),
            notes: input.notes.clone(),
            tier: input.tier,
            applied_count: 0,
            created_at: now.clone(),
            updated_at: now,
        })
    }

    pub async fn find_by_name(&self, name: &str) -> Result<Option<Company>> {
        let row = sqlx::query(
            "SELECT id, name, website, notes, tier, applied_count, created_at, updated_at
               FROM companies WHERE name_key = ?",
        )
        .bind(name_key(name))
        .fetch_optional(&self.pool)
        .await?;
        row.as_ref().map(map_company).transpose()
    }

    pub async fn update(&self, company: &Company) -> Result<()> {
        sqlx::query(
            "UPDATE companies SET name = ?, name_key = ?, website = ?, notes = ?, tier = ?,
                    updated_at = ?
              WHERE id = ?",
        )
        .bind(&company.name)
        .bind(name_key(&company.name))
        .bind(&company.website)
        .bind(&company.notes)
        .bind(company.tier.map(|t| t.as_str()))
        .bind(now_wire())
        .bind(company.id.0.to_string())
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn delete(&self, id: CompanyId) -> Result<()> {
        let res = sqlx::query("DELETE FROM companies WHERE id = ?")
            .bind(id.0.to_string())
            .execute(&self.pool)
            .await?;
        if res.rows_affected() == 0 {
            return Err(DbError::not_found("company", id));
        }
        Ok(())
    }

    /// One company by id. Missing is a `not_found` error rather than `None`, so
    /// every caller has to decide what a missing company means.
    pub async fn get(&self, id: CompanyId) -> Result<Company> {
        let row = sqlx::query(
            "SELECT id, name, website, notes, tier, applied_count, created_at, updated_at
               FROM companies WHERE id = ?",
        )
        .bind(id.0.to_string())
        .fetch_optional(&self.pool)
        .await?;

        row.as_ref()
            .map(map_company)
            .transpose()?
            .ok_or_else(|| DbError::not_found("company", id))
    }

    /// Recomputes `applied_count` from the applications table.
    ///
    /// Derived rather than incremented: the count is a join over applications, and
    /// maintaining it by hand would drift the moment an application was deleted or
    /// its opportunity renamed.
    pub async fn refresh_applied_counts(&self) -> Result<Vec<Company>> {
        // Matches manual applications too: they carry the company as free
        // text with no opportunity link, so an inner JOIN counted none of
        // them. `list()` derives the same count live; this keeps the stored
        // column honest for anything that still reads it directly.
        sqlx::query(
            "UPDATE companies SET applied_count = (
                 SELECT COUNT(*) FROM applications AS a
                  LEFT JOIN opportunities AS o ON o.id = a.opportunity_id
                 WHERE lower(trim(a.company)) = lower(trim(companies.name))
                    OR lower(trim(o.organizer)) = lower(trim(companies.name))
             )",
        )
        .execute(&self.pool)
        .await?;
        self.list().await
    }
}

/// Canonical lookup key for a company name: lowercased with runs of whitespace
/// collapsed to single spaces and the ends trimmed.
///
/// `pub` because the API layer needs the identical function to match an
/// opportunity's free-text `organizer` against this table. A second,
/// slightly-different normalizer in the API is how "Zerion" and "zerion" end up
/// as two companies.
pub fn name_key(name: &str) -> String {
    name.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn map_company(row: &sqlx::sqlite::SqliteRow) -> Result<Company> {
    Ok(Company {
        id: CompanyId::parse(&string(row, "id")).unwrap_or_else(|_| CompanyId::new()),
        name: string(row, "name"),
        website: opt_string(row, "website"),
        notes: opt_string(row, "notes"),
        tier: opt_string(row, "tier").and_then(|t| CompanyTier::parse(&t)),
        applied_count: int(row, "applied_count"),
        created_at: place_me_core::dates::to_wire(instant(row, "companies", "created_at")?),
        updated_at: place_me_core::dates::to_wire(instant(row, "companies", "updated_at")?),
    })
}

// Needed by `row.rs` consumers of this module.
#[allow(unused_imports)]
use chrono::NaiveDate as _NaiveDate;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pool::open_in_memory;
    use crate::repo_opportunity::SqliteOpportunityRepo;

    /// Applications carry an FK to `opportunities`, and the FK is enforced, so
    /// these tests seed a real opportunity rather than inventing an id.
    async fn seeded() -> (SqliteApplicationRepo, SqliteOpportunityRepo, OpportunityId) {
        let pool = open_in_memory().await.expect("db");
        let opps = SqliteOpportunityRepo::new(pool.clone());
        let opp = make_opportunity("Acme", "https://acme.test/1");
        opps.upsert_batch(std::slice::from_ref(&opp))
            .await
            .expect("seed opp");
        (SqliteApplicationRepo::new(pool), opps, opp.id)
    }

    /// A second, distinct opportunity **in the same database**, so the applications
    /// repo's foreign keys still resolve.
    async fn seed_more(opps: &SqliteOpportunityRepo) -> OpportunityId {
        let opp = make_opportunity("Globex", "https://globex.test/2");
        opps.upsert_batch(std::slice::from_ref(&opp))
            .await
            .expect("seed opp");
        opp.id
    }

    async fn goals() -> SqliteGoalRepo {
        SqliteGoalRepo::new(open_in_memory().await.expect("db"))
    }

    async fn companies() -> SqliteCompanyRepo {
        SqliteCompanyRepo::new(open_in_memory().await.expect("db"))
    }

    fn input(opp: OpportunityId) -> ApplicationInput {
        ApplicationInput {
            opportunity_id: Some(opp),
            company: "Acme".into(),
            role: "Backend Engineer".into(),
            status: Some(ApplicationStatus::Applied),
            applied_at: None,
            source: None,
            resume_variant_id: None,
            next_step: None,
            next_step_at: None,
            notes: None,
            links: vec![],
        }
    }

    #[tokio::test]
    async fn creating_an_application_records_the_time() {
        let (r, _opps, opp) = seeded().await;
        let (a, created) = r.create(&input(opp)).await.expect("create");
        assert!(created);
        assert_eq!(a.status, ApplicationStatus::Applied);
        assert!(
            a.applied_at.is_some(),
            "an applied row is stamped automatically"
        );
        assert_eq!(a.company, "Acme");
        assert_eq!(r.list().await.expect("list").len(), 1);
    }

    #[tokio::test]
    async fn moving_to_applied_stamps_the_time_and_a_patch_can_clear_it() {
        let (r, _opps, opp) = seeded().await;
        let (a, _) = r
            .create(&ApplicationInput {
                status: Some(ApplicationStatus::Wishlist),
                ..input(opp)
            })
            .await
            .expect("create");
        assert!(a.applied_at.is_none());
        let applied = r
            .set_status(a.id, ApplicationStatus::Applied, false)
            .await
            .expect("apply");
        assert!(applied.applied_at.is_some());
        let cleared = r
            .patch(
                a.id,
                &ApplicationPatch {
                    applied_at: Some(None),
                    ..Default::default()
                },
            )
            .await
            .expect("clear");
        assert!(cleared.applied_at.is_none());
    }

    #[tokio::test]
    async fn applying_twice_returns_the_existing_row() {
        // The one thing an application tracker must get right: a duplicate would
        // double-count in the pipeline metrics.
        let (r, _opps, opp) = seeded().await;

        let (first, created_first) = r.create(&input(opp)).await.expect("first");
        let (second, created_second) = r.create(&input(opp)).await.expect("second");

        assert!(created_first);
        assert!(!created_second);
        assert_eq!(first.id, second.id);
        assert_eq!(r.list().await.expect("list").len(), 1);
    }

    #[tokio::test]
    async fn different_opportunities_get_separate_applications() {
        let (r, opps, opp) = seeded().await;
        let other = seed_more(&opps).await;
        r.create(&input(opp)).await.expect("a");
        r.create(&input(other)).await.expect("b");
        assert_eq!(r.list().await.expect("list").len(), 2);
    }

    #[tokio::test]
    async fn status_advances_through_the_pipeline() {
        let (r, _opps, opp) = seeded().await;
        let (a, _) = r.create(&input(opp)).await.expect("create");

        // The chain, one step at a time: this is the path the transition table
        // allows without an override.
        for (step, expected) in [
            (
                ApplicationStatus::OnlineAssessment,
                ApplicationStatus::OnlineAssessment,
            ),
            (ApplicationStatus::Interview, ApplicationStatus::Interview),
            (ApplicationStatus::Offer, ApplicationStatus::Offer),
        ] {
            let moved = r.set_status(a.id, step, false).await.expect("forward move");
            assert_eq!(moved.status, expected);
        }
    }

    #[tokio::test]
    async fn a_jump_needs_force_and_is_marked() {
        let (r, _opps, opp) = seeded().await;
        let (a, _) = r.create(&input(opp)).await.expect("create");

        // wishlist -> interview skips the pipeline: refused, with the reason.
        let err = r
            .set_status(a.id, ApplicationStatus::Interview, false)
            .await
            .expect_err("a jump must be refused");
        assert!(err.to_string().contains("allowed next"), "{err}");

        // The same move with force succeeds and is marked on the row.
        let moved = r
            .set_status(a.id, ApplicationStatus::Interview, true)
            .await
            .expect("forced move");
        assert_eq!(moved.status, ApplicationStatus::Interview);
        assert!(moved.forced, "a forced move is recorded as forced");
    }

    #[tokio::test]
    async fn a_terminal_application_will_not_reopen() {
        // Otherwise the pipeline metrics count an outcome that never happened.
        let (r, _opps, opp) = seeded().await;
        let (a, _) = r.create(&input(opp)).await.expect("create");
        r.set_status(a.id, ApplicationStatus::Rejected, false)
            .await
            .expect("reject");

        assert!(r
            .set_status(a.id, ApplicationStatus::Interview, false)
            .await
            .is_err());
        // A forced reopen is possible but marked, so the metrics can tell the
        // difference between a step and a correction.
        let forced = r
            .set_status(a.id, ApplicationStatus::Withdrawn, true)
            .await
            .expect("forced close-out");
        assert!(forced.forced);
    }

    #[tokio::test]
    async fn status_counts_feed_the_pipeline_metrics() {
        let (r, opps, opp) = seeded().await;
        let other = seed_more(&opps).await;

        let (first, _) = r.create(&input(opp)).await.expect("a");
        assert!(first.opportunity_id.is_some());
        r.create(&input(other)).await.expect("b");
        let (third, _) = r.create(&input(other)).await.expect("dedup");
        r.set_status(third.id, ApplicationStatus::Applied, false)
            .await
            .expect("applied");
        r.set_status(third.id, ApplicationStatus::OnlineAssessment, false)
            .await
            .expect("oa");
        r.set_status(third.id, ApplicationStatus::Interview, false)
            .await
            .expect("interview");
        r.set_status(third.id, ApplicationStatus::Offer, false)
            .await
            .expect("offer");

        let counts = r.counts_by_status().await.expect("counts");
        assert!(
            counts.contains(&(ApplicationStatus::Applied, 1)),
            "{counts:?}"
        );
        assert!(
            counts.contains(&(ApplicationStatus::Offer, 1)),
            "{counts:?}"
        );
        assert_eq!(
            counts.iter().map(|(_, n)| n).sum::<i64>(),
            2,
            "two applications, not three: the duplicate was absorbed"
        );
    }

    #[tokio::test]
    async fn deleting_an_application_removes_it() {
        let (r, _opps, opp) = seeded().await;
        let (a, _) = r.create(&input(opp)).await.expect("create");
        r.delete(a.id).await.expect("delete");
        assert!(r.list().await.expect("list").is_empty());
        assert!(r.delete(a.id).await.is_err(), "already gone");
    }

    #[tokio::test]
    async fn goals_require_a_sane_period_and_target() {
        let r = goals().await;
        assert!(r
            .create(&GoalInput {
                title: "Solve 100".into(),
                metric: "leetcode_solves".into(),
                target: 0.0,
                period_start: "2026-10-01".into(),
                period_end: "2026-10-31".into(),
            })
            .await
            .is_err());

        assert!(r
            .create(&GoalInput {
                title: "Backwards".into(),
                metric: "leetcode_solves".into(),
                target: 10.0,
                period_start: "2026-10-31".into(),
                period_end: "2026-10-01".into(),
            })
            .await
            .is_err());
    }

    #[tokio::test]
    async fn goal_percentages_are_clamped() {
        let r = goals().await;
        let g = r
            .create(&GoalInput {
                title: "Solve 100".into(),
                metric: "leetcode_solves".into(),
                target: 100.0,
                period_start: "2026-10-01".into(),
                period_end: "2026-10-31".into(),
            })
            .await
            .expect("create");

        assert_eq!(core::models::percent_complete(&g), 0.0);

        let mut over = g.clone();
        over.progress = 250.0;
        assert_eq!(
            core::models::percent_complete(&over),
            100.0,
            "capped, not 250%"
        );

        let mut half = g.clone();
        half.progress = 50.0;
        assert_eq!(core::models::percent_complete(&half), 50.0);
    }

    #[tokio::test]
    async fn ended_unmet_goals_are_surfaced_for_the_review() {
        // F-53: an expired goal nobody finished should prompt a "what next?" offer.
        let r = goals().await;
        let past = r
            .create(&GoalInput {
                title: "Stale".into(),
                metric: "leetcode_solves".into(),
                target: 10.0,
                period_start: "2020-01-01".into(),
                period_end: "2020-01-31".into(),
            })
            .await
            .expect("create");
        r.create(&GoalInput {
            title: "Current".into(),
            metric: "leetcode_solves".into(),
            target: 10.0,
            period_start: "2026-10-01".into(),
            period_end: "2026-10-31".into(),
        })
        .await
        .expect("create");

        let today = NaiveDate::from_ymd_opt(2026, 10, 3).expect("valid");
        let unmet = r.ended_unmet(today).await.expect("unmet");
        assert_eq!(unmet.len(), 1);
        assert_eq!(unmet[0].id, past.id);
    }

    #[tokio::test]
    async fn company_names_are_normalised() {
        let r = companies().await;
        let a = r
            .upsert(&CompanyInput {
                name: "Acme Corp".into(),
                website: Some("https://acme.test".into()),
                notes: None,
                tier: Some(CompanyTier::Target),
            })
            .await
            .expect("create");

        let b = r
            .upsert(&CompanyInput {
                name: "acme  corp".into(),
                website: None,
                notes: Some("had a referral".into()),
                tier: None,
            })
            .await
            .expect("upsert again");

        assert_eq!(a.id, b.id, "one company, not two spellings");
        assert_eq!(r.list().await.expect("list").len(), 1);
        assert_eq!(
            b.tier,
            Some(CompanyTier::Target),
            "existing fields are kept"
        );
        assert_eq!(b.website.as_deref(), Some("https://acme.test"));
        assert_eq!(b.notes.as_deref(), Some("had a referral"));
    }

    #[tokio::test]
    async fn applied_counts_are_recomputed_not_incremented() {
        let pool = open_in_memory().await.expect("db");
        let opps = SqliteOpportunityRepo::new(pool.clone());
        let apps = SqliteApplicationRepo::new(pool.clone());
        let comps = SqliteCompanyRepo::new(pool);

        let opp = make_opportunity("Acme Corp", "https://acme.test/1");
        let outcome = opps
            .upsert_batch(std::slice::from_ref(&opp))
            .await
            .expect("opp");
        assert_eq!(outcome.inserted, 1);
        apps.create(&input(opp.id)).await.expect("apply");

        comps
            .upsert(&CompanyInput {
                name: "Acme Corp".into(),
                website: None,
                notes: None,
                tier: None,
            })
            .await
            .expect("company");

        let with_counts = comps.refresh_applied_counts().await.expect("refresh");
        assert_eq!(
            with_counts[0].applied_count, 1,
            "derived from the applications join, so it cannot drift"
        );

        // Deleting the application and refreshing again drops the count back,
        // which an incremented counter could not do.
        let apps_list = apps.list().await.expect("list");
        apps.delete(apps_list[0].id).await.expect("delete");
        let after = comps.refresh_applied_counts().await.expect("refresh");
        assert_eq!(after[0].applied_count, 0, "and it falls back on delete");
    }

    #[tokio::test]
    async fn list_counts_manual_applications_without_an_opportunity_link() {
        // Manual applications carry the company as free text and no
        // opportunity_id; they are most of what a real user tracks, and
        // they read 0 here before this test existed.
        let pool = open_in_memory().await.expect("db");
        let apps = SqliteApplicationRepo::new(pool.clone());
        let comps = SqliteCompanyRepo::new(pool);

        apps.create(&ApplicationInput {
            opportunity_id: None,
            company: "acme  corp".into(),
            role: "Backend Engineer".into(),
            status: None,
            applied_at: None,
            source: None,
            resume_variant_id: None,
            next_step: None,
            next_step_at: None,
            notes: None,
            links: vec![],
        })
        .await
        .expect("manual apply");

        comps
            .upsert(&CompanyInput {
                name: "Acme Corp".into(),
                website: None,
                notes: None,
                tier: None,
            })
            .await
            .expect("company");

        let listed = comps.list().await.expect("list");
        assert_eq!(
            listed[0].applied_count, 1,
            "list derives the count, name_key-normalised, with no refresh call"
        );
    }

    fn make_opportunity(organizer: &str, url: &str) -> Opportunity {
        Opportunity {
            id: OpportunityId::new(),
            r#type: OpportunityType::Internship,
            title: "x".into(),
            organizer: organizer.into(),
            url: url.into(),
            canonical_url: url.into(),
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
}
