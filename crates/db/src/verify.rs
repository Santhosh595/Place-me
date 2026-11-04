//! The consistency report behind `GET /verify` and `career-os verify`.
//!
//! Lives in `db` rather than in either caller so the HTTP endpoint and the CLI
//! cannot drift: two implementations of "is this database healthy" would
//! eventually disagree, and the CLI is what a user runs when the endpoint is not
//! reachable.
//!
//! Every check answers a question the user cannot answer by looking at the app.
//! Row counts are not a problem report; "3 expired rows are still marked live" is.

use serde::Serialize;

use crate::repo_learning::{SqliteProfileRepo, SqliteResourceRepo, SqliteSkillRepo};
use crate::repo_opportunity::SqliteOpportunityRepo;
use crate::repo_ops::{SqliteRejectRepo, SqliteReminderRepo, SqliteSourceRepo};
use crate::repo_track::SqliteApplicationRepo;
use sqlx::SqlitePool;

/// Row counts, for orientation.
#[derive(Debug, Default, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct VerifyCounts {
    pub opportunities: i64,
    pub active: i64,
    pub needs_date: i64,
    pub skills: i64,
    pub resources: i64,
    pub sources: i64,
    pub reminders: i64,
    pub applications: i64,
    pub rejects: i64,
}

/// The report itself.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct VerifyReport {
    /// True when no problems were found.
    pub ok: bool,
    pub counts: VerifyCounts,
    /// `(source name, health)` for every source.
    pub source_health: Vec<(String, String)>,
    /// `(reason, count)` for the rejects table.
    pub rejects_by_reason: Vec<(String, i64)>,
    /// Whether the FTS index agrees with the base table.
    ///
    /// The one integrity problem a user cannot see by using the app: search
    /// silently returning nothing looks identical to "nothing matched".
    pub search_consistent: bool,
    /// Human-readable problems. Empty when `ok`.
    pub problems: Vec<String>,
}

/// Builds the report.
pub async fn verify(pool: &SqlitePool, now: chrono::DateTime<chrono::Utc>) -> VerifyReport {
    let opps = SqliteOpportunityRepo::new(pool.clone());
    let skills = SqliteSkillRepo::new(pool.clone());
    let resources = SqliteResourceRepo::new(pool.clone());
    let sources = SqliteSourceRepo::new(pool.clone());
    let reminders = SqliteReminderRepo::new(pool.clone());
    let apps = SqliteApplicationRepo::new(pool.clone());
    let rejects = SqliteRejectRepo::new(pool.clone());

    let mut problems = Vec::new();

    let total = opps.total().await.unwrap_or(0);
    let active = opps
        .live(now, 10_000)
        .await
        .map(|v| v.len() as i64)
        .unwrap_or(0);
    let needs_date = opps.needs_date_count().await.unwrap_or(0);

    // An expired row still marked live means the archive sweep has not run, so the
    // feed is showing things the user cannot apply to.
    let stale = opps.expired_but_live(now).await.unwrap_or_default();
    if !stale.is_empty() {
        problems.push(format!(
            "{} expired opportunit{} still marked live; run `career-os sync`",
            stale.len(),
            if stale.len() == 1 { "y is" } else { "ies are" }
        ));
    }

    // The FTS index is maintained by triggers, so drift means a trigger is missing
    // or a bulk write bypassed it.
    let search_consistent = opps.search_index_consistent().await.unwrap_or(false);
    if !search_consistent {
        problems.push(
            "the full-text index does not match the opportunities table; \
             search results will be incomplete"
                .to_string(),
        );
    }

    let source_rows = sources.list().await.unwrap_or_default();
    let health: Vec<(String, String)> = source_rows
        .iter()
        .map(|s| (s.name.clone(), s.health.as_str().to_string()))
        .collect();

    for (name, h) in &health {
        if h == "failing" {
            problems.push(format!("source `{name}` is failing"));
        }
    }

    // A profile with no target roles makes relevance scoring useless, and nothing
    // on screen says why nothing is being ranked. Only worth reporting once there
    // is something to rank: a brand-new install has no roles *and* no
    // opportunities, and calling that a problem means `verify` cries wolf on every
    // fresh machine.
    if let Ok(profile) = SqliteProfileRepo::new(pool.clone()).get().await {
        if profile.target_roles.is_empty() && total > 0 {
            problems.push(
                "no target roles are set, so relevance scoring has nothing to match against"
                    .to_string(),
            );
        }
    }

    let rejects_by_reason: Vec<(String, i64)> = rejects
        .counts_by_reason()
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|(r, n)| (r.as_str().to_string(), n))
        .collect();

    let skill_rows = skills.list().await;
    let resource_rows = resources.list().await;
    let reminder_rows = reminders.list(true).await;
    let application_rows = apps.list().await;

    VerifyReport {
        ok: problems.is_empty(),
        counts: VerifyCounts {
            opportunities: total,
            active,
            needs_date,
            skills: count_rows(&skill_rows),
            resources: count_rows(&resource_rows),
            sources: source_rows.len() as i64,
            reminders: count_rows(&reminder_rows),
            applications: count_rows(&application_rows),
            rejects: rejects_by_reason.iter().map(|(_, n)| *n).sum(),
        },
        source_health: health,
        rejects_by_reason,
        search_consistent,
        problems,
    }
}

/// Number of rows in an optional result.
///
/// A failed count reports zero rather than propagating: the purpose of this report
/// is to tell the user what is wrong, and an error tells them nothing useful.
fn count_rows<T>(r: &Result<Vec<T>, crate::error::DbError>) -> i64 {
    r.as_ref().map(|v| v.len() as i64).unwrap_or(0)
}

impl VerifyReport {
    /// A plain-text rendering for the terminal.
    ///
    /// `problems` is listed first and is what the command exits on, because it is
    /// the only part that needs acting on.
    pub fn render(&self) -> String {
        use std::fmt::Write;

        let mut out = String::new();

        if self.ok {
            let _ = writeln!(out, "No problems found.");
        } else {
            let _ = writeln!(out, "{} problem(s) found:", self.problems.len());
        }

        for p in &self.problems {
            let _ = writeln!(out, "  - {p}");
        }

        if !self.problems.is_empty() {
            let _ = writeln!(out);
        }

        let c = &self.counts;
        let _ = writeln!(out, "Counts");
        let _ = writeln!(out, "  opportunities   {}", c.opportunities);
        let _ = writeln!(out, "  live            {}", c.active);
        let _ = writeln!(out, "  needs a date    {}", c.needs_date);
        let _ = writeln!(out, "  skills          {}", c.skills);
        let _ = writeln!(out, "  resources       {}", c.resources);
        let _ = writeln!(out, "  sources         {}", c.sources);
        let _ = writeln!(out, "  reminders       {}", c.reminders);
        let _ = writeln!(out, "  applications    {}", c.applications);
        let _ = writeln!(out, "  rejects         {}", c.rejects);

        if !self.source_health.is_empty() {
            let _ = writeln!(out, "\nSources");
            for (name, health) in &self.source_health {
                let _ = writeln!(out, "  {name:<28} {health}");
            }
        }

        if !self.rejects_by_reason.is_empty() {
            let _ = writeln!(out, "\nRejected items");
            for (reason, n) in &self.rejects_by_reason {
                let _ = writeln!(out, "  {reason:<28} {n}");
            }
        }

        let _ = writeln!(
            out,
            "\nSearch index: {}",
            if self.search_consistent {
                "consistent"
            } else {
                "DRIFTED -- search will be incomplete"
            }
        );

        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pool::open_in_memory;

    #[tokio::test]
    async fn an_empty_database_has_no_problems() {
        // A fresh install must not report problems; otherwise `verify` cries wolf
        // on every new machine.
        let pool = open_in_memory().await.expect("db");
        let report = verify(&pool, chrono::Utc::now()).await;

        assert!(report.ok, "{:?}", report.problems);
        assert_eq!(report.counts.opportunities, 0);
        assert!(report.search_consistent);
        assert!(report.problems.is_empty());
    }

    #[tokio::test]
    async fn the_report_serializes_to_camel_case() {
        let pool = open_in_memory().await.expect("db");
        let report = verify(&pool, chrono::Utc::now()).await;
        let json = serde_json::to_string(&report).expect("json");

        assert!(json.contains("\"sourceHealth\""), "{json}");
        assert!(json.contains("\"rejectsByReason\""), "{json}");
        assert!(json.contains("\"searchConsistent\""), "{json}");
        assert!(json.contains("\"needsDate\""), "{json}");
    }

    #[tokio::test]
    async fn an_empty_database_is_clean_even_without_target_roles() {
        let pool = open_in_memory().await.expect("db");
        let report = verify(&pool, chrono::Utc::now()).await;
        assert!(report.ok, "{:?}", report.problems);
    }

    #[tokio::test]
    async fn a_missing_target_role_list_is_reported_once_there_is_data() {
        // Nothing on screen explains why nothing is being ranked -- but only
        // complain when there is something to rank.
        use career_os_core::enums::{OpportunityStatus, OpportunityType, Verified};
        use career_os_core::ids::*;
        use career_os_core::models::Opportunity;

        let pool = open_in_memory().await.expect("db");
        SqliteOpportunityRepo::new(pool.clone())
            .upsert_batch(&[Opportunity {
                id: OpportunityId::new(),
                r#type: OpportunityType::Internship,
                title: "Backend Intern".into(),
                organizer: "Acme".into(),
                url: "https://acme.test/jobs/1".into(),
                canonical_url: "https://acme.test/jobs/1".into(),
                deadline_at: Some("2030-01-01T00:00:00Z".into()),
                starts_at: None,
                ends_at: None,
                location: None,
                remote: false,
                prize: None,
                eligibility: None,
                skills: vec!["Rust".into()],
                source_id: SourceId::new(),
                external_id: None,
                status: OpportunityStatus::Active,
                relevance_score: None,
                verified: Verified::Unverified,
                first_seen_at: "2026-10-01T00:00:00Z".into(),
                posted_at: None,
                country: None,
                last_seen_at: "2026-10-01T00:00:00Z".into(),
                raw: None,
            }])
            .await
            .expect("insert");

        let report = verify(&pool, chrono::Utc::now()).await;
        assert!(
            report.problems.iter().any(|p| p.contains("target roles")),
            "{:?}",
            report.problems
        );
        assert!(!report.ok);
    }

    #[tokio::test]
    async fn counts_reflect_what_is_stored() {
        use career_os_core::enums::SkillStatus;
        use career_os_core::models::SkillInput;

        let pool = open_in_memory().await.expect("db");
        let skills = SqliteSkillRepo::new(pool.clone());
        for name in ["Rust", "Go", "SQL"] {
            skills
                .create(&SkillInput {
                    name: name.into(),
                    category: String::new(),
                    status: SkillStatus::Learning,
                    level: Some(1),
                    target_date: None,
                    notes: None,
                    source: Default::default(),
                })
                .await
                .expect("create");
        }

        let report = verify(&pool, chrono::Utc::now()).await;
        assert_eq!(report.counts.skills, 3);
    }

    #[test]
    fn the_text_rendering_leads_with_problems() {
        // The CLI exits on `problems`, so it has to be the first thing shown.
        let text = VerifyReport {
            ok: false,
            counts: VerifyCounts::default(),
            source_health: vec![("GitHub".into(), "failing".into())],
            rejects_by_reason: vec![("missing_title".into(), 4)],
            search_consistent: false,
            problems: vec!["source `GitHub` is failing".into()],
        }
        .render();

        let first_problem = text
            .find("source `GitHub` is failing")
            .expect("problem listed");
        let counts_at = text.find("Counts").expect("counts listed");
        assert!(
            first_problem < counts_at,
            "problems must come first:\n{text}"
        );

        assert!(text.contains("DRIFTED"), "{text}");
        assert!(text.contains("missing_title"), "{text}");
    }

    #[test]
    fn a_clean_report_says_so_plainly() {
        let text = VerifyReport {
            ok: true,
            counts: VerifyCounts::default(),
            source_health: vec![],
            rejects_by_reason: vec![],
            search_consistent: true,
            problems: vec![],
        }
        .render();

        assert!(text.starts_with("No problems found."), "{text}");
        assert!(text.contains("consistent"), "{text}");
        assert!(!text.contains("DRIFTED"), "{text}");
    }
}
