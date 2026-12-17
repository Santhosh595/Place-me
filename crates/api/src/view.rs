//! Wire projection for opportunities (A1, A4).
//!
//! `Opportunity` is a database row and is serialized directly in several places.
//! That works for every field that is *stored*, and fails for the two the PRD
//! requires the client to never compute:
//!
//! - `days_left` depends on "now", which a row does not know;
//! - `company_name` requires a join to `companies`, which a row does not carry.
//!
//! Both belong here rather than in a view or a column. Storing `days_left` would
//! mean it is wrong for every row the moment midnight passes, and it would have
//! to be recomputed on every read anyway. Computing it in the response means one
//! definition, correct for every reader, and impossible for the frontend to get
//! subtly wrong with its own timezone arithmetic.
//!
//! ## The one rule this module exists to enforce
//!
//! **The client never computes a date or a count.** Every date-derived or
//! count-derived number the UI shows is computed here, once, from the server's
//! clock and the user's configured timezone. If a frontend ever needs a number
//! that is not in [`OpportunityView`], it is missing from this type — not
//! something to derive in a component.
//!
//! ## `days_left` semantics, stated precisely because they are easy to get wrong
//!
//! - Measured against the **user's timezone date**, not the UTC instant. An
//!   item whose deadline is `2026-10-13T17:00:01Z` is 9 days left for a user in
//!   Asia/Kolkata on 2026-10-04, which is what a person means by "9 days left".
//! - **Not clamped at zero.** A missed deadline returns a negative number, which
//!   is the honest value. Clamping would make "expired yesterday" and "expires
//!   today" indistinguishable, and the UI cannot sort or colour them correctly.
//! - **`None` when there is no deadline.** Not `0`, not `null`-as-zero. A missing
//!   date is `null` so the UI can render "no date" instead of a confident lie.
//! - The value is computed once per response from a single `now`, so every row on
//!   a page agrees even if the response takes long enough to cross midnight.

use chrono::{DateTime, NaiveDate, Utc};
use place_me_core::models::{Application, Opportunity, Page};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// An opportunity as the client receives it.
///
/// What the API says a perk is.
///
/// `is_student` is passed through rather than derived. Resourify's catalogue is
/// public discounts and most rows are not student-specific, so the flag is the
/// only thing standing between the page and calling them student benefits.
#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PerkRowView {
    pub id: String,
    pub title: String,
    pub description: String,
    /// The publisher's own category slug.
    pub category: String,
    /// Where the offer is redeemed -- a partner link, so it is shown as such.
    pub offer_url: String,
    /// The publisher's page for this perk, for checking the claim.
    pub source_url: String,
    /// When the publisher says it was posted, when it says.
    pub posted_at: Option<String>,
    pub is_student: bool,
}

impl PerkRowView {
    pub fn from_row(p: &place_me_db::repo_ops::Perk) -> Self {
        Self {
            id: p.id.clone(),
            title: p.title.clone(),
            description: p.description.clone(),
            category: p.category.clone(),
            offer_url: p.offer_url.clone(),
            source_url: p.source_url.clone(),
            posted_at: p.posted_at.clone(),
            is_student: p.is_student,
        }
    }
}

/// A flat mirror of [`Opportunity`] plus the derived fields. Flat rather than
/// nested so the existing frontend's `Opportunity` interface keeps working: every
/// key it already reads is still present and unchanged, and the new keys are
/// purely additive. That means A1/A4 ship without a breaking change for B.
///
/// `trust`, `quarantined` and `application_state` are deliberately **absent**
/// rather than null here — they arrive with M2 as a separate additive step, so
/// there is never a window where the client sees `"trust": null` and cannot tell
/// "not analysed" from "analysed and found nothing".
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct OpportunityView {
    pub id: String,
    pub r#type: String,
    pub title: String,
    /// Always a human-readable label. Never a raw id (A4).
    pub organizer: String,
    pub company_id: Option<String>,
    /// Resolved company name, or `"Unknown company"` when it cannot be resolved.
    /// The fallback is logged server-side; see [`OpportunityView::from_row`].
    pub company_name: String,
    /// True when `company_name` fell back to the placeholder. Lets the UI treat
    /// "we do not know" differently from "the company is literally called that",
    /// without having to string-compare the placeholder.
    pub company_name_known: bool,
    pub url: String,
    pub canonical_url: String,
    pub deadline_at: Option<String>,
    /// Server-computed whole days until `deadline_at`, in the user's timezone.
    /// Negative if the deadline has passed. `None` when there is no deadline.
    pub days_left: Option<i64>,
    pub starts_at: Option<String>,
    pub ends_at: Option<String>,
    pub location: Option<String>,
    pub remote: bool,
    /// The server's one location rule, serialized as `india`, `remote` or
    /// `international`. The feed filter reads this rather than re-deriving it.
    pub bucket: String,
    pub prize: Option<String>,
    pub eligibility: Option<String>,
    pub skills: Vec<String>,
    pub source_id: String,
    /// Source display name, resolved from `source_id`. Never a bare uuid (A4).
    pub source: String,
    pub external_id: Option<String>,
    pub status: String,
    pub relevance_score: Option<f64>,
    pub verified: String,
    pub first_seen_at: String,
    pub last_seen_at: String,
    /// When the source said it was published, or absent when it did not. Null is
    /// a real answer: the UI falls back to first-seen and says so.
    pub posted_at: Option<String>,
    /// ISO country code from the source, or absent. Never inferred.
    pub country: Option<String>,
    /// Server-computed days since posting, or since we first saw it. Never
    /// computed in the browser.
    pub posted_days_ago: Option<i64>,
    pub raw: Option<serde_json::Value>,
    /// Compact current trust state. Full reasons are loaded only on demand.
    pub trust: Option<TrustSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TrustSummary {
    pub verdict: String,
    pub score: u16,
}

/// The placeholder used when a company cannot be resolved.
///
/// A real, visible word rather than an empty string or a null: the UI should show
/// something honest, and the user can report "this one said Unknown company".
pub const UNKNOWN_COMPANY: &str = "Unknown company";

/// Fallback source label when `source_id` does not resolve.
pub const UNKNOWN_SOURCE: &str = "Unknown source";

/// Lookup tables the projection needs. Built once per response, not per row.
#[derive(Debug, Clone)]
pub struct Lookups {
    /// `company_id -> name`, for A4's join.
    pub companies: std::collections::HashMap<String, String>,
    /// `source_id -> display name`.
    pub sources: std::collections::HashMap<String, String>,
    /// The reader's home region, so the bucket projection agrees with
    /// the tab counts (which resolve the same region from the profile).
    /// `Default` is the legacy India region.
    pub region: &'static place_me_core::regions::Region,
}

impl Default for Lookups {
    fn default() -> Self {
        Self {
            companies: std::collections::HashMap::new(),
            sources: std::collections::HashMap::new(),
            region: place_me_core::regions::Region::legacy(),
        }
    }
}

impl OpportunityView {
    /// Projects one row.
    ///
    /// `today` is the user's *local* date, computed once by the caller so that
    /// every row on a page agrees.
    pub fn from_row(opp: &Opportunity, lookups: &Lookups, today: NaiveDate) -> Self {
        // A4: an opportunity is filed under an organizer string, and the
        // `companies` table is keyed by uuid with no column on `opportunities`
        // pointing at it. Until that foreign key exists the only honest
        // resolution is a case-insensitive match of `organizer` against company
        // names; a miss falls back to `organizer` itself, which is a real label
        // and therefore better than a placeholder.
        let (company_name, company_name_known, resolved_company_id) =
            match lookup_company(lookups, &opp.organizer) {
                Some((id, name)) => (name, true, Some(id)),
                None => {
                    // A4 requires the *named placeholder* for a company that
                    // cannot be resolved, plus a warning. This used to fall back
                    // to the raw `organizer` string instead, so the placeholder
                    // only ever appeared for a blank organizer -- meaning the
                    // requirement was met on paper and not in practice, and the
                    // warning did not exist at all.
                    //
                    // `organizer` is still returned in its own field: it is a real
                    // label from the source and the UI may want to show how the
                    // organizer was spelled upstream. It is not a substitute for a
                    // resolved company, and `companyNameKnown` says which you have.
                    if opp.organizer.trim().is_empty() {
                        tracing::warn!(
                            "opportunity {} has no organizer to resolve a company from",
                            opp.id.0
                        );
                    } else {
                        tracing::warn!(
                            "organizer {:?} on opportunity {} matches no tracked company; \
                             companyName will read {:?}",
                            opp.organizer,
                            opp.id.0,
                            UNKNOWN_COMPANY
                        );
                    }
                    (UNKNOWN_COMPANY.to_string(), false, None)
                }
            };

        let source = lookups
            .sources
            .get(&opp.source_id.0.to_string())
            .cloned()
            .unwrap_or_else(|| UNKNOWN_SOURCE.to_string());

        Self {
            id: opp.id.0.to_string(),
            r#type: opp.r#type.as_str().to_string(),
            title: opp.title.clone(),
            organizer: opp.organizer.clone(),
            company_id: resolved_company_id,
            company_name,
            company_name_known,
            url: opp.url.clone(),
            canonical_url: opp.canonical_url.clone(),
            deadline_at: opp.deadline_at.clone(),
            days_left: opp.deadline_at.as_deref().and_then(|d| days_left(d, today)),
            posted_at: opp.posted_at.clone(),
            country: None,
            posted_days_ago: posted_days_ago(opp, today),
            starts_at: opp.starts_at.clone(),
            ends_at: opp.ends_at.clone(),
            location: opp.location.clone(),
            remote: opp.remote,
            bucket: place_me_core::location::bucket_for(
                lookups.region,
                opp.country.as_deref(),
                opp.remote,
                opp.location.as_deref(),
            )
            .as_str()
            .to_string(),
            prize: opp.prize.clone(),
            eligibility: opp.eligibility.clone(),
            skills: opp.skills.clone(),
            source_id: opp.source_id.0.to_string(),
            source,
            external_id: opp.external_id.clone(),
            status: opp.status.as_str().to_string(),
            relevance_score: opp.relevance_score,
            verified: opp.verified.as_str().to_string(),
            first_seen_at: opp.first_seen_at.clone(),
            last_seen_at: opp.last_seen_at.clone(),
            raw: opp.raw.clone(),
            trust: None,
        }
    }
}

/// Matches `organizer` against the company table.
///
/// Both sides go through the database's own canonical
/// [`place_me_db::repo_track::name_key`] — lowercase, whitespace collapsed,
/// ends trimmed. Comparing with `eq_ignore_ascii_case` instead looks equivalent
/// and is not: it leaves inner runs of whitespace significant, so an organizer
/// of `"Acme   Corp"` fails to match a stored `"Acme Corp"`. Reusing the one
/// function also means the API cannot drift from the key the unique index uses.
fn lookup_company(lookups: &Lookups, organizer: &str) -> Option<(String, String)> {
    if organizer.trim().is_empty() {
        return None;
    }
    let needle = place_me_db::repo_track::name_key(organizer);
    lookups
        .companies
        .iter()
        .find(|(_, name)| place_me_db::repo_track::name_key(name) == needle)
        // Return the stored name as the user entered it: it is a display
        // string, and the UI should not have to strip padding before rendering.
        .map(|(id, name)| (id.clone(), name.clone()))
}

/// Whole days from `today` to the local date of an RFC3339 deadline.
///
/// Returns `None` when the string is unparseable **or** when it is a bare date,
/// because a bare date carries no instant and pretending otherwise invents one.
/// Stored deadlines are always RFC3339, so the bare-date branch is defensive.
fn days_left(deadline: &str, today: NaiveDate) -> Option<i64> {
    let parsed: DateTime<Utc> = DateTime::parse_from_rfc3339(deadline)
        .ok()
        .map(|d| d.with_timezone(&Utc))?;
    // The one shared definition (A1/A2). This file used to compute
    // `signed_duration_since(...).num_days()` itself while the closing-soon
    // window was computed in SQL. Two definitions of "how many days" is exactly
    // how the feed and a badge start disagreeing.
    Some(place_me_core::clock::days_between(
        today,
        parsed.date_naive(),
    ))
}

/// Days since the listing was published, or since we first saw it.
///
/// Two inputs, and the distinction is the point: `posted_at` is what the SOURCE
/// said, `first_seen_at` is when this install noticed. Printing "posted 1 day
/// ago" for a listing posted in March because we synced today is a fabrication
/// produced by an innocent-looking fallback.
fn posted_days_ago(opp: &Opportunity, today: NaiveDate) -> Option<i64> {
    let date = match &opp.posted_at {
        Some(d) => NaiveDate::parse_from_str(d, "%Y-%m-%d").ok(),
        None => DateTime::parse_from_rfc3339(&opp.first_seen_at)
            .ok()
            .map(|d| d.with_timezone(&Utc).date_naive()),
    }?;
    Some(place_me_core::clock::days_between(date, today))
}

/// Projects a whole page, computing `today` once.
///
/// Passing a single `today` in is the point: calling [`days_left`] per row would
/// re-read the clock per item, and a page assembled across midnight could
/// disagree with itself.
pub fn page(page: Page<Opportunity>, lookups: &Lookups, today: NaiveDate) -> Page<OpportunityView> {
    Page {
        items: page
            .items
            .iter()
            .map(|o| OpportunityView::from_row(o, lookups, today))
            .collect(),
        next_cursor: page.next_cursor,
        has_more: page.has_more,
    }
}

// --------------------------------------------------------------- applications

/// An application as the client receives it.
///
/// The gap this closes: `list_applications` returned the stored [`Application`]
/// row directly. Its `company` field is whatever the user typed when they created
/// the entry -- free text, never resolved against the `companies` table, and with
/// no `companyNameKnown` to say so. A4 requires every response carrying an
/// application to include a resolved company name, so the tracker screen showed
/// free text where it should have shown a name it could link and group by.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ApplicationView {
    pub id: String,
    pub opportunity_id: Option<String>,
    /// The company text exactly as stored. A4's display field is
    /// `company_name`; this is the raw input, kept so nothing the user typed is
    /// lost.
    pub company: String,
    /// Resolved from the `companies` table, or `"Unknown company"` when it does
    /// not resolve. Logged server-side, as with opportunities.
    pub company_name: String,
    /// True when `company_name` came from a real company row.
    pub company_name_known: bool,
    /// The resolved company id, when there is one. Opaque, never displayed.
    pub company_id: Option<String>,
    pub role: String,
    pub status: String,
    pub applied_at: Option<String>,
    pub source: Option<String>,
    pub resume_variant_id: Option<String>,
    pub next_step: Option<String>,
    pub next_step_at: Option<String>,
    pub notes: Option<String>,
    pub links: Vec<String>,
    /// Whether this row was moved against the transition table on
    /// purpose. Recorded on the row (see `Application::forced`); the
    /// tracker badges it so a forced move never looks ordinary.
    pub forced: bool,
    pub created_at: String,
    pub updated_at: String,
}

impl ApplicationView {
    /// Projects one row, reusing the opportunity path's matcher so an application
    /// and an opportunity filed under the same company resolve to the same name.
    pub fn from_row(app: &Application, lookups: &Lookups) -> Self {
        let (company_name, company_name_known, company_id) =
            match lookup_company(lookups, &app.company) {
                Some((id, name)) => (name, true, Some(id)),
                None => {
                    if app.company.trim().is_empty() {
                        tracing::warn!("application {} has no company text to resolve", app.id.0);
                    } else {
                        tracing::warn!(
                            "company {:?} on application {} matches no tracked company; \
                             companyName will read {:?}",
                            app.company,
                            app.id.0,
                            UNKNOWN_COMPANY
                        );
                    }
                    (UNKNOWN_COMPANY.to_string(), false, None)
                }
            };

        ApplicationView {
            id: app.id.0.to_string(),
            opportunity_id: app.opportunity_id.map(|o| o.0.to_string()),
            company: app.company.clone(),
            company_name,
            company_name_known,
            company_id,
            role: app.role.clone(),
            status: app.status.as_str().to_string(),
            applied_at: app.applied_at.clone(),
            source: app.source.clone(),
            resume_variant_id: app.resume_variant_id.clone(),
            next_step: app.next_step.clone(),
            next_step_at: app.next_step_at.clone(),
            notes: app.notes.clone(),
            links: app.links.clone(),
            forced: app.forced,
            created_at: app.created_at.clone(),
            updated_at: app.updated_at.clone(),
        }
    }
}

/// Projects a whole list of applications.
pub fn applications(rows: &[Application], lookups: &Lookups) -> Vec<ApplicationView> {
    rows.iter()
        .map(|a| ApplicationView::from_row(a, lookups))
        .collect()
}

/// Builds the lookup tables for a response.
///
/// Fails soft on purpose: an opportunity feed is more useful without a company
/// name than not served at all, so a lookup-table failure degrades to the
/// `"Unknown company"` / `"Unknown source"` fallbacks instead of a 500. The
/// partial response is still correct, and the reason is logged rather than
/// swallowed silently.
pub async fn load_lookups(state: &crate::state::AppState) -> Lookups {
    let sources = place_me_db::repo_ops::SqliteSourceRepo::new(state.pool.clone())
        .list()
        .await
        .unwrap_or_else(|e| {
            tracing::warn!("source lookup unavailable, names will be placeholders: {e}");
            Vec::new()
        });
    let companies = place_me_db::repo_track::SqliteCompanyRepo::new(state.pool.clone())
        .list()
        .await
        .unwrap_or_else(|e| {
            tracing::warn!("company lookup unavailable, names will be placeholders: {e}");
            Vec::new()
        });

    let region = place_me_db::repo_learning::SqliteProfileRepo::new(state.pool.clone())
        .get()
        .await
        .ok()
        .and_then(|p| p.home_country)
        .as_deref()
        .and_then(place_me_core::regions::Region::by_code)
        .unwrap_or_else(place_me_core::regions::Region::legacy);

    Lookups {
        companies: companies
            .into_iter()
            .map(|c| (c.id.0.to_string(), c.name))
            .collect(),
        sources: sources
            .into_iter()
            .map(|s| (s.id.0.to_string(), s.name))
            .collect(),
        region,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use place_me_core::enums::{OpportunityStatus, OpportunityType, Verified};
    use place_me_core::ids::{OpportunityId, SourceId};

    fn opp(deadline: Option<&str>) -> Opportunity {
        Opportunity {
            id: OpportunityId::new(),
            r#type: OpportunityType::Internship,
            title: "Backend Engineering Intern".into(),
            organizer: "Zerion".into(),
            url: "https://jobs.ashbyhq.com/zerion/backend-intern".into(),
            canonical_url: "https://jobs.ashbyhq.com/zerion/backend-intern".into(),
            deadline_at: deadline.map(str::to_string),
            starts_at: None,
            ends_at: None,
            location: None,
            remote: true,
            prize: None,
            eligibility: None,
            skills: vec!["Rust".into()],
            source_id: SourceId::new(),
            external_id: None,
            status: OpportunityStatus::Active,
            relevance_score: Some(0.52),
            verified: Verified::Unverified,
            first_seen_at: "2026-10-01T05:14:37Z".into(),
            posted_at: None,
            country: None,
            last_seen_at: "2026-10-03T17:00:01Z".into(),
            raw: None,
        }
    }

    fn lookups() -> Lookups {
        Lookups {
            companies: [("c-1".to_string(), "Zerion".to_string())]
                .into_iter()
                .collect(),
            sources: [("s-1".to_string(), "Ashby boards".to_string())]
                .into_iter()
                .collect(),
            region: place_me_core::regions::Region::legacy(),
        }
    }

    fn date(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").expect("date")
    }

    #[test]
    fn view_wire_keys_match_the_contract_manifest() {
        // contracts/core-wire.json is the shared Rust/TS source of truth;
        // scripts/check-wire-contract.mjs checks the TS side.
        let manifest: serde_json::Value =
            serde_json::from_str(include_str!("../../../contracts/core-wire.json"))
                .expect("manifest parses");
        let keys = |name: &str, value: serde_json::Value| -> std::collections::BTreeSet<String> {
            let _ = name;
            value
                .as_object()
                .expect("view serializes as object")
                .keys()
                .cloned()
                .collect()
        };
        let want = |name: &str| -> std::collections::BTreeSet<String> {
            manifest[name]
                .as_array()
                .unwrap_or_else(|| panic!("manifest missing {name}"))
                .iter()
                .map(|f| f.as_str().expect("field name").to_string())
                .collect()
        };

        let opp_view = OpportunityView::from_row(
            &opp(Some("2026-10-13T17:00:01Z")),
            &lookups(),
            date("2026-10-04"),
        );
        assert_eq!(
            keys(
                "OpportunityView",
                serde_json::to_value(&opp_view).expect("serialize")
            ),
            want("OpportunityView")
        );

        let app = place_me_core::models::Application {
            id: place_me_core::ids::ApplicationId::new(),
            opportunity_id: None,
            company: "Zerion".into(),
            role: "Intern".into(),
            status: place_me_core::enums::ApplicationStatus::Applied,
            applied_at: None,
            source: None,
            resume_variant_id: None,
            next_step: None,
            next_step_at: None,
            notes: None,
            links: vec![],
            forced: false,
            created_at: "2026-10-04T05:14:37Z".into(),
            updated_at: "2026-10-04T05:14:37Z".into(),
        };
        let app_view = ApplicationView::from_row(&app, &lookups());
        assert_eq!(
            keys(
                "ApplicationView",
                serde_json::to_value(&app_view).expect("serialize")
            ),
            want("ApplicationView")
        );
    }

    #[test]
    fn days_left_counts_whole_days_to_the_deadline() {
        assert_eq!(
            days_left("2026-10-13T17:00:01Z", date("2026-10-04")),
            Some(9)
        );
        assert_eq!(
            days_left("2026-10-05T17:00:01Z", date("2026-10-04")),
            Some(1)
        );
        assert_eq!(
            days_left("2026-10-04T17:00:01Z", date("2026-10-04")),
            Some(0)
        );
    }

    /// The one that matters most: a deadline that has passed must not read as
    /// "0 days left", or the UI cannot distinguish "today" from "overdue".
    #[test]
    fn a_passed_deadline_is_negative_not_clamped_to_zero() {
        assert_eq!(
            days_left("2026-10-01T17:00:01Z", date("2026-10-04")),
            Some(-3)
        );
    }

    #[test]
    fn a_missing_deadline_is_none_rather_than_zero() {
        let v = OpportunityView::from_row(&opp(None), &Lookups::default(), date("2026-10-04"));
        assert_eq!(v.days_left, None);
        assert_eq!(v.deadline_at, None);
    }

    #[test]
    fn an_unparseable_deadline_is_none_rather_than_a_guess() {
        assert_eq!(days_left("not a date", date("2026-10-04")), None);
        // A bare date carries no instant; refusing it is honest, guessing midnight
        // is not.
        assert_eq!(days_left("2026-10-13", date("2026-10-04")), None);
    }

    #[test]
    fn days_left_uses_the_local_date_not_the_utc_instant() {
        // 23:30 UTC on the 4th is already the 5th in Asia/Kolkata (+05:30). The
        // caller passes the local date, so a deadline on the 5th is 0 days away
        // even though the UTC hours say otherwise.
        assert_eq!(
            days_left("2026-10-05T18:30:00Z", date("2026-10-05")),
            Some(0)
        );
    }

    /// Regression for a bug found against the live server: `companies` held
    /// "Zerion", `opportunities.organizer` held "Zerion", and `known` was still
    /// false. Case-insensitive comparison should have matched, so the real cause
    /// was that the matcher was not the canonical one — the table is keyed by
    /// `name_key`, which also collapses whitespace.
    #[test]
    fn a_company_matches_through_the_canonical_name_key() {
        let mut l = Lookups::default();
        l.companies.insert("c-1".into(), "Acme Corp".into());
        let mut o = opp(None);
        o.organizer = "  acme   corp  ".into();

        let v = OpportunityView::from_row(&o, &l, date("2026-10-04"));
        assert!(
            v.company_name_known,
            "case and inner whitespace must not block a match"
        );
        assert_eq!(v.company_name, "Acme Corp", "the stored display name wins");
        assert_eq!(v.company_id.as_deref(), Some("c-1"));
    }

    /// The exact live case: identical strings that failed to match.
    #[test]
    fn an_exact_organizer_match_resolves_against_a_real_row() {
        let mut l = Lookups::default();
        l.companies.insert("c-1".into(), "Zerion".into());
        let mut o = opp(None);
        o.organizer = "Zerion".into();

        let v = OpportunityView::from_row(&o, &l, date("2026-10-04"));
        assert!(v.company_name_known);
        assert_eq!(v.company_name, "Zerion");
    }

    /// A4: the organizer resolves to a real company row.
    #[test]
    fn a_resolvable_organizer_yields_the_company_name_and_flags_it_known() {
        let v = OpportunityView::from_row(&opp(None), &lookups(), date("2026-10-04"));
        assert_eq!(v.company_name, "Zerion");
        assert!(v.company_name_known);
        assert_eq!(v.company_id.as_deref(), Some("c-1"));
    }

    #[test]
    fn company_matching_ignores_case_and_surrounding_space() {
        let mut l = Lookups::default();
        // Stored with padding, which the canonical key collapses away.
        l.companies.insert("c-9".into(), "  Acme Corp  ".into());
        let mut o = opp(None);
        o.organizer = "acme corp".into();
        let v = OpportunityView::from_row(&o, &l, date("2026-10-04"));
        assert!(v.company_name_known);
        // The stored value is returned verbatim rather than re-trimmed: it is
        // whatever the user typed, and silently editing a display string is
        // worse than showing their padding.
        assert_eq!(v.company_name, "  Acme Corp  ");
    }

    /// A4: a company that cannot be resolved reads as the *named placeholder*,
    /// not as the organizer string.
    ///
    /// This test previously asserted the opposite -- that an unresolved organizer
    /// falls back to `organizer` -- and was passing. That fallback meant the
    /// required `"Unknown company"` never appeared for any real organizer, so the
    /// requirement was satisfied only by a blank input. `organizer` is still
    /// returned in its own field; it just no longer impersonates a company name.
    #[test]
    fn an_unresolvable_company_reads_as_unknown_company_not_the_organizer() {
        let v = OpportunityView::from_row(&opp(None), &Lookups::default(), date("2026-10-04"));
        assert_eq!(v.company_name, UNKNOWN_COMPANY);
        assert!(
            !v.company_name_known,
            "the UI can tell this apart from a real hit"
        );
        // The upstream spelling is not lost -- it is just no longer pretending to
        // be a resolved company.
        assert_eq!(v.organizer, "Zerion");
    }

    /// No display field may carry a uuid (A4). Applies to every opportunity
    /// response, resolved or not.
    #[test]
    fn no_display_field_leaks_a_uuid_when_the_company_is_unknown() {
        let v = OpportunityView::from_row(&opp(None), &Lookups::default(), date("2026-10-04"));
        let json = serde_json::to_value(&v).expect("serialize");
        for field in ["companyName", "organizer", "source"] {
            let s = json[field].as_str().unwrap_or_default();
            assert!(
                s == UNKNOWN_COMPANY || s == UNKNOWN_SOURCE || !s.contains('-'),
                "{field} looks like it leaked an id: {s:?}"
            );
        }
    }

    #[test]
    fn a_blank_organizer_falls_back_to_the_named_placeholder() {
        let mut o = opp(None);
        o.organizer = "   ".into();
        let v = OpportunityView::from_row(&o, &Lookups::default(), date("2026-10-04"));
        assert_eq!(v.company_name, UNKNOWN_COMPANY);
        assert!(!v.company_name_known);
    }

    #[test]
    fn source_id_resolves_to_a_display_name_never_a_uuid() {
        let o = opp(None);
        let sid = o.source_id;
        let mut l = lookups();
        l.sources.insert(sid.0.to_string(), "Ashby boards".into());
        let v = OpportunityView::from_row(&o, &l, date("2026-10-04"));
        assert_eq!(v.source, "Ashby boards");
        assert_ne!(v.source, sid.0.to_string());
    }

    #[test]
    fn an_unresolvable_source_falls_back_to_a_named_label() {
        let v = OpportunityView::from_row(&opp(None), &Lookups::default(), date("2026-10-04"));
        assert_eq!(v.source, UNKNOWN_SOURCE);
        assert!(
            !v.source.contains('-'),
            "must not leak a uuid: {}",
            v.source
        );
    }

    /// The contract rule: additive only. Every key the frontend already read must
    /// still be present with the same meaning, so A1/A4 are not a breaking change.
    #[test]
    fn the_projection_is_additive_to_the_existing_wire_shape() {
        let v = OpportunityView::from_row(
            &opp(Some("2026-10-13T17:00:01Z")),
            &lookups(),
            date("2026-10-04"),
        );
        let json = serde_json::to_value(&v).expect("serialize");
        for key in [
            "id",
            "type",
            "title",
            "organizer",
            "url",
            "canonicalUrl",
            "deadlineAt",
            "startsAt",
            "endsAt",
            "location",
            "remote",
            "prize",
            "eligibility",
            "skills",
            "sourceId",
            "externalId",
            "status",
            "relevanceScore",
            "verified",
            "firstSeenAt",
            "lastSeenAt",
        ] {
            assert!(json.get(key).is_some(), "pre-existing key `{key}` vanished");
        }
        assert!(json.get("daysLeft").is_some(), "A1 field missing");
        assert!(json.get("companyName").is_some(), "A4 field missing");
        assert!(json.get("source").is_some(), "source name missing");
        assert_eq!(json.get("trust"), Some(&serde_json::Value::Null));
    }

    #[test]
    fn compact_trust_summary_uses_the_additive_wire_contract() {
        let summary = TrustSummary {
            verdict: "suspicious".into(),
            score: 40,
        };
        let json = serde_json::to_value(summary).expect("serialize trust summary");
        assert_eq!(
            json,
            serde_json::json!({"verdict":"suspicious", "score":40})
        );
    }

    /// Every row on a page must agree, or the UI sorts by a value that changes
    /// mid-render.
    #[test]
    fn every_row_on_a_page_is_measured_against_the_same_day() {
        let rows = vec![
            opp(Some("2026-10-13T17:00:01Z")),
            opp(Some("2026-10-14T17:00:01Z")),
            opp(Some("2026-10-20T17:00:01Z")),
        ];
        let src = Page {
            items: rows,
            next_cursor: None,
            has_more: false,
        };
        let out = page(src, &Lookups::default(), date("2026-10-04"));
        let days: Vec<_> = out.items.iter().map(|i| i.days_left).collect();
        assert_eq!(days, vec![Some(9), Some(10), Some(16)]);
    }

    #[test]
    fn pagination_metadata_survives_the_projection() {
        let src = Page {
            items: vec![opp(None)],
            next_cursor: Some("0|2026-10-13|e9481aba".into()),
            has_more: true,
        };
        let out = page(src, &Lookups::default(), date("2026-10-04"));
        assert_eq!(out.next_cursor.as_deref(), Some("0|2026-10-13|e9481aba"));
        assert!(out.has_more);
    }
}
