//! College records over HTTP.
//!
//! The properties that matter:
//! - an upload becomes a workspace source document and a parsed record;
//! - the fields and subject rows come from the document, not from a fixture;
//! - an edit keeps the parsed value and marks the field corrected;
//! - adding to the resume is explicit and repeatable without duplicates.

use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;
use tower::ServiceExt;

use career_os_api::{router, AppState};
use career_os_core::config::Config;

fn temp_dir() -> PathBuf {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("career-os-college-test-{stamp}"));
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

async fn fresh() -> axum::Router {
    let config = Config {
        data_dir: Some(temp_dir()),
        ..Config::default()
    };
    let pool = career_os_db::pool::open_in_memory()
        .await
        .expect("in-memory db");
    router(AppState::new(Arc::new(config), pool))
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

/// A real single-page PDF with a correct xref. The transcript table needs its
/// spacing, so the text is written with multiple spaces and read with
/// `pdftotext -layout`.
fn transcript_pdf() -> Vec<u8> {
    let lines = [
        "Example Institute of Technology",
        "Department of Computer Science",
        "Programme: B.Tech Computer Science",
        "Semester: 4",
        "Academic Year: 2024-2025",
        "Roll No: CS22-1042",
        "Batch: 2022-2026",
        "CGPA: 8.74",
        "SGPA: 8.61",
        "Backlogs: 0",
        "Overall Attendance: 86.5%",
        "Code    Subject                Attendance   Internal   External   Total   Max   Grade   Credits",
        "CS401   Operating Systems      88           24         62         86      100   A       4",
        "CS402   Database Systems       84           22         58         80      100   B+      3",
        "CS403   Computer Networks      91           25         65         90      100   A       3",
    ];
    let mut objs: Vec<Vec<u8>> = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R \
         /Resources << /Font << /F1 5 0 R >> >> >>"
            .to_vec(),
    ];
    let mut content = b"BT /F1 10 Tf 36 750 Td 14 TL\n".to_vec();
    for line in lines {
        let esc = line
            .replace('\\', "\\\\")
            .replace('(', "\\(")
            .replace(')', "\\)");
        content.extend_from_slice(format!("({esc}) Tj T*\n").as_bytes());
    }
    content.extend_from_slice(b"ET");
    objs.push(
        format!("<< /Length {} >>\nstream\n", content.len())
            .into_bytes()
            .into_iter()
            .chain(content)
            .chain(b"\nendstream".to_vec())
            .collect(),
    );
    objs.push(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec());

    let mut out: Vec<u8> = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (i, obj) in objs.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
        out.extend_from_slice(obj);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref_at = out.len();
    let size = objs.len() + 1;
    out.extend_from_slice(format!("xref\n0 {size}\n0000000000 65535 f \n").as_bytes());
    for off in &offsets {
        out.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!("trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{xref_at}\n%%EOF\n")
            .as_bytes(),
    );
    out
}

fn multipart(filename: &str, bytes: &[u8]) -> Vec<u8> {
    let mut body = Vec::new();
    body.extend_from_slice(
        b"--BOUND\r\nContent-Disposition: form-data; name=\"file\"; filename=\"",
    );
    body.extend_from_slice(filename.as_bytes());
    body.extend_from_slice(b"\"\r\nContent-Type: application/pdf\r\n\r\n");
    body.extend_from_slice(bytes);
    body.extend_from_slice(b"\r\n--BOUND--\r\n");
    body
}

async fn upload(router: &axum::Router, bytes: Vec<u8>) -> (StatusCode, Value) {
    let req = from_loopback(
        Request::builder()
            .method("POST")
            .uri("/college/records/extract")
            .header(header::CONTENT_TYPE, "multipart/form-data; boundary=BOUND")
            .body(Body::from(bytes))
            .expect("request"),
    );
    let res = router.clone().oneshot(req).await.expect("router");
    let status = res.status();
    let raw = axum::body::to_bytes(res.into_body(), 4 * 1024 * 1024)
        .await
        .expect("body");
    (status, serde_json::from_slice(&raw).unwrap_or(Value::Null))
}

async fn call(
    router: &axum::Router,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let payload = body
        .map(|v| Body::from(serde_json::to_vec(&v).unwrap()))
        .unwrap_or_else(Body::empty);
    let req = from_loopback(
        Request::builder()
            .method(method)
            .uri(path)
            .header("content-type", "application/json")
            .body(payload)
            .expect("request"),
    );
    let res = router.clone().oneshot(req).await.expect("router");
    let status = res.status();
    let raw = axum::body::to_bytes(res.into_body(), 4 * 1024 * 1024)
        .await
        .expect("body");
    (status, serde_json::from_slice(&raw).unwrap_or(Value::Null))
}

#[tokio::test]
async fn a_pdf_is_stored_and_parsed_from_its_own_text() {
    let router = fresh().await;
    let (status, body) = upload(&router, multipart("semester-4.pdf", &transcript_pdf())).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["extractionMethod"], "text-layer");
    assert!(body["sourceDocId"].is_string());
    assert!(body["rawTextChars"].as_i64().unwrap() > 100);

    let field = |name: &str| {
        body["fields"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["field"] == name)
            .unwrap()
            .clone()
    };
    assert_eq!(
        field("institution")["value"],
        "Example Institute of Technology"
    );
    assert_eq!(field("cgpa")["value"], "8.74");
    assert_eq!(field("attendance_overall")["value"], "86.5");
    assert_eq!(body["subjects"].as_array().unwrap().len(), 3);
    assert_eq!(body["summary"]["cgpa"], 8.74);
    assert_eq!(body["summary"]["backlogCount"], 0);
    assert_eq!(body["summary"]["creditsEarned"], 10.0);
    assert_eq!(body["resumeAdded"], false);

    let id = body["id"].as_str().unwrap().to_string();
    let (status, list) = call(&router, "GET", "/college/records", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list["items"].as_array().unwrap().len(), 1);
    assert_eq!(list["items"][0]["id"], id);

    let (status, workspace) = call(&router, "GET", "/workspace/docs", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(workspace.as_array().unwrap().len(), 1);
    assert_eq!(workspace[0]["doc_kind"], "transcript");
}

#[tokio::test]
async fn an_edit_keeps_the_parsed_value_and_marks_the_field_corrected() {
    let router = fresh().await;
    let (_, created) = upload(&router, multipart("semester-4.pdf", &transcript_pdf())).await;
    let id = created["id"].as_str().unwrap().to_string();
    let fields = created["fields"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| {
            json!({
                "field": f["field"],
                "value": if f["field"] == "cgpa" { json!("8.80") } else { f["value"].clone() }
            })
        })
        .collect::<Vec<_>>();
    let subjects = created["subjects"].as_array().unwrap().clone();

    let (status, body) = call(
        &router,
        "PUT",
        &format!("/college/records/{id}"),
        Some(json!({ "fields": fields, "subjects": subjects })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let cgpa = body["fields"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["field"] == "cgpa")
        .unwrap();
    assert_eq!(cgpa["extractedValue"], "8.74");
    assert_eq!(cgpa["value"], "8.80");
    assert_eq!(cgpa["corrected"], true);
    assert_eq!(body["summary"]["cgpa"], 8.8);
}

#[tokio::test]
async fn adding_to_resume_is_explicit_and_repeatable() {
    let router = fresh().await;
    let (_, created) = upload(&router, multipart("semester-4.pdf", &transcript_pdf())).await;
    let id = created["id"].as_str().unwrap().to_string();

    let (status, body) = call(
        &router,
        "POST",
        &format!("/college/records/{id}/resume"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["entry"]["title"], "Example Institute of Technology");
    assert_eq!(body["entry"]["marksKind"], "cgpa");
    let entry_id = body["resumeEntryId"].as_str().unwrap().to_string();

    let (status, again) = call(
        &router,
        "POST",
        &format!("/college/records/{id}/resume"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(again["resumeEntryId"], entry_id);

    let (_, profile) = call(&router, "GET", "/resume/profile", None).await;
    assert_eq!(
        profile["profile"]["sections"]["education"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[tokio::test]
async fn an_unsupported_upload_does_not_create_a_record() {
    let router = fresh().await;
    let (status, body) = upload(&router, multipart("notes.txt", b"CGPA: 8.7")).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    let (_, list) = call(&router, "GET", "/college/records", None).await;
    assert_eq!(list["items"], json!([]));
}
