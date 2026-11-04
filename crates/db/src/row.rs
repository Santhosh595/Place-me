//! Row mapping: the single boundary between SQLite columns and domain types.
//!
//! Every `SELECT` in this crate goes through `sqlx::query` plus an explicit
//! accessor here, rather than `query_as` with derived `FromRow`. Three reasons:
//!
//!  1. Our enums are plain `serde` types, not sqlx `Type` impls. Deriving
//!     `FromRow` would mean a parallel set of sqlx enums that can drift from the
//!     domain ones.
//!  2. An unrecognised enum value must surface as an explicit error. A derived
//!     decoder with a default would silently produce a wrong-but-valid row.
//!  3. Date columns are `TEXT`; the conversion to and from `chrono` happens here
//!     so no other module has to remember the wire format.

use chrono::{DateTime, NaiveDate, Utc};
use sqlx::sqlite::SqliteRow;
use sqlx::Row;

use crate::error::{DbError, Result};

/// Current instant in the canonical wire format.
pub fn now_wire() -> String {
    wire_instant(Utc::now())
}

/// Re-exported from core so there is exactly one definition of the format. The db
/// crate compares these strings lexicographically in SQL, which is only correct
/// because the width never varies.
pub use career_os_core::dates::to_wire as wire_instant;
pub use career_os_core::dates::to_wire_date as wire_date;

pub fn parse_instant(
    entity: &'static str,
    field: &'static str,
    raw: &str,
) -> Result<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(raw)
        .map(|d| d.with_timezone(&Utc))
        .map_err(|e| DbError::corrupt(entity, field, format!("{raw:?} ({e})")))
}

pub fn parse_date(entity: &'static str, field: &'static str, raw: &str) -> Result<NaiveDate> {
    NaiveDate::parse_from_str(raw, "%Y-%m-%d")
        .map_err(|e| DbError::corrupt(entity, field, format!("{raw:?} ({e})")))
}

// -------------------------------------------------------------- accessors

pub fn string(row: &SqliteRow, col: &str) -> String {
    row.try_get::<Option<String>, _>(col)
        .ok()
        .flatten()
        .unwrap_or_default()
}

pub fn opt_string(row: &SqliteRow, col: &str) -> Option<String> {
    row.try_get::<Option<String>, _>(col).ok().flatten()
}

pub fn int(row: &SqliteRow, col: &str) -> i64 {
    row.try_get::<Option<i64>, _>(col)
        .ok()
        .flatten()
        .unwrap_or(0)
}

pub fn opt_int(row: &SqliteRow, col: &str) -> Option<i64> {
    row.try_get::<Option<i64>, _>(col).ok().flatten()
}

pub fn real(row: &SqliteRow, col: &str) -> f64 {
    row.try_get::<Option<f64>, _>(col)
        .ok()
        .flatten()
        .unwrap_or(0.0)
}

pub fn opt_real(row: &SqliteRow, col: &str) -> Option<f64> {
    row.try_get::<Option<f64>, _>(col).ok().flatten()
}

pub fn flag(row: &SqliteRow, col: &str) -> bool {
    int(row, col) != 0
}

pub fn opt_flag(row: &SqliteRow, col: &str) -> Option<bool> {
    opt_int(row, col).map(|v| v != 0)
}

pub fn instant(row: &SqliteRow, entity: &'static str, col: &'static str) -> Result<DateTime<Utc>> {
    match opt_string(row, col) {
        Some(raw) => parse_instant(entity, col, &raw),
        None => Err(DbError::corrupt(entity, col, "missing")),
    }
}

pub fn opt_instant(
    row: &SqliteRow,
    entity: &'static str,
    col: &'static str,
) -> Result<Option<DateTime<Utc>>> {
    match opt_string(row, col) {
        Some(raw) => Ok(Some(parse_instant(entity, col, &raw)?)),
        None => Ok(None),
    }
}

pub fn date(row: &SqliteRow, entity: &'static str, col: &'static str) -> Result<NaiveDate> {
    match opt_string(row, col) {
        Some(raw) => parse_date(entity, col, &raw),
        None => Err(DbError::corrupt(entity, col, "missing")),
    }
}

pub fn opt_date(
    row: &SqliteRow,
    entity: &'static str,
    col: &'static str,
) -> Result<Option<NaiveDate>> {
    match opt_string(row, col) {
        Some(raw) => Ok(Some(parse_date(entity, col, &raw)?)),
        None => Ok(None),
    }
}

/// A JSON array column, decoded to a `Vec<String>`.
///
/// A malformed value yields an empty list rather than an error: these columns
/// hold derived, non-authoritative data (skill tags, source keywords), and one
/// bad row should not make a whole listing unreadable.
pub fn string_list(row: &SqliteRow, col: &str) -> Vec<String> {
    let Some(raw) = opt_string(row, col) else {
        return Vec::new();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

/// A JSON object column, decoded to a `serde_json::Value`.
pub fn json(row: &SqliteRow, col: &str) -> serde_json::Value {
    match opt_string(row, col) {
        Some(raw) => serde_json::from_str(&raw).unwrap_or(serde_json::Value::Null),
        None => serde_json::Value::Null,
    }
}

pub fn opt_json(row: &SqliteRow, col: &str) -> Option<serde_json::Value> {
    let raw = opt_string(row, col)?;
    serde_json::from_str(&raw).ok()
}

/// Encodes a list for storage.
pub fn encode_list(values: &[String]) -> String {
    serde_json::to_string(values).unwrap_or_else(|_| "[]".to_string())
}

/// Encodes a JSON value for storage.
pub fn encode_json(value: &serde_json::Value) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "{}".to_string())
}

// ------------------------------------------------------- enum decoding
//
// These are plain functions rather than macros: thirteen enums each need one
// `parse` plus a column name, and a macro that takes a path fragment as a token
// tree turns out to be more awkward to call than just writing the expression.

/// Decodes a required enum column.
pub fn decode<T>(
    entity: &'static str,
    field: &'static str,
    raw: &str,
    parse: impl Fn(&str) -> Option<T>,
) -> Result<T> {
    parse(raw).ok_or_else(|| DbError::corrupt(entity, field, raw))
}

/// Decodes an optional enum column.
pub fn decode_opt<T>(
    entity: &'static str,
    field: &'static str,
    raw: Option<&str>,
    parse: impl Fn(&str) -> Option<T>,
) -> Result<Option<T>> {
    match raw {
        Some(r) => parse(r)
            .map(Some)
            .ok_or_else(|| DbError::corrupt(entity, field, r)),
        None => Ok(None),
    }
}
