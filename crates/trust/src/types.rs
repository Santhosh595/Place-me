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

    /// When the source says the listing was published, ISO-8601 date or instant.
    ///
    /// Used by the stale-posting rule. Absent means the source did not say, which
    /// is not the same as "posted today" and must not be scored as fresh.
    #[serde(default)]
    pub posted_at: Option<String>,

    /// When this server first saw the listing, ISO-8601.
    ///
    /// A fallback age signal when `posted_at` is missing, and deliberately kept
    /// separate so the UI can say which date it used.
    #[serde(default)]
    pub first_seen_at: Option<String>,

    /// How many distinct sources returned the same canonical listing.
    ///
    /// One is normal. A high count can mean an aggregator is recycling the same
    /// role, which is worth showing but not proof of fraud.
    #[serde(default)]
    pub duplicate_count: Option<u32>,

    /// Human label for where the listing came from, e.g. `Remotive`.
    #[serde(default)]
    pub source: Option<String>,
}

/// The concrete thing that made a rule fire.
///
/// A reason is only actionable when the reader can see what it refers to: the
/// quoted phrase, the sending domain, the DNS answer, the posting age. Evidence
/// is deliberately data rather than prose so the UI can render it as a card and
/// a future export can be audited without parsing English.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Evidence {
    /// Stable class, e.g. `message`, `sender`, `dns`, `posting`.
    pub kind: String,
    /// Short human label, e.g. `Registration fee`.
    pub label: String,
    /// The observed value. Never the whole message; a short excerpt at most.
    pub value: String,
    /// The URL the evidence came from, when one exists.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

impl Evidence {
    pub fn new(kind: &str, label: &str, value: impl Into<String>) -> Self {
        Self {
            kind: kind.to_string(),
            label: label.to_string(),
            value: value.into(),
            url: None,
        }
    }

    pub fn with_url(mut self, url: impl Into<String>) -> Self {
        let url = url.into();
        if !url.trim().is_empty() {
            self.url = Some(url);
        }
        self
    }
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
    /// The concrete observations behind the reason. Empty when a rule fired from
    /// an absence rather than a quotable detail.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub evidence: Vec<Evidence>,
}

impl Reason {
    pub fn new(code: &str, weight: u16, detail: impl Into<String>) -> Self {
        Self {
            code: code.to_string(),
            weight,
            detail: detail.into(),
            evidence: Vec::new(),
        }
    }

    /// Attach a concrete observation that made this rule fire.
    pub fn with_evidence(mut self, evidence: Evidence) -> Self {
        self.evidence.push(evidence);
        self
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

/// The rules that produced a verdict.
///
/// The version is returned so a stored report can be compared with the rules that
/// are running now. Without it a re-check that changes a verdict looks like a bug
/// rather than a rule-pack upgrade.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RulePackInfo {
    pub version: String,
    pub updated: String,
    pub rules: usize,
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
    /// The rule pack that produced this verdict.
    pub rule_pack: RulePackInfo,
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
