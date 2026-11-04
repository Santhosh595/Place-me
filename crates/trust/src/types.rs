//! Wire types for the trust engine.
//!
//! These are the exact shapes `POST /api/trust/analyze` returns. Field names and
//! the nesting of `reasons` are the contract -- the frontend renders
//! `reasons[].code` as a stable key, so renaming one is a breaking change.

use serde::{Deserialize, Serialize};

/// The request body.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnalyzeRequest {
    /// Message text to analyse: a recruiter email, a WhatsApp forward, a job post.
    #[serde(default)]
    pub message: String,

    /// The URL the message points at, if any.
    ///
    /// Separate from `message` on purpose. A domain only deserves the full
    /// DNS/certificate/redirect cost when we were actually given one, and the
    /// rules that read the URL (lookalike domain, domain intelligence) work
    /// without ever needing the message text.
    #[serde(default)]
    pub url: Option<String>,

    /// The sender's email address, e.g. `recruiter@gmail.com`.
    ///
    /// A first-class field rather than something parsed out of `message`, because
    /// two of the seven rules are about the *envelope* and not the body: a message
    /// that says "Google" in its signature can arrive from any address. Clients
    /// that have the original mail should pass the real header value here.
    #[serde(default)]
    pub sender_email: Option<String>,

    /// The company the message claims to be from.
    ///
    /// Drives the sender/domain mismatch rule. Absent means "no claim was made",
    /// which is not the same as "the claim was false" and must not be scored.
    #[serde(default)]
    pub company: Option<String>,

    /// Optional known-company list to check the domain against.
    ///
    /// Per-request rather than global so the caller controls the reference set: a
    /// global list would make the verdict depend on server state the request
    /// cannot see.
    #[serde(default)]
    pub known_companies: Vec<String>,
}

/// One piece of evidence.
///
/// `code` is stable and machine-readable; `detail` is prose for a human and may
/// change freely. `weight` is repeated here so a client can explain a score
/// without hardcoding this crate's config.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Reason {
    /// Stable identifier, e.g. `fee_or_payment`.
    pub code: String,
    /// Points this contributed, from `config::weights`.
    pub weight: u16,
    /// Human-readable explanation. Never contains the raw message beyond a short
    /// quoted phrase.
    pub detail: String,
}

impl Reason {
    pub fn new(code: &str, weight: u16, detail: impl Into<String>) -> Self {
        Self {
            code: code.to_string(),
            weight,
            detail: detail.into(),
        }
    }
}

/// The verdict selected by the score.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Verdict {
    Safe,
    Cautious,
    Suspicious,
    Scam,
}

impl Verdict {
    /// The threshold this verdict starts at.
    pub fn min_score(self) -> u16 {
        match self {
            Verdict::Safe => crate::config::verdict::SAFE,
            Verdict::Cautious => crate::config::verdict::CAUTIOUS,
            Verdict::Suspicious => crate::config::verdict::SUSPICIOUS,
            Verdict::Scam => crate::config::verdict::SCAM,
        }
    }

    /// True for the two verdicts that mean "do not engage".
    pub fn is_actionable(self) -> bool {
        matches!(self, Verdict::Suspicious | Verdict::Scam)
    }

    /// The stored/wire token.
    pub fn as_str(self) -> &'static str {
        match self {
            Verdict::Safe => "safe",
            Verdict::Cautious => "cautious",
            Verdict::Suspicious => "suspicious",
            Verdict::Scam => "scam",
        }
    }

    /// Parse a stored token. `None` for anything unrecognised, so a corrupted row
    /// is detectable rather than silently defaulting to a verdict.
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "safe" => Some(Verdict::Safe),
            "cautious" => Some(Verdict::Cautious),
            "suspicious" => Some(Verdict::Suspicious),
            "scam" => Some(Verdict::Scam),
            _ => None,
        }
    }
}

impl std::fmt::Display for Verdict {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let s = match self {
            Verdict::Safe => "safe",
            Verdict::Cautious => "cautious",
            Verdict::Suspicious => "suspicious",
            Verdict::Scam => "scam",
        };
        f.write_str(s)
    }
}

/// The response body.
///
/// Field order here is the field order on the wire, because it is the order a
/// human reads: what happened, how bad, why, when.
/// Serialises camelCase to match every other response in this API.
///
/// Verified against the live server rather than assumed: `/progress/summary`
/// returns `activeToday`, not `active_today`. Defaulting to snake_case here would
/// have been the only response in the API that disagreed, and the frontend reads
/// `checked_at` and `domain_incomplete`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnalyzeResponse {
    /// `safe` | `cautious` | `suspicious` | `scam`.
    pub verdict: Verdict,
    /// `0` = safe, `100` = scam. Always `0..=100`.
    pub score: u16,
    /// Every rule that fired, ordered by descending weight so the strongest
    /// evidence is first. Empty for a clean message.
    pub reasons: Vec<Reason>,
    /// One or two sentences, assembled from the reasons. Safe to show directly.
    pub explanation: String,
    /// When the analysis ran, RFC3339 UTC.
    pub checked_at: String,
    /// Domain-intelligence findings, when a URL was supplied and the lookup ran.
    ///
    /// `null` rather than empty when no URL was given, so a client can tell
    /// "not applicable" from "looked and found nothing".
    pub domain: Option<DomainReport>,
    /// True when the domain check was skipped or failed, so the caller knows the
    /// content-only score is not the whole picture.
    pub domain_incomplete: bool,
}

/// Domain-intelligence results, one entry per reason-derived signal.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DomainReport {
    /// The domain that was analysed.
    pub domain: String,
    /// Days since registration, when RDAP/WHOIS answered.
    pub age_days: Option<i64>,
    /// WHOIS/RDAP shows a privacy service or redacted registrant.
    pub privacy_redacted: bool,
    /// Has an MX record. `None` means the lookup did not produce an answer.
    pub has_mx: Option<bool>,
    /// Has an SPF record. `None` means the lookup did not produce an answer.
    pub has_spf: Option<bool>,
    /// Has a DMARC record. `None` means the lookup did not produce an answer.
    pub has_dmarc: Option<bool>,
    /// The host answered a request.
    pub reachable: bool,
    /// The HTTPS certificate is currently valid for this host.
    pub cert_valid: bool,
    /// Where the URL ended up after following redirects.
    pub final_url: Option<String>,
    /// How many redirects were followed.
    pub redirect_count: usize,
    /// The last HTTP status seen.
    pub status: Option<u16>,
    /// Individual findings, each already a `Reason` so they can be merged with
    /// content reasons without conversion.
    pub findings: Vec<Reason>,
}

impl DomainReport {
    /// True if nothing worth reporting was found.
    pub fn is_clean(&self) -> bool {
        self.findings.is_empty()
    }

    /// DNS signals that could not be checked, in a form the UI and bot can show.
    ///
    /// A signal that was never measured must not be silently indistinguishable from
    /// one that was measured and came back clean. Returning an empty list means
    /// "everything we looked at, we checked"; a non-empty list is an explicit
    /// "could not check these", so the caller can say so instead of implying the
    /// domain was verified.
    pub fn unchecked_records(&self) -> Vec<&'static str> {
        let mut out = Vec::new();
        for (name, value) in [
            ("MX", self.has_mx),
            ("SPF", self.has_spf),
            ("DMARC", self.has_dmarc),
        ] {
            if value.is_none() {
                out.push(name);
            }
        }
        out
    }
}
