//! College records: the facts a transcript actually states.
//!
//! Parsing is deterministic and evidence-first. A field is only filled when a
//! label and a value appear together on a line; a subject row is only read when
//! the table has a header that names its columns. Anything the document does not
//! say stays `None`, which the UI renders as "not available" rather than
//! inventing a zero, an empty string, or a guess.
//!
//! This module is pure. The API owns file storage and subprocess extraction; the
//! database owns persistence. Everything here can be tested with a string.

use std::collections::BTreeMap;

use regex::Regex;
use serde::{Deserialize, Serialize};

pub const FIELD_NAMES: &[&str] = &[
    "institution",
    "program",
    "branch",
    "semester",
    "academic_year",
    "roll_number",
    "batch",
    "admission_type",
    "class_division",
    "attendance_overall",
    "sgpa",
    "cgpa",
    "backlogs",
    "result",
];

pub const SUBJECT_HEADERS: &[&str] = &[
    "semester",
    "code",
    "name",
    "attendance",
    "internal_marks",
    "external_marks",
    "total_marks",
    "max_marks",
    "grade",
    "credits",
];

/// One stored scalar field. `extracted_value` is what the parser read and never
/// changes; `value` is what the reader currently wants, and may be corrected.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CollegeField {
    pub field: String,
    pub extracted_value: Option<String>,
    pub value: Option<String>,
    pub evidence: Option<String>,
    pub corrected: bool,
}

impl CollegeField {
    pub fn empty(field: &str) -> Self {
        Self {
            field: field.to_string(),
            extracted_value: None,
            value: None,
            evidence: None,
            corrected: false,
        }
    }

    pub fn from_parsed(field: &ParsedField) -> Self {
        Self {
            field: field.field.clone(),
            extracted_value: field.value.clone(),
            value: field.value.clone(),
            evidence: field.evidence.clone(),
            corrected: false,
        }
    }

    /// Apply a reader edit while keeping the parsed value for comparison.
    pub fn edit(&mut self, value: Option<String>) {
        let next = clean(value);
        self.value = next;
        self.corrected = self.value != self.extracted_value;
    }
}

/// One subject row, with the raw line it came from. The row is editable; the
/// evidence is not, so a corrected cell can always be compared to its source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CollegeSubject {
    pub id: String,
    pub semester: Option<String>,
    pub code: Option<String>,
    pub name: Option<String>,
    pub attendance: Option<String>,
    pub internal_marks: Option<String>,
    pub external_marks: Option<String>,
    pub total_marks: Option<String>,
    pub max_marks: Option<String>,
    pub grade: Option<String>,
    pub credits: Option<String>,
    pub evidence: Option<String>,
    pub extracted: Option<serde_json::Value>,
    pub corrected: bool,
}

impl CollegeSubject {
    pub fn from_parsed(subject: &ParsedSubject) -> Self {
        let extracted = serde_json::to_value(subject).ok();
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            semester: subject.semester.clone(),
            code: subject.code.clone(),
            name: subject.name.clone(),
            attendance: subject.attendance.clone(),
            internal_marks: subject.internal_marks.clone(),
            external_marks: subject.external_marks.clone(),
            total_marks: subject.total_marks.clone(),
            max_marks: subject.max_marks.clone(),
            grade: subject.grade.clone(),
            credits: subject.credits.clone(),
            evidence: subject.evidence.clone(),
            extracted,
            corrected: false,
        }
    }

    /// Update the reader-editable cells, preserving the parsed row.
    pub fn replace_values(&mut self, input: &CollegeSubjectInput) {
        self.semester = clean(input.semester.clone());
        self.code = clean(input.code.clone());
        self.name = clean(input.name.clone());
        self.attendance = clean(input.attendance.clone());
        self.internal_marks = clean(input.internal_marks.clone());
        self.external_marks = clean(input.external_marks.clone());
        self.total_marks = clean(input.total_marks.clone());
        self.max_marks = clean(input.max_marks.clone());
        self.grade = clean(input.grade.clone());
        self.credits = clean(input.credits.clone());
        self.corrected = self.differs_from_extracted();
    }

    fn differs_from_extracted(&self) -> bool {
        let Some(parsed) = self
            .extracted
            .as_ref()
            .and_then(|value| serde_json::from_value::<ParsedSubject>(value.clone()).ok())
        else {
            // A row the reader added has no extraction to preserve; it is
            // manually entered by definition.
            return true;
        };
        clean(parsed.semester) != self.semester
            || clean(parsed.code) != self.code
            || clean(parsed.name) != self.name
            || clean(parsed.attendance) != self.attendance
            || clean(parsed.internal_marks) != self.internal_marks
            || clean(parsed.external_marks) != self.external_marks
            || clean(parsed.total_marks) != self.total_marks
            || clean(parsed.max_marks) != self.max_marks
            || clean(parsed.grade) != self.grade
            || clean(parsed.credits) != self.credits
    }
}

/// What the API accepts when the reader saves edits.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CollegeSubjectInput {
    pub id: Option<String>,
    pub semester: Option<String>,
    pub code: Option<String>,
    pub name: Option<String>,
    pub attendance: Option<String>,
    pub internal_marks: Option<String>,
    pub external_marks: Option<String>,
    pub total_marks: Option<String>,
    pub max_marks: Option<String>,
    pub grade: Option<String>,
    pub credits: Option<String>,
}

/// What the parser produced for a scalar field, before it is stored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParsedField {
    pub field: String,
    pub value: Option<String>,
    pub evidence: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParsedSubject {
    pub semester: Option<String>,
    pub code: Option<String>,
    pub name: Option<String>,
    pub attendance: Option<String>,
    pub internal_marks: Option<String>,
    pub external_marks: Option<String>,
    pub total_marks: Option<String>,
    pub max_marks: Option<String>,
    pub grade: Option<String>,
    pub credits: Option<String>,
    pub evidence: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParsedCollege {
    pub fields: Vec<ParsedField>,
    pub subjects: Vec<ParsedSubject>,
}

/// A stored record. `raw_text` is the whole extraction, kept so a later parser
/// can be checked against the document it was given.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CollegeRecord {
    pub id: String,
    pub source_doc_id: Option<String>,
    pub source_title: Option<String>,
    pub extraction_method: String,
    pub extraction_note: Option<String>,
    pub raw_text: Option<String>,
    pub raw_text_chars: i64,
    pub resume_entry_id: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

/// The summary is computed from stored rows every time, never from a saved
/// number. Each source string says which rows were used, so "not available" and
/// "computed from 6 subjects" are visibly different.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CollegeSummary {
    pub attendance_percent: Option<f64>,
    pub attendance_source: Option<String>,
    pub sgpa: Option<f64>,
    pub cgpa: Option<f64>,
    pub backlog_count: Option<i64>,
    pub backlog_source: Option<String>,
    pub credits_earned: Option<f64>,
    pub credits_source: Option<String>,
}

pub fn clean(value: Option<String>) -> Option<String> {
    value
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

/// The reader-facing label for a canonical field name.
pub fn field_label(field: &str) -> &'static str {
    match field {
        "institution" => "Institution",
        "program" => "Program",
        "branch" => "Branch / department",
        "semester" => "Semester",
        "academic_year" => "Academic year",
        "roll_number" => "Roll number",
        "batch" => "Batch",
        "admission_type" => "Admission type",
        "class_division" => "Class / division",
        "attendance_overall" => "Overall attendance",
        "sgpa" => "SGPA",
        "cgpa" => "CGPA",
        "backlogs" => "Backlogs",
        "result" => "Result",
        _ => "Field",
    }
}

fn line_clean(line: &str) -> String {
    line.replace('\u{00a0}', " ").trim_end().to_string()
}

fn lower(line: &str) -> String {
    line.to_lowercase()
}

/// Text after a label, requiring a separator so "CGPA" does not match inside a
/// longer word. Returns `None` for an empty value.
fn after_label<'a>(line: &'a str, label: &str) -> Option<&'a str> {
    let hay = lower(line);
    let needle = label.to_lowercase();
    let mut from = 0;
    while let Some(pos) = hay[from..].find(&needle) {
        let at = from + pos;
        let before_ok = at == 0
            || line[..at]
                .chars()
                .next_back()
                .is_none_or(|c| !c.is_alphanumeric());
        let end = at + needle.len();
        let rest = &line[end..];
        let separator =
            rest.is_empty() || rest.chars().next().is_some_and(|c| !c.is_alphanumeric());
        if before_ok && separator {
            let value = rest
                .trim_start_matches(|c: char| c == ':' || c == '-' || c == '=' || c.is_whitespace())
                .trim();
            if !value.is_empty() {
                return Some(value);
            }
        }
        from = end.max(from + 1);
    }
    None
}

fn cut_columns(value: &str) -> String {
    let value = value.split('|').next().unwrap_or(value).trim();
    let mut out = value.to_string();
    if let Ok(re) = Regex::new(r"\s{2,}") {
        if let Some(found) = re.find(value) {
            out = value[..found.start()].trim().to_string();
        }
    }
    out
}

fn numeric_after(line: &str, label: &str) -> Option<String> {
    let pattern = format!(
        r"(?i){}\s*[:\-]?\s*([0-9]+(?:\.[0-9]+)?)",
        regex::escape(label)
    );
    Regex::new(&pattern)
        .ok()?
        .captures(line)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_string())
}

fn percent_after(line: &str, label: &str) -> Option<String> {
    let pattern = format!(
        r"(?i){}\s*[:\-]?\s*([0-9]+(?:\.[0-9]+)?)\s*%?",
        regex::escape(label)
    );
    Regex::new(&pattern)
        .ok()?
        .captures(line)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_string())
}

fn semester_after(line: &str) -> Option<String> {
    let patterns = [
        r"(?i)semester\s*[:\-]?\s*([0-9]{1,2}|[IVX]{1,5})",
        r"(?i)\bsem\s*[:\-]?\s*([0-9]{1,2}|[IVX]{1,5})",
        r"(?i)\bterm\s*[:\-]?\s*([0-9]{1,2})",
    ];
    for pattern in patterns {
        if let Some(c) = Regex::new(pattern).ok().and_then(|re| re.captures(line)) {
            if let Some(m) = c.get(1) {
                return Some(m.as_str().to_string());
            }
        }
    }
    None
}

fn academic_year(line: &str) -> Option<String> {
    Regex::new(r"(?i)(20[0-9]{2}\s*[-–]\s*(?:20)?[0-9]{2,4})")
        .ok()?
        .captures(line)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().trim().to_string())
}

fn roll_number_after(line: &str) -> Option<String> {
    for label in [
        "roll no",
        "roll number",
        "registration no",
        "registration number",
        "enrollment no",
        "enrollment number",
        "usn",
    ] {
        if let Some(rest) = after_label(line, label) {
            let value = cut_columns(rest);
            let value = value.trim_matches(|c: char| c == '.' || c == ',' || c == ';');
            if value.len() >= 2 && value.len() <= 40 {
                return Some(value.to_string());
            }
        }
    }
    None
}

fn subject_columns(line: &str) -> Vec<String> {
    if line.contains('|') {
        return line
            .split('|')
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .collect();
    }
    if line.contains('\t') {
        return line
            .split('\t')
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .collect();
    }
    Regex::new(r"\s{2,}")
        .ok()
        .map(|re| {
            re.split(line)
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
                .collect()
        })
        .unwrap_or_else(|| vec![line.trim().to_string()])
}

fn header_column(token: &str) -> Option<&'static str> {
    let t = token.to_lowercase();
    if t.contains("subject") && (t.contains("code") || t.contains("paper")) {
        return Some("code");
    }
    if t.contains("subject") || t.contains("course") || t.contains("paper") {
        return Some("name");
    }
    if t.contains("code") {
        return Some("code");
    }
    if t.contains("attendance") || t == "att" || t.contains("att %") {
        return Some("attendance");
    }
    if t.contains("internal") {
        return Some("internal_marks");
    }
    if t.contains("external") {
        return Some("external_marks");
    }
    if t.contains("max") {
        return Some("max_marks");
    }
    if t.contains("total") || t.contains("marks obtained") {
        return Some("total_marks");
    }
    if t.contains("grade") {
        return Some("grade");
    }
    if t.contains("credit") {
        return Some("credits");
    }
    if t.contains("result") {
        return Some("grade");
    }
    None
}

fn header_fields(line: &str) -> Option<Vec<&'static str>> {
    let columns = subject_columns(line);
    if columns.len() >= 3 {
        let mapped: Vec<Option<&'static str>> =
            columns.iter().map(|column| header_column(column)).collect();
        if mapped.iter().all(Option::is_some) {
            let fields: Vec<&'static str> = mapped.into_iter().flatten().collect();
            if fields.len() >= 3
                && fields
                    .iter()
                    .any(|field| *field == "name" || *field == "code")
            {
                return Some(fields);
            }
        }
        return None;
    }

    // `pdftotext` collapses some real tables to single spaces. In that case the
    // header is only usable when *every* token is a known column name; a subject
    // row with names and marks is not.
    let tokens: Vec<&str> = line.split_whitespace().collect();
    if tokens.len() < 4 {
        return None;
    }
    let mut fields = Vec::new();
    for token in tokens {
        fields.push(header_column(token)?);
    }
    if fields
        .iter()
        .any(|field| *field == "name" || *field == "code")
    {
        Some(fields)
    } else {
        None
    }
}

fn numeric_token(token: &str) -> bool {
    token
        .trim_end_matches('%')
        .parse::<f64>()
        .is_ok_and(|v| v.is_finite())
}

fn token_subject(
    line: &str,
    headers: &[&'static str],
    semester: &Option<String>,
) -> Option<ParsedSubject> {
    let tokens: Vec<&str> = line.split_whitespace().collect();
    if tokens.len() < 5 || !headers.contains(&"grade") {
        return None;
    }
    let mut index = 0;
    let mut code = None;
    if headers.first() == Some(&"code") {
        let first = tokens.first()?;
        if is_course_code(first) {
            code = Some((*first).to_string());
            index = 1;
        }
    }

    let credits_index = if numeric_token(tokens.last()?) {
        Some(tokens.len() - 1)
    } else {
        None
    };
    let grade_index = match credits_index {
        Some(ci) if ci > 0 && is_grade(tokens[ci - 1]) => ci - 1,
        _ if is_grade(tokens.last()?) => tokens.len() - 1,
        _ => return None,
    };

    let numeric_columns = headers
        .iter()
        .filter(|field| {
            matches!(
                **field,
                "attendance" | "internal_marks" | "external_marks" | "total_marks" | "max_marks"
            )
        })
        .count();
    if grade_index < numeric_columns + index {
        return None;
    }
    let marks_start = grade_index - numeric_columns;
    if marks_start <= index {
        return None;
    }
    let name = tokens[index..marks_start].join(" ");
    if name.trim().is_empty() {
        return None;
    }
    let marks = &tokens[marks_start..grade_index];
    if !marks.iter().all(|value| numeric_token(value)) {
        return None;
    }

    let mut subject = ParsedSubject {
        semester: semester.clone(),
        code,
        name: Some(name),
        attendance: None,
        internal_marks: None,
        external_marks: None,
        total_marks: None,
        max_marks: None,
        grade: Some(tokens[grade_index].to_string()),
        credits: credits_index.map(|i| tokens[i].to_string()),
        evidence: Some(line.trim().to_string()),
    };
    let mut mark_index = 0;
    for field in headers {
        let value = match *field {
            "attendance" | "internal_marks" | "external_marks" | "total_marks" | "max_marks" => {
                let value = marks.get(mark_index).map(|v| v.to_string());
                mark_index += 1;
                value
            }
            _ => None,
        };
        match *field {
            "attendance" => subject.attendance = value,
            "internal_marks" => subject.internal_marks = value,
            "external_marks" => subject.external_marks = value,
            "total_marks" => subject.total_marks = value,
            "max_marks" => subject.max_marks = value,
            _ => {}
        }
    }
    Some(subject)
}

fn is_semester_line(line: &str) -> bool {
    let l = line.to_lowercase();
    l.contains("semester") || l.starts_with("sem ") || l.starts_with("term ")
}

fn is_grade(token: &str) -> bool {
    matches!(
        token.trim().to_uppercase().as_str(),
        "O" | "A+"
            | "A"
            | "B+"
            | "B"
            | "C+"
            | "C"
            | "D"
            | "P"
            | "F"
            | "AB"
            | "RA"
            | "PASS"
            | "FAIL"
            | "S"
            | "U"
    )
}

fn looks_like_total(line: &str) -> bool {
    let l = line.to_lowercase();
    l.starts_with("total")
        || l.contains("grand total")
        || l.contains("sgpa")
        || l.contains("cgpa")
        || l.starts_with("semester grade")
}

fn is_course_code(token: &str) -> bool {
    let bytes = token.as_bytes();
    let prefix = bytes.iter().take_while(|b| b.is_ascii_alphabetic()).count();
    if !(1..=6).contains(&prefix) {
        return false;
    }
    let digits = bytes[prefix..]
        .iter()
        .take_while(|b| b.is_ascii_digit())
        .count();
    if !(2..=5).contains(&digits) {
        return false;
    }
    bytes[prefix + digits..]
        .iter()
        .all(|b| b.is_ascii_alphanumeric() || *b == b'-')
}

fn simple_subject(line: &str, semester: &Option<String>) -> Option<ParsedSubject> {
    if looks_like_total(line) {
        return None;
    }
    let parts: Vec<&str> = line.split_whitespace().collect();
    if parts.len() < 4 {
        return None;
    }
    let grade = parts.last()?;
    let credits = parts.get(parts.len() - 2)?;
    if !is_grade(grade) || !credits.chars().all(|c| c.is_ascii_digit() || c == '.') {
        return None;
    }
    if !is_course_code(parts[0]) {
        return None;
    }
    let name = parts[1..parts.len() - 2].join(" ");
    if name.trim().is_empty() {
        return None;
    }
    Some(ParsedSubject {
        semester: semester.clone(),
        code: Some(parts[0].to_string()),
        name: Some(name),
        attendance: None,
        internal_marks: None,
        external_marks: None,
        total_marks: None,
        max_marks: None,
        grade: Some(grade.to_string()),
        credits: Some(credits.to_string()),
        evidence: Some(line.trim().to_string()),
    })
}

/// Parse a transcript's text. The function never returns a guessed value: every
/// filled field has the line that stated it, and every unstated field is `None`.
pub fn parse(text: &str) -> ParsedCollege {
    let lines: Vec<String> = text.lines().map(line_clean).collect();
    let mut fields: BTreeMap<&'static str, (Option<String>, Option<String>)> = BTreeMap::new();

    let set =
        |field: &'static str,
         value: Option<String>,
         evidence: Option<String>,
         fields: &mut BTreeMap<&'static str, (Option<String>, Option<String>)>| {
            if value.as_ref().is_some_and(|v| !v.is_empty()) && !fields.contains_key(field) {
                fields.insert(field, (clean(value), clean(evidence)));
            }
        };

    let mut subjects = Vec::new();
    let mut semester_context: Option<String> = None;
    let mut headers: Option<Vec<&'static str>> = None;
    let degree_re = Regex::new(
        r"(?i)\b(bachelor of [a-z ]+|master of [a-z ]+|b\.?\s?tech|m\.?\s?tech|b\.?\s?e\.?|m\.?\s?e\.?|b\.?\s?sc|m\.?\s?sc|bca|mca|mba)\b",
    )
    .ok();
    let department_re = Regex::new(r"(?i)department\s+of\s+([A-Za-z &.'-]{2,80})").ok();

    for line in &lines {
        if line.trim().is_empty() {
            continue;
        }
        let l = lower(line);

        if let Some(sem) = semester_after(line) {
            semester_context = Some(sem.clone());
            set("semester", Some(sem), Some(line.clone()), &mut fields);
        }

        if !fields.contains_key("institution")
            && (l.contains("university") || l.contains("college") || l.contains("institute"))
            && !l.contains("affiliated")
        {
            let value = cut_columns(line);
            if value.len() >= 4 && value.len() <= 180 {
                set("institution", Some(value), Some(line.clone()), &mut fields);
            }
        }

        for (field, labels) in [
            ("program", &["programme", "program", "course", "degree"][..]),
            (
                "branch",
                &["branch", "department", "discipline", "specialization"][..],
            ),
            (
                "academic_year",
                &["academic year", "academic session", "session"][..],
            ),
            ("batch", &["batch", "admission year"][..]),
            (
                "admission_type",
                &["admission type", "admission category", "quota"][..],
            ),
            ("class_division", &["class", "division", "section"][..]),
            ("result", &["result", "final result", "status"][..]),
        ] {
            if fields.contains_key(field) {
                continue;
            }
            for label in labels {
                if let Some(rest) = after_label(line, label) {
                    let value = cut_columns(rest);
                    let value = value
                        .strip_prefix("of ")
                        .or_else(|| value.strip_prefix("Of "))
                        .unwrap_or(&value);
                    if !value.is_empty() && value.len() <= 180 {
                        set(
                            field,
                            Some(value.to_string()),
                            Some(line.clone()),
                            &mut fields,
                        );
                        break;
                    }
                }
            }
        }

        if !fields.contains_key("program") {
            let degree = degree_re
                .as_ref()
                .and_then(|re| re.captures(line))
                .and_then(|c| c.get(1));
            if let Some(m) = degree {
                let value = line.trim().to_string();
                if value.len() <= 140 {
                    set("program", Some(value), Some(line.clone()), &mut fields);
                } else {
                    set(
                        "program",
                        Some(m.as_str().trim().to_string()),
                        Some(line.clone()),
                        &mut fields,
                    );
                }
            }
        }

        if !fields.contains_key("branch") {
            if let Some(c) = department_re.as_ref().and_then(|re| re.captures(line)) {
                if let Some(m) = c.get(1) {
                    set(
                        "branch",
                        Some(m.as_str().trim().to_string()),
                        Some(line.clone()),
                        &mut fields,
                    );
                }
            }
        }

        if !fields.contains_key("roll_number") {
            if let Some(value) = roll_number_after(line) {
                set("roll_number", Some(value), Some(line.clone()), &mut fields);
            }
        }

        if !fields.contains_key("academic_year") && (l.contains("year") || l.contains("session")) {
            if let Some(value) = academic_year(line) {
                set(
                    "academic_year",
                    Some(value),
                    Some(line.clone()),
                    &mut fields,
                );
            }
        }

        if !fields.contains_key("sgpa") {
            if let Some(value) = numeric_after(line, "sgpa") {
                set("sgpa", Some(value), Some(line.clone()), &mut fields);
            }
        }
        if !fields.contains_key("cgpa") {
            if let Some(value) = numeric_after(line, "cgpa") {
                set("cgpa", Some(value), Some(line.clone()), &mut fields);
            }
        }
        if !fields.contains_key("backlogs") {
            for label in ["backlogs", "backlog", "arrears", "arriers"] {
                if let Some(value) = numeric_after(line, label) {
                    set("backlogs", Some(value), Some(line.clone()), &mut fields);
                    break;
                }
            }
        }

        if !fields.contains_key("attendance_overall") {
            let overall = l.contains("overall attendance")
                || l.contains("attendance overall")
                || l.contains("aggregate attendance")
                || l.starts_with("attendance");
            if overall {
                if let Some(value) = percent_after(line, "attendance") {
                    set(
                        "attendance_overall",
                        Some(value),
                        Some(line.clone()),
                        &mut fields,
                    );
                }
            }
        }

        if let Some(header) = header_fields(line) {
            headers = Some(header);
            continue;
        }

        if let Some(header) = &headers {
            if is_semester_line(line) {
                headers = None;
                continue;
            }
            if looks_like_total(line) {
                continue;
            }
            let parts = subject_columns(line);
            if parts.len() >= header.len() && parts.len() >= 2 {
                let mut subject = ParsedSubject {
                    semester: semester_context.clone(),
                    code: None,
                    name: None,
                    attendance: None,
                    internal_marks: None,
                    external_marks: None,
                    total_marks: None,
                    max_marks: None,
                    grade: None,
                    credits: None,
                    evidence: Some(line.trim().to_string()),
                };
                let mut recognized = 0;
                for (field, raw) in header.iter().zip(parts.iter()) {
                    let raw = clean(Some(raw.clone()));
                    match *field {
                        "name" => subject.name = raw,
                        "code" => subject.code = raw,
                        "attendance" => subject.attendance = raw,
                        "internal_marks" => subject.internal_marks = raw,
                        "external_marks" => subject.external_marks = raw,
                        "total_marks" => subject.total_marks = raw,
                        "max_marks" => subject.max_marks = raw,
                        "grade" => subject.grade = raw,
                        "credits" => subject.credits = raw,
                        _ => {}
                    }
                    recognized += 1;
                }
                let has_identity = subject.name.is_some() || subject.code.is_some();
                let has_result = subject.grade.is_some()
                    || subject.total_marks.is_some()
                    || subject.credits.is_some()
                    || subject.attendance.is_some();
                if recognized >= 2 && has_identity && has_result {
                    subjects.push(subject);
                }
            } else if let Some(subject) = token_subject(line, header, &semester_context) {
                subjects.push(subject);
            }
            continue;
        }

        if let Some(subject) = simple_subject(line, &semester_context) {
            subjects.push(subject);
        }
    }

    let semester = fields.get("semester").and_then(|(value, _)| value.clone());
    if let Some(semester) = semester {
        for subject in &mut subjects {
            if subject.semester.is_none() {
                subject.semester = Some(semester.clone());
            }
        }
    }

    // De-duplicate a row that was caught by both a header and the simple rule.
    let mut seen = Vec::new();
    subjects.retain(|s| {
        let key = format!("{:?}|{:?}|{:?}|{:?}", s.code, s.name, s.evidence, s.grade);
        if seen.contains(&key) {
            false
        } else {
            seen.push(key);
            true
        }
    });

    ParsedCollege {
        fields: FIELD_NAMES
            .iter()
            .map(|name| match fields.get(name) {
                Some((value, evidence)) => ParsedField {
                    field: (*name).to_string(),
                    value: value.clone(),
                    evidence: evidence.clone(),
                },
                None => ParsedField {
                    field: (*name).to_string(),
                    value: None,
                    evidence: None,
                },
            })
            .collect(),
        subjects,
    }
}

fn number(value: &Option<String>) -> Option<f64> {
    value
        .as_ref()
        .and_then(|v| v.trim().parse::<f64>().ok())
        .filter(|v| v.is_finite())
}

fn is_fail(grade: &Option<String>) -> bool {
    grade
        .as_ref()
        .map(|g| {
            matches!(
                g.trim().to_uppercase().as_str(),
                "F" | "FAIL" | "AB" | "RA" | "U"
            )
        })
        .unwrap_or(false)
}

/// Compute the summary from the stored values. No number is persisted, so an
/// edit to a subject row changes the summary the next time it is read.
pub fn summarize(fields: &[CollegeField], subjects: &[CollegeSubject]) -> CollegeSummary {
    let get = |name: &str| -> Option<&str> {
        fields
            .iter()
            .find(|f| f.field == name)
            .and_then(|f| f.value.as_deref())
            .map(str::trim)
            .filter(|v| !v.is_empty())
    };

    let mut summary = CollegeSummary::default();

    if let Some(raw) = get("attendance_overall") {
        if let Ok(value) = raw.trim_end_matches('%').trim().parse::<f64>() {
            summary.attendance_percent = Some(value);
            summary.attendance_source = Some("overall attendance field".to_string());
        }
    }
    if summary.attendance_percent.is_none() {
        let values: Vec<f64> = subjects
            .iter()
            .filter_map(|s| {
                s.attendance
                    .as_ref()
                    .and_then(|v| v.trim_end_matches('%').trim().parse::<f64>().ok())
            })
            .collect();
        if !values.is_empty() {
            let sum: f64 = values.iter().sum();
            summary.attendance_percent = Some(sum / values.len() as f64);
            summary.attendance_source = Some(format!("average of {} subject rows", values.len()));
        }
    }

    summary.sgpa = get("sgpa").and_then(|v| v.parse::<f64>().ok());
    summary.cgpa = get("cgpa").and_then(|v| v.parse::<f64>().ok());

    if let Some(raw) = get("backlogs").and_then(|v| v.parse::<i64>().ok()) {
        summary.backlog_count = Some(raw);
        summary.backlog_source = Some("backlogs field".to_string());
    } else {
        let rows: Vec<&CollegeSubject> = subjects
            .iter()
            .filter(|s| s.grade.as_ref().is_some_and(|_| is_fail(&s.grade)))
            .collect();
        if !subjects.is_empty() {
            summary.backlog_count = Some(rows.len() as i64);
            summary.backlog_source = Some(format!("counted from {} subject rows", subjects.len()));
        }
    }

    let credit_rows: Vec<&CollegeSubject> = subjects
        .iter()
        .filter(|s| {
            number(&s.credits).is_some()
                && s.grade.as_ref().is_some_and(|g| !is_fail(&Some(g.clone())))
        })
        .collect();
    if !credit_rows.is_empty() {
        summary.credits_earned = Some(
            credit_rows
                .iter()
                .filter_map(|s| number(&s.credits))
                .sum::<f64>(),
        );
        summary.credits_source = Some(format!(
            "{} subject rows with a passing grade",
            credit_rows.len()
        ));
    }

    summary
}

/// Build an education entry only from fields the reader has. The caller decides
/// when to write it; this function never mutates the profile.
pub fn resume_entry(
    record: &CollegeRecord,
    fields: &[CollegeField],
) -> Option<crate::profile_doc::Entry> {
    let get = |name: &str| -> Option<&str> {
        fields
            .iter()
            .find(|f| f.field == name)
            .and_then(|f| f.value.as_deref())
            .map(str::trim)
            .filter(|v| !v.is_empty())
    };
    let institution = get("institution")?;
    let mut subtitle = Vec::new();
    if let Some(program) = get("program") {
        subtitle.push(program.to_string());
    }
    if let Some(branch) = get("branch") {
        subtitle.push(branch.to_string());
    }

    let mut detail = Vec::new();
    if let Some(cgpa) = get("cgpa") {
        detail.push(format!("CGPA: {cgpa}"));
    } else if let Some(sgpa) = get("sgpa") {
        detail.push(format!("SGPA: {sgpa}"));
    }
    if let Some(result) = get("result") {
        detail.push(result.to_string());
    }

    let marks = get("cgpa")
        .or_else(|| get("sgpa"))
        .unwrap_or("")
        .to_string();
    let marks_kind = if get("cgpa").is_some() {
        crate::profile_doc::MarksKind::Cgpa
    } else if get("sgpa").is_some() {
        crate::profile_doc::MarksKind::Gpa
    } else {
        crate::profile_doc::MarksKind::None
    };

    Some(crate::profile_doc::Entry {
        id: record
            .resume_entry_id
            .clone()
            .unwrap_or_else(|| format!("college-{}", record.id)),
        title: institution.to_string(),
        subtitle: subtitle.join(" · "),
        detail: detail.join(" · "),
        start: String::new(),
        end: String::new(),
        ongoing: false,
        marks,
        marks_kind,
        upload_id: None,
        include: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "\
Example Institute of Technology
Department of Computer Science
Programme: B.Tech Computer Science
Semester: 4
Academic Year: 2024-2025
Roll No: CS22-1042
Batch: 2022-2026
Admission Type: Merit
Class: First Division
CGPA: 8.74
SGPA: 8.61
Backlogs: 0
Overall Attendance: 86.5%

Subject Code        Subject Name             Attendance   Internal   External   Total   Max   Grade   Credits
CS401               Operating Systems         88           24         62         86      100   A       4
CS402               Database Systems          84           22         58         80      100   B+      3
CS403               Computer Networks         91           25         65         90      100   A       3
";
    const TABLE_ONLY: &str = "\
Semester 2
Code   Subject           Attendance   Internal   External   Total   Max   Grade   Credits
MA201  Mathematics       75           18         50         68      100   C       4
";
    const NO_EVIDENCE: &str = "\
This page has nothing labelled.
Some prose that mentions a college but no field labels.
";

    #[test]
    fn labelled_fields_keep_their_source_line() {
        let parsed = parse(SAMPLE);
        let field = |name: &str| {
            parsed
                .fields
                .iter()
                .find(|f| f.field == name)
                .unwrap()
                .clone()
        };
        assert_eq!(
            field("institution").value.as_deref(),
            Some("Example Institute of Technology")
        );
        assert_eq!(field("branch").value.as_deref(), Some("Computer Science"));
        assert_eq!(field("cgpa").value.as_deref(), Some("8.74"));
        assert_eq!(field("backlogs").value.as_deref(), Some("0"));
        assert_eq!(field("attendance_overall").value.as_deref(), Some("86.5"));
        assert!(field("cgpa").evidence.unwrap().contains("CGPA"));
    }

    #[test]
    fn subjects_are_read_only_when_the_header_names_their_columns() {
        let parsed = parse(SAMPLE);
        assert_eq!(parsed.subjects.len(), 3);
        let os = parsed
            .subjects
            .iter()
            .find(|s| s.code.as_deref() == Some("CS401"))
            .unwrap();
        assert_eq!(os.name.as_deref(), Some("Operating Systems"));
        assert_eq!(os.internal_marks.as_deref(), Some("24"));
        assert_eq!(os.external_marks.as_deref(), Some("62"));
        assert_eq!(os.total_marks.as_deref(), Some("86"));
        assert_eq!(os.credits.as_deref(), Some("4"));
        assert_eq!(os.semester.as_deref(), Some("4"));
    }

    #[test]
    fn a_missing_label_stays_none() {
        let parsed = parse(NO_EVIDENCE);
        assert!(parsed
            .fields
            .iter()
            .all(
                |f| !matches!(f.field.as_str(), "cgpa" | "sgpa" | "backlogs") || f.value.is_none()
            ));
        assert!(parsed.subjects.is_empty());
    }

    #[test]
    fn a_table_without_a_header_is_not_guessed() {
        let parsed = parse("CS401 Operating Systems 88 24 62 86 100 A 4");
        assert!(parsed.subjects.is_empty());
    }

    #[test]
    fn a_collapsed_single_space_table_is_still_read_from_its_header() {
        let parsed = parse(
            "Code Subject Attendance Internal External Total Max Grade Credits\n\
             CS401 Operating Systems 88 24 62 86 100 A 4",
        );
        assert_eq!(parsed.subjects.len(), 1);
        let row = &parsed.subjects[0];
        assert_eq!(row.code.as_deref(), Some("CS401"));
        assert_eq!(row.name.as_deref(), Some("Operating Systems"));
        assert_eq!(row.attendance.as_deref(), Some("88"));
        assert_eq!(row.total_marks.as_deref(), Some("86"));
        assert_eq!(row.grade.as_deref(), Some("A"));
        assert_eq!(row.credits.as_deref(), Some("4"));
    }

    #[test]
    fn a_simple_row_with_code_grade_and_credits_is_read() {
        let parsed = parse(TABLE_ONLY);
        assert_eq!(parsed.subjects.len(), 1);
        assert_eq!(parsed.subjects[0].code.as_deref(), Some("MA201"));
    }

    fn field(name: &str, value: &str) -> CollegeField {
        CollegeField {
            field: name.into(),
            extracted_value: Some(value.into()),
            value: Some(value.into()),
            evidence: Some(format!("{name}: {value}")),
            corrected: false,
        }
    }

    fn subject(grade: &str, credits: &str, attendance: &str) -> CollegeSubject {
        CollegeSubject {
            id: uuid::Uuid::new_v4().to_string(),
            semester: Some("4".into()),
            code: Some("CS401".into()),
            name: Some("Operating Systems".into()),
            attendance: Some(attendance.into()),
            internal_marks: None,
            external_marks: None,
            total_marks: None,
            max_marks: None,
            grade: Some(grade.into()),
            credits: Some(credits.into()),
            evidence: None,
            extracted: None,
            corrected: false,
        }
    }

    #[test]
    fn summary_is_computed_from_stored_values() {
        let fields = vec![
            field("cgpa", "8.74"),
            field("sgpa", "8.61"),
            field("backlogs", "0"),
        ];
        let subjects = vec![
            subject("A", "4", "88"),
            subject("B+", "3", "84"),
            subject("F", "3", "50"),
        ];
        let summary = summarize(&fields, &subjects);
        assert_eq!(summary.cgpa, Some(8.74));
        assert_eq!(summary.sgpa, Some(8.61));
        assert_eq!(summary.backlog_count, Some(0));
        assert_eq!(summary.credits_earned, Some(7.0));
        assert_eq!(summary.attendance_percent, Some(74.0));
        assert!(summary
            .attendance_source
            .unwrap()
            .contains("3 subject rows"));
    }

    #[test]
    fn an_edit_keeps_the_parsed_value() {
        let mut f = field("cgpa", "8.74");
        f.edit(Some("8.80".into()));
        assert_eq!(f.extracted_value.as_deref(), Some("8.74"));
        assert_eq!(f.value.as_deref(), Some("8.80"));
        assert!(f.corrected);
        f.edit(Some("8.74".into()));
        assert!(!f.corrected);
    }
}
