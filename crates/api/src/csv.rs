//! CSV serialisation for the per-table export (F-64).
//!
//! Small enough to write directly, and writing it directly is the point: the
//! alternative -- deriving it -- means every model change silently changes a file
//! format people open in a spreadsheet.

use serde::Serialize;

/// Serialises rows as RFC 4180 CSV, with a header row.
///
/// Values are read from the camelCase JSON form, so the CSV column names match what
/// the API and the frontend use rather than the Rust field names.
pub fn to_csv<T: Serialize>(rows: &[T]) -> String {
    let values: Vec<serde_json::Value> = rows
        .iter()
        .map(|r| serde_json::to_value(r).unwrap_or(serde_json::Value::Null))
        .collect();

    if values.is_empty() {
        // No rows means no columns to name, so the header cannot be derived. An
        // empty file is the honest answer; inventing a header would imply a schema
        // this table does not have.
        return String::new();
    }

    // `serde_json::Map` is a `BTreeMap`, so this is already alphabetical and stable
    // across runs. That is fine for a spreadsheet, and it is better than depending
    // on struct field order, which would silently reorder columns when a model
    // gains a field.
    let columns: Vec<String> = values[0]
        .as_object()
        .map(|o| o.keys().cloned().collect())
        .unwrap_or_default();

    let mut out = String::new();
    out.push_str(
        &columns
            .iter()
            .map(|c| escape(c))
            .collect::<Vec<_>>()
            .join(","),
    );
    out.push_str("\r\n");

    for row in &values {
        let cells: Vec<String> = columns
            .iter()
            .map(|c| match row.get(c) {
                Some(serde_json::Value::String(s)) => escape(s),
                Some(serde_json::Value::Null) | None => String::new(),
                Some(other) => escape(&other.to_string()),
            })
            .collect();
        out.push_str(&cells.join(","));
        out.push_str("\r\n");
    }

    out
}

/// Quotes a field when it contains a delimiter, quote, or newline.
///
/// A bare newline inside a field is legal in RFC 4180 only inside quotes, and
/// spreadsheet tools are strict about it -- so it forces quoting rather than being
/// stripped.
fn escape(value: &str) -> String {
    let needs_quotes = value.contains([',', '"', '\n', '\r'])
        // A leading space or tab is silently dropped by Excel on import, which
        // would corrupt the first column.
        || value.starts_with(' ')
        || value.starts_with('\t');

    if !needs_quotes {
        return value.to_string();
    }

    format!("\"{}\"", value.replace('"', "\"\""))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Serialize;

    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Row {
        name: String,
        note: String,
        count: i64,
    }

    fn rows() -> Vec<Row> {
        vec![Row {
            name: "plain".into(),
            note: "has, comma".into(),
            count: 3,
        }]
    }

    #[test]
    fn a_comma_forces_the_field_to_be_quoted() {
        let csv = to_csv(&rows());
        assert!(csv.starts_with("count,name,note\r\n"), "{csv:?}");
        assert!(csv.contains("\"has, comma\""), "{csv:?}");
    }

    #[test]
    fn a_quote_is_doubled_inside_a_quoted_field() {
        let csv = to_csv(&[Row {
            name: "say \"hi\"".into(),
            note: String::new(),
            count: 0,
        }]);
        assert!(csv.contains("\"say \"\"hi\"\"\""), "{csv:?}");
    }

    #[test]
    fn a_newline_inside_a_value_keeps_the_field_on_one_record() {
        let csv = to_csv(&[Row {
            name: "line one\nline two".into(),
            note: String::new(),
            count: 0,
        }]);
        let records: Vec<&str> = csv.trim_end().split("\r\n").collect();
        assert_eq!(records.len(), 2, "header plus one record: {csv:?}");
        assert!(records[1].contains("line one\nline two"), "{csv:?}");
    }

    #[test]
    fn a_leading_space_is_quoted_so_spreadsheets_keep_it() {
        // Excel drops an unquoted leading space on import, which silently corrupts
        // the first column.
        let csv = to_csv(&[Row {
            name: " padded".into(),
            note: String::new(),
            count: 0,
        }]);
        assert!(csv.contains("\" padded\""), "{csv:?}");
    }

    #[test]
    fn an_empty_table_produces_an_empty_file_not_a_made_up_header() {
        // Inventing a header would imply a schema the table does not have.
        assert_eq!(to_csv::<Row>(&[]), "");
    }

    #[test]
    fn numbers_are_written_without_quotes_or_json_noise() {
        let csv = to_csv(&rows());
        assert!(csv.contains("\r\n3,plain"), "{csv:?}");
        assert!(!csv.contains("\"3\""), "{csv:?}");
    }
}
