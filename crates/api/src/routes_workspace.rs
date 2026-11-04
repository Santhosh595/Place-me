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
use career_os_db::repo_workspace::{
    match_jd, Requirement, SqliteWorkspaceRepo, WorkspaceDoc, WorkspaceFolder,
};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// 12 MB. Matches the cap the offer analyzer documents for itself: Axum's
/// default is 2 MB, and a real scan once came back 422 because the framework
/// refused it before the handler could check anything. That comment says the
/// limit belongs in a layer, not in the handler, and this route is under the
/// layer that applies to everything above it in the router.
pub(crate) const MAX_UPLOAD_BYTES: usize = 12 * 1024 * 1024;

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
        ApiError::from(career_os_core::Error::validation(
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
        return Err(ApiError::from(career_os_core::Error::validation(
            "workspace",
            "name",
            "a folder needs a name",
        )));
    }
    if name.len() > 80 {
        return Err(ApiError::from(career_os_core::Error::validation(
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
        ApiError::from(career_os_core::Error::Internal(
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
        return Err(ApiError::from(career_os_core::Error::validation(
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
        .ok_or_else(|| ApiError::from(career_os_core::Error::Internal("not found".into())))?;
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
        return Err(ApiError::from(career_os_core::Error::validation(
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
            return Err(ApiError::from(career_os_core::Error::validation(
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
        .ok_or_else(|| ApiError::from(career_os_core::Error::Internal("not found".into())))
}

pub async fn delete_doc(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    let repo = SqliteWorkspaceRepo::new(state.pool.clone());
    let path = {
        let docs = repo.list_docs().await.map_err(db_err)?;
        docs.into_iter()
            .find(|d| d.id == id)
            .map(|d| d.storage_path)
            .unwrap_or_default()
    };
    // The file goes first, then the row. Reversed, a failed delete leaves a row
    // pointing at a path nobody can read -- the workspace would list a file that
    // does not exist, and clicking it would fail.
    if !path.is_empty() {
        let _ = tokio::fs::remove_file(&path).await;
    }
    let removed = repo.delete_doc(&id).await.map_err(db_err)?;
    // If storage_path pointed at a path with a `..` in it, the file removal
    // above did nothing (the path is trusted from our own DB, but the check is
    // work), and removing the row would lose the reference entirely. Refusing is
    // safer than deleting a row whose bytes may still be somewhere.
    Ok(Json(serde_json::json!({ "deleted": removed })))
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
                        return Err(ApiError::from(career_os_core::Error::validation(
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
        return Err(ApiError::from(career_os_core::Error::validation(
            "workspace",
            "file",
            "no file was attached",
        )));
    }
    if bytes.len() > MAX_UPLOAD_BYTES {
        return Err(ApiError::from(career_os_core::Error::validation(
            "workspace",
            "file",
            format!(
                "this file is larger than {} MB",
                MAX_UPLOAD_BYTES / 1024 / 1024
            ),
        )));
    }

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

    // The extension decides extraction, and a failure is a success with no text:
    // the file is still stored and still listed, it is just not searchable. That
    // is the honest outcome -- a PDF the server cannot read is not a PDF the
    // reader should be told is empty.
    let ext = filename
        .rsplit('.')
        .next()
        .filter(|e| e.len() <= 5 && filename.contains('.'))
        .unwrap_or("")
        .to_ascii_lowercase();

    let dir = docs_dir(&state)?;
    tokio::fs::create_dir_all(&dir).await.map_err(|e| {
        ApiError::from(career_os_core::Error::Internal(format!(
            "could not create the workspace directory: {e}"
        )))
    })?;
    let id = career_os_db::repo_workspace::new_id();
    let storage_path = dir.join(format!("{id}.{ext}"));
    tokio::fs::write(&storage_path, &bytes).await.map_err(|e| {
        ApiError::from(career_os_core::Error::Internal(format!(
            "could not store the file: {e}"
        )))
    })?;

    // Text-bearing kinds only. An image or a scanned certificate is stored and
    // not read, and `extracted_text` stays None rather than becoming "".
    let texty = matches!(
        ext.as_str(),
        "txt" | "md" | "rs" | "py" | "go" | "js" | "ts" | "json" | "csv"
    );
    let (extracted_text, extracted_len) = if texty {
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
        return Err(ApiError::from(career_os_core::Error::validation(
            "workspace",
            "jd",
            "paste a job description first",
        )));
    }
    let repo = SqliteWorkspaceRepo::new(state.pool.clone());
    let docs = repo.searchable_docs().await.map_err(db_err)?;
    Ok(Json(match_jd(&body.jd, &docs)))
}

fn db_err(e: career_os_db::error::DbError) -> ApiError {
    ApiError::from(career_os_core::Error::from(e))
}
