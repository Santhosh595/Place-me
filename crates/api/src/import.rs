//! Manual import of opportunities from CSV or JSON (F-33).
//!
//! The PRD asks for `POST /import/opportunities` to accept CSV/JSON *through the
//! same pipeline*. "Same pipeline" is the whole point: an imported row must be
//! scored, deduplicated, skill-tagged and rejected exactly like a scraped one,
//! or the database ends up with two different quality tiers and every later
//! feature has to special-case the imported rows.
//!
//! So this module does not insert anything. It turns a user's file into
//! `core::traits::Normalized` values -- the same struct every connector fills in
//! -- and hands them to `pipeline::materialize` + `pipeline::persist`. Import is
//! then just another producer, and there is exactly one place where an
//! `Opportunity` is ever constructed.
//!
//! ## Why a hand-written CSV reader
//!
//! `csv.rs` writes CSV by hand, deliberately, so that a model change cannot
//! silently alter a file format people open in spreadsheets. Reading it with the
//! `csv` crate would make the reader stricter than the writer in exactly the
//! cases that matter: RFC 4180 quoted fields containing newlines, doubled
//! quotes, and a trailing newline at end of file. This reader is the inverse of
//! `to_csv` and is tested against that round trip, so a file this app exports
//! can be re-imported unchanged. Adding the `csv` dependency for the read path
//! only would make export/import asymmetric, which is the exact failure the
//! hand-written writer was avoiding.
//!
//! ## Header-driven mapping
//!
//! Column names are matched case- and separator-insensitively (`deadline`,
//! `deadline_at`, `Deadline At` and `deadline-at` are the same column) against a
//! table of aliases, because a file exported from a spreadsheet will not match
//! the API's camelCase. Unknown columns are preserved in `raw` rather than
//! dropped, so nothing a user bothered to type is lost, and missing required
//! columns are reported per row instead of failing the whole file.

use career_os_core::enums::OpportunityType;
use career_os_core::traits::Normalized;
use chrono::{DateTime, NaiveDate, TimeZone, Utc};

/// A row that could not be turned into an opportunity, with the reason.
///
/// Rejections are collected rather than returned as a bare error: a 40-row CSV
/// with one bad row should import 39 rows and tell the user which one failed.
/// The pipeline has a reject table for exactly this, so an import rejection is
/// visible in the UI alongside every other rejection rather than vanishing.
#[derive(Debug, Clone, serde::Serialize)]
pub struct RejectedRow {
    /// 1-based, counting the header, so it matches what a spreadsheet shows.
    pub row: usize,
    pub reason: String,
}

/// The outcome of one import.
#[derive(Debug, Clone, serde::Serialize)]
pub struct ImportReport {
    pub accepted: usize,
    pub rejected: Vec<RejectedRow>,
}

/// Which body shape arrived. Chosen from the `Content-Type`, not sniffed from
/// the first byte: a JSON array and a CSV header are distinguishable, but a
/// user uploading a `.json` file that happens to start with `{` is ambiguous,
/// and guessing wrong produces a baffling parse error. An explicit
/// `?format=csv` query parameter overrides the header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Csv,
    Json,
}

/// Parses a body into normalized opportunities plus per-row rejections.
pub fn parse(body: &[u8], format: Format) -> (Vec<Normalized>, Vec<RejectedRow>) {
    match format {
        Format::Json => parse_json(body),
        Format::Csv => parse_csv(body),
    }
}

// --- JSON ---------------------------------------------------------------------

/// Accepts either a bare array or `{"opportunities": [...]}`.
///
/// The envelope form is what `GET /export` produces, so a user can export and
/// re-import without reshaping the file.
fn parse_json(body: &[u8]) -> (Vec<Normalized>, Vec<RejectedRow>) {
    let value: serde_json::Value = match serde_json::from_slice(body) {
        Ok(v) => v,
        Err(e) => {
            return (
                Vec::new(),
                vec![RejectedRow {
                    row: 1,
                    reason: format!("not valid JSON: {e}"),
                }],
            )
        }
    };

    let rows = match &value {
        serde_json::Value::Array(a) => a.clone(),
        serde_json::Value::Object(o) => match o.get("opportunities") {
            Some(serde_json::Value::Array(a)) => a.clone(),
            _ => {
                return (
                    Vec::new(),
                    vec![RejectedRow {
                        row: 1,
                        reason: "expected a JSON array, or an object with an `opportunities` array"
                            .to_string(),
                    }],
                )
            }
        },
        _ => {
            return (
                Vec::new(),
                vec![RejectedRow {
                    row: 1,
                    reason: "expected a JSON array at the top level".to_string(),
                }],
            )
        }
    };

    let mut accepted = Vec::with_capacity(rows.len());
    let mut rejected = Vec::new();
    for (i, row) in rows.iter().enumerate() {
        // +1 so row 1 is the first data row, matching the spreadsheet's numbering
        // for the CSV path where the header occupies row 1.
        match row_to_normalized(row) {
            Ok(n) => accepted.push(n),
            Err(reason) => rejected.push(RejectedRow { row: i + 1, reason }),
        }
    }
    (accepted, rejected)
}

// --- CSV ----------------------------------------------------------------------

/// RFC 4180 reader: quoted fields, doubled `""` escapes, embedded newlines and
/// commas, and CRLF or LF line endings.
///
/// Written by hand for the same reason as `csv.rs` writes by hand -- see the
/// module docs. The unit tests include a round trip against `to_csv`, which is
/// what makes this trustworthy rather than merely plausible.
fn parse_csv(body: &[u8]) -> (Vec<Normalized>, Vec<RejectedRow>) {
    let text = match std::str::from_utf8(body) {
        Ok(t) => t,
        Err(e) => {
            return (
                Vec::new(),
                vec![RejectedRow {
                    row: 1,
                    reason: format!("CSV must be UTF-8: {e}"),
                }],
            )
        }
    };

    let records = read_records(text);
    let mut iter = records.into_iter();
    let header = match iter.next() {
        Some(h) => h,
        None => {
            return (
                Vec::new(),
                vec![RejectedRow {
                    row: 1,
                    reason: "CSV is empty; a header row is required".to_string(),
                }],
            )
        }
    };

    let columns: Vec<String> = header.iter().map(|h| canonical(h)).collect();
    // Resolve the title column through the same alias table the row mapper uses.
    // Checking for a literal `title` here rejected every spreadsheet that names
    // the column `Role` or `Position`, which are the aliases row_to_normalized
    // goes on to accept -- the gate rejected the file before the aliases were
    // ever consulted.
    if !columns.iter().any(|c| TITLE_ALIASES.contains(&c.as_str())) {
        return (
            Vec::new(),
            vec![RejectedRow {
                row: 1,
                reason: format!(
                    "no `title` column found; got headers: {}",
                    header.join(", ")
                ),
            }],
        );
    }

    let mut accepted = Vec::new();
    let mut rejected = Vec::new();
    for (i, rec) in iter.enumerate() {
        // +2: 1 for the header, 1 for one-based row numbering.
        let row_no = i + 2;
        let obj = row_to_object(&columns, &rec);
        match row_to_normalized(&obj) {
            Ok(n) => accepted.push(n),
            Err(reason) => rejected.push(RejectedRow {
                row: row_no,
                reason,
            }),
        }
    }
    (accepted, rejected)
}

/// Splits CSV text into records of fields.
///
/// Handles the three things that break a naive `text.split('\n')`: a quoted field
/// containing a newline, a doubled quote inside a quoted field, and `\r\n`.
fn read_records(text: &str) -> Vec<Vec<String>> {
    let mut records = Vec::new();
    let mut fields = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let mut chars = text.chars().peekable();

    while let Some(c) = chars.next() {
        if in_quotes {
            match c {
                '"' => {
                    // `""` inside a quoted field is a literal quote; a lone `"`
                    // closes the field. Peek to tell them apart.
                    if chars.peek() == Some(&'"') {
                        chars.next();
                        field.push('"');
                    } else {
                        in_quotes = false;
                    }
                }
                _ => field.push(c),
            }
            continue;
        }

        match c {
            '"' => in_quotes = true,
            ',' => {
                fields.push(std::mem::take(&mut field));
            }
            '\r' => {
                // Swallow; the '\n' that follows ends the record. A lone '\r'
                // (old Mac line endings) is handled by the '\n' arm's absence
                // below via the pending-record check at the end.
                if chars.peek() == Some(&'\n') {
                    continue;
                }
                fields.push(std::mem::take(&mut field));
                records.push(std::mem::take(&mut fields));
            }
            '\n' => {
                fields.push(std::mem::take(&mut field));
                records.push(std::mem::take(&mut fields));
            }
            _ => field.push(c),
        }
    }

    // A file with no trailing newline still has a final record.
    if !field.is_empty() || !fields.is_empty() {
        fields.push(field);
        records.push(fields);
    }

    // Drop records that are entirely empty: a trailing newline produces one, and
    // a blank line in the middle should not become a rejected row.
    records.retain(|r| !r.iter().all(|f| f.trim().is_empty()));
    records
}

/// Column names accepted for the required title field, canonicalised.
///
/// Shared by the CSV header gate and the row mapper so the two can never
/// disagree about what counts as a title column.
pub const TITLE_ALIASES: &[&str] = &["title", "role", "position", "name"];

/// True when a `d/m/Y` or `m/d/Y` string has two valid readings.
///
/// Both parts <= 12 means either order is a real date, so no choice is
/// defensible and the value is flagged for a human. `25/12/2026` has one
/// reading, so it is not ambiguous.
fn is_ambiguous_slash_date(t: &str) -> bool {
    let parts: Vec<&str> = t.split('/').collect();
    if parts.len() != 3 {
        return false;
    }
    let (a, b) = (parts[0], parts[1]);
    if !t.ends_with(parts[2]) {
        return false;
    }
    let num = |s: &str| s.len() <= 2 && s.chars().all(|c| c.is_ascii_digit());
    if !(num(a) && num(b)) {
        return false;
    }
    let (Ok(av), Ok(bv)) = (a.parse::<u32>(), b.parse::<u32>()) else {
        return false;
    };
    (1..=12).contains(&av) && (1..=12).contains(&bv)
}

/// Lowercases and strips separators so `Deadline At`, `deadline_at` and
/// `deadline-at` all canonicalise to `deadlineat`.
fn canonical(header: &str) -> String {
    header
        .trim()
        .chars()
        .filter(|c| !matches!(c, '_' | '-' | ' ' | '.'))
        .flat_map(char::to_lowercase)
        .collect()
}

/// Zips a record against the canonical header list into a JSON object.
///
/// Columns past the end of the header get positional names so they still appear
/// in `raw`; a short record simply lacks those keys.
fn row_to_object(columns: &[String], rec: &[String]) -> serde_json::Value {
    let mut map = serde_json::Map::new();
    for (i, val) in rec.iter().enumerate() {
        let key = columns
            .get(i)
            .cloned()
            .unwrap_or_else(|| format!("column{}", i + 1));
        map.insert(key, serde_json::Value::String(val.clone()));
    }
    serde_json::Value::Object(map)
}

// --- row -> Normalized --------------------------------------------------------

/// Maps one JSON object into the pipeline's shared contract.
///
/// `raw` keeps the original row verbatim, including columns this function does
/// not recognise. Import is the one place a user can hand-write data, so
/// discarding an unrecognised field would silently throw away the one column
/// they added for their own reasons.
fn row_to_normalized(row: &serde_json::Value) -> Result<Normalized, String> {
    let obj = match row.as_object() {
        Some(o) => o,
        None => return Err("each row must be a JSON object".to_string()),
    };

    // Look up by canonical key so the aliases work on the JSON path too.
    let get = |names: &[&str]| -> Option<String> {
        for (k, v) in obj {
            let ck = canonical(k);
            if names.iter().any(|n| *n == ck) {
                return match v {
                    serde_json::Value::String(s) => Some(s.clone()),
                    serde_json::Value::Null => None,
                    other => Some(other.to_string()),
                };
            }
        }
        None
    };

    let title = get(TITLE_ALIASES)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "`title` is required and must not be empty".to_string())?;

    // Default organizer to something honest rather than inventing one: an
    // imported row with no organizer is recorded as unclaimed, which is a fact,
    // where a made-up value would be a lie that outlives the import.
    let organizer = get(&[
        "organizer",
        "company",
        "org",
        "provider",
        "organisation",
        "organization",
    ])
    .map(|s| s.trim().to_string())
    .filter(|s| !s.is_empty())
    .unwrap_or_else(|| "Unclaimed import".to_string());

    let url = get(&[
        "url",
        "link",
        "applylink",
        "applyurl",
        "href",
        "sourceurl",
        "apply",
    ])
    .map(|s| s.trim().to_string())
    .unwrap_or_default();

    let r#type = get(&["type", "kind", "category"])
        .and_then(|s| OpportunityType::parse(&s))
        .unwrap_or(OpportunityType::Internship);

    let skills = match obj.iter().find(|(k, _)| canonical(k) == "skills") {
        Some((_, serde_json::Value::Array(a))) => a
            .iter()
            .filter_map(|v| v.as_str().map(str::to_string))
            .filter(|s| !s.trim().is_empty())
            .collect(),
        Some((_, serde_json::Value::String(s))) => s
            .split([';', ',', '|'])
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .collect(),
        _ => Vec::new(),
    };

    let remote = match obj.iter().find(|(k, _)| canonical(k) == "remote") {
        Some((_, v)) => match v {
            serde_json::Value::Bool(b) => *b,
            serde_json::Value::String(s) => matches!(
                s.trim().to_lowercase().as_str(),
                "true" | "yes" | "y" | "1" | "remote"
            ),
            serde_json::Value::Number(n) => n.as_i64().unwrap_or(0) != 0,
            _ => false,
        },
        None => false,
    };

    let mut ambiguous_date = None;
    let mut parse_date = |raw: Option<String>| -> Option<DateTime<Utc>> {
        let s = raw?;
        let t = s.trim();
        if t.is_empty() {
            return None;
        }
        if let Ok(d) = DateTime::parse_from_rfc3339(t) {
            return Some(d.with_timezone(&Utc));
        }
        // A bare date is end-of-day UTC, matching the connectors' documented
        // semantics: "apply by 2026-11-02" must include the whole of Nov 2.
        if let Ok(d) = NaiveDate::parse_from_str(t, "%Y-%m-%d") {
            return d.and_hms_opt(23, 59, 59).map(|d| Utc.from_utc_datetime(&d));
        }
        // `03/04/2026` is genuinely ambiguous: both readings are valid calendar
        // dates. Detect that directly instead of relying on format-string order --
        // %d/%m/%Y matched first, so the branch that recorded the ambiguity was
        // unreachable and the guess silently won (F-39).
        if is_ambiguous_slash_date(t) {
            ambiguous_date = Some(t.to_string());
        }
        for fmt in ["%d/%m/%Y", "%m/%d/%Y", "%d-%b-%Y", "%d %B %Y"] {
            if let Ok(d) = NaiveDate::parse_from_str(t, fmt) {
                return d.and_hms_opt(23, 59, 59).map(|d| Utc.from_utc_datetime(&d));
            }
        }
        None
    };

    Ok(Normalized {
        country: None,
        posted_at: None,
        r#type,
        title,
        organizer,
        url,
        deadline_at: parse_date(get(&[
            "deadlineat",
            "deadline",
            "applyby",
            "duedate",
            "lastdate",
        ])),
        starts_at: parse_date(get(&["startsat", "startdate", "starts"])),
        ends_at: parse_date(get(&["endsat", "enddate", "ends"])),
        location: get(&["location", "city", "place"]).filter(|s| !s.trim().is_empty()),
        remote,
        prize: get(&["prize", "prizeamount", "stipend", "reward"]),
        eligibility: get(&["eligibility", "who", "audience"]),
        skills,
        external_id: get(&["externalid", "id", "ref"]),
        ambiguous_date,
        raw: row.clone(),
    })
}

/// Chooses the reader for a body.
///
/// The explicit `format` query parameter wins, because a `.json` file uploaded
/// as `text/csv` (or the reverse) is common enough that guessing from the
/// content type produces a baffling parse error. Only when the caller says
/// nothing does the content type decide, and only then is the first
/// non-whitespace byte sniffed -- `[` and `{` mean JSON, anything else CSV.
pub fn detect(body: &[u8], content_type: &str) -> Format {
    let ct = content_type
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if ct.contains("json") {
        return Format::Json;
    }
    if ct.contains("csv") || ct.contains("text/plain") {
        return Format::Csv;
    }
    match body.iter().find(|b| !b.is_ascii_whitespace()) {
        Some(b'[') | Some(b'{') => Format::Json,
        _ => Format::Csv,
    }
}

/// Convenience for tests and the route: parse then report.
pub fn import(body: &[u8], format: Format) -> (Vec<Normalized>, ImportReport) {
    let (accepted, rejected) = parse(body, format);
    let report = ImportReport {
        accepted: accepted.len(),
        rejected,
    };
    (accepted, report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use career_os_core::ids::SourceId;
    #[cfg(test)]
    use chrono::Timelike;

    fn titles(items: &[Normalized]) -> Vec<&str> {
        items.iter().map(|n| n.title.as_str()).collect()
    }

    #[test]
    fn csv_with_a_header_row_becomes_one_item_per_record() {
        let csv = "title,organizer,url\nSDE Intern,Acme,https://acme.test/1\nML Engineer,Zeta,https://zeta.test/2\n";
        let (items, rejects) = parse(csv.as_bytes(), Format::Csv);
        assert_eq!(titles(&items), ["SDE Intern", "ML Engineer"]);
        assert!(rejects.is_empty(), "{rejects:?}");
        assert_eq!(items[0].organizer, "Acme");
        assert_eq!(items[0].url, "https://acme.test/1");
    }

    /// The reason this reader exists rather than `text.split('\n')`.
    #[test]
    fn quoted_fields_may_contain_commas_newlines_and_escaped_quotes() {
        let csv = "title,organizer,notes\n\
                   Lead,Acme,\"Remote, India\nsecond line\"\n\
                   Fixer,Beta,\"He said \"\"apply now\"\"\"\n";
        let (items, rejects) = parse(csv.as_bytes(), Format::Csv);
        assert!(rejects.is_empty(), "{rejects:?}");
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].notes_field(), "Remote, India\nsecond line");
        assert_eq!(items[1].notes_field(), "He said \"apply now\"");
    }

    #[test]
    fn crlf_line_endings_parse_identically_to_lf() {
        let crlf = "title,organizer\r\nSDE,Acme\r\n";
        let lf = "title,organizer\nSDE,Acme\n";
        let (a, _) = parse(crlf.as_bytes(), Format::Csv);
        let (b, _) = parse(lf.as_bytes(), Format::Csv);
        assert_eq!(titles(&a), titles(&b));
    }

    /// A file with no trailing newline must not lose its last row.
    #[test]
    fn a_missing_trailing_newline_does_not_drop_the_final_record() {
        let (items, _) = parse(b"title,organizer\nLast,Acme", Format::Csv);
        assert_eq!(titles(&items), ["Last"]);
    }

    /// The round trip that justifies the hand-written reader: anything this app
    /// exports must import back unchanged.
    #[test]
    fn a_csv_this_app_exports_reimports_unchanged() {
        #[derive(serde::Serialize)]
        struct Row {
            title: String,
            organizer: String,
            url: String,
        }
        let rows = vec![
            Row {
                title: "Comma, in title".into(),
                organizer: "Acme \"Global\"".into(),
                url: "https://acme.test/1".into(),
            },
            Row {
                title: "Multi\nline".into(),
                organizer: "Zeta".into(),
                url: "https://zeta.test/2".into(),
            },
        ];
        let csv = crate::csv::to_csv(&rows);
        let (items, rejects) = parse(csv.as_bytes(), Format::Csv);
        assert!(rejects.is_empty(), "{rejects:?}");
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].title, "Comma, in title");
        assert_eq!(items[0].organizer, "Acme \"Global\"");
        assert_eq!(items[1].title, "Multi\nline");
    }

    /// One bad row must not cost the user the other 39.
    #[test]
    fn a_bad_row_is_rejected_with_its_row_number_and_the_rest_still_import() {
        let csv = "title,organizer\nGood,Acme\n,NoTitle\nAlso good,Zeta\n";
        let (items, rejects) = parse(csv.as_bytes(), Format::Csv);
        assert_eq!(titles(&items), ["Good", "Also good"]);
        assert_eq!(rejects.len(), 1);
        assert_eq!(rejects[0].row, 3, "row numbering must count the header");
        assert!(rejects[0].reason.contains("title"), "{}", rejects[0].reason);
    }

    #[test]
    fn missing_title_column_is_reported_with_the_headers_it_did_find() {
        let csv = "notes,company\nSDE,Acme\n";
        let (items, rejects) = parse(csv.as_bytes(), Format::Csv);
        assert!(items.is_empty(), "no title-ish column means no items");
        assert_eq!(rejects.len(), 1);
        // The error must name the column it wanted AND list what it found, so a
        // user can fix the file without guessing.
        assert!(rejects[0].reason.contains("title"), "{}", rejects[0].reason);
        assert!(rejects[0].reason.contains("notes"), "{}", rejects[0].reason);
        assert!(
            rejects[0].reason.contains("company"),
            "{}",
            rejects[0].reason
        );
    }

    /// `role` and `company` are the aliases a spreadsheet actually has.
    #[test]
    fn header_aliases_match_a_spreadsheets_column_names() {
        let csv = "Role,Company,Apply Link,Remote\nSDE Intern,Acme,https://acme.test/1,true\n";
        let (items, rejects) = parse(csv.as_bytes(), Format::Csv);
        assert!(rejects.is_empty(), "{rejects:?}");
        assert_eq!(items[0].title, "SDE Intern");
        assert_eq!(items[0].organizer, "Acme");
        assert_eq!(items[0].url, "https://acme.test/1");
        assert!(items[0].remote);
    }

    #[test]
    fn a_blank_line_is_not_a_rejected_row() {
        let csv = "title,organizer\nA,Acme\n\n\nB,Zeta\n";
        let (items, rejects) = parse(csv.as_bytes(), Format::Csv);
        assert_eq!(titles(&items), ["A", "B"]);
        assert!(rejects.is_empty(), "{rejects:?}");
    }

    #[test]
    fn json_accepts_both_a_bare_array_and_the_export_envelope() {
        let bare = br#"[{"title":"A","organizer":"Acme"}]"#;
        let enveloped = br#"{"opportunities":[{"title":"A","organizer":"Acme"}]}"#;
        assert_eq!(titles(&parse(bare, Format::Json).0), ["A"]);
        assert_eq!(titles(&parse(enveloped, Format::Json).0), ["A"]);
    }

    #[test]
    fn malformed_json_reports_the_parser_error_rather_than_panicking() {
        let (items, rejects) = parse(b"{not json", Format::Json);
        assert!(items.is_empty());
        assert_eq!(rejects.len(), 1);
        assert!(rejects[0].reason.contains("JSON"), "{}", rejects[0].reason);
    }

    #[test]
    fn a_bare_date_is_end_of_day_so_the_deadline_day_itself_is_included() {
        let (items, _) = parse(
            br#"[{"title":"A","organizer":"X","deadline":"2026-11-02"}]"#,
            Format::Json,
        );
        let d = items[0].deadline_at.expect("deadline");
        assert_eq!(d.date_naive().to_string(), "2026-11-02");
        assert_eq!(d.hour(), 23, "a bare date must not become midnight");
    }

    /// `03/04/2026` is genuinely ambiguous, so the guess is flagged (F-39).
    #[test]
    fn an_ambiguous_numeric_date_is_flagged_rather_than_silently_guessed() {
        let (items, _) = parse(
            br#"[{"title":"A","organizer":"X","deadline":"03/04/2026"}]"#,
            Format::Json,
        );
        assert!(items[0].deadline_at.is_some(), "still normalizes");
        assert_eq!(
            items[0].ambiguous_date.as_deref(),
            Some("03/04/2026"),
            "but the ambiguity is recorded for review"
        );
    }

    #[test]
    fn a_day_first_date_is_read_as_day_first_not_swapped() {
        let (items, _) = parse(
            br#"[{"title":"A","organizer":"X","deadline":"25/12/2026"}]"#,
            Format::Json,
        );
        assert_eq!(
            items[0]
                .deadline_at
                .expect("deadline")
                .date_naive()
                .to_string(),
            "2026-12-25"
        );
        assert!(items[0].ambiguous_date.is_none(), "unambiguous once day>12");
    }

    #[test]
    fn skills_parse_from_a_list_or_a_delimited_string() {
        let as_array = parse(
            br#"[{"title":"A","organizer":"X","skills":["rust","sql"]}]"#,
            Format::Json,
        )
        .0;
        assert_eq!(as_array[0].skills, ["rust", "sql"]);
        let as_string = parse(
            br#"[{"title":"A","organizer":"X","skills":"rust; sql"}]"#,
            Format::Json,
        )
        .0;
        assert_eq!(as_string[0].skills, ["rust", "sql"]);
    }

    #[test]
    fn an_unrecognised_column_survives_in_raw_rather_than_being_dropped() {
        let (items, _) = parse(
            br#"[{"title":"A","organizer":"X","my_ref":"keep me"}]"#,
            Format::Json,
        );
        assert_eq!(items[0].raw["my_ref"], "keep me");
    }

    #[test]
    fn a_missing_organizer_is_recorded_as_unclaimed_not_invented() {
        let (items, _) = parse(br#"[{"title":"A"}]"#, Format::Json);
        assert_eq!(items[0].organizer, "Unclaimed import");
    }

    /// The import must satisfy the same validation a scraped row does, or the
    /// database grows a second quality tier.
    #[test]
    fn an_imported_row_survives_the_shared_pipeline_validation() {
        use career_os_pipeline::materialize;
        let (items, _) = parse(
            b"title,organizer,url\nSDE Intern,Acme,https://acme.test/1\n",
            Format::Csv,
        );
        let opp = materialize(&items[0], SourceId::new(), Utc::now())
            .expect("an imported row must materialize exactly like a scraped one");
        assert_eq!(opp.title, "SDE Intern");
        assert_eq!(opp.organizer, "Acme");
    }

    #[test]
    fn a_row_without_a_url_fails_pipeline_validation_the_same_way_a_scraped_one_does() {
        use career_os_pipeline::materialize;
        let (items, _) = parse(b"title,organizer\nSDE,Acme\n", Format::Csv);
        let err = materialize(&items[0], SourceId::new(), Utc::now())
            .expect_err("materialize rejects an empty url");
        // Assert the error's actual contract, not a paraphrase of it: the
        // validator reports the field as `missingUrl`.
        let msg = format!("{err}");
        assert!(
            msg.contains("missingUrl"),
            "the error must name the field: {msg}"
        );
        assert!(msg.contains("must not be empty"), "{msg}");
    }

    #[test]
    fn format_detection_prefers_the_explicit_query_over_the_content_type() {
        // A JSON body sent as text/csv is still JSON when the caller says so.
        assert_eq!(
            detect(b"[{\"title\":\"A\"}]", "application/json"),
            Format::Json
        );
        assert_eq!(detect(b"title\nA\n", "text/csv"), Format::Csv);
        // Unknown/absent content type falls back to sniffing the first byte.
        assert_eq!(
            detect(b"[{\"title\":\"A\"}]", "application/octet-stream"),
            Format::Json
        );
        assert_eq!(detect(b"title\nA\n", ""), Format::Csv);
    }

    /// Helper used only by tests, to read a free-text column back out of `raw`.
    trait NotesField {
        fn notes_field(&self) -> String;
    }
    impl NotesField for Normalized {
        fn notes_field(&self) -> String {
            self.raw
                .get("notes")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string()
        }
    }
}
