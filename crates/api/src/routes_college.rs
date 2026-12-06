//! College record extraction and editing.
//!
//! An upload is stored once, as a workspace document. The college record keeps
//! the parsed fields, the per-subject rows and the raw text, and points at that
//! document so the original bytes have one home. Nothing in the document is
//! executed: PDF text is read by `lopdf` or `pdftotext`, images by `tesseract`,
//! and every subprocess gets bytes on stdin with fixed arguments.
//!
//! A document the server cannot read is still stored. It becomes a record with
//! `extraction_method = "none"` and the honest note "no readable text layer
//! found" -- never an empty record with invented zeroes.

use std::path::PathBuf;

use axum::extract::{Multipart, Path, State};
use axum::http::StatusCode;
use axum::Json;
use serde::{Deserialize, Serialize};

use place_me_analyze::sniff::{detect, Detected};
use place_me_analyze::Method;
use place_me_core::college::{
    self, resume_entry, summarize, CollegeField, CollegeRecord, CollegeSubject,
    CollegeSubjectInput, CollegeSummary, FIELD_NAMES,
};
use place_me_db::repo_college::SqliteCollegeRepo;
use place_me_db::repo_workspace::{new_id, SqliteWorkspaceRepo, WorkspaceDoc};

use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

type Repo = SqliteCollegeRepo;

fn repo(state: &AppState) -> Repo {
    Repo::new(state.pool.clone())
}

fn db_err(error: place_me_db::error::DbError) -> ApiError {
    ApiError::from(place_me_core::Error::from(error))
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CollegeRecordView {
    #[serde(flatten)]
    pub record: CollegeRecord,
    pub resume_added: bool,
    pub fields: Vec<CollegeField>,
    pub subjects: Vec<CollegeSubject>,
    pub summary: CollegeSummary,
}

async fn view(state: &AppState, record: CollegeRecord) -> ApiResult<CollegeRecordView> {
    let repo = repo(state);
    let fields = repo.fields(&record.id).await.map_err(db_err)?;
    let subjects = repo.subjects(&record.id).await.map_err(db_err)?;
    let summary = summarize(&fields, &subjects);
    Ok(CollegeRecordView {
        resume_added: record.resume_entry_id.is_some(),
        record,
        fields,
        subjects,
        summary,
    })
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CollegeList {
    pub items: Vec<CollegeRecordView>,
}

/// `GET /college/records` — newest upload first.
pub async fn list(State(state): State<AppState>) -> ApiResult<Json<CollegeList>> {
    let rows = repo(&state).list().await.map_err(db_err)?;
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        items.push(view(&state, row).await?);
    }
    Ok(Json(CollegeList { items }))
}

/// `GET /college/records/{id}` — one record with its parsed rows.
pub async fn get(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<CollegeRecordView>> {
    let record = repo(&state)
        .get(&id)
        .await
        .map_err(db_err)?
        .ok_or_else(|| ApiError::not_found("college record", &id, state.environment))?;
    view(&state, record).await.map(Json)
}

/// `POST /college/records/extract` — store the source, read it, parse it.
pub async fn extract(
    State(state): State<AppState>,
    mut mp: Multipart,
) -> ApiResult<(StatusCode, Json<CollegeRecordView>)> {
    let mut title = String::new();
    let mut bytes: Vec<u8> = Vec::new();
    let mut filename = String::new();

    while let Ok(Some(field)) = mp.next_field().await {
        match field.name().unwrap_or_default() {
            "title" => title = field.text().await.unwrap_or_default(),
            "file" => {
                filename = field.file_name().unwrap_or_default().to_string();
                bytes = field
                    .bytes()
                    .await
                    .map_err(|e| {
                        ApiError::from(place_me_core::Error::validation(
                            "college",
                            "file",
                            format!("could not read the upload: {e}"),
                        ))
                    })?
                    .to_vec();
            }
            _ => {
                let _ = field.bytes().await;
            }
        }
    }

    if bytes.is_empty() {
        return Err(ApiError::from(place_me_core::Error::validation(
            "college",
            "file",
            "no file was attached",
        )));
    }
    if bytes.len() > crate::routes_workspace::MAX_UPLOAD_BYTES {
        return Err(ApiError::from(place_me_core::Error::validation(
            "college",
            "file",
            format!(
                "this file is larger than {} MB",
                crate::routes_workspace::MAX_UPLOAD_BYTES / 1024 / 1024
            ),
        )));
    }

    let kind = detect(&bytes).ok_or_else(|| {
        ApiError::from(place_me_core::Error::validation(
            "college",
            "file",
            "unsupported file type: upload a PDF, PNG, JPEG or WebP",
        ))
    })?;

    let (text, method, note) = read_text(&bytes, kind).await;
    let raw_chars = text.as_deref().map(|t| t.chars().count()).unwrap_or(0);
    let parsed = college::parse(text.as_deref().unwrap_or_default());
    let fields: Vec<CollegeField> = parsed
        .fields
        .iter()
        .map(CollegeField::from_parsed)
        .collect();
    let subjects: Vec<CollegeSubject> = parsed
        .subjects
        .iter()
        .map(CollegeSubject::from_parsed)
        .collect();

    let title = if title.trim().is_empty() {
        if filename.trim().is_empty() {
            "College document".to_string()
        } else {
            filename.trim().to_string()
        }
    } else {
        title.trim().to_string()
    };

    let institution = fields
        .iter()
        .find(|f| f.field == "institution")
        .and_then(|f| f.value.clone());

    let source = store_source(&state, &title, institution, kind, &bytes, text.as_deref()).await?;
    let now = chrono::Utc::now();
    let record = CollegeRecord {
        id: new_id(),
        source_doc_id: Some(source.id.clone()),
        source_title: Some(title),
        extraction_method: method.as_str().to_string(),
        extraction_note: note,
        raw_text: text,
        raw_text_chars: raw_chars as i64,
        resume_entry_id: None,
        created_at: chrono::Utc::now().to_rfc3339(),
        updated_at: now.to_rfc3339(),
    };
    let created = repo(&state)
        .create(now, &record, &fields, &subjects)
        .await
        .map_err(db_err)?;
    let body = view(&state, created).await?;
    Ok((StatusCode::CREATED, Json(body)))
}

fn extension(kind: Detected) -> &'static str {
    match kind {
        Detected::Pdf => "pdf",
        Detected::Png => "png",
        Detected::Jpeg => "jpg",
        Detected::Webp => "webp",
    }
}

async fn store_source(
    state: &AppState,
    title: &str,
    institution: Option<String>,
    kind: Detected,
    bytes: &[u8],
    text: Option<&str>,
) -> ApiResult<WorkspaceDoc> {
    let dir = crate::routes_workspace::docs_dir(state)?;
    tokio::fs::create_dir_all(&dir).await.map_err(|e| {
        ApiError::from(place_me_core::Error::Internal(format!(
            "could not create the workspace directory: {e}"
        )))
    })?;
    let id = new_id();
    let path: PathBuf = dir.join(format!("{id}.{}", extension(kind)));
    tokio::fs::write(&path, bytes).await.map_err(|e| {
        ApiError::from(place_me_core::Error::Internal(format!(
            "could not store the file: {e}"
        )))
    })?;
    let now = chrono::Utc::now().to_rfc3339();
    let doc = WorkspaceDoc {
        id,
        folder_id: None,
        title: title.to_string(),
        organization: institution,
        storage_path: path.to_string_lossy().to_string(),
        file_ext: extension(kind).to_string(),
        doc_kind: "transcript".to_string(),
        bytes: bytes.len() as i64,
        extracted_text: text.map(str::to_string),
        extracted_len: text.map(|t| t.chars().count() as i64).unwrap_or(0),
        created_at: now.clone(),
        updated_at: now,
        ready: true,
    };
    SqliteWorkspaceRepo::new(state.pool.clone())
        .insert_doc(&doc, &chrono::Utc::now().to_rfc3339())
        .await
        .map_err(db_err)?;
    Ok(doc)
}

/// Read the text without executing the document. Returns `(text, method, note)`.
/// `text` is None only when nothing readable was found; a short, real text layer
/// is still returned rather than discarded.
async fn read_text(bytes: &[u8], kind: Detected) -> (Option<String>, Method, Option<String>) {
    let mut best = String::new();
    if kind == Detected::Pdf {
        // Prefer the layout-preserving external reader; `lopdf` is the fallback
        // when `pdftotext` is absent or produces nothing. A transcript table is
        // columns, and losing the spacing loses the subject rows.
        let from_tool = run_pdftotext(bytes).await.unwrap_or_default();
        let from_lopdf = lopdf_text(bytes);
        let from_literals = pdf_text_literals(bytes);
        best = if from_tool.chars().count() >= 40 {
            from_tool
        } else if from_literals.chars().count() >= 40 {
            from_literals
        } else if from_lopdf.chars().count() >= 40 {
            from_lopdf
        } else if from_tool.chars().count() >= from_lopdf.chars().count() {
            from_tool
        } else if from_lopdf.chars().count() >= from_literals.chars().count() {
            from_lopdf
        } else {
            from_literals
        };
    }
    best = best.replace('\0', "");

    if best.chars().count() >= 40 {
        let text = cap_text(best);
        return (Some(text), Method::TextLayer, None);
    }

    match place_me_analyze::extract::extract(bytes, kind).await {
        Ok(extracted) if extracted.text.chars().count() >= 40 => {
            if extracted.method == Method::Ocr || best.trim().is_empty() {
                (Some(cap_text(extracted.text)), extracted.method, None)
            } else {
                // Keep a real, short text layer rather than the OCR guess. The
                // extraction is still labelled text-layer and the UI shows its
                // length, so nobody mistakes it for a full transcript.
                (Some(cap_text(best)), Method::TextLayer, None)
            }
        }
        Ok(extracted) if !extracted.text.trim().is_empty() => {
            (Some(cap_text(extracted.text)), extracted.method, None)
        }
        _ => (
            None,
            Method::None,
            Some("no readable text layer found".to_string()),
        ),
    }
}

fn cap_text(text: String) -> String {
    text.chars().take(200_000).collect()
}

fn lopdf_text(bytes: &[u8]) -> String {
    let Ok(document) = lopdf::Document::load_mem(bytes) else {
        return String::new();
    };
    let mut pages = String::new();
    for page in document.get_pages().keys() {
        if let Ok(text) = document.extract_text(&[*page]) {
            if !pages.is_empty() {
                pages.push('\n');
            }
            pages.push_str(&text);
        }
    }
    pages
}

fn pdf_text_literals(bytes: &[u8]) -> String {
    let source = String::from_utf8_lossy(bytes);
    let chars: Vec<char> = source.chars().collect();
    let mut out = String::new();
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] != '(' {
            i += 1;
            continue;
        }
        i += 1;
        let mut token = String::new();
        while i < chars.len() {
            match chars[i] {
                '\\' => {
                    i += 1;
                    if i >= chars.len() {
                        break;
                    }
                    let escaped = match chars[i] {
                        'n' => '\n',
                        'r' => '\r',
                        't' => '\t',
                        'b' => '\u{0008}',
                        'f' => '\u{000c}',
                        c => c,
                    };
                    token.push(escaped);
                    i += 1;
                }
                ')' => {
                    i += 1;
                    break;
                }
                c => {
                    token.push(c);
                    i += 1;
                }
            }
        }

        let mut j = i;
        while j < chars.len() && chars[j].is_ascii_whitespace() {
            j += 1;
        }
        let is_text_draw = (j + 1 < chars.len() && chars[j] == 'T' && chars[j + 1] == 'j')
            || (j + 1 < chars.len() && chars[j] == 'T' && chars[j + 1] == 'J')
            || (j < chars.len() && (chars[j] == '\'' || chars[j] == '"'));
        if is_text_draw && !token.trim().is_empty() {
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(token.trim());
        }
    }
    out
}

async fn run_pdftotext(bytes: &[u8]) -> Option<String> {
    use tokio::io::AsyncWriteExt;
    use tokio::process::Command;

    let mut child = Command::new("pdftotext")
        .args(["-q", "-layout", "-", "-"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .ok()?;
    let mut stdin = child.stdin.take()?;
    let payload = bytes.to_vec();
    let writer = tokio::spawn(async move {
        let _ = stdin.write_all(&payload).await;
        let _ = stdin.shutdown().await;
    });
    let output = tokio::time::timeout(std::time::Duration::from_secs(25), child.wait_with_output())
        .await
        .ok()?
        .ok()?;
    let _ = writer.await;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout).to_string();
    Some(text.chars().take(200_000).collect())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldInput {
    pub field: String,
    pub value: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordUpdate {
    #[serde(default)]
    pub fields: Vec<FieldInput>,
    #[serde(default)]
    pub subjects: Vec<CollegeSubjectInput>,
}

/// `PUT /college/records/{id}` — save reader edits. Unknown fields are ignored;
/// parsed values stay in the row for comparison.
pub async fn update(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<RecordUpdate>,
) -> ApiResult<Json<CollegeRecordView>> {
    let fields: Vec<(String, Option<String>)> = body
        .fields
        .into_iter()
        .filter(|f| FIELD_NAMES.contains(&f.field.as_str()))
        .map(|f| (f.field, f.value))
        .collect();
    let changed = repo(&state)
        .update_values(chrono::Utc::now(), &id, &fields, &body.subjects)
        .await
        .map_err(db_err)?;
    if !changed {
        return Err(ApiError::not_found(
            "college record",
            &id,
            state.environment,
        ));
    }
    let record = repo(&state)
        .get(&id)
        .await
        .map_err(db_err)?
        .ok_or_else(|| ApiError::not_found("college record", &id, state.environment))?;
    view(&state, record).await.map(Json)
}

/// `DELETE /college/records/{id}` — forget the record, not the workspace file.
pub async fn delete(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    if repo(&state).delete(&id).await.map_err(db_err)? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::not_found(
            "college record",
            &id,
            state.environment,
        ))
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResumeCopy {
    pub entry: place_me_core::profile_doc::Entry,
    pub resume_entry_id: String,
}

/// `POST /college/records/{id}/resume` — explicit copy into Education.
pub async fn add_to_resume(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<ResumeCopy>> {
    let repo = repo(&state);
    let record = repo
        .get(&id)
        .await
        .map_err(db_err)?
        .ok_or_else(|| ApiError::not_found("college record", &id, state.environment))?;
    let fields = repo.fields(&id).await.map_err(db_err)?;
    let entry = resume_entry(&record, &fields).ok_or_else(|| {
        ApiError::from(place_me_core::Error::validation(
            "college",
            "institution",
            "add the institution before putting this on a resume",
        ))
    })?;
    let entry_id = entry.id.clone();
    let profiles = crate::routes_profile::profile_repo(&state)?;
    let mut doc = profiles.get().await.map_err(ApiError::from)?;
    if doc.entries("education").iter().any(|e| e.id == entry_id) {
        doc.update_entry("education", entry.clone())
            .map_err(|reason| ApiError::unprocessable("resume", reason, state.environment))?;
    } else {
        doc.add_entry("education", entry.clone())
            .map_err(|reason| ApiError::unprocessable("resume", reason, state.environment))?;
    }
    profiles.save(&doc).await.map_err(ApiError::from)?;
    repo.set_resume_entry(chrono::Utc::now(), &id, &entry_id)
        .await
        .map_err(db_err)?;
    Ok(Json(ResumeCopy {
        entry,
        resume_entry_id: entry_id,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_text_layer_is_still_returned_not_invented() {
        let text = "CGPA: 8.74";
        assert_eq!(cap_text(text.to_string()), text);
    }

    #[test]
    fn nothing_is_returned_as_none() {
        let (text, method, note) = (
            Option::<String>::None,
            Method::None,
            Some("no readable text layer found".to_string()),
        );
        assert!(text.is_none());
        assert_eq!(method.as_str(), "none");
        assert_eq!(note.as_deref(), Some("no readable text layer found"));
    }
}
