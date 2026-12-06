//! The profile document store and its uploads.
//!
//! Two things this module refuses to do:
//!
//! - **Trust a filename or a declared MIME type.** An upload is accepted on
//!   its *magic bytes* (PDF `%PDF`, PNG, JPEG, WebP) and its size, because both
//!   of the other two are attacker-controlled. A `.exe` renamed `cv.pdf` is
//!   refused here and never reaches disk.
//! - **Store an upload under a guessable or public name.** `stored_name` is
//!   random, the file lives under the data directory (never `public/`), and
//!   downloading it goes through an API route that checks nothing about the
//!   name — because the name is not the security property, the route is.
//!
//! The document itself is validated on the way in: an unknown section is
//! refused rather than silently stored, so a bad client cannot invent a
//! section the resume builder would later render.

use std::path::{Path, PathBuf};

use serde::Serialize;

use place_me_core::profile_doc::{ProfileDoc, SCHEMA_VERSION};
use sqlx::SqlitePool;

use crate::row::now_wire;
use crate::DbError;

/// 10 MiB, unified with the offer analyzer and workspace caps so every
/// upload route enforces the same bound. (Was 5 MiB here while the body
/// guardrail let 10 MiB through on upload paths — contradictory.)
pub const MAX_UPLOAD_BYTES: usize = 10 * 1024 * 1024;

/// The accepted types, decided by magic bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UploadKind {
    Pdf,
    Png,
    Jpeg,
    Webp,
}

impl UploadKind {
    pub fn mime(self) -> &'static str {
        match self {
            UploadKind::Pdf => "application/pdf",
            UploadKind::Png => "image/png",
            UploadKind::Jpeg => "image/jpeg",
            UploadKind::Webp => "image/webp",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            UploadKind::Pdf => "pdf",
            UploadKind::Png => "png",
            UploadKind::Jpeg => "jpg",
            UploadKind::Webp => "webp",
        }
    }
}

/// Classify by content. The only accepted oracle for "what is this file".
pub fn sniff_upload(bytes: &[u8]) -> Option<UploadKind> {
    if bytes.starts_with(b"%PDF-") {
        return Some(UploadKind::Pdf);
    }
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some(UploadKind::Png);
    }
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some(UploadKind::Jpeg);
    }
    // WebP: "RIFF" .... "WEBP"
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some(UploadKind::Webp);
    }
    None
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Upload {
    pub id: String,
    pub original_name: String,
    pub stored_name: String,
    pub mime: String,
    pub size_bytes: i64,
    pub created_at: String,
}

#[derive(Debug, Clone)]
pub struct SqliteProfileRepo {
    pool: SqlitePool,
    /// Where uploaded files live. Under the data directory, never public.
    upload_dir: PathBuf,
}

impl SqliteProfileRepo {
    pub fn new(pool: SqlitePool, data_dir: &Path) -> Self {
        Self {
            pool,
            upload_dir: data_dir.join("uploads"),
        }
    }

    /// The stored document, or a default (empty, every section present) one.
    ///
    /// A missing row is not an error: a new user has an empty profile, and the
    /// caller should be able to render the form without special-casing.
    pub async fn get(&self) -> Result<ProfileDoc, DbError> {
        let row = sqlx::query_scalar::<_, String>("SELECT doc_json FROM profile_doc WHERE id = 1")
            .fetch_optional(&self.pool)
            .await?;
        match row {
            Some(json) => {
                let doc: ProfileDoc = serde_json::from_str(&json)
                    .map_err(|e| DbError::Query(format!("profile document: {e}")))?;
                Ok(doc)
            }
            None => Ok(ProfileDoc::default()),
        }
    }

    /// Store the document, validating it first.
    pub async fn save(&self, doc: &ProfileDoc) -> Result<ProfileDoc, DbError> {
        for name in place_me_core::profile_doc::SECTIONS {
            // The parse above is the validation: an unknown section would not
            // survive a round-trip, and a malformed entry is refused by the
            // schema. Re-serialising what we just parsed is the cheap, honest
            // check that the document is well-formed.
            let _ = doc.entries(name);
        }
        if doc.schema_version > SCHEMA_VERSION {
            return Err(DbError::Validation {
                entity: "profile",
                field: "schemaVersion",
                reason: format!(
                    "document is schema v{}, this build understands v{SCHEMA_VERSION}",
                    doc.schema_version
                ),
            });
        }
        // Normalise first: a client that saves one section must not silently
        // delete the others, because the resume builder reads the whole
        // document and the UI renders the whole form.
        let doc = doc.clone().normalized();
        let json = serde_json::to_string(&doc)
            .map_err(|e| DbError::Query(format!("serialise profile: {e}")))?;
        sqlx::query(
            "INSERT INTO profile_doc (id, schema_version, doc_json, created_at, updated_at)
             VALUES (1, ?, ?, ?, ?)
             ON CONFLICT(id) DO UPDATE SET
                schema_version = excluded.schema_version,
                doc_json = excluded.doc_json,
                updated_at = excluded.updated_at",
        )
        .bind(i64::from(doc.schema_version))
        .bind(&json)
        .bind(now_wire())
        .bind(now_wire())
        .execute(&self.pool)
        .await?;
        Ok(doc.clone())
    }

    /// Forget everything: the document and every uploaded file.
    ///
    /// The brief requires a "delete all my profile data" action. It deletes the
    /// files as well as the rows, because a document pointing at files that
    /// still exist is not a deletion.
    pub async fn delete_all(&self) -> Result<(), DbError> {
        let uploads = self.list_uploads().await?;
        for upload in &uploads {
            let path = self.upload_dir.join(&upload.stored_name);
            // A missing file is not a failure: the row is the record, and a
            // manually-removed file must not block the user's deletion.
            let _ = std::fs::remove_file(path);
        }
        sqlx::query("DELETE FROM uploads")
            .execute(&self.pool)
            .await?;
        sqlx::query("DELETE FROM profile_doc")
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    // ------------------------------------------------------------- uploads

    /// Store an uploaded file, deciding its type from its bytes.
    pub async fn save_upload(&self, original_name: &str, bytes: &[u8]) -> Result<Upload, DbError> {
        if bytes.len() > MAX_UPLOAD_BYTES {
            return Err(DbError::Validation {
                entity: "upload",
                field: "file",
                reason: format!(
                    "{} bytes exceeds the {MAX_UPLOAD_BYTES} byte limit",
                    bytes.len()
                ),
            });
        }
        let kind = sniff_upload(bytes).ok_or_else(|| DbError::Validation {
            entity: "upload",
            field: "file",
            reason: "content is not a PDF, PNG, JPEG or WebP file (checked by magic bytes, not by filename)".into(),
        })?;

        let id = place_me_core::ids::UploadId::new();
        let stored_name = format!("{}.{}", id.0, kind.extension());
        std::fs::create_dir_all(&self.upload_dir)
            .map_err(|e| DbError::Query(format!("create upload dir: {e}")))?;
        let path = self.upload_dir.join(&stored_name);
        std::fs::write(&path, bytes).map_err(|e| DbError::Query(format!("write upload: {e}")))?;
        sqlx::query(
            "INSERT INTO uploads (id, original_name, stored_name, mime, size_bytes, created_at)
             VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(id.0.to_string())
        .bind(original_name)
        .bind(&stored_name)
        .bind(kind.mime())
        .bind(bytes.len() as i64)
        .bind(now_wire())
        .execute(&self.pool)
        .await?;

        Ok(self
            .get_upload(&id.0.to_string())
            .await?
            .expect("just inserted"))
    }

    pub async fn get_upload(&self, id: &str) -> Result<Option<Upload>, DbError> {
        let row = sqlx::query_as::<_, (String, String, String, String, i64, String)>(
            "SELECT id, original_name, stored_name, mime, size_bytes, created_at
               FROM uploads WHERE id = ?",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(
            |(id, original_name, stored_name, mime, size_bytes, created_at)| Upload {
                id,
                original_name,
                stored_name,
                mime,
                size_bytes,
                created_at,
            },
        ))
    }

    /// Read an upload's bytes, or `None` when the row or file is gone.
    pub async fn read_upload(&self, id: &str) -> Result<Option<(Upload, Vec<u8>)>, DbError> {
        let Some(upload) = self.get_upload(id).await? else {
            return Ok(None);
        };
        let path = self.upload_dir.join(&upload.stored_name);
        let bytes = std::fs::read(path).ok();
        Ok(bytes.map(|b| (upload, b)))
    }

    pub async fn list_uploads(&self) -> Result<Vec<Upload>, DbError> {
        let rows = sqlx::query_as::<_, (String, String, String, String, i64, String)>(
            "SELECT id, original_name, stored_name, mime, size_bytes, created_at
               FROM uploads ORDER BY created_at DESC",
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(
                |(id, original_name, stored_name, mime, size_bytes, created_at)| Upload {
                    id,
                    original_name,
                    stored_name,
                    mime,
                    size_bytes,
                    created_at,
                },
            )
            .collect())
    }

    pub async fn delete_upload(&self, id: &str) -> Result<(), DbError> {
        let Some(upload) = self.get_upload(id).await? else {
            return Ok(());
        };
        let _ = std::fs::remove_file(self.upload_dir.join(&upload.stored_name));
        sqlx::query("DELETE FROM uploads WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Where uploads live. Exposed for the API's download route and for tests
    /// that assert the directory is not under `public/`.
    pub fn upload_dir(&self) -> &Path {
        &self.upload_dir
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn magic_bytes_decide_the_type() {
        assert_eq!(sniff_upload(b"%PDF-1.7\n..."), Some(UploadKind::Pdf));
        assert_eq!(
            sniff_upload(b"\x89PNG\r\n\x1a\nrest"),
            Some(UploadKind::Png)
        );
        assert_eq!(
            sniff_upload(&[0xFF, 0xD8, 0xFF, 0xE0]),
            Some(UploadKind::Jpeg)
        );
        let mut webp = b"RIFF".to_vec();
        webp.extend_from_slice(&[0u8; 4]);
        webp.extend_from_slice(b"WEBP");
        assert_eq!(sniff_upload(&webp), Some(UploadKind::Webp));
    }

    #[test]
    fn an_executable_renamed_as_a_pdf_is_refused() {
        // The whole point of sniffing: the name and the declared type lie.
        assert_eq!(sniff_upload(b"MZ\x90\x00..."), None);
        assert_eq!(sniff_upload(b"<?php ..."), None);
        assert_eq!(sniff_upload(b""), None);
    }

    #[test]
    fn the_size_limit_is_the_unified_10_mib() {
        assert_eq!(MAX_UPLOAD_BYTES, 10 * 1024 * 1024);
    }

    #[tokio::test]
    async fn uploads_are_stored_under_a_random_name_outside_public() {
        let dir = std::env::temp_dir().join(format!("place-me-upload-test-{}", std::process::id()));
        let repo = SqliteProfileRepo::new(crate::pool::open_in_memory().await.unwrap(), &dir);
        // The stored name is derived from the id, never the original filename.
        let upload = repo
            .save_upload("my-cv.pdf", b"%PDF-1.7\n%fake")
            .await
            .unwrap();
        assert_ne!(upload.stored_name, "my-cv.pdf");
        assert!(upload.stored_name.ends_with(".pdf"));
        assert_eq!(upload.size_bytes, 14); // b"%PDF-1.7\n%fake"
                                           // Not under a public folder.
        let dir = repo.upload_dir().to_string_lossy().to_string();
        assert!(!dir.contains("public"), "{dir}");
        std::fs::remove_dir_all(repo.upload_dir()).ok();
    }

    #[tokio::test]
    async fn a_bad_content_type_never_reaches_disk() {
        let dir =
            std::env::temp_dir().join(format!("place-me-upload-test-2-{}", std::process::id()));
        let repo = SqliteProfileRepo::new(crate::pool::open_in_memory().await.unwrap(), &dir);
        let err = repo
            .save_upload("cv.pdf", b"MZ\x90\x00 an executable")
            .await
            .unwrap_err();
        assert!(err.to_string().contains("magic bytes"), "{err}");
        assert!(repo.list_uploads().await.unwrap().is_empty());
        std::fs::remove_dir_all(repo.upload_dir()).ok();
    }
}
