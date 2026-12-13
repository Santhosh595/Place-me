//! Relevance scoring (F-41).
//!
//! Every score is explainable: `score()` returns the components alongside the
//! total, and `GET /opportunities/:id/score-breakdown` serves them verbatim. A
//! ranking the user cannot interrogate is a ranking they stop trusting.
//!
//! Weights come from config (PRD 14: skills 40%, role 20%, location 15%,
//! deadline proximity 15%, source trust 10%) and are validated to sum to 1.0 at
//! boot, so the components below can be summed without renormalisation.

use chrono::{DateTime, Duration, Utc};

use crate::config::ScoringConfig;
use crate::models::{Opportunity, Profile, Skill};

/// One component of a relevance score.
#[derive(Debug, Clone, PartialEq)]
pub struct ScoreComponent {
    pub name: &'static str,
    /// Contribution to the final score, already multiplied by its weight.
    pub contribution: f64,
    /// Weight from config.
    pub weight: f64,
    /// Raw 0..1 score before weighting.
    pub raw: f64,
    /// Why this number, in one sentence.
    pub reason: String,
}

/// A full, explainable score.
#[derive(Debug, Clone, PartialEq)]
pub struct ScoreBreakdown {
    /// Sum of all contributions, 0..1.
    pub total: f64,
    pub components: Vec<ScoreComponent>,
}

impl ScoreBreakdown {
    /// Compact form for the opportunity row.
    pub fn total_rounded(&self) -> f64 {
        (self.total * 100.0).round() / 100.0
    }
}

/// How much trust to place in a source, by name.
///
/// Unknown sources get a neutral 0.5 rather than 0: a new connector should not
/// be buried until someone edits this table.
fn source_trust(source_type: crate::enums::SourceType) -> f64 {
    use crate::enums::SourceType;
    match source_type {
        // Structured JSON over an official API is the most trustworthy.
        SourceType::Github | SourceType::Ctftime | SourceType::Ats => 1.0,
        SourceType::Leetcode => 0.9,
        // Feeds are as good as their publisher.
        SourceType::Rss => 0.75,
        // HTML scraping is the least reliable: dates and titles get mangled.
        SourceType::Scrape => 0.5,
        SourceType::Import => 0.8,
        SourceType::Picoctf => 0.6,
        // India-first platforms. SimplifyJobs and Devpost publish structured JSON,
        // so they sit with the API-backed sources; Unstop and Internshala are
        // scraped listing pages, and Devfolio/MLH are community-edited, which is
        // where the date and title mangling starts. All stay above the generic
        // `Scrape` row above because these are known publishers with stable
        // shapes -- but they should not be trusted like an official API.
        SourceType::Simplifyjobs | SourceType::Devpost => 0.7,
        SourceType::Devfolio | SourceType::Mlh => 0.55,
        SourceType::Unstop | SourceType::Internshala => 0.5,
        // Structured JSON from a job board with a stable public API. The board
        // still curates the listing, so it sits below an employer's own ATS.
        SourceType::Remotive
        | SourceType::Arbeitnow
        | SourceType::Remoteok
        | SourceType::Jobicy
        | SourceType::Himalayas
        | SourceType::Workingnomads => 0.7,
        // Resourify publishes schema.org JSON-LD, which is structured but
        // community-submitted: the markup is machine-written and the claims
        // inside it are not verified by Resourify. Sits with the other
        // community-edited sources rather than with an official API.
        SourceType::Resourify | SourceType::Studentperks => 0.55,
    }
}

/// Scores an opportunity for a specific profile.
///
/// An absent profile or empty skill list is normal on a fresh install, so those
/// degrade to neutral scores instead of errors — an unconfigured account must
/// still show a ranked (if arbitrary) feed rather than an empty page.
pub fn score(
    opp: &Opportunity,
    profile: Option<&Profile>,
    skills: &[Skill],
    config: &ScoringConfig,
    source_type: crate::enums::SourceType,
    now: DateTime<Utc>,
) -> ScoreBreakdown {
    let components = vec![
        skill_component(opp, skills, config),
        role_component(opp, profile, config),
        location_component(opp, profile, config),
        deadline_component(opp, config, now),
        trust_component(source_type, config),
    ];

    let total: f64 = components.iter().map(|c| c.contribution).sum();

    ScoreBreakdown {
        // Clamp: floating-point summation can land a hair outside 0..1.
        total: total.clamp(0.0, 1.0),
        components,
    }
}

/// Skill overlap: what fraction of the user's in-progress skills this role asks
/// for, plus a bonus for skills it mentions that the user does not track yet.
///
/// The second term is what makes the score useful rather than only flattering:
/// an internship needing Rust and k8s for someone who has neither should rank
/// *below* one needing only skills they already have.
fn skill_component(opp: &Opportunity, skills: &[Skill], config: &ScoringConfig) -> ScoreComponent {
    let want: Vec<String> = opp.skills.iter().map(|s| s.to_lowercase()).collect();
    let have: Vec<String> = skills
        .iter()
        .filter(|s| s.status != crate::enums::SkillStatus::Done)
        .map(|s| s.name.to_lowercase())
        .collect();
    let done: Vec<String> = skills
        .iter()
        .filter(|s| s.status == crate::enums::SkillStatus::Done)
        .map(|s| s.name.to_lowercase())
        .collect();

    if want.is_empty() {
        return ScoreComponent {
            name: "skills",
            contribution: config.skills * 0.5,
            weight: config.skills,
            raw: 0.5,
            reason: "listing names no skills; scored neutral".into(),
        };
    }

    let matched_in_progress = want.iter().filter(|w| have.contains(w)).count();
    let matched_done = want.iter().filter(|w| done.contains(w)).count();
    // Skills the role wants that the user is not tracking at all.
    let unmatched = want
        .iter()
        .filter(|w| !have.contains(w) && !done.contains(w))
        .count();

    let coverage = (matched_in_progress + matched_done) as f64 / want.len() as f64;
    // Each untracked skill costs a little, but a role is not disqualified for
    // naming something new.
    let penalty = 0.12 * (unmatched as f64 / want.len() as f64);
    let raw = (coverage - penalty).clamp(0.0, 1.0);

    ScoreComponent {
        name: "skills",
        contribution: raw * config.skills,
        weight: config.skills,
        raw,
        reason: format!(
            "{}/{} required skills already tracked; {unmatched} untracked",
            matched_in_progress + matched_done,
            want.len()
        ),
    }
}

/// Role-title similarity against the user's target roles.
fn role_component(
    opp: &Opportunity,
    profile: Option<&Profile>,
    config: &ScoringConfig,
) -> ScoreComponent {
    let Some(profile) = profile else {
        return neutral("role_match", config.role_match, "no profile configured");
    };

    if profile.target_roles.is_empty() {
        return neutral("role_match", config.role_match, "no target roles set");
    }

    let haystack = crate::dedupe::normalize_text(&format!("{} {}", opp.title, opp.organizer));
    let best = profile
        .target_roles
        .iter()
        .map(|r| {
            let needle = crate::dedupe::normalize_text(r);
            crate::dedupe::text_similarity(&needle, &haystack)
        })
        .fold(0.0f64, f64::max);

    // Substring hits matter more than fuzzy similarity here: "backend" appearing
    // in "Backend Engineer Intern" is decisive even though the strings differ a
    // lot in length.
    let substring_hit = profile.target_roles.iter().any(|r| {
        let needle = crate::dedupe::normalize_text(r);
        !needle.is_empty() && haystack.contains(&needle)
    });
    let raw = if substring_hit { 1.0 } else { best };

    ScoreComponent {
        name: "role_match",
        contribution: raw * config.role_match,
        weight: config.role_match,
        raw,
        reason: if substring_hit {
            "title matches a target role".into()
        } else {
            format!("closest target role similarity {:.0}%", raw * 100.0)
        },
    }
}

/// Location and remote fit, with the India-first boost from PRD 14.
fn location_component(
    opp: &Opportunity,
    profile: Option<&Profile>,
    config: &ScoringConfig,
) -> ScoreComponent {
    // Remote is a strong signal on its own: PRD 14 says remote-friendly roles
    // rank high.
    if opp.remote {
        return ScoreComponent {
            name: "location",
            contribution: config.location,
            weight: config.location,
            raw: 1.0,
            reason: "remote role".into(),
        };
    }

    let Some(profile) = profile else {
        return neutral("location", config.location, "no profile configured");
    };

    if profile.target_locations.is_empty() {
        return neutral("location", config.location, "no target locations set");
    }

    let haystack = crate::dedupe::normalize_text(opp.location.as_deref().unwrap_or(""));
    let matched = profile.target_locations.iter().any(|l| {
        let needle = crate::dedupe::normalize_text(l);
        !needle.is_empty() && haystack.contains(&needle)
    });

    let raw = if matched {
        1.0
    } else if config.india_first && mentions_india(&haystack) {
        // India-first: a role in India outranks one in a country the user never
        // listed, but not one that matched an explicit target.
        0.6
    } else {
        0.0
    };

    ScoreComponent {
        name: "location",
        contribution: raw * config.location,
        weight: config.location,
        raw,
        reason: if matched {
            "location matches a target".into()
        } else if raw > 0.0 {
            "India-based, boosted by india_first".into()
        } else {
            "location not in targets".into()
        },
    }
}

/// India detection, deliberately substring-based on a normalized string.
fn mentions_india(haystack: &str) -> bool {
    [
        "india",
        "indian",
        "bangalore",
        "bengaluru",
        "hyderabad",
        "pune",
        "chennai",
        "delhi",
        "mumbai",
        "noida",
        "gurgaon",
        "kolkata",
    ]
    .iter()
    .any(|c| haystack.contains(c))
}

/// Deadline proximity. Items closing imminently rank higher because they need
/// action now; undated items sit mid-scale rather than at zero, since they are
/// in the review queue rather than the live feed anyway.
fn deadline_component(
    opp: &Opportunity,
    config: &ScoringConfig,
    now: DateTime<Utc>,
) -> ScoreComponent {
    let Some(deadline) = opp.expiry_at() else {
        return ScoreComponent {
            name: "deadline_proximity",
            contribution: config.deadline_proximity * 0.4,
            weight: config.deadline_proximity,
            raw: 0.4,
            reason: "no date; needs review".into(),
        };
    };

    let days: i64 = (deadline - now).num_days();
    // 0 days out -> 1.0; 60+ days out -> 0.0, linear in between.
    let raw: f64 = (1.0 - (days as f64 / 60.0)).clamp(0.0, 1.0);

    ScoreComponent {
        name: "deadline_proximity",
        contribution: raw * config.deadline_proximity,
        weight: config.deadline_proximity,
        raw,
        reason: if days < 0 {
            "already expired".into()
        } else if days == 0 {
            "closes today".into()
        } else {
            format!("closes in {days} day(s)")
        },
    }
}

fn trust_component(
    source_type: crate::enums::SourceType,
    config: &ScoringConfig,
) -> ScoreComponent {
    let raw = source_trust(source_type);
    ScoreComponent {
        name: "source_trust",
        contribution: raw * config.source_trust,
        weight: config.source_trust,
        raw,
        reason: format!("{raw:.2} trust for this source type"),
    }
}

fn neutral(name: &'static str, weight: f64, reason: &str) -> ScoreComponent {
    ScoreComponent {
        name,
        contribution: weight * 0.5,
        weight,
        raw: 0.5,
        reason: reason.to_string(),
    }
}

/// Whole days until an instant, used by the digest and the reminder generator.
///
/// Truncates toward zero, so 25 hours away reads as 1 day rather than 0. That
/// matters for the "closes today" label: a deadline 25 hours out is still
/// tomorrow, and reporting 0 would tell the user it closes today.
pub fn days_until(instant: Option<DateTime<Utc>>, now: DateTime<Utc>) -> Option<i64> {
    instant.map(|t| (t - now).num_days())
}

/// Whether a deadline falls inside the reminder offsets from PRD 14 (7d, 2d,
/// day-of), returning the offset label for the dedupe key (F-54).
pub fn reminder_offset_label(instant: DateTime<Utc>, now: DateTime<Utc>) -> Option<&'static str> {
    let delta = instant - now;
    if delta < Duration::zero() {
        return None;
    }
    let days = delta.num_days();
    match days {
        0 => Some("day-of"),
        1..=2 => Some("2d"),
        3..=7 => Some("7d"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::enums::*;
    use crate::ids::*;
    use crate::urls::canonicalize;

    fn now() -> DateTime<Utc> {
        "2026-10-02T00:00:00Z".parse().expect("valid")
    }

    fn opp(title: &str, url: &str, deadline: Option<&str>) -> Opportunity {
        Opportunity {
            id: OpportunityId::new(),
            r#type: OpportunityType::Internship,
            title: title.into(),
            organizer: "Acme".into(),
            url: url.into(),
            canonical_url: canonicalize(url),
            deadline_at: deadline.map(str::to_string),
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
            first_seen_at: now().to_string(),
            posted_at: None,
            country: None,
            last_seen_at: now().to_string(),
            raw: None,
        }
    }

    fn skill(name: &str, status: SkillStatus) -> Skill {
        Skill {
            id: SkillId::new(),
            name: name.into(),
            category: "languages".into(),
            status,
            level: 2,
            target_date: None,
            notes: None,
            source: SkillSource::Manual,
            completed_at: None,
            created_at: now().to_string(),
            updated_at: now().to_string(),
        }
    }

    fn profile() -> Profile {
        Profile {
            id: ProfileId::new(),
            name: "Test".into(),
            college: "Test College".into(),
            target_roles: vec!["Backend Engineer".into()],
            target_locations: vec!["Bangalore".into()],
            remote_ok: true,
            timezone: "Asia/Kolkata".into(),
            home_country: None,
            graduation_year: Some(2027),
            goals_text: None,
        }
    }

    #[test]
    fn components_sum_to_the_total() {
        let mut o = opp(
            "Backend Engineer Intern",
            "https://a.com/1",
            Some("2026-10-05T00:00:00Z"),
        );
        o.skills = vec!["Rust".into()];
        let skills = vec![skill("Rust", SkillStatus::Learning)];
        let b = score(
            &o,
            Some(&profile()),
            &skills,
            &ScoringConfig::default(),
            SourceType::Github,
            now(),
        );
        let sum: f64 = b.components.iter().map(|c| c.contribution).sum();
        assert!((b.total - sum).abs() < 1e-9);
        assert!((0.0..=1.0).contains(&b.total));
    }

    #[test]
    fn a_good_match_beats_a_poor_one() {
        let mut good = opp(
            "Backend Engineer Intern",
            "https://a.com/1",
            Some("2026-10-03T00:00:00Z"),
        );
        good.skills = vec!["Rust".into()];
        good.location = Some("Bangalore".into());

        let mut poor = opp(
            "Marketing Coordinator",
            "https://b.com/2",
            Some("2026-12-01T00:00:00Z"),
        );
        poor.skills = vec!["Rust".into()];

        let skills = vec![skill("Rust", SkillStatus::Learning)];
        let cfg = ScoringConfig::default();

        let bg = score(
            &good,
            Some(&profile()),
            &skills,
            &cfg,
            SourceType::Github,
            now(),
        );
        let bp = score(
            &poor,
            Some(&profile()),
            &skills,
            &cfg,
            SourceType::Scrape,
            now(),
        );

        assert!(bg.total > bp.total, "{} should beat {}", bg.total, bp.total);
    }

    #[test]
    fn untracked_skills_lower_the_score() {
        let mut known = opp("Role", "https://a.com/1", None);
        known.skills = vec!["Rust".into()];
        let mut unknown = opp("Role", "https://b.com/2", None);
        unknown.skills = vec!["Fortran".into()];

        let skills = vec![skill("Rust", SkillStatus::Learning)];
        let cfg = ScoringConfig::default();

        let bk = score(&known, None, &skills, &cfg, SourceType::Rss, now());
        let bu = score(&unknown, None, &skills, &cfg, SourceType::Rss, now());
        assert!(bk.total > bu.total);
    }

    #[test]
    fn missing_profile_degrades_to_neutral_rather_than_erroring() {
        let b = score(
            &opp("Anything", "https://a.com/1", None),
            None,
            &[],
            &ScoringConfig::default(),
            SourceType::Rss,
            now(),
        );
        assert!((0.0..=1.0).contains(&b.total));
    }

    #[test]
    fn remote_outranks_an_unlisted_country() {
        let mut remote = opp("Backend Engineer", "https://a.com/1", None);
        remote.remote = true;
        let mut berlin = opp("Backend Engineer", "https://b.com/2", None);
        berlin.location = Some("Berlin, Germany".into());

        let cfg = ScoringConfig::default();
        let p = profile();
        let br = score(&remote, Some(&p), &[], &cfg, SourceType::Rss, now());
        let bb = score(&berlin, Some(&p), &[], &cfg, SourceType::Rss, now());
        assert!(br.total > bb.total);
    }

    #[test]
    fn india_boost_applies_only_when_enabled() {
        let mut india = opp("Backend Engineer", "https://a.com/1", None);
        india.location = Some("Bengaluru, India".into());
        let p = profile();

        let on = ScoringConfig {
            india_first: true,
            ..ScoringConfig::default()
        };
        let off = ScoringConfig {
            india_first: false,
            ..ScoringConfig::default()
        };

        let s_on = score(&india, Some(&p), &[], &on, SourceType::Rss, now());
        let s_off = score(&india, Some(&p), &[], &off, SourceType::Rss, now());
        assert!(s_on.total > s_off.total);
    }

    #[test]
    fn every_component_explains_itself() {
        let mut o = opp(
            "Backend Engineer Intern",
            "https://a.com/1",
            Some("2026-10-03T00:00:00Z"),
        );
        o.skills = vec!["Rust".into()];
        o.location = Some("Bangalore".into());
        let b = score(
            &o,
            Some(&profile()),
            &[skill("Rust", SkillStatus::Learning)],
            &ScoringConfig::default(),
            SourceType::Github,
            now(),
        );
        assert_eq!(b.components.len(), 5);
        for c in &b.components {
            assert!(!c.reason.is_empty(), "{} has no reason", c.name);
            assert!((0.0..=1.0).contains(&c.raw), "{} raw out of range", c.name);
        }
    }

    #[test]
    fn imminent_deadlines_outrank_distant_ones() {
        let soon = opp("E", "https://a.com/1", Some("2026-10-03T00:00:00Z"));
        let later = opp("E", "https://b.com/2", Some("2026-11-30T00:00:00Z"));
        let cfg = ScoringConfig::default();
        let bs = score(&soon, None, &[], &cfg, SourceType::Rss, now());
        let bl = score(&later, None, &[], &cfg, SourceType::Rss, now());
        assert!(bs.total > bl.total);
    }

    #[test]
    fn reminder_offsets_match_the_prd() {
        let n = now();
        assert_eq!(reminder_offset_label(n + Duration::days(7), n), Some("7d"));
        assert_eq!(reminder_offset_label(n + Duration::days(2), n), Some("2d"));
        assert_eq!(reminder_offset_label(n, n), Some("day-of"));
        assert_eq!(reminder_offset_label(n + Duration::days(30), n), None);
        assert_eq!(reminder_offset_label(n - Duration::days(1), n), None);
    }
}

/// The serialisable form of a score component.
///
/// `ScoreComponent` borrows its name as a `&'static str`, which is right in-process
/// and wrong on the wire: `ScoreBreakdown` is returned verbatim by
/// `GET /opportunities/:id/score-breakdown`, so it needs an owned form.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ScoreComponentWire {
    pub name: String,
    /// Contribution to the final score, already multiplied by its weight.
    pub contribution: f64,
    /// Weight from config.
    pub weight: f64,
    /// Raw 0..1 score before weighting.
    pub raw: f64,
    /// Why this number, in one sentence.
    pub reason: String,
}

impl From<&ScoreComponent> for ScoreComponentWire {
    fn from(c: &ScoreComponent) -> Self {
        Self {
            name: c.name.to_string(),
            contribution: c.contribution,
            weight: c.weight,
            raw: c.raw,
            reason: c.reason.clone(),
        }
    }
}

impl From<ScoreComponent> for ScoreComponentWire {
    fn from(c: ScoreComponent) -> Self {
        Self {
            name: c.name.to_string(),
            contribution: c.contribution,
            weight: c.weight,
            raw: c.raw,
            reason: c.reason,
        }
    }
}
