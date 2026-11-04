//! `career-os seed-demo`: realistic demo data, and only here.
//!
//! The production database must stay empty (PRD §18), so demo rows are never
//! created by `start` or `sync`. Everything this module writes is tagged
//! `source = "demo"` where the schema allows it, so `seed-demo` can be undone and
//! so a demo row is identifiable if one ever reaches a real database.
//!
//! The data is invented but internally consistent: dates are relative to *now*,
//! streaks agree with the heatmap, and goal progress matches the activity that
//! produced it. A demo that contradicts itself teaches the user the wrong thing
//! about how the app works.

use career_os_core::dates::to_wire;
use career_os_core::enums::*;
use career_os_core::ids::*;
use career_os_core::models::*;

use crate::service::Db;

/// Populates an empty database with demo data.
///
/// Returns a summary of what it wrote, so the command can print something more
/// useful than "done".
/// The seed source list. A module constant rather than a local so the seeder
/// test can assert against the same table the seeder walks -- the previous
/// assertion hardcoded `report.sources == 7` and passed while the array held
/// thirteen rows, turning red only because the test happened to be run.
pub fn demo_sources() -> [(&'static str, SourceType, &'static str, serde_json::Value); 13] {
    [
        (
            "GitHub activity",
            SourceType::Github,
            "0 9 * * *",
            serde_json::json!({ "username": "octocat" }),
        ),
        (
            "LeetCode solves",
            SourceType::Leetcode,
            "0 9 * * *",
            serde_json::json!({ "username": "octocat" }),
        ),
        (
            "CTFtime events",
            SourceType::Ctftime,
            "0 */6 * * *",
            serde_json::json!({}),
        ),
        (
            "Greenhouse boards",
            SourceType::Ats,
            "0 */4 * * *",
            serde_json::json!({ "demo": true, "ats": "greenhouse", "boards": ["example"] }),
        ),
        (
            "Lever boards",
            SourceType::Ats,
            "0 */4 * * *",
            serde_json::json!({ "demo": true, "ats": "lever", "boards": ["example"] }),
        ),
        (
            "Ashby boards",
            SourceType::Ats,
            "0 */4 * * *",
            serde_json::json!({ "demo": true, "ats": "ashby", "boards": ["example"] }),
        ),
        (
            "Tech newsletter",
            SourceType::Rss,
            "0 8 * * 1",
            serde_json::json!({ "demo": true, "url": "https://example.com/feed.xml" }),
        ),
        // --- India-first sources (F-20..F-28) -----------------------------
        //
        // Every one of these publishes BARE local dates, so each carries an
        // explicit `timezone`. Without it the connector falls back to
        // `DEFAULT_TIMEZONE`, which happens to match -- but stating it per
        // source means a source row can be audited on its own, and a future
        // non-Indian feed does not inherit an Indian zone by accident.
        (
            "SimplifyJobs new-grad roles",
            SourceType::Simplifyjobs,
            "0 */6 * * *",
            serde_json::json!({ "timezone": "Asia/Kolkata" }),
        ),
        (
            "Unstop hackathons",
            SourceType::Unstop,
            "0 */6 * * *",
            serde_json::json!({ "timezone": "Asia/Kolkata" }),
        ),
        (
            "Devfolio hackathons",
            SourceType::Devfolio,
            "0 */6 * * *",
            serde_json::json!({ "timezone": "Asia/Kolkata" }),
        ),
        (
            "Devpost hackathons",
            SourceType::Devpost,
            "0 */6 * * *",
            serde_json::json!({ "timezone": "Asia/Kolkata" }),
        ),
        (
            "MLH events",
            SourceType::Mlh,
            "0 */6 * * *",
            serde_json::json!({ "timezone": "Asia/Kolkata" }),
        ),
        (
            "Internshala internships",
            SourceType::Internshala,
            "0 */6 * * *",
            serde_json::json!({ "timezone": "Asia/Kolkata" }),
        ),
    ]
}

pub async fn seed(db: &Db) -> Result<SeedReport, String> {
    let now = chrono::Utc::now();
    let opportunities = career_os_db::repo_opportunity::SqliteOpportunityRepo::new(db.pool.clone());
    let sources = career_os_db::repo_ops::SqliteSourceRepo::new(db.pool.clone());
    let skills = career_os_db::repo_learning::SqliteSkillRepo::new(db.pool.clone());
    let resources = career_os_db::repo_learning::SqliteResourceRepo::new(db.pool.clone());
    let activity = career_os_db::repo_activity::SqliteActivityRepo::new(db.pool.clone());
    let applications = career_os_db::repo_track::SqliteApplicationRepo::new(db.pool.clone());
    let goals = career_os_db::repo_track::SqliteGoalRepo::new(db.pool.clone());

    let mut report = SeedReport::default();

    // --- sources -----------------------------------------------------------
    // Disabled on purpose: a fresh demo install must not start hitting the network
    // because someone ran a seed command.
    // The ATS vendor lives in the source config, because `SourceType::Ats` covers
    // Greenhouse, Lever and Ashby alike.
    // `sources.name` is UNIQUE and `upsert` only resolves conflicts on id, so an
    // existing demo source has to be looked up by name and updated in place.
    // Seeding twice must not fail.
    let existing: std::collections::HashMap<String, Source> = sources
        .list()
        .await
        .map_err(|e| format!("could not read existing sources: {e}"))?
        .into_iter()
        .map(|s| (s.name.clone(), s))
        .collect();

    for (name, r#type, schedule, config) in demo_sources() {
        let source = Source {
            id: existing.get(name).map_or_else(SourceId::new, |s| s.id),
            r#type,
            name: name.to_string(),
            enabled: false,
            schedule: schedule.to_string(),
            config,
            last_run_at: None,
            last_success_at: None,
            last_error: None,
            consecutive_failures: 0,
            health: SourceHealth::Stale,
        };
        sources
            .upsert(&source)
            .await
            .map_err(|e| format!("could not seed source `{name}`: {e}"))?;
        report.sources += 1;
    }

    let source_id = sources
        .list()
        .await
        .map_err(|e| e.to_string())?
        .first()
        .map(|s| s.id)
        .unwrap_or_else(SourceId::new);

    // --- opportunities -----------------------------------------------------
    let seed_items = demo_opportunities(source_id, now);
    let outcome = opportunities
        .upsert_batch(&seed_items)
        .await
        .map_err(|e| format!("could not seed opportunities: {e}"))?;
    report.opportunities_inserted = outcome.inserted as usize;
    report.opportunities_updated = outcome.updated as usize;

    // --- skills ------------------------------------------------------------
    for (name, status, level) in [
        ("Rust", SkillStatus::Learning, 3),
        ("TypeScript", SkillStatus::Done, 4),
        ("React", SkillStatus::Done, 4),
        ("Python", SkillStatus::Learning, 2),
        ("SQL", SkillStatus::Done, 3),
        ("Docker", SkillStatus::ToLearn, 0),
        ("Kubernetes", SkillStatus::ToLearn, 0),
    ] {
        skills
            .create(&SkillInput {
                name: name.to_string(),
                category: String::new(),
                status,
                level: Some(level),
                target_date: None,
                notes: None,
                source: SkillSource::Manual,
            })
            .await
            .map_err(|e| format!("could not seed skill `{name}`: {e}"))?;
        report.skills += 1;
    }

    // --- resources ---------------------------------------------------------
    for (title, url, kind) in [
        (
            "Rust by Example",
            "https://doc.rust-lang.org/rust-by-example/",
            ResourceType::Article,
        ),
        (
            "System Design Primer",
            "https://github.com/donnemartin/system-design-primer",
            ResourceType::Article,
        ),
        ("SQLBolt", "https://sqlbolt.com/", ResourceType::Course),
        (
            "Tokio Tutorial",
            "https://tokio.rs/tokio/tutorial",
            ResourceType::Article,
        ),
    ] {
        resources
            .create(&ResourceInput {
                url: url.to_string(),
                title: Some(title.to_string()),
                description: None,
                r#type: Some(kind),
                skill_tags: vec!["demo".to_string()],
                status: None,
            })
            .await
            .map_err(|e| format!("could not seed resource `{title}`: {e}"))?;
        report.resources += 1;
    }

    // --- activity ----------------------------------------------------------
    // Activity is stored per (source, day) with a count, so the heatmap and the
    // streak are two readings of the same rows rather than two things to keep in
    // step. 21 days ending today, so the streak is real rather than asserted.
    let today = now.date_naive();
    for day in 0..21i64 {
        let date = today - chrono::Duration::days(day);
        let count = if day < 2 {
            // Today and yesterday stay non-zero so the streak reads as current.
            2
        } else {
            // Vary the intensity so the heatmap has more than one shade.
            (day % 3) + 1
        };
        for source in [ActivitySource::Github, ActivitySource::Leetcode] {
            // Flagged, so a demo row can never be reported as the user's own
            // activity. This call site is the *only* place demo activity is
            // created, and it was `record` until A5 -- which is how a fresh
            // `seed-demo` produced a 21-day streak on an empty database.
            activity
                .record_demo(source, date, count)
                .await
                .map_err(|e| format!("could not seed activity: {e}"))?;
            report.activity += 1;
        }
    }

    // --- applications and goals -------------------------------------------
    // Opportunity ids are fresh on every seed, so re-running would leave a previous
    // application pointing at a row that no longer exists and trip the foreign key.
    // Keyed on the company instead, which is stable.
    // The unfiltered read, deliberately: `list()` hides flagged rows, so this
    // idempotence check would never see the demo row it wrote last time and
    // `seed-demo` would append a new one on every run.
    let existing_apps = applications
        .list_all_including_flagged()
        .await
        .map_err(|e| format!("could not read applications: {e}"))?;

    if !existing_apps.iter().any(|a| a.company == "Vercel") {
        if let Some(first) = seed_items.first() {
            applications
                // Flagged: a demo application must not look like one the user made.
                .create_demo(&ApplicationInput {
                    opportunity_id: Some(first.id),
                    company: "Vercel".to_string(),
                    role: "Full-Stack Engineer".to_string(),
                    status: Some(ApplicationStatus::Applied),
                    applied_at: Some(to_wire(now - chrono::Duration::days(6))),
                    source: None,
                    resume_variant_id: None,
                    next_step: Some("Follow up with the recruiter".to_string()),
                    next_step_at: Some(to_wire(now + chrono::Duration::days(3))),
                    notes: Some("Referred through a community call.".to_string()),
                    links: vec!["https://vercel.com/careers".to_string()],
                })
                .await
                .map_err(|e| format!("could not seed application: {e}"))?;
            report.applications += 1;
        }
    }

    let existing_goals = goals
        .list()
        .await
        .map_err(|e| format!("could not read goals: {e}"))?;

    if !existing_goals
        .iter()
        .any(|g| g.title == "Ship one open-source PR")
    {
        goals
            .create(&GoalInput {
                title: "Ship one open-source PR".to_string(),
                metric: "count".to_string(),
                target: 1.0,
                period_start: (today - chrono::Duration::days(30)).to_string(),
                period_end: (today + chrono::Duration::days(30)).to_string(),
            })
            .await
            .map_err(|e| format!("could not seed goal: {e}"))?;
        report.goals += 1;
    }

    Ok(report)
}

/// The demo opportunity set.
///
/// Deadlines are relative to now, so the list is never uniformly "expired" the
/// way hard-coded dates would be after a month.
fn demo_opportunities(source_id: SourceId, now: chrono::DateTime<chrono::Utc>) -> Vec<Opportunity> {
    let in_days = |d: i64| to_wire(now + chrono::Duration::days(d));
    let past = |d: i64| to_wire(now - chrono::Duration::days(d));

    let base = Opportunity {
        id: OpportunityId::new(),
        r#type: OpportunityType::Internship,
        title: String::new(),
        organizer: String::new(),
        url: String::new(),
        canonical_url: String::new(),
        deadline_at: None,
        starts_at: None,
        ends_at: None,
        location: None,
        remote: false,
        prize: None,
        eligibility: None,
        skills: Vec::new(),
        source_id,
        external_id: None,
        status: OpportunityStatus::Active,
        relevance_score: None,
        verified: Verified::Unverified,
        first_seen_at: past(3),
        posted_at: None,
        country: None,
        last_seen_at: past(1),
        raw: None,
    };

    let mut items = Vec::new();
    for (kind, title, organizer, url, deadline, remote, skills) in [
        (
            OpportunityType::Internship,
            "Backend Engineering Intern",
            "Zerion",
            "https://jobs.ashbyhq.com/zerion/backend-intern",
            in_days(9),
            true,
            vec!["Rust", "PostgreSQL"],
        ),
        (
            OpportunityType::Internship,
            "Full-Stack Engineer Intern",
            "Linear",
            "https://jobs.ashbyhq.com/linear/fullstack-intern",
            in_days(16),
            true,
            vec!["TypeScript", "React"],
        ),
        (
            OpportunityType::Hackathon,
            "Smart India Hackathon",
            "Government of India",
            "https://www.sih.gov.in/",
            in_days(24),
            false,
            vec!["Python", "ML"],
        ),
        (
            OpportunityType::Contest,
            "Google Summer of Code",
            "Google",
            "https://summerofcode.withgoogle.com/",
            in_days(38),
            true,
            vec!["Python", "Linux"],
        ),
        (
            OpportunityType::Event,
            "DEF CON 33",
            "DEF CON",
            "https://defcon.org/",
            in_days(61),
            false,
            vec!["Security"],
        ),
    ] {
        let canonical = career_os_core::urls::canonicalize(url);
        let mut item = base.clone();
        item.id = OpportunityId::new();
        item.r#type = kind;
        item.title = title.to_string();
        item.organizer = organizer.to_string();
        item.url = url.to_string();
        item.canonical_url = canonical;
        item.deadline_at = Some(deadline.to_string());
        item.remote = remote;
        item.skills = skills.into_iter().map(String::from).collect();
        items.push(item);
    }

    // One undated item, so the needs-a-date queue is populated and visible.
    let canonical = career_os_core::urls::canonicalize("https://careers.example.com/undated-role");
    let mut undated = base.clone();
    undated.id = OpportunityId::new();
    undated.title = "Research Intern (date TBC)".to_string();
    undated.organizer = "Example Labs".to_string();
    undated.url = "https://careers.example.com/undated-role".to_string();
    undated.canonical_url = canonical;
    undated.deadline_at = None;
    // A null deadline alone does not park an item in the review queue: the query
    // matches `status = 'needs_date'` as well, so both have to agree.
    undated.status = OpportunityStatus::NeedsDate;
    items.push(undated);

    items
}

/// What a seed run wrote.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct SeedReport {
    pub sources: usize,
    pub opportunities_inserted: usize,
    pub opportunities_updated: usize,
    pub skills: usize,
    pub resources: usize,
    pub activity: usize,
    pub applications: usize,
    pub goals: usize,
}

impl std::fmt::Display for SeedReport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        writeln!(f, "Seeded demo data:")?;
        writeln!(f, "  sources             {}", self.sources)?;
        writeln!(
            f,
            "  opportunities       {} new, {} updated",
            self.opportunities_inserted, self.opportunities_updated
        )?;
        writeln!(f, "  skills              {}", self.skills)?;
        writeln!(f, "  resources           {}", self.resources)?;
        writeln!(f, "  activity records    {}", self.activity)?;
        writeln!(f, "  applications        {}", self.applications)?;
        writeln!(f, "  goals               {}", self.goals)?;
        writeln!(f)?;
        writeln!(
            f,
            "Every source was created disabled, so nothing will sync until you enable it."
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // `list` comes from the repository trait, not the inherent impl.
    use career_os_core::traits::OpportunityRepo;

    async fn db() -> Db {
        Db::open_in_memory().await.expect("in-memory db")
    }

    #[tokio::test]
    async fn seeding_produces_rows_every_read_endpoint_needs() {
        let d = db().await;
        let report = seed(&d).await.expect("seed");

        // Derived from the same table the seeder reads, not hardcoded. The
        // previous literal `7` passed silently while the array held thirteen
        // rows: it only went red when this test happened to be run. A magic
        // number here re-breaks the moment anyone adds a source.
        assert_eq!(
            report.sources as usize,
            demo_sources().len(),
            "every demo source must be seeded"
        );
        // The India-first sources are the point of F-20..F-28, so assert they
        // are present by type rather than trusting the total alone.
        for want in [
            SourceType::Simplifyjobs,
            SourceType::Unstop,
            SourceType::Devfolio,
            SourceType::Devpost,
            SourceType::Mlh,
            SourceType::Internshala,
        ] {
            let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sources WHERE type = ?")
                .bind(want.as_str())
                .fetch_one(&d.pool)
                .await
                .expect("count sources by type");
            assert_eq!(n, 1, "expected exactly one seeded {want:?} source");
        }

        assert_eq!(report.skills, 7);
        assert_eq!(report.resources, 4);
        assert_eq!(report.applications, 1);
        assert_eq!(report.goals, 1);
        assert!(report.activity > 0, "the heatmap needs activity");

        let opps = career_os_db::repo_opportunity::SqliteOpportunityRepo::new(d.pool.clone())
            .list(
                &OpportunityFilter {
                    // The default feed hides undated rows by design, so the count
                    // has to ask for them.
                    include_needs_date: Some(true),
                    ..Default::default()
                },
                50,
                None,
            )
            .await
            .expect("list");
        assert_eq!(opps.items.len(), 6, "five dated plus one undated");
    }

    #[tokio::test]
    async fn no_source_is_left_enabled() {
        // A demo install must not start making outbound requests on its own.
        let d = db().await;
        seed(&d).await.expect("seed");

        let sources = career_os_db::repo_ops::SqliteSourceRepo::new(d.pool.clone())
            .list()
            .await
            .expect("list");
        assert!(!sources.is_empty());
        assert!(
            sources.iter().all(|s| !s.enabled),
            "every demo source must start disabled"
        );
    }

    #[tokio::test]
    async fn demo_deadlines_are_in_the_future() {
        // Hard-coded dates would leave the whole list expired after a month.
        let d = db().await;
        seed(&d).await.expect("seed");

        let opps = career_os_db::repo_opportunity::SqliteOpportunityRepo::new(d.pool.clone())
            .list(&OpportunityFilter::default(), 50, None)
            .await
            .expect("list");

        let dated: Vec<_> = opps
            .items
            .iter()
            .filter(|o| o.deadline_at.is_some())
            .collect();
        assert_eq!(dated.len(), 5);
        for o in dated {
            let at: chrono::DateTime<chrono::Utc> = o
                .deadline_at
                .as_deref()
                .expect("dated")
                .parse()
                .expect("instant");
            assert!(at > chrono::Utc::now(), "{} has already expired", o.title);
        }
    }

    #[tokio::test]
    async fn the_undated_item_lands_in_the_needs_date_queue() {
        // Otherwise the needs-a-date screen has nothing to show in a demo.
        let d = db().await;
        seed(&d).await.expect("seed");

        let undated = career_os_db::repo_opportunity::SqliteOpportunityRepo::new(d.pool.clone())
            .needs_date(50)
            .await
            .expect("needs_date");
        assert_eq!(undated.len(), 1);
        assert_eq!(undated[0].organizer, "Example Labs");
    }

    #[tokio::test]
    async fn seeding_twice_does_not_duplicate() {
        // `seed-demo` should be safe to run again.
        let d = db().await;
        seed(&d).await.expect("first");
        let second = seed(&d).await.expect("second");

        // The default feed hides undated rows by design, so ask for them; the
        // point here is that the total across both sets is unchanged.
        let opps = career_os_db::repo_opportunity::SqliteOpportunityRepo::new(d.pool.clone())
            .list(
                &OpportunityFilter {
                    include_needs_date: Some(true),
                    ..Default::default()
                },
                50,
                None,
            )
            .await
            .expect("list");
        assert_eq!(
            opps.items.len(),
            6,
            "a second seed must not duplicate or drop rows"
        );
        assert_eq!(second.opportunities_inserted, 0, "nothing new on a re-seed");
    }

    /// A5: demo activity is present but must not be reported as the user's own.
    ///
    /// This test used to assert `total > 0` -- "a seeded demo should show an active
    /// streak" -- and it passed. That assertion is the reported bug stated as a
    /// requirement: `seed-demo` creates every source disabled with
    /// `last_success_at = null`, and the dashboard was showing a 21-day streak and a
    /// 3/2/1 heatmap from that data.
    ///
    /// The tension with "the demo should not look empty" is real, and the
    /// resolution is that demo data is demo data. A demo install shows zero
    /// activity until a connector is enabled, which is the honest answer for
    /// someone who has not connected anything yet. What the demo *is* for -- the
    /// opportunities, skills and resources -- is still there.
    #[tokio::test]
    async fn demo_activity_is_written_but_never_reported_as_a_streak() {
        let d = db().await;
        seed(&d).await.expect("seed");

        // The rows are really there, and really flagged.
        let total_rows: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM activity WHERE is_seed = 1 AND is_test = 0")
                .fetch_one(&d.pool)
                .await
                .expect("count");
        assert_eq!(total_rows, 42, "the demo still writes its activity rows");

        // And nothing reports them.
        let streaks = career_os_db::repo_activity::SqliteActivityRepo::new(d.pool.clone())
            .streaks(None, chrono::Utc::now().date_naive())
            .await
            .expect("streaks");
        let total: i64 = streaks.iter().map(|s| s.current).sum();
        assert_eq!(
            total, 0,
            "demo activity must not produce a visible streak: {streaks:?}"
        );

        let heatmap = career_os_db::repo_activity::SqliteActivityRepo::new(d.pool.clone())
            .heatmap(
                chrono::Utc::now().date_naive() - chrono::Duration::days(30),
                chrono::Utc::now().date_naive(),
            )
            .await
            .expect("heatmap");
        assert_eq!(
            heatmap.active_days, 0,
            "demo activity must not light up the heatmap"
        );
    }

    /// The rest of the demo is unaffected: opportunities, skills and resources are
    /// the point of `seed-demo` and stay visible.
    #[tokio::test]
    async fn the_rest_of_the_demo_is_still_visible() {
        let d = db().await;
        seed(&d).await.expect("seed");

        let opps = career_os_db::repo_opportunity::SqliteOpportunityRepo::new(d.pool.clone())
            .live(chrono::Utc::now(), 100)
            .await
            .expect("opportunities");
        assert!(!opps.is_empty(), "demo opportunities must remain visible");

        let skills = career_os_db::repo_learning::SqliteSkillRepo::new(d.pool.clone())
            .list()
            .await
            .expect("skills");
        assert!(!skills.is_empty(), "demo skills must remain visible");

        // The demo application is flagged, so it is absent from the human list --
        // but a tracker with no applications is the wrong first-run impression, so
        // this asserts the row exists and is flagged rather than that it is listed.
        let apps = career_os_db::repo_track::SqliteApplicationRepo::new(d.pool.clone())
            .list_all_including_flagged()
            .await
            .expect("applications");
        assert_eq!(apps.len(), 1, "the demo application row is written");
    }

    #[test]
    fn the_report_reads_as_a_summary() {
        let text = SeedReport {
            sources: 7,
            opportunities_inserted: 6,
            opportunities_updated: 0,
            skills: 7,
            resources: 4,
            activity: 30,
            applications: 1,
            goals: 1,
        }
        .to_string();

        assert!(text.contains("sources             7"));
        assert!(text.contains("6 new"));
        assert!(text.contains("disabled"), "must say sources start disabled");
    }
}
