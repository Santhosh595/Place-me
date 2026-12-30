//! Keeps personal details out of prompts unless the reader opts in.
//!
//! The agent is useful because it can see skills, goals and applications. It
//! does not need a name, a college, an email address or a phone number to write
//! a study plan. This module is deliberately mechanical: it removes things that
//! identify a person and leaves the substance alone.

use std::sync::OnceLock;

use regex::RegexBuilder;

pub const REDACTED: &str = "[redacted]";

fn email_re() -> &'static regex::Regex {
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    RE.get_or_init(|| {
        regex::Regex::new(r"[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}")
            .expect("the email pattern is valid")
    })
}

fn profile_link_re() -> &'static regex::Regex {
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    RE.get_or_init(|| {
        regex::Regex::new(r"(?i)https?://(?:www\.)?(?:linkedin\.com/in|github\.com)/\S+")
            .expect("the profile-link pattern is valid")
    })
}

/// Redacts emails, phone-like numbers, profile links and the supplied literals
/// (typically the reader's name and college).
///
/// The literals are matched case-insensitively with word boundaries, so a name
/// "Sam" does not turn "Samsung" into "[redacted]sung".
pub fn redact_personal(text: &str, known: &[&str]) -> String {
    let mut out = text.to_string();
    for literal in known {
        let literal = literal.trim();
        if literal.chars().count() < 2 {
            continue;
        }
        let pattern = format!(r"(?i)\b{}\b", regex::escape(literal));
        if let Ok(re) = RegexBuilder::new(&pattern).build() {
            out = re.replace_all(&out, REDACTED).into_owned();
        }
    }
    out = email_re().replace_all(&out, REDACTED).into_owned();
    out = profile_link_re().replace_all(&out, REDACTED).into_owned();
    redact_phone_numbers(&out)
}

/// Replaces runs of 10-15 digits that look like phone numbers.
///
/// A bare date or a year is left alone. A run only counts when it has a phone
/// separator (`+`, space, dot, hyphen, parentheses) or at least 11 digits.
fn redact_phone_numbers(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        let start_ok = chars[i].is_ascii_digit() || chars[i] == '+' || chars[i] == '(';
        if !start_ok {
            out.push(chars[i]);
            i += 1;
            continue;
        }
        let mut end = i;
        let mut digits = 0;
        let mut separator = false;
        while end < chars.len() {
            let c = chars[end];
            if c.is_ascii_digit() {
                digits += 1;
                end += 1;
            } else if matches!(c, ' ' | '.' | '-' | '(' | ')' | '+') {
                separator = true;
                end += 1;
            } else {
                break;
            }
        }
        let looks_like_phone = (10..=15).contains(&digits) && (separator || digits >= 11);
        if looks_like_phone {
            out.push_str(REDACTED);
        } else {
            out.extend(&chars[i..end]);
        }
        i = end;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contact_details_and_names_are_removed() {
        let text =
            "Test User\ntest.user@example.com\n+91 90000 00000\nExample Institute\nRust, SQL";
        let out = redact_personal(text, &["Test User", "Example Institute"]);
        assert!(!out.contains("Test User"));
        assert!(!out.contains("test.user@example.com"));
        assert!(!out.contains("90000"));
        assert!(!out.contains("Example Institute"));
        assert!(out.contains("Rust, SQL"));
    }

    #[test]
    fn a_date_is_not_mistaken_for_a_phone_number() {
        let out = redact_personal("Deadline 2026-11-15 and 15 November 2026", &[]);
        assert!(out.contains("2026-11-15"));
    }

    #[test]
    fn a_name_inside_a_longer_word_is_left_alone() {
        let out = redact_personal("Samsung and Sam", &["Sam"]);
        assert!(out.contains("Samsung"));
        assert!(out.contains("[redacted]"));
    }

    #[test]
    fn profile_links_are_removed_but_ordinary_code_words_survive() {
        let out = redact_personal(
            "https://github.com/someone/repo and https://careers.google.com/ role",
            &[],
        );
        assert!(!out.contains("github.com/someone"));
        assert!(out.contains("https://careers.google.com/"));
    }
}
