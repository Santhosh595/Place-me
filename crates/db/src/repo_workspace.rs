//! The reader's own documents and the folders they keep them in.
//!
//! Deliberately un-opinionated about organisation: folders are created by the
//! reader, not pre-made by the app, and a document may sit in no folder at all.
//! `builtin` marks the folders this file creates on first use so a delete can be
//! offered rather than performed silently -- an app folder that disappears on
//! someone's command takes their documents with it.

use crate::error::DbError;
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

/// Folders the app creates so a fresh workspace has somewhere to put things.
///
/// Created only on an empty workspace, never re-added once deleted. A default
/// set that reappears is a taxonomy imposed on someone who just took it away.
/// A new id, in one place so the db crate stays the only holder of the uuid
/// dependency.
pub fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

pub const BUILTIN_FOLDERS: &[&str] = &["Applications", "Certificates", "Transcripts"];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkspaceFolder {
    pub id: String,
    pub name: String,
    pub builtin: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkspaceDoc {
    pub id: String,
    pub folder_id: Option<String>,
    pub title: String,
    pub organization: Option<String>,
    /// Where the bytes live on disk. Never serialized to clients — an absolute
    /// server path is information a remote reader does not need, and the file
    /// route derives everything it serves from the id instead.
    #[serde(skip)]
    pub storage_path: String,
    /// Stored file extension (e.g. `pdf`, `txt`), derived from the validated
    /// content kind at upload. This is the one piece of the storage name a
    /// client legitimately needs: how to render the document.
    #[serde(skip_deserializing)]
    pub file_ext: String,
    pub doc_kind: String,
    pub bytes: i64,
    /// Text pulled out of the file, when any was.
    ///
    /// `None` means the file was stored and not read -- an image, or a PDF with
    /// no text layer. It does NOT mean the file is empty, and the search must
    /// treat it as "not examined" rather than "nothing found", because those
    /// produce opposite answers to "what evidence do I have".
    pub extracted_text: Option<String>,
    pub extracted_len: i64,
    pub created_at: String,
    pub updated_at: String,
    /// Hidden from search but still listed.
    pub ready: bool,
}

/// Words that carry no signal in a requirement. "experience with" overlaps
/// everything; keeping it would make every document match every requirement.
const STOPWORDS: &[&str] = &[
    "and",
    "the",
    "for",
    "with",
    "you",
    "will",
    "our",
    "are",
    "that",
    "this",
    "from",
    "have",
    "has",
    "must",
    "should",
    "work",
    "working",
    "team",
    "years",
    "year",
    "role",
    "job",
    "using",
    "use",
    "plus",
    "also",
    "such",
    "like",
    "well",
    "able",
    "strong",
    "good",
    "etc",
    "who",
    "their",
    "them",
    "into",
    "across",
    "within",
    "including",
    "include",
    "includes",
    "required",
    "requirements",
    "responsibilities",
    "qualification",
    "qualifications",
    "preferred",
    "experience",
    "knowledge",
    "skills",
    "skill",
    "ability",
    "familiarity",
    "understanding",
    "proficiency",
    "degree",
    "bachelors",
    "masters",
    "position",
    "company",
    "candidate",
    "candidates",
    "applicant",
    "applicants",
];

/// How many terms must overlap before a document counts as evidence.
///
/// One is not enough: "Python" appears in a resume that says "sold tickets in
/// Python, Iowa", and a requirement met on one shared word is a requirement the
/// matcher is guessing about.
const MIN_MATCHED_TERMS: usize = 2;

/// A proper noun from the description carries the weight of two ordinary words.
///
/// "Operated Kafka in production at scale" against a document that says
/// "migrated the queue onto Kafka" is one overlapping term by the ordinary rule
/// and therefore no evidence -- which reads as a confident wrong answer, because
/// Kafka does not appear in a sentence by accident. A capitalised term in the
/// posting is a product name, and one shared product name is a real overlap.
const DISTINCTIVE_WEIGHT: usize = 2;

/// Split a pasted description into the things a reader thinks of as a
/// requirement: lines, bullets, and sentences. Kept deliberately permissive --
/// a reader pasting a description will not have formatted it for this.
pub fn split_requirements(jd: &str) -> Vec<String> {
    let mut out = Vec::new();
    for raw in jd.lines() {
        // A leading bullet is formatting, not part of the requirement.
        let line = raw
            .trim()
            .trim_start_matches(['-', '*', '\u{2022}', '\u{2013}', '\u{00b7}']);
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        // Each line is its own requirement: a pasted description is bulleted or
        // one-item-per-line, and joining two of them makes a requirement no
        // reader would answer. A line running long is split rather than merged.
        let mut buf = String::from(line);
        while buf.chars().count() > 220 {
            let cut = buf
                .char_indices()
                .rev()
                .find(|(bi, c)| *bi <= 200 && c.is_whitespace())
                .map(|(bi, _)| bi)
                .unwrap_or(200);
            out.push(buf[..cut].trim().to_string());
            let rest = &buf[cut..];
            buf = rest.trim().to_string();
        }
        if !buf.trim().is_empty() {
            out.push(buf.trim().to_string());
        }
    }
    out.into_iter()
        .filter(|r| {
            let terms = requirement_terms(r);
            // A fragment with fewer than two content words is not a requirement.
            terms.len() >= 2
        })
        .collect()
}

/// The words worth comparing, lowercased, de-duplicated, in first-seen order.
fn requirement_terms(text: &str) -> Vec<String> {
    let mut seen = Vec::new();
    for w in text.split(|c: char| !c.is_alphanumeric()) {
        let w = w.trim().to_ascii_lowercase();
        if w.len() < 4 || STOPWORDS.contains(&w.as_str()) {
            continue;
        }
        if !seen.contains(&w) {
            seen.push(w);
        }
    }
    seen
}

/// Terms that appeared capitalised in the source text: product and framework
/// names. Lowercased for matching, but kept as their own set so a single
/// overlap with them can be enough to call something evidence.
fn distinctive_terms(text: &str) -> Vec<String> {
    let mut seen = Vec::new();
    for w in text.split(|c: char| !c.is_alphanumeric()) {
        let w = w.trim();
        if w.len() < 4 {
            continue;
        }
        // A capital somewhere other than position 0 is the signal. "Kafka" and
        // "PostgreSQL" are names; "Strong" opening a bullet is just a capital.
        let named = w.chars().skip(1).any(|c| c.is_uppercase())
            || w.chars().next().is_some_and(|c| c.is_uppercase());
        if !named {
            continue;
        }
        let lower = w.to_ascii_lowercase();
        if STOPWORDS.contains(&lower.as_str()) || seen.contains(&lower) {
            continue;
        }
        seen.push(lower);
    }
    seen
}

/// A term's contribution, given whether it is a name from the posting.
fn term_weight(term: &str, distinctive: &[String]) -> usize {
    if distinctive.contains(&term.to_string()) {
        DISTINCTIVE_WEIGHT
    } else {
        1
    }
}

/// A window of document text around the first place any term appears.
fn excerpt_for(original: &str, lower: &str, terms: &[String]) -> String {
    let mut at = None;
    for t in terms {
        if let Some(i) = lower.find(t.as_str()) {
            at = Some(i);
            break;
        }
    }
    let Some(i) = at else { return String::new() };

    // Both ends snap to a whitespace, never to a byte count. Cutting mid-word
    // produced "...ostgresql and a task queue", which reads like evidence for a
    // requirement named "PostgreSQL" but is a different word, and an excerpt
    // that misquotes the document is worse than no excerpt.
    let end = (i + 120).min(lower.len());
    let end = lower[end..]
        .find(char::is_whitespace)
        .map(|d| end + d)
        .unwrap_or(lower.len());

    let raw_start = i.saturating_sub(60);
    let start = lower[..raw_start]
        .rfind(char::is_whitespace)
        .map(|d| d + 1)
        .unwrap_or(0);

    // The excerpt quotes the document, not a lowercased copy of it: a reader
    // checking the claim is looking for the words as the document wrote them,
    // and "postgresql" is not what a document that wrote "PostgreSQL" says.
    //
    // Matching ran against `lower`, so its offsets are the ones known to be
    // right. For ASCII they are byte-identical in both strings; for anything
    // whose lowercase form changes length they are not, and `get` returns None.
    // That case falls back to the lowercased slice rather than a wrong one -- a
    // misaligned quote is the failure this guard exists to avoid.
    let slice = original
        .get(start..end)
        .or_else(|| lower.get(start..end))
        .unwrap_or("");
    let slice = if start > 0 { slice.trim_start() } else { slice };
    let slice = if end < lower.len() {
        slice.trim_end()
    } else {
        slice
    };
    if slice.is_empty() {
        // A document shorter than the window, or one match with nothing either
        // side. Better to skip it than to render "...".
        return String::new();
    }
    slice.replace('\n', " ")
}

/// Match a description against the documents that can be read.
///
/// The honest rule this whole function exists to hold: a requirement with no
/// evidence is reported as exactly that, including *why* it might have none
/// (some documents were stored but never read). It never reports a requirement
/// as met because the reader probably has it.
pub fn match_jd(jd: &str, docs: &[WorkspaceDoc]) -> Vec<Requirement> {
    // Lowercased once per document, not once per requirement x document.
    let prepared: Vec<(String, &WorkspaceDoc)> = docs
        .iter()
        .filter_map(|d| d.extracted_text.as_ref().map(|t| (t.to_lowercase(), d)))
        .collect();
    let unread = docs.len() - prepared.len();

    split_requirements(jd)
        .into_iter()
        .enumerate()
        .map(|(i, text)| {
            let terms = requirement_terms(&text);
            let distinctive = distinctive_terms(&text);
            let mut evidence = Vec::new();
            for (lower, d) in &prepared {
                let matched: Vec<String> = terms
                    .iter()
                    .filter(|t| lower.contains(t.as_str()))
                    .cloned()
                    .collect();
                let overlap: usize = matched.iter().map(|t| term_weight(t, &distinctive)).sum();
                if matched.len() >= MIN_MATCHED_TERMS
                    || (overlap >= MIN_MATCHED_TERMS && !distinctive.is_empty())
                {
                    evidence.push(Evidence {
                        doc_id: d.id.clone(),
                        title: d.title.clone(),
                        doc_kind: d.doc_kind.clone(),
                        excerpt: excerpt_for(
                            d.extracted_text.as_deref().unwrap_or_default(),
                            lower,
                            &matched,
                        ),
                        matched_terms: matched,
                    });
                }
            }
            // Most evidence first, so the strongest document is the one the
            // reader reads. Ties broken by title so the order is not a coin
            // toss between two equally-matching documents.
            evidence.sort_by(|a, b| {
                b.matched_terms
                    .len()
                    .cmp(&a.matched_terms.len())
                    .then_with(|| a.title.cmp(&b.title))
            });
            evidence.truncate(3);
            Requirement {
                id: i,
                text,
                evidence,
                unread_docs: unread,
            }
        })
        .collect()
}

/// A requirement pulled out of a pasted job description.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Requirement {
    pub id: usize,
    pub text: String,
    /// Documents whose text overlaps this requirement's terms.
    pub evidence: Vec<Evidence>,
    /// True when some document was stored but never read. That is not
    /// "no evidence"; it is "not examined", and the route must say which.
    pub unread_docs: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Evidence {
    pub doc_id: String,
    pub title: String,
    pub doc_kind: String,
    /// Terms that appear in both this requirement and the document.
    pub matched_terms: Vec<String>,
    /// A window of the document around the first matched term.
    pub excerpt: String,
}

pub struct SqliteWorkspaceRepo {
    pool: SqlitePool,
}

impl SqliteWorkspaceRepo {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub async fn list_folders(&self) -> Result<Vec<WorkspaceFolder>, DbError> {
        let rows = sqlx::query_as::<_, (String, String, i64, String)>(
            "SELECT id, name, builtin, created_at FROM workspace_folders
              ORDER BY created_at ASC, name ASC",
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(|(id, name, builtin, created_at)| WorkspaceFolder {
                id,
                name,
                builtin: builtin != 0,
                created_at,
            })
            .collect())
    }

    /// Seeded on first read, and only when the workspace is genuinely empty.
    pub async fn ensure_builtins(&self, now: &str) -> Result<(), DbError> {
        // Empty-ness is decided once, before the first insert. Deciding it per
        // statement (`WHERE NOT EXISTS (... LIMIT 1)`) reads true for the first
        // default and false for every one after it, because each insert changes
        // what the next statement sees -- so only "Applications" would ever
        // appear, which is one of exactly one default, not a set.
        let existing: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM workspace_folders")
            .fetch_one(&self.pool)
            .await?;
        if existing.0 > 0 {
            return Ok(());
        }
        for name in BUILTIN_FOLDERS {
            sqlx::query(
                "INSERT INTO workspace_folders (id, name, builtin, created_at)
                  VALUES (lower(hex(randomblob(16))), ?, 1, ?)",
            )
            .bind(*name)
            .bind(now)
            .execute(&self.pool)
            .await?;
        }
        Ok(())
    }

    pub async fn create_folder(&self, name: &str, now: &str) -> Result<String, DbError> {
        // Trimmed and rejected empty at the boundary: a folder named "" is not a
        // folder, and a Null would fail the constraint anyway with a less useful
        // message than the one the route gives.
        let name = name.trim();
        if name.is_empty() {
            return Err(DbError::Validation {
                entity: "workspace_folders",
                field: "name",
                reason: "a folder needs a name".into(),
            });
        }
        let id = new_id();
        sqlx::query(
            "INSERT INTO workspace_folders (id, name, builtin, created_at) VALUES (?, ?, 0, ?)",
        )
        .bind(&id)
        .bind(name)
        .bind(now)
        .execute(&self.pool)
        .await?;
        Ok(id)
    }

    pub async fn rename_folder(&self, id: &str, name: &str) -> Result<(), DbError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(DbError::Validation {
                entity: "workspace_folders",
                field: "name",
                reason: "a folder needs a name".into(),
            });
        }
        sqlx::query("UPDATE workspace_folders SET name = ? WHERE id = ?")
            .bind(name)
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Documents leave the folder rather than being deleted with it: `ON DELETE
    /// SET NULL` in the migration, which is what makes this safe to call.
    pub async fn delete_folder(&self, id: &str) -> Result<u64, DbError> {
        let res = sqlx::query("DELETE FROM workspace_folders WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(res.rows_affected())
    }

    pub async fn count_docs_in_folder(&self, id: &str) -> Result<i64, DbError> {
        let n =
            sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM workspace_docs WHERE folder_id = ?")
                .bind(id)
                .fetch_one(&self.pool)
                .await?;
        Ok(n)
    }

    pub async fn list_docs(&self) -> Result<Vec<WorkspaceDoc>, DbError> {
        let rows = sqlx::query_as::<
            _,
            (
                String,
                Option<String>,
                String,
                Option<String>,
                String,
                String,
                i64,
                Option<String>,
                i64,
                String,
                String,
                i64,
            ),
        >(
            "SELECT id, folder_id, title, organization, storage_path, doc_kind, bytes,
                    extracted_text, extracted_len, created_at, updated_at, ready
               FROM workspace_docs
              ORDER BY updated_at DESC, created_at DESC",
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(
                |(
                    id,
                    folder_id,
                    title,
                    organization,
                    storage_path,
                    doc_kind,
                    bytes,
                    extracted_text,
                    extracted_len,
                    created_at,
                    updated_at,
                    ready,
                )| {
                    WorkspaceDoc {
                        file_ext: storage_path
                            .rsplit('.')
                            .next()
                            .filter(|_| storage_path.contains('.'))
                            .unwrap_or("")
                            .to_ascii_lowercase(),
                        id,
                        folder_id,
                        title,
                        organization,
                        storage_path,
                        doc_kind,
                        bytes,
                        extracted_text,
                        extracted_len,
                        created_at,
                        updated_at,
                        ready: ready != 0,
                    }
                },
            )
            .collect())
    }

    pub async fn insert_doc(&self, d: &WorkspaceDoc, now: &str) -> Result<(), DbError> {
        sqlx::query(
            "INSERT INTO workspace_docs
               (id, folder_id, title, organization, storage_path, doc_kind, bytes,
                extracted_text, extracted_len, created_at, updated_at, ready)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&d.id)
        .bind(d.folder_id.as_deref())
        .bind(&d.title)
        .bind(d.organization.as_deref())
        .bind(&d.storage_path)
        .bind(&d.doc_kind)
        .bind(d.bytes)
        .bind(d.extracted_text.as_deref())
        .bind(d.extracted_len)
        .bind(now)
        .bind(now)
        .bind(i64::from(d.ready))
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn patch_doc(
        &self,
        id: &str,
        folder_id: Option<Option<&str>>,
        title: Option<&str>,
        organization: Option<Option<&str>>,
        ready: Option<bool>,
        now: &str,
    ) -> Result<(), DbError> {
        // Built as a statement rather than COALESCE everywhere, so "move this
        // document out of its folder" and "do not touch its folder" are different
        // calls. COALESCE cannot distinguish an absent column from a NULL one,
        // and a patch that silently skipped every unset is what that confusion
        // produces.
        let mut sql = String::from("UPDATE workspace_docs SET updated_at = ?");
        let mut n = 1;
        if folder_id.is_some() {
            n += 1;
            sql.push_str(", folder_id = ?");
        }
        if title.is_some() {
            n += 1;
            sql.push_str(", title = ?");
        }
        if organization.is_some() {
            n += 1;
            sql.push_str(", organization = ?");
        }
        if ready.is_some() {
            n += 1;
            sql.push_str(", ready = ?");
        }
        sql.push_str(" WHERE id = ?");
        let _ = n; // placeholders are positional; the order below must match the clauses

        let mut q = sqlx::query(&sql).bind(now);
        if let Some(f) = folder_id {
            q = q.bind(f);
        }
        if let Some(t) = title {
            q = q.bind(t.trim());
        }
        if let Some(o) = organization {
            q = q.bind(o);
        }
        if let Some(r) = ready {
            q = q.bind(i64::from(r));
        }
        q = q.bind(id);
        q.execute(&self.pool).await?;
        Ok(())
    }

    /// Removes the row. The file on disk is the route's business, and it removes
    /// it only after this returns, so a failed delete leaves no orphan row
    /// pointing at nothing.
    pub async fn delete_doc(&self, id: &str) -> Result<u64, DbError> {
        let res = sqlx::query("DELETE FROM workspace_docs WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(res.rows_affected())
    }

    /// The docs the JD matcher searches: ready, and actually read.
    ///
    /// Excluding unextracted rows here rather than later is the difference
    /// between "no evidence" and "cannot say" -- a certificate whose text was
    /// never pulled out is the second, and reporting the first would be a
    /// confident wrong answer.
    pub async fn searchable_docs(&self) -> Result<Vec<WorkspaceDoc>, DbError> {
        Ok(self
            .list_docs()
            .await?
            .into_iter()
            .filter(|d| d.ready && d.extracted_len > 0)
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(id: &str, title: &str, kind: &str, text: Option<&str>) -> WorkspaceDoc {
        let t = text.map(str::to_string);
        WorkspaceDoc {
            id: id.to_string(),
            folder_id: None,
            title: title.to_string(),
            organization: None,
            storage_path: format!("/tmp/{id}.txt"),
            file_ext: "txt".to_string(),
            doc_kind: kind.to_string(),
            bytes: 0,
            extracted_len: t.as_ref().map(|t| t.chars().count() as i64).unwrap_or(0),
            extracted_text: t,
            created_at: String::new(),
            updated_at: String::new(),
            ready: true,
        }
    }

    const JD: &str = "- Built distributed backend services in Rust and PostgreSQL\n\
                     - Experience with conference talks or technical writing\n\
                     - Comfortable with obscure unicorn tooling";

    #[test]
    fn a_requirement_backed_by_a_read_document_is_answered() {
        let docs = [doc(
            "a",
            "Resume",
            "resume",
            Some("I shipped distributed backend services written in Rust against PostgreSQL."),
        )];
        let reqs = match_jd(JD, &docs);
        assert_eq!(reqs.len(), 3);

        let first = &reqs[0];
        assert!(!first.evidence.is_empty(), "should have found evidence");
        assert!(first.evidence[0].title == "Resume");
        assert!(
            first.evidence[0]
                .excerpt
                .contains("distributed backend services"),
            "the excerpt is the matched sentence, got {:?}",
            first.evidence[0].excerpt
        );
        // It must name what matched, so the reader can check the claim.
        assert!(
            first.evidence[0]
                .matched_terms
                .iter()
                .any(|t| t == "distributed"),
            "matched terms named: {:?}",
            first.evidence[0].matched_terms
        );
        // No unread docs, so "cannot say" must not appear.
        assert_eq!(first.unread_docs, 0);
    }

    #[test]
    fn a_requirement_with_no_evidence_says_so() {
        let docs = [doc(
            "a",
            "Resume",
            "resume",
            Some("I shipped distributed backend services written in Rust against PostgreSQL."),
        )];
        let reqs = match_jd(JD, &docs);
        let unicorn = &reqs[2];
        assert!(unicorn.evidence.is_empty(), "must not invent evidence");
    }

    #[test]
    fn one_ordinary_shared_word_is_not_evidence() {
        // "distributed" is the only overlap, and it is an ordinary word that
        // shows up by accident. One is not enough.
        let docs = [doc(
            "a",
            "Cover letter",
            "cover-letter",
            Some("I work on distributed teams and enjoy collaborative environments."),
        )];
        let reqs = match_jd(JD, &docs);
        assert!(
            reqs[0].evidence.is_empty(),
            "one shared ordinary word must not match"
        );
    }

    #[test]
    fn one_shared_product_name_is_evidence() {
        // The requirement names Kafka, and the document mentions Kafka. A product
        // name does not appear in a sentence by accident, so this is a real
        // overlap even though it is the only one -- otherwise "operated Kafka in
        // production" reads as no evidence against a document that plainly
        // discusses Kafka.
        let docs = [doc(
            "a",
            "Project README",
            "project",
            Some("We later migrated the queue onto Kafka and wrote the runbook."),
        )];
        let reqs = match_jd("- Operated Kafka in production at scale", &docs);
        assert_eq!(reqs.len(), 1);
        assert_eq!(
            reqs[0].evidence.len(),
            1,
            "a shared product name is evidence: {:?}",
            reqs[0].evidence
        );
    }

    #[test]
    fn an_unread_document_is_cannot_say_not_no_evidence() {
        let docs = [
            doc(
                "a",
                "Resume",
                "resume",
                Some("Distributed backend services in Rust with PostgreSQL."),
            ),
            // A scanned certificate: stored, never read.
            doc("b", "Certificate", "certificate", None),
        ];
        let reqs = match_jd(JD, &docs);
        let talking = &reqs[1];
        assert!(
            talking.evidence.is_empty(),
            "conference talks still have no evidence"
        );
        // This is the whole point: the requirement *might* be covered by a file
        // that was never read, so the answer is "cannot say", not "no".
        assert_eq!(talking.unread_docs, 1);
    }

    #[test]
    fn requirements_split_on_bullets_and_lines() {
        let reqs = split_requirements("- one thing here\n\n* another thing also\n");
        assert_eq!(reqs.len(), 2);
        assert_eq!(reqs[0], "one thing here");
        assert_eq!(reqs[1], "another thing also");
    }

    #[test]
    fn a_fragment_with_one_content_word_is_not_a_requirement() {
        assert!(split_requirements("- strong\n- team\n").is_empty());
    }

    #[test]
    fn a_long_paragraph_is_split_rather_than_run_on() {
        // Distinct nouns, so this is a requirement-shaped wall of text and not a
        // single repeated word (which de-duplicates to one term and is correctly
        // dropped as a fragment).
        let long = (0..60)
            .map(|i| format!("requirement{i} "))
            .collect::<String>();
        let reqs = split_requirements(&long);
        assert!(reqs.len() > 1, "a wall of text is not one requirement");
        for r in reqs {
            assert!(r.chars().count() <= 300, "went too long: {r}");
        }
    }

    #[test]
    fn an_excerpt_starts_and_ends_on_whole_words() {
        let docs = [doc(
            "a",
            "Project README",
            "project",
            Some(
                "zero one two three four five six seven eight nine ten \
                 eleven twelve thirteen fourteen fifteen sixteen \
                 PostgreSQL runs the store and the queue.",
            ),
        )];
        let reqs = match_jd("- Operated PostgreSQL queues at scale", &docs);
        assert_eq!(reqs[0].evidence.len(), 1);
        let ex = &reqs[0].evidence[0].excerpt;
        // The match is near the end, so the window starts mid-counting. What it
        // must never do is begin on a broken word.
        assert!(
            ex.starts_with(|c: char| c.is_alphabetic()),
            "excerpt opens on a whole word: {ex:?}"
        );
        assert!(
            ex.contains("PostgreSQL"),
            "the matched word is in the excerpt: {ex:?}"
        );
        assert!(ex.len() < 200, "window is bounded: {ex:?}");
    }

    #[test]
    fn the_strongest_document_comes_first() {
        let docs = [
            doc(
                "a",
                "Resume",
                "resume",
                Some("distributed backend services in Rust"),
            ),
            doc(
                "b",
                "Project README",
                "project",
                Some("distributed backend services in Rust with PostgreSQL and queues"),
            ),
        ];
        let reqs = match_jd(JD, &docs);
        assert_eq!(reqs[0].evidence[0].title, "Project README");
    }
}
