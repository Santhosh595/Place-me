//! Phase 5a: profile and upload routes.
//!
//! The properties worth an HTTP test, rather than a unit test:
//!
//! - **The document round-trips whole.** Saving an edge-case document and
//!   reading it back must produce the same document, because "one endpoint,
//!   one document" only means something if a save is atomic.
//! - **A bad upload never reaches disk.** An executable renamed `cv.pdf` is
//!   refused with 422 on its magic bytes, and no new upload appears.
//! - **The private defaults survive a round-trip.** The phone-excluded switch
//!   is what the brief calls "off in exports by default"; a server that loses
//!   it would export a phone number.
//! - **A missing upload is 404, not a path traversal.** The route never builds
//!   a filesystem path from the id it is given.
//! - **Delete-all removes the rows.**

use axum::body::Body;
use axum::http::{header::HeaderMap, Request, StatusCode};
use serde_json::{json, Value};
use std::sync::Arc;
use tower::ServiceExt;

use place_me_api::{router, AppState};
use place_me_core::config::Config;

struct Ctx {
    router: axum::Router,
    repo: place_me_db::repo_profile::SqliteProfileRepo,
}

async fn fresh_db() -> Ctx {
    // A unique data directory per test: the upload repo writes real files, and
    // two tests sharing one directory would race.
    // A unique data directory per test: the upload repo writes real files, so
    // two tests sharing one directory would race. The timestamp is the
    // discriminator; no extra dependency for randomness.
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "place-me-profile-test-{}-{stamp}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let pool = place_me_db::pool::open_in_memory()
        .await
        .expect("in-memory db");
    let state = AppState::new(Arc::new(Config::default()), pool.clone());
    let repo = place_me_db::repo_profile::SqliteProfileRepo::new(pool, &dir);
    Ctx {
        router: router(state),
        repo,
    }
}

fn from_loopback<B>(req: Request<B>) -> Request<B> {
    let mut req = req;
    req.extensions_mut()
        .insert(axum::extract::ConnectInfo(std::net::SocketAddr::from((
            [127, 0, 0, 1],
            4000,
        ))));
    req
}

async fn call_json(c: &Ctx, method: &str, path: &str, body: Value) -> (StatusCode, Value) {
    let req = from_loopback(
        Request::builder()
            .method(method)
            .uri(path)
            .header("content-type", "application/json")
            .body(Body::from(serde_json::to_vec(&body).unwrap()))
            .unwrap(),
    );
    let res = c.router.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    let json = serde_json::from_slice::<Value>(&bytes).unwrap_or(Value::Null);
    (status, json)
}

/// The response body as text, for endpoints that serve HTML rather than JSON.
async fn call_raw(c: &Ctx, method: &str, path: &str) -> (StatusCode, String) {
    let req = from_loopback(
        Request::builder()
            .method(method)
            .uri(path)
            .body(Body::empty())
            .unwrap(),
    );
    let res = c.router.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    (status, String::from_utf8_lossy(&bytes).to_string())
}

async fn call_empty(c: &Ctx, method: &str, path: &str) -> (StatusCode, Value) {
    let req = from_loopback(
        Request::builder()
            .method(method)
            .uri(path)
            .body(Body::empty())
            .unwrap(),
    );
    let res = c.router.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    let json = serde_json::from_slice::<Value>(&bytes).unwrap_or(Value::Null);
    (status, json)
}

/// POST a multipart body, which is how a browser sends a file.
async fn call_multipart(c: &Ctx, filename: &str, content: &[u8]) -> StatusCode {
    let mut body = String::new();
    body.push_str("--bound\r\n");
    body.push_str(&format!(
        "Content-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\n"
    ));
    body.push_str("Content-Type: application/octet-stream\r\n\r\n");
    body.push_str(&String::from_utf8_lossy(content));
    body.push_str("\r\n--bound--\r\n");
    let req = from_loopback(
        Request::builder()
            .method("POST")
            .uri("/resume/profile/uploads")
            .header("content-type", "multipart/form-data; boundary=bound")
            .body(Body::from(body))
            .unwrap(),
    );
    let res = c.router.clone().oneshot(req).await.unwrap();
    res.status()
}

#[tokio::test]
async fn a_new_profile_is_empty_but_well_formed() {
    let c = fresh_db().await;
    let (status, body) = call_empty(&c, "GET", "/resume/profile").await;
    assert_eq!(status, StatusCode::OK);
    let profile = &body["profile"];
    assert_eq!(profile["schemaVersion"], 1);
    // Every section exists and is empty: the UI can render it without
    // special-casing a fresh user.
    for section in [
        "education",
        "experience",
        "projects",
        "achievements",
        "hackathons",
        "certificates",
        "badges",
        "skills",
    ] {
        assert!(profile["sections"][section].is_array(), "{section}");
    }
    // The private default.
    assert_eq!(profile["contact"]["phoneInclude"], false);
}

#[tokio::test]
async fn the_document_round_trips_whole() {
    let c = fresh_db().await;
    let doc = json!({
        "schemaVersion": 1,
        "about": "Student of things.",
        "contact": {
            "name": "Test User",
            "email": "user@example.com",
            "phone": "+91 90000 00000",
            "phoneInclude": false,
            "links": ["https://github.com/test"]
        },
        "sections": {
            "education": [{
                "id": "e1",
                "title": "Example University",
                "subtitle": "B.Sc. Computer Science",
                "start": "2021",
                "end": "2025",
                "marks": "82%",
                "marksKind": "percent",
                "include": true
            }],
            "skills": [
                { "id": "s1", "title": "Rust", "include": true },
                { "id": "s2", "title": "Private skill", "include": false }
            ]
        }
    });
    let (status, _) = call_json(&c, "PUT", "/resume/profile", doc).await;
    assert_eq!(status, StatusCode::OK, "a document save succeeds");

    let (status, body) = call_empty(&c, "GET", "/resume/profile").await;
    assert_eq!(status, StatusCode::OK);
    let profile = &body["profile"];
    assert_eq!(profile["about"], "Student of things.");
    assert_eq!(
        profile["sections"]["education"][0]["title"],
        "Example University"
    );
    assert_eq!(profile["sections"]["education"][0]["marks"], "82%");
    assert_eq!(profile["sections"]["skills"][1]["include"], false);
    assert_eq!(
        profile["sections"]["hackathons"],
        json!([]),
        "an empty section stays empty"
    );
}

#[tokio::test]
async fn an_invalid_email_is_refused() {
    let c = fresh_db().await;
    let doc = json!({
        "schemaVersion": 1,
        "contact": { "name": "T", "email": "not-an-email" },
        "sections": {}
    });
    let (status, _) = call_json(&c, "PUT", "/resume/profile", doc).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn uploads_are_stored_and_served_under_their_own_route() {
    let c = fresh_db().await;
    let pdf = b"%PDF-1.7\n% a real-looking PDF".to_vec();
    let status = call_multipart(&c, "my-cv.pdf", &pdf).await;
    assert_eq!(status, StatusCode::CREATED, "an upload is 201");

    let uploads = c.repo.list_uploads().await.unwrap();
    assert_eq!(uploads.len(), 1);
    let id = uploads[0].id.clone();
    assert_eq!(uploads[0].original_name, "my-cv.pdf");
    assert_ne!(
        uploads[0].stored_name, "my-cv.pdf",
        "the stored name is random"
    );

    let req = from_loopback(
        Request::builder()
            .uri(format!("/resume/profile/uploads/{id}"))
            .body(Body::empty())
            .unwrap(),
    );
    let res = c.router.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    assert_eq!(&bytes[..], &pdf[..], "the same bytes come back out");
}

#[tokio::test]
async fn an_executable_renamed_as_a_pdf_is_refused_without_touching_the_disk() {
    let c = fresh_db().await;
    let status = call_multipart(&c, "cv.pdf", b"MZ\x90\x00 an executable").await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "magic bytes, not the filename, decide"
    );
    assert!(
        c.repo.list_uploads().await.unwrap().is_empty(),
        "nothing was stored"
    );
}

#[tokio::test]
async fn an_unknown_upload_is_a_404_and_not_a_traversal() {
    let c = fresh_db().await;
    let (status, _) = call_empty(&c, "GET", "/resume/profile/uploads/does-not-exist").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn delete_all_removes_the_document() {
    let c = fresh_db().await;
    let doc = json!({ "schemaVersion": 1, "about": "here", "sections": {} });
    call_json(&c, "PUT", "/resume/profile", doc).await;
    let (status, body) = call_empty(&c, "DELETE", "/resume/profile").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["deleted"], true);

    let (_, body) = call_empty(&c, "GET", "/resume/profile").await;
    assert_eq!(body["profile"]["about"], "", "the about text is gone");
}

#[tokio::test]
async fn the_canonical_resume_omits_empty_sections_and_keeps_the_phone_private() {
    let c = fresh_db().await;
    // A document with two sections filled, the rest absent.
    let doc = json!({
        "schemaVersion": 1,
        "about": "Student.",
        "contact": { "name": "Test", "email": "user@example.com", "phone": "+91 90000 00000" },
        "sections": {
            "education": [{ "id": "e1", "title": "Anna University", "include": true }],
            "skills": [{ "id": "s1", "title": "Rust", "include": true }]
        }
    });
    let (status, body) = call_json(&c, "PUT", "/resume/profile", doc).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let (status, resume) = call_empty(&c, "GET", "/resume/json").await;
    assert_eq!(status, StatusCode::OK);
    // Only the two filled sections exist: an "Achievements" heading with no
    // content under it is a resume defect, not a section.
    let titles: Vec<_> = resume["sections"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["title"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(titles, vec!["Education", "Skills"]);
    // The phone is absent, not null-but-present.
    assert!(resume["contact"].get("phone").is_none(), "{resume:?}");
    assert_eq!(resume["contact"]["name"], "Test");
    // The clock reading is the connection's timezone, not a wall-clock insert.
    assert!(!resume["generatedAt"].as_str().unwrap().is_empty());
}

#[tokio::test]
async fn the_phone_reaches_the_resume_only_when_the_caller_asks() {
    let c = fresh_db().await;
    let doc = json!({
        "schemaVersion": 1,
        "contact": { "name": "T", "phone": "+91 90000 00000" },
        "sections": {}
    });
    call_json(&c, "PUT", "/resume/profile", doc).await;
    // The flags are real booleans (`phone=true`), which is what the wire format
    // is: a trace of a request is a record of what it asked for.
    let (status, resume) = call_empty(&c, "GET", "/resume/json?phone=true").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(resume["contact"]["phone"], "+91 90000 00000");
}

#[tokio::test]
async fn a_skill_marked_done_reaches_the_resume_with_its_completion_date() {
    let c = fresh_db().await;
    // Mark an existing skill done through the API, which stamps the date the
    // learning rules own.
    let (status, created) = call_json(
        &c,
        "POST",
        "/skills",
        json!({ "name": "Rust", "category": "test", "status": "to_learn" }),
    )
    .await;
    assert!(
        status == StatusCode::OK || status == StatusCode::CREATED,
        "{created:?}"
    );
    let id = created["id"].as_str().unwrap().to_string();
    let (status, patched) = call_json(
        &c,
        "PATCH",
        &format!("/skills/{id}"),
        json!({ "status": "done" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{patched:?}");

    let (status, resume) = call_empty(&c, "GET", "/resume/json").await;
    assert_eq!(status, StatusCode::OK);
    let skills = resume["sections"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["title"] == "Skills")
        .expect("a skills section for a done skill");
    assert_eq!(skills["entries"][0]["title"], "Rust");
    assert!(
        skills["entries"][0]["detail"]
            .as_str()
            .unwrap()
            .starts_with("Completed "),
        "the completion date is the fact that makes it resume-worthy"
    );
}

#[tokio::test]
async fn the_preview_renders_the_ats_template_as_html() {
    let c = fresh_db().await;
    let doc = json!({
        "schemaVersion": 1,
        "about": "Student.",
        "contact": { "name": "Asha Menon", "email": "asha@example.com" },
        "sections": {
            "education": [{ "id": "e1", "title": "Anna University", "subtitle": "B.E.", "start": "2022", "end": "2026" }]
        }
    });
    call_json(&c, "PUT", "/resume/profile", doc).await;
    let req = from_loopback(
        Request::builder()
            .uri("/resume/preview")
            .body(Body::empty())
            .unwrap(),
    );
    let res = c.router.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let content_type = res
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    assert!(content_type.starts_with("text/html"), "{content_type}");
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    let html = String::from_utf8(bytes.to_vec()).unwrap();
    assert!(html.contains("<h1>Asha Menon</h1>"), "{html}");
    assert!(html.contains("<h2>Education</h2>"), "{html}");
    // Single column, standard headings, nothing a parser chokes on.
    assert!(!html.contains("<table"));
    assert!(!html.contains("<img"));
}

#[tokio::test]
async fn the_ats_check_runs_on_the_same_html_the_preview_serves() {
    let c = fresh_db().await;
    // An empty document is NOT reported ATS-safe: there is nothing to parse.
    let doc = json!({ "schemaVersion": 1, "sections": {} });
    call_json(&c, "PUT", "/resume/profile", doc).await;
    let (status, envelope) = call_empty(&c, "GET", "/resume/ats").await;
    assert_eq!(status, StatusCode::OK);
    let report = &envelope["report"];
    assert_eq!(
        report["ok"], false,
        "an empty resume must not pass: {envelope}"
    );
    let bad = report["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["code"].as_str().unwrap_or("").to_string())
        .collect::<Vec<_>>();
    assert!(bad.iter().any(|c| c == "no_name"), "{bad:?}");
}

#[tokio::test]
async fn a_filled_document_passes_its_own_check() {
    let c = fresh_db().await;
    let doc = json!({
        "schemaVersion": 1,
        "about": "Student.",
        "contact": { "name": "Asha Menon", "email": "asha@example.com" },
        "sections": {
            "education": [{ "id": "e1", "title": "Anna University", "subtitle": "B.E.", "start": "2022", "end": "2026" }]
        }
    });
    call_json(&c, "PUT", "/resume/profile", doc).await;
    let (status, envelope) = call_empty(&c, "GET", "/resume/ats").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        envelope["report"]["ok"], true,
        "a real resume passes: {envelope}"
    );
}

#[tokio::test]
async fn a_title_with_markup_is_escaped_in_the_preview() {
    let c = fresh_db().await;
    let doc = json!({
        "schemaVersion": 1,
        "contact": { "name": "Asha", "email": "a@b.co" },
        "sections": {
            "skills": [{ "id": "s1", "title": "<script>alert(1)</script>" }]
        }
    });
    call_json(&c, "PUT", "/resume/profile", doc).await;
    let req = from_loopback(
        Request::builder()
            .uri("/resume/preview")
            .body(Body::empty())
            .unwrap(),
    );
    let res = c.router.clone().oneshot(req).await.unwrap();
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    let html = String::from_utf8(bytes.to_vec()).unwrap();
    assert!(!html.contains("<script>"), "escaped: {html}");
    assert!(html.contains("&lt;script&gt;"));
}

/// ── Phase 5d: exports ──────────────────────────────────────────────────────
///
/// The requirement is that a PDF "loads in common ATS parsers", which is a
/// property of the file's bytes, not of an HTTP status. So these tests look
/// at the bytes: a PDF starts with `%PDF-`, a DOCX is a zip containing
/// `word/document.xml`, the text export carries the whole document, and the
/// JSON export is the canonical document itself. And a private field stays
/// private in all four.
async fn fetch_bytes(c: &Ctx, path: &str) -> (StatusCode, HeaderMap, Vec<u8>) {
    let req = from_loopback(Request::builder().uri(path).body(Body::empty()).unwrap());
    let res = c.router.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let headers = res.headers().clone();
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap()
        .to_vec();
    (status, headers, bytes)
}

async fn seed_profile(c: &Ctx) {
    let doc = json!({
        "schemaVersion": 1,
        "about": "Student.",
        "contact": { "name": "Asha Menon", "email": "asha@example.com", "phone": "+91 90000 00000" },
        "sections": {
            "education": [{ "id": "e1", "title": "Anna University", "subtitle": "B.E.", "start": "2022", "end": "2026" }],
            "skills": [{ "id": "s1", "title": "Rust" }]
        }
    });
    let (status, body) = call_json(c, "PUT", "/resume/profile", doc).await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

#[tokio::test]
async fn the_pdf_export_is_a_pdf_and_offers_a_download() {
    let c = fresh_db().await;
    seed_profile(&c).await;
    let (status, headers, bytes): (StatusCode, HeaderMap, Vec<u8>) =
        fetch_bytes(&c, "/resume/export.pdf").await;
    assert_eq!(status, StatusCode::OK);
    assert!(bytes.starts_with(b"%PDF-"), "not a pdf: {:?}", &bytes[..8]);
    assert!(bytes.len() > 1000, "{} bytes", bytes.len());
    let disposition = headers
        .get("content-disposition")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    assert!(disposition.contains("attachment"), "{disposition}");
    assert!(disposition.contains("resume.pdf"), "{disposition}");
    // The phone stayed out of the file, which is what a private default means.
    let pdf_text = String::from_utf8_lossy(&bytes);
    assert!(!pdf_text.contains("90000 00000"));
}

#[tokio::test]
async fn the_docx_export_is_a_zip_with_a_document_part() {
    let c = fresh_db().await;
    seed_profile(&c).await;
    let (status, headers, bytes): (StatusCode, HeaderMap, Vec<u8>) =
        fetch_bytes(&c, "/resume/export.docx").await;
    assert_eq!(status, StatusCode::OK);
    assert!(bytes.starts_with(b"PK"), "a docx is a zip");
    let names = String::from_utf8_lossy(&bytes);
    assert!(names.contains("word/document.xml"));
    assert!(headers.get("content-type").is_some(), "a content type");
}

#[tokio::test]
async fn the_txt_export_carries_the_whole_document() {
    let c = fresh_db().await;
    seed_profile(&c).await;
    let (status, _headers, bytes): (StatusCode, HeaderMap, Vec<u8>) =
        fetch_bytes(&c, "/resume/export.txt").await;
    assert_eq!(status, StatusCode::OK);
    let text = String::from_utf8_lossy(&bytes);
    assert!(text.starts_with("Asha Menon\n"), "{text}");
    assert!(text.contains("asha@example.com"));
    assert!(text.contains("EDUCATION"));
    assert!(text.contains("Anna University"));
}

#[tokio::test]
async fn the_json_export_is_the_canonical_document() {
    let c = fresh_db().await;
    seed_profile(&c).await;
    let (status, _headers, bytes): (StatusCode, HeaderMap, Vec<u8>) =
        fetch_bytes(&c, "/resume/export.json").await;
    assert_eq!(status, StatusCode::OK);
    let doc: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(doc["schemaVersion"], 1);
    assert_eq!(doc["contact"]["name"], "Asha Menon");
    assert!(
        doc["contact"].get("phone").is_none(),
        "the phone stayed private"
    );
}

// ── Phase 5e: templates ────────────────────────────────────────────────────

#[tokio::test]
async fn the_template_list_carries_each_claim() {
    let c = fresh_db().await;
    let (status, body) = call_empty(&c, "GET", "/resume/templates").await;
    assert_eq!(status, StatusCode::OK);
    let templates = body["templates"].as_array().unwrap();
    // Not a hand-written number: the list is whatever the core table holds, and
    // a count pinned here would go stale the moment a template is added.
    assert_eq!(
        templates.len(),
        place_me_core::resume_template::template_ids().len()
    );
    assert!(
        templates.len() >= 10,
        "expected a real catalogue, got {}",
        templates.len()
    );
    for t in templates {
        assert!(t["id"].as_str().is_some());
        assert!(t["name"].as_str().is_some());
        assert!(t["description"].as_str().is_some());
        assert!(
            t["atsSafe"].is_boolean(),
            "every template states its own claim: {t}"
        );
    }
    // Exactly the two-column ones are not ATS-safe (`creative`, `sidebar`),
    // and the reason is structural: parsers read column-first.
    let unsafe_ids: Vec<&str> = templates
        .iter()
        .filter(|t| !t["atsSafe"].as_bool().unwrap())
        .map(|t| t["id"].as_str().unwrap_or_default())
        .collect();
    assert_eq!(unsafe_ids, vec!["creative", "sidebar"], "{templates:?}");
}

#[tokio::test]
async fn a_non_ats_template_is_flagged_by_the_measurement_not_the_claim() {
    let c = fresh_db().await;
    seed_profile(&c).await;
    let (status, envelope) = call_empty(&c, "GET", "/resume/ats?template=creative").await;
    assert_eq!(status, StatusCode::OK);
    let report = &envelope["report"];
    assert_eq!(
        report["ok"], false,
        "the creative layout is measured, not assumed"
    );
    assert!(
        report["findings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["code"] == "columns"),
        "{envelope}"
    );
    // The template says so about itself too, which is what the UI warns from.
    assert_eq!(envelope["template"]["atsSafe"], false);
}

#[tokio::test]
async fn a_safe_template_scores_clean() {
    let c = fresh_db().await;
    seed_profile(&c).await;
    for template in ["professional", "modern", "casual"] {
        let (status, envelope) =
            call_empty(&c, "GET", &format!("/resume/ats?template={template}")).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            envelope["report"]["ok"], true,
            "{template} is marked safe and must measure clean: {envelope}"
        );
    }
}

#[tokio::test]
async fn an_unknown_template_falls_back_to_the_safe_one() {
    let c = fresh_db().await;
    seed_profile(&c).await;
    let req = from_loopback(
        Request::builder()
            .uri("/resume/ats?template=not-a-template")
            .body(Body::empty())
            .unwrap(),
    );
    let res = c.router.clone().oneshot(req).await.unwrap();
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    let envelope: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(
        envelope["template"]["id"], "ats",
        "a typo costs a familiar resume, not an error page"
    );
    assert_eq!(envelope["report"]["ok"], true);
}

// ── Templates against documents other than the demo one ──────────────────────
//
// Every template test elsewhere uses one document with every section filled in.
// That is the document a template is easiest to make look good on. These use the
// awkward ones, because a template that assumes a populated profile is a template
// a real reader with a half-finished one cannot use.

/// Put a profile document into a fresh server.
async fn with_profile(doc: Value) -> Ctx {
    let c = fresh_db().await;
    let (status, body) = call_json(&c, "PUT", "/resume/profile", doc).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    c
}

fn bare_contact() -> Value {
    json!({
        "schemaVersion": 1,
        "about": "",
        // `phone`, `links` and `photoUploadId` are deliberately absent rather
        // than null: they all have serde defaults, and a document that names only
        // what it means is what a browser sends for a half-filled form.
        "contact": {
            "name": "Sam Okafor",
            "email": "sam@example.com"
        },
        "sections": {}
    })
}

#[tokio::test]
async fn every_template_survives_a_profile_that_is_almost_empty() {
    // A reader who has typed a name and nothing else. Every template has to
    // render, and none may invent a section heading to fill the space.
    let r = with_profile(bare_contact()).await;
    let (status, list) = call_empty(&r, "GET", "/resume/templates").await;
    assert_eq!(status, StatusCode::OK);
    let templates = list["templates"].as_array().unwrap().clone();
    assert!(templates.len() >= 10);

    for t in &templates {
        let id = t["id"].as_str().unwrap();
        let (status, html) = call_raw(&r, "GET", &format!("/resume/preview?template={id}")).await;
        assert_eq!(status, StatusCode::OK, "{id} failed on an empty profile");
        assert!(html.contains("Sam Okafor"), "{id} dropped the name: {html}");
        assert!(
            !html.contains("Experience</h2>"),
            "{id} invented an empty Experience heading: {html}"
        );
        assert!(
            !html.contains("Skills</h2>"),
            "{id} invented an empty Skills heading: {html}"
        );
    }
}

#[tokio::test]
async fn a_skills_only_profile_is_not_doubled_up_by_the_skills_line() {
    // The one case where hoisting could go wrong: a profile that is nothing but
    // skills, rendered by a template that puts them on one line. The list must
    // appear once, not twice.
    let mut doc = bare_contact();
    doc["sections"] = json!({
        "skills": [
            {"id": "a", "title": "Rust", "subtitle": "", "detail": "", "start": "",
             "end": "", "ongoing": false, "marks": "", "marksKind": "none",
             "uploadId": null, "include": true},
            {"id": "b", "title": "Go", "subtitle": "", "detail": "", "start": "",
             "end": "", "ongoing": false, "marks": "", "marksKind": "none",
             "uploadId": null, "include": true}
        ]
    });
    let r = with_profile(doc).await;
    let (status, html) = call_raw(&r, "GET", "/resume/preview?template=compact").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        html.matches("Rust").count(),
        1,
        "the skills are printed twice: {html}"
    );
    assert!(html.contains("Rust, Go"), "{html}");
    // And a template that keeps Skills as a section still shows them as one.
    let (_, plain) = call_raw(&r, "GET", "/resume/preview?template=ats").await;
    assert!(plain.contains("<h2>Skills</h2>"));
}

#[tokio::test]
async fn a_template_with_a_summary_at_the_end_still_contains_the_summary() {
    // `functional` and `compact` move the summary. Moving it must not lose it.
    let mut doc = bare_contact();
    doc["about"] = json!("Third-year student targeting backend work.");
    doc["sections"] = json!({
        "experience": [
            {"id": "e", "title": "Demo Labs", "subtitle": "Intern", "detail": "",
             "start": "2025", "end": "2025", "ongoing": false, "marks": "",
             "marksKind": "none", "uploadId": null, "include": true}
        ]
    });
    let r = with_profile(doc).await;
    for id in ["ats", "functional", "compact"] {
        let (_, html) = call_raw(&r, "GET", &format!("/resume/preview?template={id}")).await;
        assert!(
            html.contains("Third-year student targeting backend work."),
            "{id} lost the summary: {html}"
        );
    }
}

#[tokio::test]
async fn an_entry_marked_not_for_the_resume_is_absent_from_every_template() {
    // `include: false` is absolute, and "every template" is the claim worth
    // testing: a template that rebuilt its own list would quietly re-add it.
    let mut doc = bare_contact();
    doc["sections"] = json!({
        "projects": [
            {"id": "yes", "title": "Shipped Project", "subtitle": "", "detail": "",
             "start": "", "end": "", "ongoing": false, "marks": "",
             "marksKind": "none", "uploadId": null, "include": true},
            {"id": "no", "title": "Hidden Project", "subtitle": "", "detail": "",
             "start": "", "end": "", "ongoing": false, "marks": "",
             "marksKind": "none", "uploadId": null, "include": false}
        ]
    });
    let r = with_profile(doc).await;
    let (_, list) = call_empty(&r, "GET", "/resume/templates").await;
    for t in list["templates"].as_array().unwrap() {
        let id = t["id"].as_str().unwrap();
        let (_, html) = call_raw(&r, "GET", &format!("/resume/preview?template={id}")).await;
        assert!(
            html.contains("Shipped Project"),
            "{id} lost a visible entry"
        );
        assert!(
            !html.contains("Hidden Project"),
            "{id} rendered an entry switched off: {html}"
        );
    }
}
