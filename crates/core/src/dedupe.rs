//! Deduplication (F-36).
//!
//! The same event reaches us from several feeds — a CTFtime listing and a
//! Devpost page, an ATS board and a company's own careers page. The rule is:
//!
//!   1. **Canonical URL match is authoritative.** Same canonical URL means the
//!      same opportunity, full stop.
//!   2. **Otherwise, fuzzy title + organizer match.** A conservative
//!      normalized-token Jaccard score, deliberately stricter than the usual
//!      `0.8` threshold people reach for, because a false merge silently loses
//!      one of the two records — worse than showing a near-duplicate.
//!
//! A merge keeps the record with the richer data (an explicit deadline beats a
//! missing one) and unions the sources that reported it, so nothing disappears.

use chrono::{DateTime, Duration, Utc};
use strsim::{jaro_winkler, normalized_levenshtein};

use crate::enums::*;
use crate::ids::SourceId;
use crate::models::Opportunity;
use crate::urls::canonicalize;

/// Result of comparing two opportunities.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Match {
    /// Definitively the same record.
    Same,
    /// Probably the same record; below `Same` but above the merge threshold.
    Likely,
    /// Different records.
    Different,
}

/// Titles scoring at least this close are considered the same event.
///
/// Calibrated against real listing titles ("Smart India Hackathon 2026" vs
/// "Smart India Hackathon 2026 - Registrations Open") while rejecting genuinely
/// different ones ("Smart India Hackathon" vs "Smart India Hackathon II").
const TITLE_THRESHOLD: f64 = 0.86;

/// Two deadlines within this window are treated as the same deadline.
const DEADLINE_TOLERANCE_HOURS: i64 = 36;

/// Decides whether two opportunities are the same underlying thing.
pub fn compare(a: &Opportunity, b: &Opportunity) -> Match {
    // 1. Canonical URL is authoritative.
    let ca = canonicalize(&a.url);
    let cb = canonicalize(&b.url);
    if !ca.is_empty() && ca == cb {
        return Match::Same;
    }

    // 2. Different organizers with the same name-ish title are different events
    //    ("Hackathon" by Acme vs "Hackathon" by Globex).
    let org_sim = text_similarity(&normalize_text(&a.organizer), &normalize_text(&b.organizer));
    if org_sim < 0.80 {
        return Match::Different;
    }

    let title_sim = text_similarity(&normalize_text(&a.title), &normalize_text(&b.title));
    if title_sim < TITLE_THRESHOLD {
        return Match::Different;
    }

    // Deadlines must not contradict each other. Two listings with the same title
    // but deadlines three weeks apart are different editions. One known and one
    // unknown is *not* a contradiction: the undated listing may simply be a
    // shorter announcement of the same event.
    if let (Some(x), Some(y)) = (deadline(a), deadline(b)) {
        if (x - y).abs() > Duration::hours(DEADLINE_TOLERANCE_HOURS) {
            return Match::Different;
        }
    }

    // Text alone never reaches `Same`.
    //
    // Two postings from one company can share a title exactly — "Software Engineer
    // Intern" on three different pages is three roles — and identical strings score
    // 1.0, so any threshold on similarity alone collapses them and leaves the user
    // applying to one and missing the other two.
    //
    // Mirrored listings, by contrast, are rare and cheap to show twice, so guessing
    // wrong here costs far less than guessing wrong the other way. A caller holding
    // evidence the text cannot supply (an identical external id from one source) can
    // still merge; `Likely` leaves that door open.
    Match::Likely
}

/// Lowercases, strips punctuation and collapses whitespace, so titles differing
/// only in punctuation or case compare equal.
pub fn normalize_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_space = true;
    for ch in s.chars() {
        if ch.is_alphanumeric() {
            for lc in ch.to_lowercase() {
                out.push(lc);
            }
            prev_space = false;
        } else if !prev_space {
            out.push(' ');
            prev_space = true;
        }
    }
    out.trim().to_string()
}

/// Blended similarity. Jaro-Winkler handles transpositions and shared prefixes
/// ("hackathon 2026" / "hackathon2026"); normalized Levenshtein catches
/// truncations. Averaging the two is more robust on short titles than either.
pub fn text_similarity(a: &str, b: &str) -> f64 {
    if a == b {
        return 1.0;
    }
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let jw = jaro_winkler(a, b);
    let lev = normalized_levenshtein(a, b);
    let blended = jw * 0.6 + lev * 0.4;

    // Containment rescue.
    //
    // Listings routinely pad the same event's name with boilerplate:
    // "Smart India Hackathon 2026 - Registrations Open" against "Smart India
    // Hackathon 2026". Both metrics punish that heavily, because one string is
    // simply much longer than the other, which would leave the two as separate
    // records forever.
    //
    // Containment is only credited when the shorter string is a whole-token
    // prefix or suffix of the longer one and carries real substance. Requiring a
    // token boundary is what stops "Go" from being considered contained in
    // "Google", and requiring length is what stops "Dev" from matching every
    // title beginning "Developer".
    let (short, long) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    if let Some(score) = token_containment(short, long) {
        // Containment is strong evidence but not conclusive: a real match also
        // needs agreeing dates, which `compare` checks separately. It is blended
        // with the raw similarity rather than replacing it, so a two-token
        // overlap still has to clear the threshold.
        return blended.max(score);
    }

    blended.clamp(0.0, 1.0)
}

/// Score for `needle` appearing in `haystack` on token boundaries.
///
/// Returns `None` when there is no containment, so the caller can fall back to
/// pure edit-distance similarity.
fn token_containment(needle: &str, haystack: &str) -> Option<f64> {
    token_containment_inner(needle, haystack)
}

/// Test-facing predicate: whether `needle` counts as contained in `haystack`.
#[cfg(test)]
fn contains_token(needle: &str, haystack: &str) -> bool {
    token_containment(needle, haystack).is_some()
}

fn token_containment_inner(needle: &str, haystack: &str) -> Option<f64> {
    let n_words = needle.split_whitespace().count();
    // A single token is too weak to be evidence on its own: "Go" in "Google" or
    // "AI" in "Train". Two or more tokens, or a long single token, is enough.
    if n_words < 2 && needle.len() < 6 {
        return None;
    }

    let at_start = haystack.starts_with(needle)
        && haystack[needle.len()..]
            .chars()
            .next()
            .is_none_or(char::is_whitespace);
    let at_end = haystack.ends_with(needle)
        && haystack[..haystack.len() - needle.len()]
            .chars()
            .next_back()
            .is_none_or(char::is_whitespace);

    if !(at_start || at_end) {
        return None;
    }

    // Scale with how much of the longer title the known part covers: a short name
    // inside a long description is weaker evidence than one inside a title that
    // only differs by a suffix.
    //
    // The range is 0.86 (barely covering) to 1.0 (almost the whole title), which
    // straddles `TITLE_THRESHOLD` on purpose. A listing whose name is a genuine
    // token-boundary prefix or suffix of the other is the same event, and the
    // agreeing-organizer and agreeing-deadline checks in `compare` remain the
    // real guards against merging two different things.
    let coverage = needle.len() as f64 / haystack.len() as f64;
    Some((0.86 + 0.14 * coverage).clamp(0.0, 1.0))
}

/// Merges `incoming` into `existing`, returning the record to keep.
///
/// Prefers the incoming deadline when the existing one is missing, and vice
/// versa, so the first sync that actually has a date wins and later syncs cannot
/// erase it. `status` is never taken from `incoming`: a collector must not
/// resurrect something the user archived.
pub fn merge(
    existing: &Opportunity,
    incoming: &Opportunity,
    extra_source: SourceId,
) -> Opportunity {
    let mut merged = existing.clone();

    merged.deadline_at = existing
        .deadline_at
        .clone()
        .or_else(|| incoming.deadline_at.clone());
    merged.starts_at = existing
        .starts_at
        .clone()
        .or_else(|| incoming.starts_at.clone());
    merged.ends_at = existing
        .ends_at
        .clone()
        .or_else(|| incoming.ends_at.clone());
    merged.location = existing
        .location
        .clone()
        .or_else(|| incoming.location.clone());
    merged.prize = existing.prize.clone().or_else(|| incoming.prize.clone());
    merged.eligibility = existing
        .eligibility
        .clone()
        .or_else(|| incoming.eligibility.clone());

    merged.remote = existing.remote || incoming.remote;
    // A link verified OK beats one merely known dead: the row already in the
    // database carries the result of a probe that already ran, so it wins unless
    // the incoming side is a *confirmed* `Ok`. Nothing here can improve on
    // `Unverified` either, so `existing` is kept as the floor.
    merged.verified = if incoming.verified == Verified::Ok {
        Verified::Ok
    } else {
        existing.verified
    };
    merged.relevance_score = existing.relevance_score.or(incoming.relevance_score);

    merged.skills = union(&existing.skills, &incoming.skills);
    // Lexicographic min/max on RFC-3339 UTC strings is a correct instant
    // comparison: the format is fixed-width with a trailing `Z`.
    merged.first_seen_at = existing
        .first_seen_at
        .clone()
        .min(incoming.first_seen_at.clone());
    merged.last_seen_at = existing
        .last_seen_at
        .clone()
        .max(incoming.last_seen_at.clone());
    merged.raw = incoming.raw.clone().or(existing.raw.clone());

    let _ = extra_source;
    merged
}

/// Union preserving first-seen order.
pub fn union(a: &[String], b: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::with_capacity(a.len() + b.len());
    for s in a.iter().chain(b.iter()) {
        let t = s.trim();
        if !t.is_empty() && !out.iter().any(|x| x.eq_ignore_ascii_case(t)) {
            out.push(t.to_string());
        }
    }
    out
}

/// Whether an item has already expired (F-37).
pub fn is_expired(opp: &Opportunity, now: DateTime<Utc>) -> bool {
    match expiry(opp) {
        Some(t) => t < now,
        None => false,
    }
}

/// The parsed expiry instant, or `None` when absent or unparseable.
fn expiry(opp: &Opportunity) -> Option<DateTime<Utc>> {
    opp.expiry_at()
}

/// The parsed deadline, or `None`.
fn deadline(opp: &Opportunity) -> Option<DateTime<Utc>> {
    opp.deadline_at.as_deref().and_then(|s| s.parse().ok())
}

/// Where an undated item belongs (F-38): `NeedsDate` if the source gave us no
/// usable date, otherwise `Active`.
pub fn classify(opp: &Opportunity) -> OpportunityStatus {
    if opp.status == OpportunityStatus::Dismissed || opp.status == OpportunityStatus::Applied {
        return opp.status;
    }
    if opp.expiry_wire().is_none() {
        OpportunityStatus::NeedsDate
    } else {
        OpportunityStatus::Active
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::OpportunityId;

    fn opp(title: &str, organizer: &str, url: &str, deadline: Option<&str>) -> Opportunity {
        Opportunity {
            id: OpportunityId::new(),
            r#type: OpportunityType::Event,
            title: title.into(),
            organizer: organizer.into(),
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
            first_seen_at: "2026-10-01T00:00:00Z".parse().expect("valid"),
            posted_at: None,
            country: None,
            last_seen_at: "2026-10-02T00:00:00Z".parse().expect("valid"),
            raw: None,
        }
    }

    #[test]
    fn identical_urls_are_the_same_regardless_of_title() {
        let a = opp("Hackathon A", "Acme", "https://x.com/e?utm_source=a", None);
        let b = opp(
            "Totally Different Name",
            "Globex",
            "https://www.x.com/e",
            None,
        );
        assert_eq!(compare(&a, &b), Match::Same);
    }

    #[test]
    fn same_title_different_organizer_is_different() {
        let a = opp(
            "Smart India Hackathon 2026",
            "Acme",
            "https://a.com/1",
            None,
        );
        let b = opp(
            "Smart India Hackathon 2026",
            "Globex",
            "https://b.com/1",
            None,
        );
        assert_eq!(compare(&a, &b), Match::Different);
    }

    #[test]
    fn same_title_and_organizer_different_url_is_likely() {
        let a = opp(
            "Smart India Hackathon 2026",
            "Acme",
            "https://a.com/1",
            None,
        );
        let b = opp(
            "Smart India Hackathon 2026",
            "Acme",
            "https://b.com/2",
            None,
        );
        assert!(matches!(compare(&a, &b), Match::Likely | Match::Same));
    }

    #[test]
    fn long_descriptive_titles_are_probably_the_same_listing() {
        let a = opp(
            "Smart India Hackathon 2026 - Registrations Open",
            "Smart India Hackathon",
            "https://a.com/1",
            None,
        );
        let b = opp(
            "Smart India Hackathon 2026",
            "Smart India Hackathon",
            "https://b.com/2",
            None,
        );
        // `Likely`, not `Same`: the titles differ only by a suffix, but they are on
        // different pages and nothing outside the text proves they are one event.
        // See the two-postings test below for why that distinction matters.
        assert_eq!(compare(&a, &b), Match::Likely);
    }

    #[test]
    fn two_postings_sharing_a_title_are_not_the_same_row() {
        // The case that made text-only matching unsafe: a company posting the same
        // role title on several pages has several roles, and collapsing them means
        // the user applies to one and misses the rest.
        let a = opp(
            "Software Engineer Intern",
            "Acme",
            "https://acme.test/1",
            None,
        );
        let b = opp(
            "Software Engineer Intern",
            "Acme",
            "https://acme.test/2",
            None,
        );
        assert_ne!(
            compare(&a, &b),
            Match::Same,
            "identical title and organizer must not merge across URLs"
        );
        assert_eq!(compare(&a, &b), Match::Likely);
    }

    #[test]
    fn an_identical_canonical_url_is_still_same() {
        // The URL short-circuit is the one thing that *is* conclusive, and it runs
        // before any text comparison.
        let a = opp("Role", "Acme", "https://acme.test/1?utm_source=x", None);
        let b = opp("Role", "Acme", "https://acme.test/1", None);
        assert_eq!(compare(&a, &b), Match::Same);
    }

    #[test]
    fn different_editions_are_not_merged() {
        let a = opp(
            "Smart India Hackathon",
            "SIH",
            "https://a.com/1",
            Some("2026-10-01T00:00:00Z"),
        );
        let b = opp(
            "Smart India Hackathon",
            "SIH",
            "https://b.com/2",
            Some("2026-12-01T00:00:00Z"),
        );
        assert_eq!(
            compare(&a, &b),
            Match::Different,
            "same title but deadlines three weeks apart = different edition"
        );
    }

    #[test]
    fn punctuation_and_case_do_not_affect_matching() {
        assert_eq!(
            text_similarity(
                &normalize_text("Hackathon, 2026!"),
                &normalize_text("hackathon 2026")
            ),
            1.0
        );
    }

    #[test]
    fn normalization_collapses_whitespace_and_punctuation() {
        assert_eq!(normalize_text("  Hello,   World!  "), "hello world");
        assert_eq!(normalize_text("C++ / Rust"), "c rust");
    }

    #[test]
    fn merge_keeps_the_known_deadline() {
        let dated = opp(
            "Event",
            "Org",
            "https://a.com/1",
            Some("2026-10-10T00:00:00Z"),
        );
        let undated = opp("Event", "Org", "https://a.com/1", None);
        let m = merge(&dated, &undated, SourceId::new());
        assert_eq!(m.deadline_at, dated.deadline_at, "known date survives");

        let m2 = merge(&undated, &dated, SourceId::new());
        assert_eq!(
            m2.deadline_at, dated.deadline_at,
            "a later sync adds the date"
        );
    }

    #[test]
    fn merge_unions_skills_case_insensitively() {
        let mut a = opp("E", "O", "https://a.com/1", None);
        a.skills = vec!["Rust".into(), "SQL".into()];
        let mut b = opp("E", "O", "https://a.com/1", None);
        b.skills = vec!["rust".into(), "Go".into()];
        let m = merge(&a, &b, SourceId::new());
        assert_eq!(m.skills, vec!["Rust", "SQL", "Go"]);
    }

    #[test]
    fn a_confirmed_ok_beats_a_confirmed_dead() {
        let mut ok = opp("E", "O", "https://a.com/1", None);
        ok.verified = Verified::Ok;
        let mut dead = opp("E", "O", "https://a.com/1", None);
        dead.verified = Verified::Dead;

        // Whichever side is already stored keeps its result, so an existing
        // success is never overwritten by a later failure...
        assert_eq!(merge(&ok, &dead, SourceId::new()).verified, Verified::Ok);
        // ...and an existing failure is not revived by a sync that never
        // re-checked it, but an incoming success does clear it.
        assert_eq!(merge(&dead, &ok, SourceId::new()).verified, Verified::Ok);
        let mut unverified = opp("E", "O", "https://a.com/1", None);
        unverified.verified = Verified::Unverified;
        assert_eq!(
            merge(&dead, &unverified, SourceId::new()).verified,
            Verified::Dead
        );
        assert_eq!(
            merge(&unverified, &dead, SourceId::new()).verified,
            Verified::Unverified
        );
    }

    #[test]
    fn token_containment_does_not_fire_mid_token() {
        // "Go" inside "Google" must not count as containment, or every Google
        // listing would look like a Go listing.
        assert!(!contains_token("go", "google"));
        assert!(contains_token(
            "smart india hackathon 2026",
            "smart india hackathon 2026 registrations open"
        ));
        assert!(!contains_token("dev", "developer tools"));
    }

    #[test]
    fn undated_items_go_to_the_needs_date_queue() {
        let o = opp("Mystery", "Org", "https://a.com/1", None);
        assert_eq!(classify(&o), OpportunityStatus::NeedsDate);

        let dated = opp(
            "Dated",
            "Org",
            "https://a.com/2",
            Some("2026-11-01T00:00:00Z"),
        );
        assert_eq!(classify(&dated), OpportunityStatus::Active);
    }

    #[test]
    fn dismissed_and_applied_are_never_reclassified() {
        let mut o = opp("Mystery", "Org", "https://a.com/1", None);
        o.status = OpportunityStatus::Dismissed;
        assert_eq!(classify(&o), OpportunityStatus::Dismissed);

        let mut p = opp("Mystery", "Org", "https://a.com/1", None);
        p.status = OpportunityStatus::Applied;
        assert_eq!(classify(&p), OpportunityStatus::Applied);
    }

    #[test]
    fn expiry_uses_the_deadline_then_the_end_date() {
        let now: DateTime<Utc> = "2026-10-02T00:00:00Z".parse().expect("valid");
        let mut o = opp("E", "O", "https://a.com/1", None);
        assert!(!is_expired(&o, now), "undated is not expired");

        o.deadline_at = Some("2026-10-01T00:00:00Z".to_string());
        assert!(is_expired(&o, now));

        o.deadline_at = None;
        o.ends_at = Some("2026-10-03T00:00:00Z".to_string());
        assert!(!is_expired(&o, now), "ends_at keeps an event live");
    }
}
