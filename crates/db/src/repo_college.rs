//! College record storage.
//!
//! The record owns its field rows and subject rows. Ordering is newest upload
//! first; subject rows keep the order the transcript printed them in, because
//! that order is part of how a reader checks the extraction.
//!
//! Parsed values are written once and never overwritten by an edit. The reader's
//! `value` and the `corrected` flag are the only things an update touches, so the
//! original is always available for comparison.

use chrono::{DateTime, Utc};
use sqlx::SqlitePool;

use career_os_core::college::{
    clean, CollegeField, CollegeRecord, CollegeSubject, CollegeSubjectInput,
};

use crate::error::Result;
use crate::row::{flag, int, opt_string, string, wire_instant};

const RECORD_COLUMNS: &str =
    "id, source_doc_id, source_title, extraction_method, extraction_note, \
     raw_text, raw_text_chars, resume_entry_id, created_at, updated_at";

const FIELD_COLUMNS: &str = "record_id, field, extracted_value, value, evidence, corrected";

const SUBJECT_COLUMNS: &str = "id, record_id, semester, code, name, attendance, internal_marks, \
     external_marks, total_marks, max_marks, grade, credits, evidence, extracted_json, corrected";

fn map_record(row: &sqlx::sqlite::SqliteRow) -> CollegeRecord {
    CollegeRecord {
        id: string(row, "id"),
        source_doc_id: opt_string(row, "source_doc_id"),
        source_title: opt_string(row, "source_title"),
        extraction_method: string(row, "extraction_method"),
        extraction_note: opt_string(row, "extraction_note"),
        raw_text: opt_string(row, "raw_text"),
        raw_text_chars: int(row, "raw_text_chars"),
        resume_entry_id: opt_string(row, "resume_entry_id"),
        created_at: string(row, "created_at"),
        updated_at: string(row, "updated_at"),
    }
}

fn map_field(row: &sqlx::sqlite::SqliteRow) -> CollegeField {
    CollegeField {
        field: string(row, "field"),
        extracted_value: opt_string(row, "extracted_value"),
        value: opt_string(row, "value"),
        evidence: opt_string(row, "evidence"),
        corrected: flag(row, "corrected"),
    }
}

fn map_subject(row: &sqlx::sqlite::SqliteRow) -> CollegeSubject {
    CollegeSubject {
        id: string(row, "id"),
        semester: opt_string(row, "semester"),
        code: opt_string(row, "code"),
        name: opt_string(row, "name"),
        attendance: opt_string(row, "attendance"),
        internal_marks: opt_string(row, "internal_marks"),
        external_marks: opt_string(row, "external_marks"),
        total_marks: opt_string(row, "total_marks"),
        max_marks: opt_string(row, "max_marks"),
        grade: opt_string(row, "grade"),
        credits: opt_string(row, "credits"),
        evidence: opt_string(row, "evidence"),
        extracted: opt_string(row, "extracted_json")
            .and_then(|raw| serde_json::from_str(&raw).ok()),
        corrected: flag(row, "corrected"),
    }
}

#[derive(Debug, Clone)]
pub struct SqliteCollegeRepo {
    pool: SqlitePool,
}

impl SqliteCollegeRepo {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub async fn list(&self) -> Result<Vec<CollegeRecord>> {
        let rows = sqlx::query(&format!(
            "SELECT {RECORD_COLUMNS} FROM college_records ORDER BY created_at DESC"
        ))
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.iter().map(map_record).collect())
    }

    pub async fn get(&self, id: &str) -> Result<Option<CollegeRecord>> {
        let row = sqlx::query(&format!(
            "SELECT {RECORD_COLUMNS} FROM college_records WHERE id = ?"
        ))
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.as_ref().map(map_record))
    }

    pub async fn fields(&self, record_id: &str) -> Result<Vec<CollegeField>> {
        let rows = sqlx::query(&format!(
            "SELECT {FIELD_COLUMNS} FROM college_fields WHERE record_id = ?
             ORDER BY rowid"
        ))
        .bind(record_id)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.iter().map(map_field).collect())
    }

    pub async fn subjects(&self, record_id: &str) -> Result<Vec<CollegeSubject>> {
        let rows = sqlx::query(&format!(
            "SELECT {SUBJECT_COLUMNS} FROM college_subjects WHERE record_id = ?
             ORDER BY position ASC"
        ))
        .bind(record_id)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.iter().map(map_subject).collect())
    }

    pub async fn create(
        &self,
        now: DateTime<Utc>,
        record: &CollegeRecord,
        fields: &[CollegeField],
        subjects: &[CollegeSubject],
    ) -> Result<CollegeRecord> {
        let stamp = wire_instant(now);
        let mut tx = self.pool.begin().await?;
        sqlx::query(
            "INSERT INTO college_records
               (id, source_doc_id, source_title, extraction_method, extraction_note,
                raw_text, raw_text_chars, resume_entry_id, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, NULL, ?, ?)",
        )
        .bind(&record.id)
        .bind(record.source_doc_id.as_deref())
        .bind(record.source_title.as_deref())
        .bind(&record.extraction_method)
        .bind(record.extraction_note.as_deref())
        .bind(record.raw_text.as_deref())
        .bind(record.raw_text_chars)
        .bind(&stamp)
        .bind(&stamp)
        .execute(&mut *tx)
        .await?;

        for field in fields {
            sqlx::query(
                "INSERT INTO college_fields
                   (record_id, field, extracted_value, value, evidence, corrected)
                 VALUES (?, ?, ?, ?, ?, ?)",
            )
            .bind(&record.id)
            .bind(&field.field)
            .bind(field.extracted_value.as_deref())
            .bind(field.value.as_deref())
            .bind(field.evidence.as_deref())
            .bind(i64::from(field.corrected))
            .execute(&mut *tx)
            .await?;
        }

        for (position, subject) in subjects.iter().enumerate() {
            sqlx::query(
                "INSERT INTO college_subjects
                   (id, record_id, position, semester, code, name, attendance,
                    internal_marks, external_marks, total_marks, max_marks, grade,
                    credits, evidence, extracted_json, corrected)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(&subject.id)
            .bind(&record.id)
            .bind(position as i64)
            .bind(subject.semester.as_deref())
            .bind(subject.code.as_deref())
            .bind(subject.name.as_deref())
            .bind(subject.attendance.as_deref())
            .bind(subject.internal_marks.as_deref())
            .bind(subject.external_marks.as_deref())
            .bind(subject.total_marks.as_deref())
            .bind(subject.max_marks.as_deref())
            .bind(subject.grade.as_deref())
            .bind(subject.credits.as_deref())
            .bind(subject.evidence.as_deref())
            .bind(subject.extracted.as_ref().map(|v| v.to_string()))
            .bind(i64::from(subject.corrected))
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        self.get(&record.id).await?.ok_or_else(|| {
            crate::error::DbError::Query(
                "the college record could not be read back after it was written".into(),
            )
        })
    }

    /// Replace the reader-editable values. Parsed values and evidence are left
    /// alone; subject rows are matched by id so their parsed JSON survives.
    pub async fn update_values(
        &self,
        now: DateTime<Utc>,
        record_id: &str,
        fields: &[(String, Option<String>)],
        subjects: &[CollegeSubjectInput],
    ) -> Result<bool> {
        if self.get(record_id).await?.is_none() {
            return Ok(false);
        }
        let existing = self.subjects(record_id).await?;
        let mut tx = self.pool.begin().await?;
        for (field, value) in fields {
            let next = clean(value.clone());
            sqlx::query(
                "UPDATE college_fields
                    SET value = ?, corrected = CASE
                        WHEN ? IS NULL THEN (extracted_value IS NOT NULL)
                        ELSE (extracted_value IS NULL OR extracted_value != ?)
                    END
                  WHERE record_id = ? AND field = ?",
            )
            .bind(next.as_deref())
            .bind(next.as_deref())
            .bind(next.as_deref())
            .bind(record_id)
            .bind(field)
            .execute(&mut *tx)
            .await?;
        }

        sqlx::query("DELETE FROM college_subjects WHERE record_id = ?")
            .bind(record_id)
            .execute(&mut *tx)
            .await?;
        for (position, input) in subjects.iter().enumerate() {
            let prior = input
                .id
                .as_deref()
                .and_then(|id| existing.iter().find(|subject| subject.id == id).cloned());
            let id = prior
                .as_ref()
                .map(|s| s.id.clone())
                .or_else(|| input.id.clone())
                .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
            let mut subject = prior.unwrap_or_else(|| CollegeSubject {
                id: id.clone(),
                semester: None,
                code: None,
                name: None,
                attendance: None,
                internal_marks: None,
                external_marks: None,
                total_marks: None,
                max_marks: None,
                grade: None,
                credits: None,
                evidence: None,
                extracted: None,
                corrected: true,
            });
            subject.id = id.clone();
            subject.replace_values(input);
            sqlx::query(
                "INSERT INTO college_subjects
                   (id, record_id, position, semester, code, name, attendance,
                    internal_marks, external_marks, total_marks, max_marks, grade,
                    credits, evidence, extracted_json, corrected)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(&subject.id)
            .bind(record_id)
            .bind(position as i64)
            .bind(subject.semester.as_deref())
            .bind(subject.code.as_deref())
            .bind(subject.name.as_deref())
            .bind(subject.attendance.as_deref())
            .bind(subject.internal_marks.as_deref())
            .bind(subject.external_marks.as_deref())
            .bind(subject.total_marks.as_deref())
            .bind(subject.max_marks.as_deref())
            .bind(subject.grade.as_deref())
            .bind(subject.credits.as_deref())
            .bind(subject.evidence.as_deref())
            .bind(subject.extracted.as_ref().map(|v| v.to_string()))
            .bind(i64::from(subject.corrected))
            .execute(&mut *tx)
            .await?;
        }

        sqlx::query("UPDATE college_records SET updated_at = ? WHERE id = ?")
            .bind(wire_instant(now))
            .bind(record_id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(true)
    }

    pub async fn set_resume_entry(
        &self,
        now: DateTime<Utc>,
        record_id: &str,
        entry_id: &str,
    ) -> Result<()> {
        sqlx::query("UPDATE college_records SET resume_entry_id = ?, updated_at = ? WHERE id = ?")
            .bind(entry_id)
            .bind(wire_instant(now))
            .bind(record_id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn delete(&self, id: &str) -> Result<bool> {
        let out = sqlx::query("DELETE FROM college_records WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(out.rows_affected() > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use career_os_core::college::{parse, ParsedField};

    async fn repo() -> SqliteCollegeRepo {
        let path =
            std::env::temp_dir().join(format!("career-os-college-{}.db", uuid::Uuid::new_v4()));
        let pool = crate::pool::open(path.to_str().unwrap(), 1).await.unwrap();
        SqliteCollegeRepo::new(pool)
    }

    fn record(id: &str) -> CollegeRecord {
        CollegeRecord {
            id: id.into(),
            source_doc_id: None,
            source_title: Some("Transcript".into()),
            extraction_method: "text-layer".into(),
            extraction_note: None,
            raw_text: Some("CGPA: 8.7".into()),
            raw_text_chars: 8,
            resume_entry_id: None,
            created_at: String::new(),
            updated_at: String::new(),
        }
    }

    fn fields() -> Vec<CollegeField> {
        let parsed = parse("Institution: Example College\nCGPA: 8.7");
        parsed
            .fields
            .iter()
            .map(|f: &ParsedField| CollegeField::from_parsed(f))
            .collect()
    }

    #[tokio::test]
    async fn a_record_round_trips_with_its_fields() {
        let repo = repo().await;
        repo.create(Utc::now(), &record("c1"), &fields(), &[])
            .await
            .unwrap();
        let got = repo.get("c1").await.unwrap().unwrap();
        assert_eq!(got.source_title.as_deref(), Some("Transcript"));
        let fields = repo.fields("c1").await.unwrap();
        let cgpa = fields.iter().find(|f| f.field == "cgpa").unwrap();
        assert_eq!(cgpa.value.as_deref(), Some("8.7"));
    }

    #[tokio::test]
    async fn an_edit_preserves_the_parsed_value() {
        let repo = repo().await;
        repo.create(Utc::now(), &record("c2"), &fields(), &[])
            .await
            .unwrap();
        let update = vec![("cgpa".to_string(), Some("8.80".to_string()))];
        repo.update_values(Utc::now(), "c2", &update, &[])
            .await
            .unwrap();
        let fields = repo.fields("c2").await.unwrap();
        let cgpa = fields.iter().find(|f| f.field == "cgpa").unwrap();
        assert_eq!(cgpa.extracted_value.as_deref(), Some("8.7"));
        assert_eq!(cgpa.value.as_deref(), Some("8.80"));
        assert!(cgpa.corrected);
    }
}
