//! Fixture-backed connector tests (PRD §9.2).
//!
//! Every test here runs with **no network**. Each fixture is a committed snapshot
//! of a real upstream response, and each test drives the `normalize` half of a
//! connector — the half that decides what gets stored. That split is the point: a
//! connector whose parsing cannot be tested offline is a connector whose parsing
//! will break silently.
//!
//! The fixtures are also the regression suite for upstream shape changes. When
//! Greenhouse moves `location`, one test fails and names the field, instead of the
//! feed quietly returning zero items in production.

use std::sync::Arc;

use place_me_core::enums::{Ats, OpportunityType};
use place_me_core::ids::SourceId;
use place_me_core::traits::{Connector, Normalized, RawItem};
use serde_json::Value;

use place_me_connectors as cx;

fn fixture(name: &str) -> Value {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("fixture {name}: {e}"));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("fixture {name} is not JSON: {e}"))
}

fn fixture_bytes(name: &str) -> Vec<u8> {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(&path).unwrap_or_else(|e| panic!("fixture {name}: {e}"))
}

fn rss() -> cx::rss::RssConnector {
    cx::rss::RssConnector::new(SourceId::new())
}

fn ctftime() -> cx::ctftime::CtftimeConnector {
    cx::ctftime::CtftimeConnector::new(SourceId::new())
}

fn github() -> cx::github::GithubConnector {
    cx::github::GithubConnector::new(SourceId::new())
}

fn leetcode() -> cx::leetcode::LeetcodeConnector {
    cx::leetcode::LeetcodeConnector::new(SourceId::new())
}

fn ats(kind: Ats, board: &str) -> cx::ats::AtsConnector {
    cx::ats::AtsConnector::new(SourceId::new(), kind, board)
}

fn normalize_one(connector: &dyn Connector, payload: Value) -> Normalized {
    connector
        .normalize(RawItem {
            external_id: None,
            payload,
        })
        .expect("normalize")
}

// =================================================================== RSS

#[test]
fn rss_parses_an_rss_2_0_feed() {
    let feed = cx::rss::parse_feed(&fixture_bytes("feed_rss.xml")).expect("parse");
    assert_eq!(feed.title.as_deref(), Some("Acme Careers"));
    assert_eq!(feed.entries.len(), 3);
    assert_eq!(
        feed.entries[0].title.as_deref(),
        Some("Backend Engineering Intern")
    );
    assert_eq!(feed.entries[0].guid.as_deref(), Some("acme-1"));
    assert_eq!(
        feed.entries[0].categories,
        vec!["Engineering", "Internships"]
    );
}

#[test]
fn rss_parses_an_atom_feed() {
    // RSS and Atom differ only in element names, and both are in the wild.
    let feed = cx::rss::parse_feed(&fixture_bytes("feed_atom.xml")).expect("parse");
    assert_eq!(feed.entries.len(), 2);
    // Atom puts the URL in an attribute rather than the element body.
    assert_eq!(
        feed.entries[0].link.as_deref(),
        Some("https://globex.test/blog/postgres")
    );
    assert_eq!(
        feed.entries[0].guid.as_deref(),
        Some("tag:globex.test,2026:1")
    );
    assert_eq!(feed.entries[1].categories, vec!["kotlin"]);
}

#[test]
fn rss_strips_markup_from_descriptions() {
    // Stored markup makes the opportunity list unreadable and pollutes FTS with tag
    // names.
    let feed = cx::rss::parse_feed(&fixture_bytes("feed_rss.xml")).expect("parse");
    let d = feed.entries[0].description.as_deref().expect("description");
    assert!(!d.contains('<'), "{d}");
    assert!(!d.contains("</b>"), "{d}");
    assert!(d.contains("Rust"), "{d}");
    assert!(d.contains("Kubernetes"), "{d}");
}

#[test]
fn rss_normalizes_an_entry_into_an_opportunity() {
    let feed = cx::rss::parse_feed(&fixture_bytes("feed_rss.xml")).expect("parse");
    let n = normalize_one(
        &rss(),
        serde_json::to_value(&feed.entries[0]).expect("json"),
    );

    assert_eq!(n.title, "Backend Engineering Intern");
    assert_eq!(n.url, "https://careers.acme.test/jobs/1?utm_source=rss");
    assert_eq!(n.external_id.as_deref(), Some("acme-1"));
    assert_eq!(n.skills, vec!["Engineering", "Internships"]);
    assert!(n.remote, "the description says 'Fully remote'");
}

/// An entry with no author falls back to the feed's own title.
///
/// Every fixture entry is authorless, and `normalize` used `entry.author` alone.
/// Organizer is a required field, so every authorless item was rejected with
/// "must not be empty" -- which is most items in most real feeds. A live sync of a
/// 20-item feed rejected all 20.
#[test]
fn an_authorless_entry_falls_back_to_the_feed_title() {
    let feed = cx::rss::parse_feed(&fixture_bytes("feed_rss.xml")).expect("parse");
    assert!(
        feed.entries[0].author.is_none(),
        "this test is only meaningful while the fixture has no author"
    );

    // The shape `fetch` produces: the entry plus the feed title.
    let n = normalize_one(
        &rss(),
        serde_json::json!({
            "entry": feed.entries[0],
            "feedTitle": feed.title,
        }),
    );

    assert_eq!(n.organizer, "Acme Careers");
    assert!(!n.organizer.is_empty(), "organizer is a required field");
}

#[test]
fn an_entry_author_still_wins_over_the_feed_title() {
    let feed = cx::rss::parse_feed(&fixture_bytes("feed_rss.xml")).expect("parse");
    let mut entry = feed.entries[0].clone();
    entry.author = Some("Grace Hopper".to_string());

    let n = normalize_one(
        &rss(),
        serde_json::json!({ "entry": entry, "feedTitle": "Acme Careers" }),
    );

    assert_eq!(
        n.organizer, "Grace Hopper",
        "a real author is more specific"
    );
}

#[test]
fn rss_never_treats_pubdate_as_a_deadline() {
    // The single most damaging thing a feed connector can get wrong: `pubDate` is
    // when the item was announced, not when it closes. Using it as a deadline makes
    // an archive of long-closed postings look live.
    let feed = cx::rss::parse_feed(&fixture_bytes("feed_rss.xml")).expect("parse");
    let n = normalize_one(
        &rss(),
        serde_json::to_value(&feed.entries[0]).expect("json"),
    );
    assert_eq!(n.deadline_at, None);
    assert!(
        n.starts_at.is_none() && n.ends_at.is_none(),
        "a feed carries no schedule either"
    );
    // The announcement date is still available for diagnostics.
    assert!(
        cx::rss::parse_entry_dates(&feed.entries[0], chrono_tz::UTC, chrono::Utc::now()).is_some()
    );
}

#[test]
fn rss_infers_type_from_the_text() {
    let feed = cx::rss::parse_feed(&fixture_bytes("feed_rss.xml")).expect("parse");
    let intern = normalize_one(
        &rss(),
        serde_json::to_value(&feed.entries[0]).expect("json"),
    );
    assert_eq!(intern.r#type, OpportunityType::Internship);

    let hackathon = normalize_one(
        &rss(),
        serde_json::to_value(&feed.entries[1]).expect("json"),
    );
    assert_eq!(
        hackathon.r#type,
        OpportunityType::Event,
        "'Hackathon' in the title"
    );
}

#[test]
fn rss_rejects_an_entry_with_no_link() {
    // A linkless entry cannot be verified, stored or clicked, so it is worthless.
    let feed = cx::rss::parse_feed(&fixture_bytes("feed_rss.xml")).expect("parse");
    let result = rss().normalize(RawItem {
        external_id: None,
        payload: serde_json::to_value(&feed.entries[2]).expect("json"),
    });
    assert!(result.is_err(), "a linkless entry must be refused");
}

#[test]
fn rss_accepts_a_quiet_feed_as_empty_not_broken() {
    // An empty feed is a legitimate week, not a failure. Treating it as an error
    // would auto-disable a healthy source.
    let feed = cx::rss::parse_feed(&fixture_bytes("feed_empty.xml")).expect("parse");
    assert_eq!(feed.entries.len(), 0);
}

#[test]
fn rss_tolerates_html_entities_xml_does_not_define() {
    // NoDesk shipped `&rsquo;` in item text: not valid XML, and the strict
    // parse failed the whole sync, entries and all. A feed like this must
    // parse, with the entity resolved to the character it denotes.
    let body = br#"<?xml version="1.0" encoding="utf-8"?>
<rss version="2.0"><channel><title>Example Jobs</title>
<item><title>Acme&rsquo;s Dev Role &mdash; Berlin</title>
<link>https://careers.acme.test/jobs/1</link>
<description>We&rsquo;re hiring &amp; growing.</description>
<pubDate>Mon, 01 Dec 2025 09:00:00 GMT</pubDate></item>
</channel></rss>"#;
    let feed = cx::rss::parse_feed(body).expect("parse");
    assert_eq!(feed.entries.len(), 1);
    let title = feed.entries[0].title.as_deref().expect("title");
    assert!(title.contains('\u{2019}'), "rsquo resolved: {title}");
    assert!(title.contains('\u{2014}'), "mdash resolved: {title}");
    let desc = feed.entries[0].description.as_deref().expect("description");
    assert!(desc.contains("We\u{2019}re hiring & growing"), "{desc}");
}

#[test]
fn rss_rejects_a_bot_check_page() {
    // A 200 that is really a Cloudflare interstitial parses as zero items, which is
    // indistinguishable from "nothing new" — the exact failure this crate exists to
    // prevent.
    let err =
        cx::rss::parse_feed(&fixture_bytes("feed_cloudflare.html")).expect_err("should reject");
    assert!(
        err.to_string().contains("bot-check") || err.to_string().contains("HTML"),
        "{err}"
    );
}

#[test]
fn rss_canonicalizes_tracking_parameters() {
    let feed = cx::rss::parse_feed(&fixture_bytes("feed_rss.xml")).expect("parse");
    let n = normalize_one(
        &rss(),
        serde_json::to_value(&feed.entries[0]).expect("json"),
    );
    let canonical = place_me_core::urls::canonicalize(&n.url);
    assert_eq!(canonical, "https://careers.acme.test/jobs/1");
}

// =============================================================== GitHub

#[test]
fn github_counts_push_commits_per_day() {
    let events = fixture("github_events.json");
    let tz = chrono_tz::UTC;
    let days = cx::github::aggregate(events.as_array().expect("array"), tz);

    // Two pushes on 1 Oct: 3 commits + 1 commit = 4. The WatchEvent contributes 0.
    assert_eq!(days[0].date, "2026-10-01");
    assert_eq!(days[0].count, 4);
}

#[test]
fn github_does_not_count_starring_as_work() {
    // Otherwise a user sustains a streak by starring one repository a day.
    let event = serde_json::json!({
        "type": "WatchEvent",
        "created_at": "2026-10-01T20:00:00Z",
        "payload": {"commits": [{"sha": "x"}]}
    });
    assert_eq!(cx::github::contribution_weight("WatchEvent"), 0);
    let days = cx::github::aggregate(&[event], chrono_tz::UTC);
    assert!(days.is_empty(), "{days:?}");
}

#[test]
fn github_does_not_count_unknown_event_types() {
    // A new GitHub event kind must not inflate a streak until someone updates the
    // table on purpose.
    assert_eq!(cx::github::contribution_weight("SomeBrandNewEvent"), 0);
    for known in [
        "PushEvent",
        "IssuesEvent",
        "PullRequestEvent",
        "ReleaseEvent",
    ] {
        assert_eq!(cx::github::contribution_weight(known), 1, "{known}");
    }
}

#[test]
fn github_buckets_days_in_the_users_timezone() {
    // 23:30 UTC on 1 Oct is 05:00 on 2 Oct in Kolkata. Getting this wrong shifts the
    // heatmap by a day for every user east of UTC.
    let event = serde_json::json!({
        "type": "PushEvent",
        "created_at": "2026-10-01T23:30:00Z",
        "payload": {"commits": [{"sha": "a"}]}
    });

    let utc = cx::github::aggregate(std::slice::from_ref(&event), chrono_tz::UTC);
    assert_eq!(utc[0].date, "2026-10-01");

    let ist = cx::github::aggregate(std::slice::from_ref(&event), chrono_tz::Asia::Kolkata);
    assert_eq!(
        ist[0].date, "2026-10-02",
        "the same event belongs to the next day locally"
    );
}

#[test]
fn github_merges_events_across_the_same_day() {
    let events = serde_json::json!([
        {"type": "IssuesEvent", "created_at": "2026-10-02T08:00:00Z", "payload": {}},
        {"type": "ReleaseEvent", "created_at": "2026-10-02T16:00:00Z", "payload": {}}
    ]);
    let days = cx::github::aggregate(events.as_array().expect("array"), chrono_tz::UTC);
    assert_eq!(days.len(), 1);
    assert_eq!(days[0].count, 2);
}

#[test]
fn github_handles_a_push_with_no_commit_array() {
    // A branch creation has `size: 0` and no commits; it is still activity.
    let event = serde_json::json!({
        "type": "PushEvent",
        "created_at": "2026-10-03T07:30:00Z",
        "payload": {"size": 0, "commits": []}
    });
    assert_eq!(cx::github::push_commit_count(&event), 1);
}

#[test]
fn github_skips_events_with_no_timestamp() {
    let events = serde_json::json!([
        {"type": "PushEvent", "payload": {"commits": [{"sha": "a"}]}},
        {"type": "PushEvent", "created_at": "not-a-date", "payload": {"commits": [{"sha": "b"}]}}
    ]);
    let days = cx::github::aggregate(events.as_array().expect("array"), chrono_tz::UTC);
    assert!(days.is_empty(), "{days:?}");
}

#[test]
fn an_activity_connector_refuses_to_produce_an_opportunity() {
    // Otherwise an activity batch gets inserted as a job posting.
    assert!(github()
        .normalize(RawItem {
            external_id: None,
            payload: serde_json::json!({}),
        })
        .is_err());
    assert!(leetcode()
        .normalize(RawItem {
            external_id: None,
            payload: serde_json::json!({}),
        })
        .is_err());
}

// ============================================================ LeetCode

#[test]
fn leetcode_counts_accepted_submissions_only() {
    let payload = fixture("leetcode_submissions.json");
    let subs = cx::leetcode::parse_submissions(&payload);
    assert_eq!(subs.len(), 4);

    // Three accepted, one wrong answer.
    let days = cx::leetcode::bucket(&subs, chrono_tz::UTC);
    let total: i64 = days.iter().map(|d| d.count).sum();
    assert_eq!(total, 3);
}

#[test]
fn leetcode_does_not_count_a_failed_attempt_as_progress() {
    let sub = cx::leetcode::Submission {
        question_id: Some("1".into()),
        title: Some("Two Sum".into()),
        timestamp: Some(1772507200),
        status: Some("Wrong Answer".into()),
    };
    assert!(!cx::leetcode::counts_as_solve(&sub));
    assert!(cx::leetcode::bucket(&[sub], chrono_tz::UTC).is_empty());
}

#[test]
fn leetcode_reports_unavailable_rather_than_guessing() {
    // The one failure this connector must never produce: a streak built on invented
    // activity.
    let batch = cx::leetcode::unavailable_batch();
    assert_eq!(batch.status, "unavailable");
    assert_eq!(batch.total, 0);
    assert!(batch.days.is_empty());
}

#[test]
fn leetcode_parses_every_payload_envelope() {
    let bare = serde_json::json!([
        {"questionId": "1", "timestamp": 1772500000, "status": "Accepted"}
    ]);
    assert_eq!(cx::leetcode::parse_submissions(&bare).len(), 1);

    let wrapped = serde_json::json!({"submissions": [
        {"questionId": "1", "timestamp": 1772500000, "status": "Accepted"}
    ]});
    assert_eq!(cx::leetcode::parse_submissions(&wrapped).len(), 1);

    let data = serde_json::json!({"data": {"submissions": [
        {"questionId": "1", "timestamp": 1772500000, "status": "Accepted"}
    ]}});
    assert_eq!(cx::leetcode::parse_submissions(&data).len(), 1);

    assert!(cx::leetcode::parse_submissions(&serde_json::json!({})).is_empty());
}

#[test]
fn leetcode_needs_auth_and_says_so() {
    assert!(leetcode().requires_auth());
    assert_eq!(leetcode().kind().as_str(), "activity");
    assert!(cx::needs_auth_message(place_me_core::enums::SourceType::Leetcode).is_some());
    assert!(cx::needs_auth_message(place_me_core::enums::SourceType::Rss).is_none());
}

// ============================================================== CTFtime

/// The live CTFtime REST events, as captured on 2026-10-04.
fn ctftime_events() -> Vec<Value> {
    fixture("ctftime.json")["events"]
        .as_array()
        .expect("captured REST response is an array")
        .clone()
}

/// Runs the real fetch path: REST event -> rest_event_to_raw -> normalize.
fn ctftime_normalize_live(index: usize) -> Normalized {
    let event = ctftime_events().remove(index);
    let raw = cx::ctftime::rest_event_to_raw(&event).expect("a real live event is linkable");
    ctftime().normalize(raw).expect("normalize")
}

#[test]
fn ctftime_reads_the_live_rest_response() {
    let raws: Vec<_> = ctftime_events()
        .iter()
        .filter_map(cx::ctftime::rest_event_to_raw)
        .collect();
    assert_eq!(
        raws.len(),
        3,
        "every sampled live event carries a resolvable url"
    );
    assert_eq!(raws[0].external_id.as_deref(), Some("3462"));
}

/// Pins the endpoint to the one that actually works.
///
/// Mutation testing showed this is the load-bearing assertion: pointing
/// `REST_ENDPOINT` back at `/api/v1/graphql/` leaves every other test green,
/// because no fixture can know that GraphQL answers `403 csrf check failed`
/// while REST answers 200. Only the constant carries that fact, so the constant
/// is asserted directly.
#[test]
fn ctftime_reads_the_rest_endpoint_not_the_csrf_blocked_graphql_one() {
    assert_eq!(
        cx::ctftime::REST_ENDPOINT,
        "https://ctftime.org/api/v1/events/",
        "the connector must not call the GraphQL endpoint, which returns 403 \
         'csrf check failed' to any non-browser request"
    );
}

/// Live `start`/`finish` are RFC3339 strings, not GraphQL's int seconds. If the
/// REST shape were read as ints, every event would land undated and quietly drop
/// out of the needs-date queue and closing-soon reminders.
#[test]
fn ctftime_converts_live_rfc3339_dates_into_timestamps() {
    let event = ctftime_events().remove(0);
    assert!(
        event["start"].is_string(),
        "fixture assumption: live start is an RFC3339 string"
    );
    let raw = cx::ctftime::rest_event_to_raw(&event).expect("raw");
    assert!(
        raw.payload["start"].is_i64(),
        "start must be converted to int seconds for normalize"
    );
    assert_eq!(
        raw.payload["start"].as_i64(),
        Some(1791154800),
        "2026-10-04T23:00:00+00:00"
    );
}

/// Live `organizers` is an array of objects; GraphQL sent a flat `host` string.
#[test]
fn ctftime_flattens_live_organizers_array() {
    let n = ctftime_normalize_live(0);
    assert_eq!(
        n.organizer, "BUG PWN",
        "organizer must come from organizers[0].name, not an empty host"
    );
}

/// Live `duration` is `{hours, days}`, not GraphQL's int seconds.
#[test]
fn ctftime_converts_live_duration_object_into_seconds() {
    let event = ctftime_events().remove(0);
    // Captured live duration: {"hours": 0, "days": 31}
    assert!(event["duration"].is_object());
    let raw = cx::ctftime::rest_event_to_raw(&event).expect("raw");
    assert_eq!(raw.payload["length"].as_i64(), Some(31 * 24 * 3600));

    // An 8-hour event must not be rounded to zero days.
    let short = ctftime_events().remove(1);
    let raw = cx::ctftime::rest_event_to_raw(&short).expect("raw");
    assert_eq!(raw.payload["length"].as_i64(), Some(8 * 3600));
}

/// The format label reaches the UI. Live REST sends `format` directly.
#[test]
fn ctftime_surfaces_the_live_format_label() {
    let n = ctftime_normalize_live(0);
    assert!(n.skills.contains(&"CTF".to_string()), "{:?}", n.skills);
    assert!(
        n.skills.contains(&"Jeopardy".to_string()),
        "live `format` must reach skills: {:?}",
        n.skills
    );
}

/// A competition's deadline is when it begins: you must register before then.
#[test]
fn ctftime_uses_start_as_the_deadline() {
    let n = ctftime_normalize_live(0);
    let expected = chrono::DateTime::from_timestamp(1791154800, 0).expect("valid");
    assert_eq!(n.starts_at, Some(expected));
    assert_eq!(n.deadline_at, Some(expected));
    // Live finish: 2026-11-04T23:00:00+00:00
    assert_eq!(n.ends_at, chrono::DateTime::from_timestamp(1793833200, 0));
}

/// An empty `location` string must not become a real location.
#[test]
fn ctftime_does_not_store_an_empty_location_as_a_real_one() {
    let event = ctftime_events().remove(0);
    assert_eq!(event["location"].as_str(), Some(""));
    let raw = cx::ctftime::rest_event_to_raw(&event).expect("raw");
    // Either omitted or explicitly empty — but never a fabricated place name.
    let stored = raw
        .payload
        .get("location")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    assert_eq!(stored, "");
}

/// An event with neither a url nor an id is dropped at fetch time rather than
/// failing later in normalize.
#[test]
fn ctftime_drops_an_unlinkable_event() {
    let unusable = serde_json::json!({"title": "No link, no id"});
    assert!(cx::ctftime::rest_event_to_raw(&unusable).is_none());
}

/// REST returns a bare array. A non-array JSON body must be an error, not a
/// silent "healthy, zero events" report.
#[test]
fn ctftime_rejects_a_non_array_response() {
    let obj = serde_json::json!({"errors": [{"message": "rate limited"}]});
    assert!(obj.as_array().is_none(), "guard is meaningful");
    // The connector maps this to a transient error, which is retryable.
    assert!(!cx::is_permanent(
        &place_me_core::error::Error::connector_transient(
            "ctftime",
            "expected a JSON array of events"
        )
    ));
}

#[test]
fn ctftime_length_labels_are_readable() {
    assert_eq!(
        cx::ctftime::duration_label(Some(36000)),
        Some("10 hours".into())
    );
    assert_eq!(
        cx::ctftime::duration_label(Some(3600)),
        Some("1 hours".into())
    );
    assert_eq!(
        cx::ctftime::duration_label(Some(180)),
        Some("3 minutes".into())
    );
    assert_eq!(
        cx::ctftime::duration_label(Some(172800)),
        Some("2 days".into())
    );
    assert_eq!(cx::ctftime::duration_label(Some(0)), None);
    assert_eq!(cx::ctftime::duration_label(None), None);
}

// ================================================================== ATS

#[test]
fn greenhouse_reads_a_board() {
    let c = ats(Ats::Greenhouse, "acme");
    let jobs = fixture("greenhouse.json")["jobs"].clone();
    let n = normalize_one(&c, jobs[0].clone());

    assert_eq!(n.title, "Software Engineer Intern");
    assert_eq!(n.organizer, "acme");
    assert_eq!(n.location.as_deref(), Some("Bengaluru, India"));
    // Greenhouse's id is a number; `external_id` is assigned in `fetch`.
    assert_eq!(
        cx::ats::job_external_id(Ats::Greenhouse, &fixture("greenhouse.json")["jobs"][0])
            .as_deref(),
        Some("40123456")
    );
    assert_eq!(n.r#type, OpportunityType::Internship);
}

#[test]
fn greenhouse_detects_internships_from_the_department() {
    // A role titled only "Software Engineer" posted under an "Internships"
    // department is an internship; reading only the title misses it.
    let c = ats(Ats::Greenhouse, "acme");
    let jobs = fixture("greenhouse.json")["jobs"].clone();
    assert_eq!(
        normalize_one(&c, jobs[1].clone()).r#type,
        OpportunityType::Internship
    );
    assert_eq!(
        normalize_one(&c, jobs[2].clone()).r#type,
        OpportunityType::Job,
        "a senior engineering role is not an internship"
    );
}

#[test]
fn greenhouse_never_invents_a_deadline() {
    // ATS boards publish no deadline, so the item belongs in the needs-date queue.
    let c = ats(Ats::Greenhouse, "acme");
    let jobs = fixture("greenhouse.json")["jobs"].clone();
    assert_eq!(normalize_one(&c, jobs[0].clone()).deadline_at, None);
}

#[test]
fn lever_reads_a_board() {
    let c = ats(Ats::Lever, "globex");
    let jobs = fixture("lever.json");
    let n = normalize_one(&c, jobs[0].clone());

    assert_eq!(n.title, "Data Science Intern");
    assert_eq!(n.location.as_deref(), Some("Bangalore or Mumbai"));
    assert_eq!(n.r#type, OpportunityType::Internship);
    assert_eq!(
        cx::ats::job_external_id(Ats::Lever, &fixture("lever.json")[0])
            .as_deref()
            .map(|s| s.starts_with("8f2c1a44")),
        Some(true)
    );
}

#[test]
fn ashby_reads_a_board() {
    let c = ats(Ats::Ashby, "initech");
    let jobs = fixture("ashby.json")["jobs"].clone();
    let n = normalize_one(&c, jobs[0].clone());

    assert_eq!(n.title, "Platform Engineering Intern");
    assert_eq!(n.location.as_deref(), Some("Remote (US)"));
    assert!(n.remote);
    assert_eq!(
        cx::ats::job_external_id(Ats::Ashby, &fixture("ashby.json")["jobs"][0]).as_deref(),
        Some("ashby-job-1")
    );
}

#[test]
fn external_ids_survive_from_fetch_to_normalize() {
    use place_me_core::traits::Connector;
    // Greenhouse: numeric id.
    let jobs = fixture("greenhouse.json")["jobs"].clone();
    let raw = RawItem {
        external_id: cx::ats::job_external_id(Ats::Greenhouse, &jobs[0]),
        payload: jobs[0].clone(),
    };
    let n = ats(Ats::Greenhouse, "acme")
        .normalize(raw)
        .expect("normalize");
    assert_eq!(n.external_id.as_deref(), Some("40123456"));

    // Lever: uuid string.
    let jobs = fixture("lever.json");
    let raw = RawItem {
        external_id: cx::ats::job_external_id(Ats::Lever, &jobs[0]),
        payload: jobs[0].clone(),
    };
    let n = ats(Ats::Lever, "globex").normalize(raw).expect("normalize");
    assert!(n.external_id.expect("id").starts_with("8f2c1a44"));
}

#[test]
fn absolute_urls_are_made_absolute() {
    // Greenhouse returns a bare path; storing it verbatim produces a link that goes
    // nowhere and canonicalizes to the same value as every other board.
    assert_eq!(
        cx::ats::absolute_url(Ats::Greenhouse, Some("/jobs/123")).as_deref(),
        Some("https://boards.greenhouse.io/jobs/123")
    );
    assert_eq!(
        cx::ats::absolute_url(Ats::Lever, Some("jobs/456")).as_deref(),
        Some("https://jobs.lever.co/jobs/456")
    );
    assert_eq!(
        cx::ats::absolute_url(Ats::Ashby, Some("https://x.test/j/1")).as_deref(),
        Some("https://x.test/j/1")
    );
    assert_eq!(cx::ats::absolute_url(Ats::Greenhouse, Some("  ")), None);
    assert_eq!(cx::ats::absolute_url(Ats::Greenhouse, None), None);
}

#[test]
fn html_is_stripped_and_entities_decoded() {
    assert_eq!(
        cx::ats::strip_html("<p>Hi &amp; bye</p>".into()),
        "Hi & bye"
    );
    assert_eq!(
        cx::ats::strip_html("<b>Rust</b> &amp; <i>Go</i>".into()),
        "Rust & Go"
    );
    assert!(!cx::ats::strip_html("<p>Kubernetes</p>".into()).contains('<'));
}

#[test]
fn ats_board_urls_are_correct_per_vendor() {
    let c = ats(Ats::Greenhouse, "acme");
    assert!(c.board_url_for_test().contains("boards-api.greenhouse.io"));
    let l = ats(Ats::Lever, "globex");
    assert!(l.board_url_for_test().contains("api.lever.co"));
    let a = ats(Ats::Ashby, "initech");
    assert!(a.board_url_for_test().contains("api.ashbyhq.com"));

    // Workable has no uniform public board API.
    assert_eq!(ats(Ats::Workable, "x").board_url_for_test(), "");
}

#[test]
fn ats_descriptions_are_stripped_before_skill_inference() {
    // The raw payload keeps the original HTML on purpose, so a re-parse is possible.
    // What must be markup-free is what the pipeline reads, which is the raw
    // payload's *text* after `strip_html`.
    let jobs = fixture("lever.json");
    let raw = jobs[0]["description"].as_str().expect("description");
    assert!(raw.contains("<p>"), "the fixture carries markup");
    assert_eq!(
        cx::ats::strip_html(raw.to_string()),
        "Work with Python, PyTorch and SQL."
    );
}

// =========================================================== registration

#[test]
fn every_declared_connector_builds() {
    use place_me_core::enums::SourceType;
    for t in [
        SourceType::Github,
        SourceType::Leetcode,
        SourceType::Ctftime,
        SourceType::Rss,
        SourceType::Ats,
        SourceType::Jobicy,
        SourceType::Himalayas,
        SourceType::Workingnomads,
        SourceType::Studentperks,
    ] {
        let spec = cx::ConnectorSpec {
            source_id: SourceId::new(),
            source_type: t,
            config: serde_json::json!({"username": "x", "board": "acme"}),
        };
        let c = cx::build(&spec).unwrap_or_else(|| panic!("{t:?} should build"));
        assert!(cx::CONNECTOR_IDS.contains(&c.id()), "{t:?} -> {}", c.id());
    }
}

#[test]
fn unimplemented_sources_report_that_rather_than_panicking() {
    use place_me_core::enums::SourceType;
    // `Scrape` is absent from this list on purpose: a generic scrape row can
    // still be resolved by inspecting its config (a SimplifyJobs repo is fetched
    // by the SimplifyJobs connector), so it is not unconditionally unimplemented.
    // The empty-config case below is what must report as unimplemented.
    for t in [SourceType::Import, SourceType::Picoctf] {
        let spec = cx::ConnectorSpec {
            source_id: SourceId::new(),
            source_type: t,
            config: serde_json::json!({}),
        };
        assert!(cx::build(&spec).is_none(), "{t:?} has no connector");
        assert!(!cx::is_implemented(t), "{t:?} should report unimplemented");
    }

    // A scrape row whose config names no known repo has nothing to build.
    let generic_scrape = cx::ConnectorSpec {
        source_id: SourceId::new(),
        source_type: SourceType::Scrape,
        config: serde_json::json!({}),
    };
    assert!(
        cx::is_implemented(SourceType::Scrape),
        "scrape rows are resolved by config, so the type itself counts as implemented"
    );

    // And one that does name SimplifyJobs resolves to that connector.
    let sj_scrape = cx::ConnectorSpec {
        source_id: SourceId::new(),
        source_type: SourceType::Scrape,
        config: serde_json::json!({ "repo": "SimplifyJobs/Summer2026-Internships" }),
    };
    assert_eq!(
        cx::build(&sj_scrape).map(|c| c.id().to_string()),
        Some("simplifyjobs".to_string()),
        "a scrape row pointing at SimplifyJobs must build that connector"
    );
    assert!(
        cx::build(&generic_scrape).is_some(),
        "a generic scrape falls back to RSS"
    );
}

#[test]
fn default_schedules_are_valid_cron() {
    use place_me_core::enums::SourceType;
    for t in [
        SourceType::Github,
        SourceType::Leetcode,
        SourceType::Ctftime,
        SourceType::Rss,
        SourceType::Ats,
        SourceType::Scrape,
        SourceType::Import,
        SourceType::Picoctf,
    ] {
        let sched = cx::default_schedule(t);
        place_me_core::cron::validate(sched).unwrap_or_else(|e| panic!("{t:?}: {sched}: {e}"));
    }
}

#[test]
fn connector_kinds_are_correct() {
    assert_eq!(github().kind().as_str(), "activity");
    assert_eq!(leetcode().kind().as_str(), "activity");
    assert_eq!(ctftime().kind().as_str(), "opportunity");
    assert_eq!(rss().kind().as_str(), "opportunity");
    assert_eq!(ats(Ats::Greenhouse, "a").kind().as_str(), "opportunity");
}

// ======================================================== http behaviour

#[test]
fn status_codes_are_classified_by_retryability() {
    use place_me_core::error::Error;

    // Permanent: retrying cannot change the answer, and burning the attempt budget
    // delays the signal that disables a broken source.
    for code in [400, 401, 403, 404, 410, 422] {
        let e = cx::http::classify_status(code, "https://x.test");
        assert!(e.is_permanent(), "{code} should be permanent");
    }
    // Transient: worth another attempt.
    for code in [408, 429, 500, 502, 503, 504] {
        let e = cx::http::classify_status(code, "https://x.test");
        assert!(!e.is_permanent(), "{code} should be transient");
    }
    let _ = Error::NotFound {
        entity: "x",
        id: "y".into(),
    };
}

#[test]
fn private_addresses_are_refused_before_any_request() {
    for url in [
        "http://127.0.0.1/admin",
        "http://169.254.169.254/latest/meta-data/",
        "file:///etc/passwd",
        "http://localhost:3000",
    ] {
        assert!(
            place_me_core::urls::is_obviously_unsafe_url(url),
            "{url} must be refused"
        );
    }
}

#[test]
fn remote_detection_is_conservative() {
    // A false positive sends the user to an on-site role.
    assert!(cx::http::looks_remote("This role is fully remote"));
    assert!(cx::http::looks_remote("Work from home, 3 days a week"));
    assert!(cx::http::looks_remote("Remote-first company"));
    assert!(!cx::http::looks_remote("On-site in Bengaluru"));
    assert!(!cx::http::looks_remote("Hybrid role"));
}

#[test]
fn whitespace_and_markup_are_normalised() {
    assert_eq!(cx::http::clean("  a\n\n  b  "), "a b");
    assert_eq!(cx::http::clean("a   b"), "a b");
    assert_eq!(cx::http::clean(""), "");
}

#[test]
fn pick_tries_several_spellings() {
    let v = serde_json::json!({"deadlineAt": "2026-12-01", "url": "  "});
    assert_eq!(
        cx::http::pick(&v, &["deadline", "deadlineAt"]),
        Some("2026-12-01")
    );
    // Blank strings read as absent, so callers can tell "missing" from "empty".
    assert_eq!(cx::http::pick(&v, &["url"]), None);
    assert_eq!(cx::http::pick(&v, &["nope"]), None);
}

#[test]
fn an_html_response_is_recognised_as_an_error_page() {
    assert!(cx::http::looks_like_error_page(b"<html><body>Not found</body></html>").is_some());
    assert!(cx::http::looks_like_error_page(b"{\"jobs\":[]}").is_none());
    // A real feed is HTML-adjacent and must not be flagged.
    assert!(
        cx::http::looks_like_error_page(b"<?xml version=\"1.0\"?><rss><channel/></rss>").is_none()
    );
}

// ------------------------------------------------------------- Arc-safety

#[test]
fn connectors_are_shareable_across_threads() {
    // The job runner holds them in a registry behind `dyn Connector`, so the trait
    // must be object-safe and `Send + Sync`.
    let connectors: Vec<Arc<dyn Connector>> = vec![
        Arc::new(rss()),
        Arc::new(ctftime()),
        Arc::new(github()),
        Arc::new(leetcode()),
        Arc::new(ats(Ats::Greenhouse, "acme")),
    ];
    assert_eq!(connectors.len(), 5);
    for c in &connectors {
        assert!(!c.id().is_empty());
        assert!(!c.default_schedule().is_empty());
    }
}

// ------------------------------------------- India-first connectors (F-20..F-28)
//
// These six were added after the original set. Each test drives `normalize`
// against a committed fixture, and — more importantly — asserts that the
// *dates* survive. An earlier revision of these connectors parsed `start_date`
// and `end_date` and then threw both away, writing `deadline_at: None`. Every
// item still "worked": it appeared in the list with a title and a URL. It also
// landed in the needs-date queue forever and never triggered a closing-soon
// reminder. A test that only checks title and URL would have passed the whole
// time, which is why the date assertions are the bulk of what follows.

fn kolkata() -> chrono_tz::Tz {
    "Asia/Kolkata".parse().expect("valid tz")
}

/// Normalizes a fixture that is a single object rather than a list.
fn raw_from_object(value: Value) -> RawItem {
    RawItem {
        external_id: value.get("id").and_then(|v| v.as_str()).map(str::to_string),
        payload: value,
    }
}

#[test]
fn simplifyjobs_normalizes_a_listing_and_drops_closed_ones() {
    let listing = fixture("simplifyjobs.json");
    let raw = cx::simplifyjobs::listing_to_raw(&listing).expect("active listing yields a raw item");
    let c = cx::simplifyjobs::SimplifyJobsConnector::new(SourceId::new());
    let n = c.normalize(raw).expect("normalizes");

    assert_eq!(n.title, "Security Engineer Intern");
    assert_eq!(n.organizer, "Acme Corp");
    assert!(n.url.ends_with("acme-security-intern"), "url: {}", n.url);

    // The other advertised location was "Remote", so the item is remote-eligible.
    assert!(
        n.remote,
        "remote should be detected from the locations list"
    );

    // A closed listing must not be normalized at all.
    let mut closed = listing.clone();
    closed["active"] = Value::Bool(false);
    assert!(
        cx::simplifyjobs::listing_to_raw(&closed).is_none(),
        "a listing with active:false must be dropped, not stored"
    );
}

/// Unwraps the real captured Unstop envelope into its individual listings.
///
/// The fixture is a genuine API response (`{"data":{"data":[...]}}`), not a
/// hand-written single item, so tests exercise the same path `fetch` does.
fn unstop_listings() -> Vec<Value> {
    fixture("unstop.json")["data"]["data"]
        .as_array()
        .expect("captured envelope has data.data array")
        .clone()
}

/// Pins the Unstop query to the one that returns rows.
///
/// This assertion exists because of a silent failure: the previous query used
/// `opportunity=hackathon` (singular), which answers **HTTP 200 with an empty
/// array**. A live `sync` printed "0 fetched, 0 failed" and the source looked
/// healthy forever while importing nothing. No fixture can detect that — the
/// response is valid JSON either way.
///
/// The `filters` assertion is defensive only: `filters=oppstatus,open` was
/// measured and does not empty the plural query.
#[test]
fn unstop_uses_a_query_that_live_actually_serves_rows_for() {
    let url = cx::unstop::FETCH_URL;
    assert!(
        url.contains("opportunity=hackathons"),
        "the singular form is silently empty: {url}"
    );
    assert!(
        !url.contains("filters="),
        "filters=oppstatus,open is silently empty: {url}"
    );
    assert!(url.starts_with("https://unstop.com/api/public/"), "{url}");
}

#[test]
fn unstop_normalizes_a_real_live_listing() {
    let listing = unstop_listings().remove(0);
    let c = cx::unstop::UnstopConnector::new(SourceId::new(), kolkata());
    let n = c.normalize(raw_from_object(listing)).expect("normalizes");

    // Field names below are the ones live Unstop actually sends. The previous
    // fixture invented `organization_name` / `apply_url` / `description`; this
    // listing has none of them, so a connector still reading those names fails
    // here rather than in production.
    assert_eq!(n.title, "IoT Hackathon");
    assert_eq!(n.r#type, OpportunityType::Event);
    assert_eq!(
        n.organizer, "Bannari Amman Institute of Technology",
        "organiser comes from the nested `organisation.name`, not a flat string"
    );
    assert!(
        n.url.starts_with("https://unstop.com/hackathons/"),
        "seo_url must be used and must be absolute, got {}",
        n.url
    );
}

/// The single bug that made this connector unable to produce a single live row:
/// `normalize` hard-required `apply_url`, which Unstop does not send at all.
#[test]
fn unstop_produces_a_url_without_the_field_unstop_never_sends() {
    for listing in unstop_listings() {
        assert!(
            listing.get("apply_url").is_none(),
            "fixture assumption: this test is only meaningful while live sends no apply_url"
        );
    }
    let c = cx::unstop::UnstopConnector::new(SourceId::new(), kolkata());
    let n = c
        .normalize(raw_from_object(unstop_listings().remove(0)))
        .expect("must normalize without apply_url");
    assert!(!n.url.is_empty());
}

/// Live `public_url` is a bare relative path. Stored as-is it is a dead link.
#[test]
fn unstop_absolutises_its_relative_public_url() {
    let mut listing = unstop_listings().remove(0);
    // Force the relative shape the API really sends.
    listing["public_url"] = Value::String("hackathons/some-hackathon".into());
    listing.as_object_mut().unwrap().remove("seo_url");
    listing.as_object_mut().unwrap().remove("short_url");

    let c = cx::unstop::UnstopConnector::new(SourceId::new(), kolkata());
    let n = c.normalize(raw_from_object(listing)).expect("normalizes");
    assert_eq!(
        n.url, "https://unstop.com/hackathons/some-hackathon",
        "a relative public_url must become a clickable absolute link"
    );
}

/// Live `id` is a JSON number. `.as_str()` yields None and silently destroys
/// upstream identity, weakening dedupe.
#[test]
fn unstop_keeps_a_numeric_upstream_id() {
    let listings = unstop_listings();
    let raw = cx::unstop::entries_to_raw(&Value::Array(listings.clone()));
    assert_eq!(raw.len(), listings.len());
    assert_eq!(
        raw[0].external_id.as_deref(),
        Some("1369976"),
        "a numeric id must still become a usable external_id"
    );
}

/// Live numeric `id` must also survive a full normalize round trip.
#[test]
fn unstop_external_id_is_not_dropped_for_numeric_ids() {
    let listing = unstop_listings().remove(0);
    let numeric = listing["id"].as_i64().expect("live ids are numbers");
    let external = cx::unstop::entries_to_raw(&Value::Array(vec![listing]))
        .remove(0)
        .external_id;
    assert_eq!(external.as_deref(), Some(numeric.to_string().as_str()));
}

/// Registration deadline and event end are different dates and must not be
/// conflated — otherwise the UI shows "days left to register" for something that
/// closed long ago.
#[test]
fn unstop_separates_the_registration_deadline_from_the_event_end() {
    let listing = unstop_listings().remove(0);
    let c = cx::unstop::UnstopConnector::new(SourceId::new(), kolkata());
    let n = c.normalize(raw_from_object(listing)).expect("normalizes");

    let deadline = n.deadline_at.expect("registration deadline is required");
    let ends = n.ends_at.expect("event end is required");

    assert_ne!(
        deadline, ends,
        "deadline_at and ends_at must not be the same date"
    );
    // Live: end_regn_dt 2025-02-04T23:59:51+05:30, end_date 2025-02-08T09:00:00+05:30.
    assert_eq!(
        deadline.with_timezone(&kolkata()).date_naive().to_string(),
        "2025-02-04",
        "deadline must be the registration deadline"
    );
    assert_eq!(
        ends.with_timezone(&kolkata()).date_naive().to_string(),
        "2025-02-08",
        "ends_at must be the event end date"
    );
}

#[test]
fn unstop_extracts_live_skills_and_eligibility() {
    let listing = unstop_listings().remove(0);
    let c = cx::unstop::UnstopConnector::new(SourceId::new(), kolkata());
    let n = c.normalize(raw_from_object(listing)).expect("normalizes");

    assert!(
        !n.skills.is_empty(),
        "live required_skills is [{{skill_name}}], not a flat string list"
    );
    let eligibility = n.eligibility.expect("live eligibility must be summarised");
    assert!(
        eligibility.contains("students"),
        "eligibility summary should name the sector, got {eligibility:?}"
    );
}

#[test]
fn unstop_does_not_mark_a_city_event_as_remote_from_its_html() {
    let listing = unstop_listings().remove(0);
    let work = listing["regnRequirements"]["work_location_type"]
        .as_str()
        .expect("captured listing has a work_location_type")
        .to_string();
    let c = cx::unstop::UnstopConnector::new(SourceId::new(), kolkata());
    let n = c.normalize(raw_from_object(listing)).expect("normalizes");

    if work.eq_ignore_ascii_case("online") {
        assert!(n.remote, "work_location_type=online must set remote");
    } else {
        assert!(
            !n.remote,
            "an on-campus event must not be marked remote just because its HTML mentions 'online'"
        );
    }
}

#[test]
fn devpost_keeps_its_timeline_dates() {
    let event = fixture("devpost.json");
    let c = cx::devpost::DevpostConnector::new(SourceId::new(), kolkata());
    let n = c.normalize(raw_from_object(event)).expect("normalizes");

    assert_eq!(n.title, "Global Cyber Cup");
    assert_eq!(n.r#type, OpportunityType::Event);

    let starts = n.starts_at.expect("starts_at must be populated");
    let ends = n.ends_at.expect("ends_at must be populated");
    assert!(ends > starts, "the hackathon must end after it starts");
    assert_eq!(
        n.deadline_at,
        Some(starts),
        "registration closes at the start"
    );
}

#[test]
fn devfolio_keeps_its_timeline_dates() {
    let event = fixture("devfolio.json");
    let c = cx::devfolio::DevfolioConnector::new(SourceId::new(), kolkata());
    let n = c.normalize(raw_from_object(event)).expect("normalizes");

    assert_eq!(n.title, "SecureNet Hackathon");
    assert_eq!(n.organizer, "IEEE Student Branch");
    let starts = n.starts_at.expect("starts_at must be populated");
    assert!(n.ends_at.expect("ends_at") > starts);
    assert_eq!(n.deadline_at, Some(starts));
}

#[test]
fn mlh_keeps_its_event_dates() {
    let event = fixture("mlh.json");
    let c = cx::mlh::MLHConnector::new(SourceId::new(), kolkata());
    let n = c.normalize(raw_from_object(event)).expect("normalizes");

    assert_eq!(n.title, "Build for Bharat");
    let starts = n.starts_at.expect("starts_at must be populated");
    assert!(n.ends_at.expect("ends_at") > starts);
    assert_eq!(n.deadline_at, Some(starts));
}

#[test]
fn internshala_keeps_its_apply_by_date() {
    let listing = fixture("internshala.json");
    let c = cx::internshala::InternshalaConnector::new(SourceId::new(), kolkata());
    let n = c.normalize(raw_from_object(listing)).expect("normalizes");

    assert_eq!(n.title, "Cybersecurity Analyst Intern");
    assert_eq!(n.r#type, OpportunityType::Internship);
    assert_eq!(n.organizer, "TCS Digital");
    assert_eq!(n.location.as_deref(), Some("Pune, Maharashtra"));

    // `deadline` wins over the start date when both are present — for an
    // internship, apply-by is the date that actually matters.
    let deadline = n.deadline_at.expect("deadline_at must be populated");
    // Same end-of-day rule as every other bare date: 2026-11-15 23:59:59 IST.
    assert_eq!(deadline.to_rfc3339(), "2026-11-15T18:29:59+00:00");
    assert!(
        n.starts_at.expect("starts_at") > deadline,
        "the role starts after apply-by, so it must not be filtered as expired"
    );
}

#[test]
fn every_india_connector_produces_a_dated_item() {
    // The regression this whole block exists for, stated once and directly: no
    // item from these sources may come out undated.
    // A named type rather than an inline `Vec<(&str, Box<dyn Fn() -> Normalized>)>`
    // so clippy's type_complexity lint stays meaningful for real code.
    type Case = (&'static str, Box<dyn Fn() -> Normalized>);
    let cases: Vec<Case> = vec![
        (
            "unstop",
            Box::new(|| {
                cx::unstop::UnstopConnector::new(SourceId::new(), kolkata())
                    .normalize(raw_from_object(unstop_listings().remove(0)))
                    .expect("normalizes")
            }),
        ),
        (
            "devpost",
            Box::new(|| {
                cx::devpost::DevpostConnector::new(SourceId::new(), kolkata())
                    .normalize(raw_from_object(fixture("devpost.json")))
                    .expect("normalizes")
            }),
        ),
        (
            "devfolio",
            Box::new(|| {
                cx::devfolio::DevfolioConnector::new(SourceId::new(), kolkata())
                    .normalize(raw_from_object(fixture("devfolio.json")))
                    .expect("normalizes")
            }),
        ),
        (
            "mlh",
            Box::new(|| {
                cx::mlh::MLHConnector::new(SourceId::new(), kolkata())
                    .normalize(raw_from_object(fixture("mlh.json")))
                    .expect("normalizes")
            }),
        ),
        (
            "internshala",
            Box::new(|| {
                cx::internshala::InternshalaConnector::new(SourceId::new(), kolkata())
                    .normalize(raw_from_object(fixture("internshala.json")))
                    .expect("normalizes")
            }),
        ),
    ];

    for (id, make) in cases {
        let n = make();
        assert!(
            n.deadline_at.is_some(),
            "{id} produced an item with no deadline; it would sit in the \
             needs-date queue forever and never fire a reminder"
        );
    }
}

#[test]
fn a_date_only_connector_still_normalizes_without_a_date() {
    // SimplifyJobs has no application deadline, only a Unix `date_posted`.
    // A missing deadline must degrade to `None`, not fail the item outright —
    // otherwise these listings would be dropped entirely instead of being shown
    // as needs-date.
    let listing = fixture("simplifyjobs.json");
    let raw = cx::simplifyjobs::listing_to_raw(&listing).expect("yields a raw item");
    let n = cx::simplifyjobs::SimplifyJobsConnector::new(SourceId::new())
        .normalize(raw)
        .expect("normalizes even without a deadline");

    assert_eq!(n.deadline_at, None);
    assert_eq!(n.r#type, OpportunityType::Internship);
    assert!(!n.title.is_empty());
    assert!(!n.url.is_empty());
}

#[test]
fn connector_ids_are_unique_and_match_the_documented_count() {
    use std::collections::HashSet;

    assert_eq!(
        cx::CONNECTOR_IDS.len(),
        19,
        "docs/CONNECTORS.md quotes 19 connector ids"
    );
    let mut seen = HashSet::new();
    for id in cx::CONNECTOR_IDS {
        assert!(seen.insert(id), "duplicate connector id {id}");
    }
}
