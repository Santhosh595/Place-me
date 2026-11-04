//! Input validation shared by the API and the CLI.
//!
//! Rules live here rather than in route handlers so a value written by a
//! connector and a value typed by a user are held to the same standard, and so
//! the CLI can validate without pulling in the HTTP layer.

use chrono::NaiveDate;

use crate::error::{Error, Result};

/// A collected validation failure, so a form can report every bad field at once.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Violations {
    pub items: Vec<(String, String)>,
}

impl Violations {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, field: impl Into<String>, reason: impl Into<String>) {
        self.items.push((field.into(), reason.into()));
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Converts to an `Error` listing every problem.
    ///
    /// The offending field names are kept in the message rather than collapsed
    /// into a single `multiple` field: a client rendering this needs to know
    /// *which* inputs to highlight, and a form with three bad fields should not
    /// have to be fixed one restart at a time.
    pub fn into_error(self, entity: &'static str) -> Error {
        let detail = self
            .items
            .iter()
            .map(|(f, r)| format!("{f}: {r}"))
            .collect::<Vec<_>>()
            .join("; ");
        Error::Validation {
            entity,
            field: "multiple",
            reason: format!("{} field(s) rejected: {detail}", self.items.len()),
        }
    }
}

impl std::fmt::Display for Violations {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} violation(s)", self.items.len())
    }
}

/// Deserializes a nullable patch field so an explicit `null` means "clear this".
///
/// A `PATCH` body needs three states per field: absent (leave alone), present
/// with a value (set), and present as `null` (clear). `Option<T>` collapses the
/// last two — both arrive as `None` — so `{"notes": null}` on a field declared
/// `Option<Option<String>>` deserializes to the *outer* `None`, the handler's
/// `if let Some(..)` does not fire, and the value silently survives. `Option<T>`
/// is the correct type for "absent or nullable"; only the outer option needs
/// help.
///
/// This adapter treats a missing key as `None` (absent) and an explicit `null`
/// as `Some(None)` (clear), which is what a caller sending `"notes": null` means.
/// It has no `skip_serializing_if` counterpart because patches are only ever
/// received, never sent.
pub fn double_option<'de, T, D>(deserializer: D) -> std::result::Result<Option<Option<T>>, D::Error>
where
    T: serde::Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    serde::Deserialize::deserialize(deserializer).map(Some)
}

/// Trims a string and rejects it if empty after trimming.
pub fn required(entity: &'static str, field: &'static str, value: &str) -> Result<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(Error::validation(entity, field, "must not be empty"));
    }
    if trimmed.len() > 500 {
        return Err(Error::validation(
            entity,
            field,
            "must be at most 500 characters",
        ));
    }
    Ok(trimmed.to_string())
}

/// Optional string with a length cap.
pub fn optional(
    entity: &'static str,
    field: &'static str,
    value: Option<&str>,
) -> Result<Option<String>> {
    match value {
        None => Ok(None),
        Some(v) => {
            let t = v.trim();
            if t.is_empty() {
                return Ok(None);
            }
            if t.len() > 5000 {
                return Err(Error::validation(entity, field, "is too long"));
            }
            Ok(Some(t.to_string()))
        }
    }
}

/// Skill level, 0-5 per PRD 7.
pub fn skill_level(entity: &'static str, level: i64) -> Result<i64> {
    if !(0..=5).contains(&level) {
        return Err(Error::validation(
            entity,
            "level",
            format!("must be 0-5, got {level}"),
        ));
    }
    Ok(level)
}

/// A relevance score, when supplied.
/// Is this a plausible email address? Deliberately conservative: one `@`, a
/// dotted domain, no spaces. The point is catching typos on a form, not
/// re-implementing RFC 5322.
pub fn is_email(value: &str) -> Result<(), String> {
    let trimmed = value.trim();
    let Some((local, domain)) = trimmed.split_once('@') else {
        return Err(format!("`{trimmed}` has no `@`"));
    };
    if local.is_empty() {
        return Err(format!("`{trimmed}` has nothing before the `@`"));
    }
    if local.chars().any(char::is_whitespace) {
        return Err(format!("`{trimmed}` has a space in it"));
    }
    let mut labels = domain.split('.');
    let first = labels.next().unwrap_or_default();
    let last = labels.next_back();
    let middle: Vec<_> = labels.collect();
    if first.is_empty()
        || last.unwrap_or_default().len() < 2
        || middle.is_empty() && domain.split('.').count() < 2
    {
        return Err(format!("`{trimmed}` has no dotted domain"));
    }
    if domain.chars().any(|c| c.is_whitespace() || c == '@') {
        return Err(format!("`{trimmed}` has an invalid domain"));
    }
    Ok(())
}

pub fn score(entity: &'static str, value: f64) -> Result<f64> {
    if !value.is_finite() {
        return Err(Error::validation(
            entity,
            "score",
            "must be a finite number",
        ));
    }
    if !(0.0..=1.0).contains(&value) {
        return Err(Error::validation(
            entity,
            "score",
            format!("must be between 0 and 1, got {value}"),
        ));
    }
    Ok(value)
}

/// A goal target, which must be positive and finite.
pub fn positive_number(entity: &'static str, field: &'static str, value: f64) -> Result<f64> {
    if !value.is_finite() {
        return Err(Error::validation(entity, field, "must be a finite number"));
    }
    if value <= 0.0 {
        return Err(Error::validation(
            entity,
            field,
            format!("must be greater than zero, got {value}"),
        ));
    }
    Ok(value)
}

/// A period where the end is not before the start.
pub fn date_range(start: NaiveDate, end: NaiveDate) -> Result<(NaiveDate, NaiveDate)> {
    if end < start {
        return Err(Error::validation(
            "goal",
            "period",
            format!("end {end} is before start {start}"),
        ));
    }
    Ok((start, end))
}

/// A URL for something we will fetch later (resources, target companies).
pub fn fetchable_url(entity: &'static str, field: &'static str, url: &str) -> Result<String> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return Err(Error::validation(entity, field, "must not be empty"));
    }
    if crate::urls::is_obviously_unsafe_url(trimmed) {
        return Err(Error::validation(
            entity,
            field,
            "must be a public http(s) URL (private and loopback addresses are not allowed)",
        ));
    }
    Ok(crate::urls::canonicalize(trimmed))
}

/// A cron expression, checked for the shape the scheduler actually supports.
///
/// Deliberately shallow: a full cron parse belongs to the scheduler, and
/// duplicating it here would let the two disagree. This catches the common
/// mistake of a 5-field expression where 6 are expected.
pub fn cron_expression(entity: &'static str, expr: &str) -> Result<String> {
    let trimmed = expr.trim();
    if trimmed.is_empty() {
        return Err(Error::validation(entity, "schedule", "must not be empty"));
    }
    let fields: Vec<&str> = trimmed.split_whitespace().collect();
    if fields.len() != 5 && fields.len() != 6 {
        return Err(Error::validation(
            entity,
            "schedule",
            format!(
                "expected 5 or 6 cron fields (min hour dom month dow), got {}",
                fields.len()
            ),
        ));
    }
    Ok(trimmed.to_string())
}

/// Page size, clamped to something sane rather than rejected, because a client
/// asking for a million rows deserves a cap and a page, not a 422.
pub fn page_limit(requested: Option<u32>, default: u32, max: u32) -> u32 {
    match requested {
        None => default,
        // `limit=0` is a client bug, not a request for an empty page. Falling back
        // to the default would silently return 50 rows to a caller that asked for
        // none, which reads as "the filter matched everything".
        //
        // `max` is a floor too, so a misconfigured `max = 0` still returns one row
        // rather than a permanently empty feed.
        Some(0) => default.max(1).min(max.max(1)),
        Some(n) => n.min(max.max(1)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(serde::Deserialize, Debug, PartialEq)]
    struct Patch {
        #[serde(default, deserialize_with = "double_option")]
        notes: Option<Option<String>>,
    }

    #[test]
    fn an_absent_field_is_none() {
        let p: Patch = serde_json::from_str("{}").expect("empty body");
        assert_eq!(p.notes, None, "absent must not clear the column");
    }

    #[test]
    fn an_explicit_null_clears_the_field() {
        let p: Patch = serde_json::from_str(r#"{"notes":null}"#).expect("null body");
        assert_eq!(
            p.notes,
            Some(None),
            "an explicit null is a request to clear, which is the whole point"
        );
    }

    #[test]
    fn a_present_value_sets_the_field() {
        let p: Patch = serde_json::from_str(r#"{"notes":"hi"}"#).expect("value body");
        assert_eq!(p.notes, Some(Some("hi".to_string())));
    }

    #[test]
    fn required_trims_and_rejects_blank() {
        assert_eq!(required("skill", "name", "  Rust  ").expect("ok"), "Rust");
        assert!(required("skill", "name", "   ").is_err());
        assert!(required("skill", "name", "").is_err());
    }

    #[test]
    fn required_enforces_a_length_cap() {
        let long = "x".repeat(501);
        assert!(required("skill", "name", &long).is_err());
    }

    #[test]
    fn optional_treats_blank_as_absent() {
        assert_eq!(optional("skill", "notes", None).expect("ok"), None);
        assert_eq!(optional("skill", "notes", Some("  ")).expect("ok"), None);
        assert_eq!(
            optional("skill", "notes", Some(" hi ")).expect("ok"),
            Some("hi".to_string())
        );
    }

    #[test]
    fn skill_level_accepts_zero_through_five() {
        for l in 0..=5 {
            assert_eq!(skill_level("skill", l).expect("ok"), l);
        }
        assert!(skill_level("skill", 6).is_err());
        assert!(skill_level("skill", -1).is_err());
    }

    #[test]
    fn score_rejects_out_of_range_and_non_finite() {
        assert!(score("o", 0.0).is_ok());
        assert!(score("o", 1.0).is_ok());
        assert!(score("o", 1.1).is_err());
        assert!(score("o", -0.1).is_err());
        assert!(score("o", f64::NAN).is_err());
        assert!(score("o", f64::INFINITY).is_err());
    }

    #[test]
    fn fetchable_url_blocks_private_addresses() {
        assert!(fetchable_url("resource", "url", "https://example.com/x").is_ok());
        assert!(fetchable_url("resource", "url", "http://127.0.0.1/x").is_err());
        assert!(fetchable_url("resource", "url", "http://localhost/x").is_err());
        assert!(fetchable_url("resource", "url", "file:///etc/passwd").is_err());
    }

    #[test]
    fn fetchable_url_canonicalizes_what_it_accepts() {
        assert_eq!(
            fetchable_url("resource", "url", "https://WWW.Example.com/x?utm_source=y").expect("ok"),
            "https://example.com/x"
        );
    }

    #[test]
    fn cron_shape_is_checked() {
        assert!(cron_expression("source", "0 */6 * * *").is_ok());
        assert!(cron_expression("source", "0 0 8 * * *").is_ok());
        assert!(cron_expression("source", "nonsense").is_err());
        assert!(cron_expression("source", "").is_err());
    }

    #[test]
    fn page_limit_clamps_rather_than_rejecting() {
        assert_eq!(page_limit(None, 50, 200), 50);
        assert_eq!(page_limit(Some(10), 50, 200), 10);
        assert_eq!(
            page_limit(Some(0), 50, 200),
            50,
            "zero falls back to default"
        );
        assert_eq!(page_limit(Some(9999), 50, 200), 200, "capped, not rejected");
    }

    #[test]
    fn violations_aggregate() {
        let mut v = Violations::new();
        v.push("name", "must not be empty");
        v.push("level", "must be 0-5");
        assert_eq!(v.items.len(), 2);
        let err = v.into_error("skill");
        assert!(err.to_string().contains("name"));
        assert!(err.to_string().contains("level"));
    }
}

#[cfg(test)]
mod email_tests {
    use super::is_email;

    #[test]
    fn addresses_that_should_pass() {
        assert!(is_email("a@b.co").is_ok());
        assert!(is_email(" first.last@sub.example.com ").is_ok());
    }

    #[test]
    fn addresses_that_should_fail() {
        assert!(is_email("not-an-email").is_err());
        assert!(is_email("@b.co").is_err());
        assert!(is_email("a@b").is_err());
        assert!(is_email("a@b.c").is_err());
        assert!(is_email("a b@c.com").is_err());
        assert!(is_email("a@@b.com").is_err());
    }
}
