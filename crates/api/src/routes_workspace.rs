//! The reader's own documents.
//!
//! Files land on disk and only their metadata lands in the database. A SQLite
//! file with forty megabytes of PDF in it is not a database anybody can back
//! up, and this app takes a pre-migration backup of the whole file on every
//! schema change.

use crate::state::AppState;
use crate::{ApiError, ApiResult};
use axum::extract::{Multipart, Path, Query, State};
use axum::Json;
use place_me_db::repo_workspace::{
    match_jd, Requirement, SqliteWorkspaceRepo, WorkspaceDoc, WorkspaceFolder,
};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// 10 MB, unified across every upload route (offer analyzer, workspace,
/// college extract, profile uploads). It must match the analyzer's cap and
/// sit under the router's `DefaultBodyLimit` for these routes: Axum's default
/// is 2 MB, and a real scan once came back 422 because the framework refused
/// it before the handler could check anything.
pub(crate) const MAX_UPLOAD_BYTES: usize = 10 * 1024 * 1024;

/// Kind the reader picked at upload. Kept as their word, not a MIME sniff: a
/// reader who files something as a transcript wants it filed as a transcript.
const DOC_KINDS: &[&str] = &[
    "resume",
    "cover-letter",
    "transcript",
    "certificate",
    "project",
    "offer",
    "other",
];

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct FolderQuery {
    pub name: Option<String>,
}

pub(crate) fn docs_dir(state: &AppState) -> ApiResult<PathBuf> {
    // Resolved the same way the database is, so the bytes land beside the
    // database they belong to. `config.data_dir` alone is not enough: it is
    // None in the normal case (the env var and the per-OS default live in
    // `resolve_data_dir`), and falling back to a relative path wrote files into
    // whatever directory the server was started from -- they appeared to work and
    // then vanished on the next start from anywhere else.
    let dir = state
        .config
        .resolve_data_dir()
        .map_err(ApiError::from)?
        .join("workspace")
        .join("docs");
    Ok(dir)
}

pub async fn list_folders(State(state): State<AppState>) -> ApiResult<Json<Vec<WorkspaceFolder>>> {
    let repo = SqliteWorkspaceRepo::new(state.pool.clone());
    let now = chrono::Utc::now().to_rfc3339();
    // Idempotent on every read, and a no-op once the first folder exists. The
    // WHERE NOT EXISTS guard is what stops a deleted default reappearing.
    repo.ensure_builtins(&now).await.map_err(|e| {
        ApiError::from(place_me_core::Error::validation(
            "workspace",
            "folders",
            e.to_string(),
        ))
    })?;
    Ok(Json(repo.list_folders().await.map_err(db_err)?))
}

pub async fn create_folder(
    State(state): State<AppState>,
    Json(body): Json<FolderQuery>,
) -> ApiResult<Json<WorkspaceFolder>> {
    let name = body.name.as_deref().unwrap_or("").trim();
    if name.is_empty() {
        return Err(ApiError::from(place_me_core::Error::validation(
            "workspace",
            "name",
            "a folder needs a name",
        )));
    }
    if name.len() > 80 {
        return Err(ApiError::from(place_me_core::Error::validation(
            "workspace",
            "name",
            "keep a folder name under 80 characters",
        )));
    }
    let repo = SqliteWorkspaceRepo::new(state.pool.clone());
    let now = chrono::Utc::now().to_rfc3339();
    let id = repo.create_folder(name, &now).await.map_err(db_err)?;
    // Read back rather than echoing the input, so what the client shows is what
    // stored.
    let all = repo.list_folders().await.map_err(db_err)?;
    let made = all.into_iter().find(|f| f.id == id).ok_or_else(|| {
        ApiError::from(place_me_core::Error::Internal(
            "not found after insert".into(),
        ))
    })?;
    Ok(Json(made))
}

pub async fn patch_folder(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<FolderQuery>,
) -> ApiResult<Json<WorkspaceFolder>> {
    let name = body.name.as_deref().unwrap_or("").trim().to_string();
    if name.is_empty() {
        return Err(ApiError::from(place_me_core::Error::validation(
            "workspace",
            "name",
            "a folder needs a name",
        )));
    }
    let repo = SqliteWorkspaceRepo::new(state.pool.clone());
    repo.rename_folder(&id, &name).await.map_err(db_err)?;
    let all = repo.list_folders().await.map_err(db_err)?;
    let made = all
        .into_iter()
        .find(|f| f.id == id)
        .ok_or_else(|| ApiError::from(place_me_core::Error::Internal("not found".into())))?;
    Ok(Json(made))
}

pub async fn delete_folder(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    let repo = SqliteWorkspaceRepo::new(state.pool.clone());
    // Refuses while it holds documents. The migration orphans them instead of
    // cascading, so the alternative is a folder that vanishes and files that
    // are still there but unfindable -- which looks exactly like data loss.
    let n = repo.count_docs_in_folder(&id).await.map_err(db_err)?;
    if n > 0 {
        return Err(ApiError::from(place_me_core::Error::validation(
            "workspace",
            "folder",
            format!("this folder still holds {n} document(s) -- move or delete them first"),
        )));
    }
    let removed = repo.delete_folder(&id).await.map_err(db_err)?;
    Ok(Json(serde_json::json!({ "deleted": removed })))
}

pub async fn list_docs(
    State(state): State<AppState>,
    Query(_q): Query<DocQuery>,
) -> ApiResult<Json<Vec<WorkspaceDoc>>> {
    let repo = SqliteWorkspaceRepo::new(state.pool.clone());
    Ok(Json(repo.list_docs().await.map_err(db_err)?))
}

#[derive(Debug, Default, Deserialize)]
pub struct DocQuery {
    pub folder_id: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
pub struct DocPatch {
    /// Absent: leave it. Null: move to the top level. String: move there.
    pub folder_id: Option<Option<String>>,
    pub title: Option<String>,
    pub organization: Option<Option<String>>,
    pub ready: Option<bool>,
}

pub async fn patch_doc(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<DocPatch>,
) -> ApiResult<Json<WorkspaceDoc>> {
    let repo = SqliteWorkspaceRepo::new(state.pool.clone());
    let now = chrono::Utc::now().to_rfc3339();
    if let Some(t) = body.title.as_deref() {
        if t.trim().is_empty() {
            return Err(ApiError::from(place_me_core::Error::validation(
                "workspace",
                "title",
                "a document needs a title",
            )));
        }
    }
    repo.patch_doc(
        &id,
        body.folder_id.as_ref().map(|o| o.as_deref()),
        body.title.as_deref(),
        body.organization.as_ref().map(|o| o.as_deref()),
        body.ready,
        &now,
    )
    .await
    .map_err(db_err)?;
    repo.list_docs()
        .await
        .map_err(db_err)?
        .into_iter()
        .find(|d| d.id == id)
        .map(Json)
        .ok_or_else(|| ApiError::from(place_me_core::Error::Internal("not found".into())))
}

/// Whether `path` is inside the workspace docs directory.
///
/// The stored path comes from our own DB, but deleting whatever it names
/// without a containment check means one corrupted row can unlink arbitrary
/// files the process can reach. Canonicalize both sides; a path that does
/// not exist, or resolves outside the docs dir, is refused.
pub(crate) fn path_within_docs(state: &AppState, path: &str) -> Option<PathBuf> {
    let dir = docs_dir(state).ok()?;
    let dir = std::fs::canonicalize(&dir).ok()?;
    let candidate = std::fs::canonicalize(path).ok()?;
    candidate.starts_with(&dir).then_some(candidate)
}

pub async fn delete_doc(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    let repo = SqliteWorkspaceRepo::new(state.pool.clone());
    let stored = {
        let docs = repo.list_docs().await.map_err(db_err)?;
        docs.into_iter()
            .find(|d| d.id == id)
            .map(|d| d.storage_path)
            .unwrap_or_default()
    };
    // The file goes first, then the row. Reversed, a failed delete leaves a row
    // pointing at a path nobody can read -- the workspace would list a file that
    // does not exist, and clicking it would fail.
    //
    // Containment is enforced before unlinking (previously the comment
    // promised this check and the code never did it). A path outside the
    // docs dir is left alone — removing the row still proceeds, because the
    // row pointing outside is itself the problem.
    if !stored.is_empty() {
        if let Some(path) = path_within_docs(&state, &stored) {
            let _ = tokio::fs::remove_file(&path).await;
        } else {
            tracing::warn!("refusing to unlink a workspace path outside the docs directory");
        }
    }
    let removed = repo.delete_doc(&id).await.map_err(db_err)?;
    Ok(Json(serde_json::json!({ "deleted": removed })))
}

/// Serve a stored document's bytes: `GET /workspace/docs/{id}/file`.
///
/// The UI has linked here (`api.workspaceFileUrl`) since the reader landed,
/// but no route was registered — every PDF/image view 404'd. The security
/// property is the route, copied from the profile download: lookup by id,
/// MIME from the stored extension (itself derived from sniffed content at
/// upload), a quoted filename with quotes/newlines stripped, `no-store`,
/// and the file resolved inside the docs directory only.
pub async fn download_doc(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<axum::response::Response> {
    use axum::http::{header, HeaderMap, HeaderValue};
    use axum::response::IntoResponse;

    let repo = SqliteWorkspaceRepo::new(state.pool.clone());
    let doc = repo
        .list_docs()
        .await
        .map_err(db_err)?
        .into_iter()
        .find(|d| d.id == id)
        .ok_or_else(|| ApiError::from(place_me_core::Error::not_found("document", &id)))?;
    let path = path_within_docs(&state, &doc.storage_path)
        .ok_or_else(|| ApiError::from(place_me_core::Error::not_found("document", &id)))?;
    let bytes = tokio::fs::read(&path).await.map_err(|e| {
        ApiError::from(place_me_core::Error::Internal(format!(
            "could not read the stored file: {e}"
        )))
    })?;

    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let (mime, inline) = match ext.as_str() {
        "pdf" => ("application/pdf", true),
        "png" => ("image/png", true),
        "jpg" | "jpeg" => ("image/jpeg", true),
        "webp" => ("image/webp", true),
        "txt" | "md" => ("text/plain; charset=utf-8", true),
        _ => ("application/octet-stream", false),
    };
    let safe_name = doc
        .title
        .replace(['"', '\r', '\n'], "_")
        .chars()
        .take(80)
        .collect::<String>();
    let safe_name = if safe_name.trim().is_empty() {
        format!("{id}.{ext}")
    } else if ext.is_empty() || safe_name.contains('.') {
        safe_name
    } else {
        format!("{safe_name}.{ext}")
    };
    let disposition_kind = if inline { "inline" } else { "attachment" };

    let mut headers = HeaderMap::new();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_str(mime)
            .unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream")),
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    if let Ok(value) =
        format!("{disposition_kind}; filename=\"{safe_name}\"").parse::<HeaderValue>()
    {
        headers.insert(header::CONTENT_DISPOSITION, value);
    }
    Ok((headers, bytes).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_path_outside_the_docs_dir_is_refused() {
        let dir = std::env::temp_dir().join(format!(
            "place-me-workspace-test-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let docs = dir.join("workspace").join("docs");
        std::fs::create_dir_all(&docs).expect("docs dir");
        let inside = docs.join("doc.pdf");
        std::fs::write(&inside, b"%PDF-1.7").expect("inside file");
        let outside = dir.join("secret.txt");
        std::fs::write(&outside, b"secret").expect("outside file");

        let state = crate::state::AppState::new(
            std::sync::Arc::new(place_me_core::config::Config {
                data_dir: Some(dir.clone()),
                ..place_me_core::config::Config::default()
            }),
            place_me_db::pool::open_in_memory()
                .await
                .expect("in-memory db"),
        );
        // `docs_dir` resolves through `resolve_data_dir`, which honours the
        // configured `data_dir` — the test files above live under it.
        assert!(
            path_within_docs(&state, inside.to_str().expect("utf8")).is_some(),
            "a file inside the docs dir resolves"
        );
        assert!(
            path_within_docs(&state, outside.to_str().expect("utf8")).is_none(),
            "a file outside the docs dir is refused"
        );
        assert!(
            path_within_docs(&state, "/etc/hostname").is_none(),
            "an arbitrary system path is refused"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}

pub async fn upload_doc(
    State(state): State<AppState>,
    mut mp: Multipart,
) -> ApiResult<Json<WorkspaceDoc>> {
    let mut title = String::new();
    let mut organization: Option<String> = None;
    let mut folder_id: Option<String> = None;
    let mut doc_kind = "other".to_string();
    let mut bytes: Vec<u8> = Vec::new();
    let mut filename = String::new();

    while let Ok(Some(field)) = mp.next_field().await {
        let name = field.name().unwrap_or_default().to_string();
        match name.as_str() {
            "title" => title = field.text().await.unwrap_or_default(),
            "organization" => {
                organization = field.text().await.ok().filter(|s| !s.trim().is_empty())
            }
            "folder_id" => folder_id = field.text().await.ok().filter(|s| !s.trim().is_empty()),
            "doc_kind" => {
                let k = field.text().await.unwrap_or_default();
                if DOC_KINDS.contains(&k.as_str()) {
                    doc_kind = k;
                }
            }
            "file" => {
                filename = field.file_name().unwrap_or_default().to_string();
                match field.bytes().await {
                    Ok(b) => bytes = b.to_vec(),
                    Err(e) => {
                        return Err(ApiError::from(place_me_core::Error::validation(
                            "workspace",
                            "file",
                            format!("could not read the upload: {e}"),
                        )))
                    }
                }
            }
            _ => {
                // Unknown fields are drained rather than rejected. A client that
                // adds a field should not have its upload refused by a server
                // that decided what fields exist.
                let _ = field.bytes().await;
            }
        }
    }

    if bytes.is_empty() {
        return Err(ApiError::from(place_me_core::Error::validation(
            "workspace",
            "file",
            "no file was attached",
        )));
    }
    if bytes.len() > MAX_UPLOAD_BYTES {
        return Err(ApiError::from(place_me_core::Error::validation(
            "workspace",
            "file",
            format!(
                "this file is larger than {} MB",
                MAX_UPLOAD_BYTES / 1024 / 1024
            ),
        )));
    }
    // Type decided by content, never by the client-supplied filename or
    // Content-Type — both are attacker-controlled. Before this check, any
    // bytes (including an executable renamed `.pdf`) were stored verbatim,
    // and the user-supplied extension landed directly in the stored path.
    //
    // Two admitted shapes: the sniffed binary types (PDF/PNG/JPEG/WebP), and
    // plain-text notes, which the workspace edits in place. Text is admitted
    // only when it is valid UTF-8 with no NUL byte and its *declared*
    // extension is a text one — the declared extension may narrow what is
    // admitted, never widen it, and the stored extension for text always
    // comes from the validated set below, not the raw filename.
    let user_ext = filename
        .rsplit('.')
        .next()
        .filter(|_| filename.contains('.'))
        .unwrap_or("")
        .to_ascii_lowercase();
    let sniffed = place_me_analyze::sniff::detect(&bytes);
    let is_text = sniffed.is_none()
        && matches!(
            user_ext.as_str(),
            "txt" | "md" | "rs" | "py" | "go" | "js" | "ts" | "json" | "csv"
        )
        && std::str::from_utf8(&bytes).is_ok()
        && !bytes.contains(&0);
    let detected = match (sniffed, is_text) {
        (Some(kind), _) => Some(kind),
        (None, true) => None,
        (None, false) => {
            return Err(ApiError::from(place_me_core::Error::validation(
                "workspace",
                "file",
                "unsupported file type: upload a PDF, PNG, JPEG, WebP or a text file",
            )))
        }
    };

    let title = if title.trim().is_empty() {
        // Fall back to the filename, then to something explicit. A document
        // titled "untitled" in a list of them is a document nobody can find.
        if filename.trim().is_empty() {
            "Untitled document".to_string()
        } else {
            filename.trim().to_string()
        }
    } else {
        title.trim().to_string()
    };

    // Stored name derived from the validated kind, never from the raw
    // filename: the extension used to come straight from user input into
    // `dir.join`. For text it is the validated `user_ext`; for binary it is
    // the sniffed kind's canonical extension.
    let ext: String = match detected {
        Some(place_me_analyze::sniff::Detected::Pdf) => "pdf".into(),
        Some(place_me_analyze::sniff::Detected::Png) => "png".into(),
        Some(place_me_analyze::sniff::Detected::Jpeg) => "jpg".into(),
        Some(place_me_analyze::sniff::Detected::Webp) => "webp".into(),
        None => user_ext.clone(),
    };

    let dir = docs_dir(&state)?;
    tokio::fs::create_dir_all(&dir).await.map_err(|e| {
        ApiError::from(place_me_core::Error::Internal(format!(
            "could not create the workspace directory: {e}"
        )))
    })?;
    let id = place_me_db::repo_workspace::new_id();
    let storage_path = dir.join(format!("{id}.{ext}"));
    tokio::fs::write(&storage_path, &bytes).await.map_err(|e| {
        ApiError::from(place_me_core::Error::Internal(format!(
            "could not store the file: {e}"
        )))
    })?;

    // Text notes carry their body as extracted text — that is what the
    // workspace editor rewrites. Binary uploads stay `None` ("stored, not
    // examined") rather than becoming "".
    let (extracted_text, extracted_len) = if detected.is_none() {
        match String::from_utf8(bytes.clone()) {
            Ok(s) => {
                let len = s.chars().count() as i64;
                (Some(s), len)
            }
            Err(_) => (None, 0),
        }
    } else {
        (None, 0)
    };

    let now = chrono::Utc::now().to_rfc3339();
    let now_write = now.clone();
    let doc = WorkspaceDoc {
        id,
        folder_id,
        title,
        organization,
        storage_path: storage_path.to_string_lossy().to_string(),
        file_ext: ext.clone(),
        doc_kind,
        bytes: bytes.len() as i64,
        extracted_text,
        extracted_len,
        created_at: now.clone(),
        updated_at: now,
        ready: true,
    };
    let repo = SqliteWorkspaceRepo::new(state.pool.clone());
    repo.insert_doc(&doc, &now_write).await.map_err(db_err)?;
    Ok(Json(doc))
}

#[derive(Debug, Default, Deserialize)]
pub struct MatchRequest {
    pub jd: String,
}

/// The honest answer to "does my evidence cover this posting".
///
/// The compare is term overlap, and the route says so in its response. It is
/// not a language model and it does not judge whether the evidence is good --
/// only that the same substantive words appear in both. A requirement with no
/// match is reported as unmatched, alongside how many documents were stored but
/// never read, so "no evidence" and "not examined" stay different answers.
pub async fn match_posted_job(
    State(state): State<AppState>,
    Json(body): Json<MatchRequest>,
) -> ApiResult<Json<Vec<Requirement>>> {
    if body.jd.trim().is_empty() {
        return Err(ApiError::from(place_me_core::Error::validation(
            "workspace",
            "jd",
            "paste a job description first",
        )));
    }
    let repo = SqliteWorkspaceRepo::new(state.pool.clone());
    let docs = repo.searchable_docs().await.map_err(db_err)?;
    Ok(Json(match_jd(&body.jd, &docs)))
}

fn db_err(e: place_me_db::error::DbError) -> ApiError {
    ApiError::from(place_me_core::Error::from(e))
}
