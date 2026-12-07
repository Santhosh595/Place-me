//! Profile and resume routes.
//!
//! The profile is one document (see `place_me_core::profile_doc`) served whole
//! and saved whole. Partial updates over several endpoints would let the
//! document exist in a state no resume ever produced and no test ever saw;
//! sending the whole thing keeps one source of truth and makes saves atomic.
//!
//! Uploads are accepted on their **magic bytes** — the filename and the
//! declared content type are attacker-controlled, so neither is an oracle. An
//! executable renamed `cv.pdf` is refused here, before it reaches the disk.

use axum::{
    body::Bytes,
    extract::{Multipart, Path, Query, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Json, Router,
};
use place_me_core::error::Error as CoreError;
use place_me_core::profile_doc::ProfileDoc;
use place_me_core::resume_doc::{build_resume, LearnedSkill, ResumeOptions};
use place_me_core::resume_tailor;
use place_me_core::resume_template::{check_ats_html, render_html, template_meta};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::error::ApiError;
use crate::state::AppState;

pub(crate) fn profile_repo(
    state: &AppState,
) -> Result<place_me_db::repo_profile::SqliteProfileRepo, ApiError> {
    let dir = state
        .config
        .resolve_data_dir()
        .map_err(|e| ApiError::from(CoreError::Internal(format!("data directory: {e}"))))?;
    Ok(place_me_db::repo_profile::SqliteProfileRepo::new(
        state.pool.clone(),
        &dir,
    ))
}

/// The multipart field an upload must use.
const FILE_FIELD: &str = "file";
/// The per-entry caps, so a 4 MB "college name" cannot be stored.
const MAX_ENTRY_FIELD: usize = 2_000;

// ------------------------------------------------------------------ document

pub async fn get_profile(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let repo = profile_repo(&state)?;
    let doc = repo.get().await?;
    Ok(Json(json!({ "profile": doc })))
}

pub async fn put_profile(
    State(state): State<AppState>,
    Json(doc): Json<ProfileDoc>,
) -> Result<Json<Value>, ApiError> {
    // The contact details are the only place free text can hold an email, so
    // this is the only place its shape is checked.
    if !doc.contact.email.is_empty()
        && place_me_core::validate::is_email(&doc.contact.email).is_err()
    {
        return Err(ApiError::from(CoreError::validation(
            "profile",
            "email",
            format!("`{}` is not an email address", doc.contact.email),
        )));
    }
    if doc.about.chars().count() > 8_000 {
        return Err(ApiError::from(CoreError::validation(
            "profile",
            "about",
            "the about section is limited to 8000 characters",
        )));
    }
    for name in place_me_core::profile_doc::SECTIONS {
        for entry in doc.entries(name) {
            if entry.title.chars().count() > MAX_ENTRY_FIELD {
                return Err(ApiError::from(CoreError::validation(
                    "profile",
                    "title",
                    "an entry title is limited to 2000 characters",
                )));
            }
            if let Some(upload) = &entry.upload_id {
                if repo_upload(&state, upload).await.is_err() {
                    return Err(ApiError::from(CoreError::validation(
                        "profile",
                        "uploadId",
                        "the referenced upload does not exist",
                    )));
                }
            }
        }
    }

    let repo = profile_repo(&state)?;
    let saved = repo.save(&doc).await?;
    Ok(Json(json!({ "profile": saved })))
}

/// "Delete all my profile data": the document and every uploaded file.
pub async fn delete_profile(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let repo = profile_repo(&state)?;
    repo.delete_all().await?;
    Ok(Json(json!({ "deleted": true })))
}

async fn repo_upload(
    state: &AppState,
    id: &str,
) -> Result<place_me_db::repo_profile::Upload, ApiError> {
    let repo = profile_repo(state)?;
    repo.get_upload(id)
        .await?
        .ok_or_else(|| ApiError::not_found("upload", id, state.environment))
}

// ------------------------------------------------------------------- uploads

pub async fn upload_profile_file(
    State(state): State<AppState>,
    mut multipart: Multipart,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let mut original = String::from("upload");
    let mut bytes: Option<Vec<u8>> = None;
    while let Some(field) = multipart.next_field().await.map_err(|e| {
        ApiError::from(place_me_core::error::Error::Validation {
            entity: "upload",
            field: FILE_FIELD,
            reason: e.to_string(),
        })
    })? {
        if field.name() != Some(FILE_FIELD) {
            continue;
        }
        // The multipart filename is untrusted; only its basename is kept, and
        // only for display. The stored name comes from the id.
        if let Some(name) = field.file_name() {
            original = name
                .rsplit(['/', '\\'])
                .next()
                .unwrap_or(name)
                .trim()
                .chars()
                .take(120)
                .collect();
        }
        // A client that disconnects mid-upload errors here; that is a bad
        // request, not a reason to abort the process (release uses
        // panic="abort", so an unwrap here would take the server down).
        let data = field.bytes().await.map_err(|e| {
            ApiError::from(place_me_core::error::Error::Validation {
                entity: "upload",
                field: FILE_FIELD,
                reason: format!("upload body could not be read: {e}"),
            })
        })?;
        if bytes.is_none() {
            bytes = Some(data.to_vec());
        }
    }
    let Some(bytes) = bytes else {
        return Err(ApiError::from(place_me_core::error::Error::Validation {
            entity: "upload",
            field: FILE_FIELD,
            reason: "no file field in the request".to_string(),
        }));
    };

    let repo = profile_repo(&state)?;
    let upload = repo.save_upload(&original, &bytes).await?;
    Ok((StatusCode::CREATED, Json(json!(upload))))
}

pub async fn list_profile_uploads(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let repo = profile_repo(&state)?;
    let uploads = repo.list_uploads().await?;
    Ok(Json(json!({ "uploads": uploads })))
}

/// Serve an upload's bytes. The route is the security property, not the file
/// name: files live under the data directory, never under `public/`, so the
/// static handler cannot serve them and a guessed id yields 404.
pub async fn download_profile_upload(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let repo = profile_repo(&state)?;
    let Some((upload, bytes)) = repo.read_upload(&id).await? else {
        return Err(ApiError::not_found("upload", &id, state.environment));
    };
    let mut headers = HeaderMap::new();
    headers.insert(
        header::CONTENT_TYPE,
        upload
            .mime
            .parse()
            .unwrap_or_else(|_| header::HeaderValue::from_static("application/octet-stream")),
    );
    // Filenames in a Content-Disposition header must be quoted and cannot
    // contain a quote or a newline.
    let safe_name = upload
        .original_name
        .replace(['"', '\r', '\n'], "_")
        .chars()
        .take(80)
        .collect::<String>();
    let disposition = format!("inline; filename=\"{safe_name}\"");
    if let Ok(value) = disposition.parse::<header::HeaderValue>() {
        headers.insert(header::CONTENT_DISPOSITION, value);
    }
    headers.insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("no-store"),
    );
    Ok((headers, Bytes::copy_from_slice(&bytes)).into_response())
}

pub async fn delete_profile_upload(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let repo = profile_repo(&state)?;
    repo.delete_upload(&id).await?;
    Ok(Json(json!({ "deleted": true, "id": id })))
}

/// The canonical resume JSON: the one document every template, check and
/// export reads.
///
/// The build is `core::resume_doc::build_resume`, so the rules (omitted empty
/// sections, absolute include switches, private phone/marks/photo, learning
/// completions with their dates) are enforced in one place and unit-tested
/// there. The query flags decide what the caller wants exported; every one of
/// them defaults to private.
pub async fn get_resume_json(
    State(state): State<AppState>,
    Query(q): Query<ResumeQuery>,
) -> Result<Json<Value>, ApiError> {
    let options = ResumeOptions {
        include_phone: q.phone,
        include_marks: q.marks,
        // A photo is never on a resume in this build: the option exists so the
        // default is a decision rather than an omission.
        include_photo: false,
    };
    let doc = profile_repo(&state)?.get().await?;

    // Completed learning entries, with the date each was completed. That date
    // comes from the learning rules' first-transition stamp, which is why a
    // resume can say when something was learned rather than claiming it.
    // `SqliteSkillRepo` and `SqliteProfileRepo` live in `repo_learning` (the
    // former name of the learning module) -- the Phase 1 `profile` row and the
    // Phase 5 document are two different repos with two different shapes.
    let skills = place_me_db::repo_learning::SqliteSkillRepo::new(state.pool.clone())
        .list()
        .await?;
    let learned: Vec<LearnedSkill> = skills
        .into_iter()
        .filter(|s| s.status == place_me_core::enums::SkillStatus::Done)
        .map(|s| LearnedSkill {
            name: s.name,
            completed_at: s.completed_at,
        })
        .collect();

    // `generated_at` is the reading the configured clock resolves, in the
    // user's timezone -- not a wall-clock reading inside the builder, which is
    // what would make two identical requests produce two different documents.
    let today = state.clock().today();
    let resume = build_resume(&doc, &learned, options, &today.to_string());
    Ok(Json(json!(resume)))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TailorInput {
    pub job_description: String,
}

/// `POST /resume/tailor` -- rank the existing entries against a posting.
///
/// The answer is a selection, never a rewrite: entry titles and details are
/// copied from the canonical document, and unmatched terms are reported.
pub async fn tailor_resume(
    State(state): State<AppState>,
    Json(input): Json<TailorInput>,
) -> Result<Json<Value>, ApiError> {
    let doc = profile_repo(&state)?.get().await?;
    let skills = place_me_db::repo_learning::SqliteSkillRepo::new(state.pool.clone())
        .list()
        .await?;
    let learned: Vec<LearnedSkill> = skills
        .into_iter()
        .filter(|s| s.status == place_me_core::enums::SkillStatus::Done)
        .map(|s| LearnedSkill {
            name: s.name,
            completed_at: s.completed_at,
        })
        .collect();
    let today = state.clock().today();
    let resume = build_resume(
        &doc,
        &learned,
        ResumeOptions {
            include_phone: false,
            include_marks: false,
            include_photo: false,
        },
        &today.to_string(),
    );
    let result = resume_tailor::tailor(&resume, &input.job_description).map_err(ApiError::from)?;
    Ok(Json(json!(result)))
}

/// The live preview: the canonical document rendered by the ATS template.
///
/// Served as a full HTML document because the UI embeds it in an iframe, and
/// an iframe needs a document rather than a fragment. The body carries no
/// style of its own beyond the resume rules -- the app's own tokens are the
/// point of previews being comparable.
pub async fn get_resume_preview(
    State(state): State<AppState>,
    Query(q): Query<ResumeQuery>,
) -> Response {
    let template = q.template.clone();
    let (_doc, resume) = canonical(&state, q).await;
    let html = render_html(&resume, &template);
    let page = format!(
        "<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n         <title>Resume preview</title>\n<style>\n{css}\n</style>\n</head>\n<body>\n{html}</body>\n</html>\n",
        css = PREVIEW_CSS,
        html = html,
    );
    let mut headers = HeaderMap::new();
    headers.insert(
        header::CONTENT_TYPE,
        header::HeaderValue::from_static("text/html; charset=utf-8"),
    );
    (
        headers,
        [(header::CACHE_CONTROL, "no-store")],
        Bytes::from(page),
    )
        .into_response()
}

/// Style for the preview document. Plain type sizes and one column, because a
/// preview that looks like a spreadsheet is not previewing a resume.
const PREVIEW_CSS: &str = "body{margin:0;padding:32px;background:#fff;color:#111;font:15px/1.5 -apple-system,Segoe UI,Roboto,Helvetica,Arial,sans-serif;max-width:52rem}.resume h1{font-size:26px;margin:0 0 4px}.resume .contact{color:#444;margin:0 0 16px;font-size:14px}.resume h2{font-size:16px;text-transform:uppercase;letter-spacing:.06em;border-bottom:1px solid #ddd;margin:22px 0 8px;padding-bottom:2px}.resume h3{font-size:15px;margin:10px 0 2px}.resume .subtitle{color:#555;font-weight:400}.resume .dates{color:#555;font-size:13px;margin:0 0 4px}.resume p{margin:0 0 6px}";

/// The ATS check, run on the SAME html the preview shows.
///
/// The check runs against what the template rendered rather than against a list
/// of rules a template claims to follow: the rendered output is the artefact,
/// and a check that does not inspect the artefact can be satisfied by a
/// template that changed after the check was written.
pub async fn get_resume_ats(
    State(state): State<AppState>,
    Query(q): Query<ResumeQuery>,
) -> Result<Json<Value>, ApiError> {
    let template = q.template.clone();
    let (_doc, resume) = canonical(&state, q).await;
    let html = render_html(&resume, &template);
    let report = check_ats_html(&html);
    // The template's own claim travels with the report, so the UI can warn
    // from what the template SAYS about itself and show what the check MEASURED
    // -- and a disagreement between the two is the bug the core test catches.
    // Unknown ids render with the first catalogue template (render_html's
    // fallback), so report that template's meta — the meta must describe
    // the HTML actually checked, never the name the reader typed.
    let meta = template_meta(&template).unwrap_or_else(|| {
        place_me_core::resume_template::all_template_meta()
            .into_iter()
            .next()
            .unwrap_or(template_meta("ats").expect("catalogue always ships ats"))
    });
    Ok(Json(json!({
        "template": meta,
        "report": report,
    })))
}

/// The five templates, for the picker.
pub async fn list_resume_templates() -> Json<Value> {
    // `all_template_meta`, not the raw table: the table is `&[Template]` with a
    // `Copy` spec and no wire shape, so serialising it directly would ship the
    // layout internals to the picker and omit `atsSafe`.
    Json(json!({ "templates": place_me_core::resume_template::all_template_meta() }))
}

/// Build the canonical document the same way the JSON route does, so the
/// preview, the check and the export cannot disagree about the input.
async fn canonical(
    state: &AppState,
    q: ResumeQuery,
) -> (ProfileDoc, place_me_core::resume_doc::ResumeDoc) {
    let options = ResumeOptions {
        include_phone: q.phone,
        include_marks: q.marks,
        include_photo: false,
    };
    let doc = match profile_repo(state) {
        Ok(repo) => repo.get().await.unwrap_or_default(),
        Err(_) => ProfileDoc::default(),
    };
    let learned: Vec<LearnedSkill> =
        match place_me_db::repo_learning::SqliteSkillRepo::new(state.pool.clone())
            .list()
            .await
        {
            Ok(skills) => skills
                .into_iter()
                .filter(|s| s.status == place_me_core::enums::SkillStatus::Done)
                .map(|s| LearnedSkill {
                    name: s.name,
                    completed_at: s.completed_at,
                })
                .collect(),
            Err(_) => Vec::new(),
        };
    let today = state.clock().today().to_string();
    let resume = build_resume(&doc, &learned, options, &today);
    (doc, resume)
}

/// Serve an export.
///
/// Every format is built from the SAME canonical document as the preview and
/// the check, so what the reader previewed is what they download. A filename is
/// attached rather than rendered inline: these are downloads.
fn export(bytes: Vec<u8>, content_type: &'static str, filename: &str) -> axum::response::Response {
    let mut headers = HeaderMap::new();
    headers.insert(
        header::CONTENT_TYPE,
        header::HeaderValue::from_static(content_type),
    );
    // The name is quoted and stripped of anything a header cannot carry, and
    // it is built here rather than taken from the request.
    let safe: String = filename
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        .collect();
    if let Ok(value) = format!("attachment; filename=\"{safe}\"").parse() {
        headers.insert(header::CONTENT_DISPOSITION, value);
    }
    (headers, Bytes::from(bytes)).into_response()
}

/// A PDF with a real text layer, which is the whole point of the format.
pub async fn export_pdf(
    State(state): State<AppState>,
    Query(q): Query<ResumeQuery>,
) -> axum::response::Response {
    let (_doc, resume) = canonical(&state, q).await;
    match place_me_core::resume_export::to_pdf(&resume) {
        Ok(bytes) => export(bytes, "application/pdf", "resume.pdf"),
        Err(e) => ApiError::from(CoreError::Internal(e.to_string())).into_response(),
    }
}

pub async fn export_docx(
    State(state): State<AppState>,
    Query(q): Query<ResumeQuery>,
) -> axum::response::Response {
    let (_doc, resume) = canonical(&state, q).await;
    match place_me_core::resume_export::to_docx(&resume) {
        Ok(bytes) => export(bytes, DOCX_MIME, "resume.docx"),
        Err(e) => ApiError::from(CoreError::Internal(e.to_string())).into_response(),
    }
}

const DOCX_MIME: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";

/// Plain text, for a paste box that will not accept a file.
pub async fn export_txt(
    State(state): State<AppState>,
    Query(q): Query<ResumeQuery>,
) -> axum::response::Response {
    let (_doc, resume) = canonical(&state, q).await;
    export(
        place_me_core::resume_export::to_txt(&resume).into_bytes(),
        "text/plain; charset=utf-8",
        "resume.txt",
    )
}

/// The canonical document itself, for a reader who wants the source of truth.
pub async fn export_json(
    State(state): State<AppState>,
    Query(q): Query<ResumeQuery>,
) -> axum::response::Response {
    let (_doc, resume) = canonical(&state, q).await;
    export(
        serde_json::to_vec_pretty(&resume).unwrap_or_default(),
        "application/json; charset=utf-8",
        "resume.json",
    )
}

/// `?phone=true` and `?marks=true` are the opt-ins. A request that asks for
/// the phone is the caller saying so out loud; the document's own private
/// default stays where it is, so a template that forgets to ask cannot leak.
#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ResumeQuery {
    #[serde(default)]
    pub phone: bool,
    #[serde(default)]
    pub marks: bool,
    /// The template to render. An unknown id falls back to the ATS template in
    /// `resume_template::render_html`, so a typo costs the reader a familiar
    /// resume rather than an error.
    #[serde(default = "default_template")]
    pub template: String,
}

fn default_template() -> String {
    "ats".into()
}

pub fn routes() -> Router<AppState> {
    // `get` builds the initial MethodRouter; `.put`, `.delete` and `.post` are
    // methods on it, so they are not functions to import.
    use axum::routing::get;
    // Mounted under `/resume` by the router, so these paths are relative:
    // the document is `/resume/profile`, uploads `/resume/profile/uploads`.
    Router::new()
        .route(
            "/profile",
            get(get_profile).put(put_profile).delete(delete_profile),
        )
        .route(
            "/profile/uploads",
            get(list_profile_uploads).post(upload_profile_file),
        )
        .route(
            "/profile/uploads/{id}",
            get(download_profile_upload).delete(delete_profile_upload),
        )
        .route("/json", get(get_resume_json))
        .route("/tailor", axum::routing::post(tailor_resume))
        .route("/preview", get(get_resume_preview))
        .route("/ats", get(get_resume_ats))
        .route("/export.pdf", get(export_pdf))
        .route("/export.docx", get(export_docx))
        .route("/export.txt", get(export_txt))
        .route("/export.json", get(export_json))
        .route("/templates", get(list_resume_templates))
}
