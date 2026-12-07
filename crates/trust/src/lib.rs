//! Trust engine: deterministic scam detection for opportunities and messages.
//!
//! Two entry points, differing only in whether they touch the network:
//!
//! - [`score`] is pure. It runs the nine content rules and returns a verdict.
//!   No I/O; the only clock use is turning an optional posting date into an age
//!   and stamping the response.
//! - [`analyze`] additionally runs domain intelligence for a supplied URL. Every
//!   network call goes through [`ssrf`], and every failure degrades to
//!   `domain_incomplete: true` rather than failing the request.
//!
//! The score model is additive and capped. Nine content rules and up to ten
//! domain signals contribute fixed weights from [`config`]; the sum is clamped to
//! `0..=100` and mapped to a verdict by the thresholds in the same file. Weights
//! are not percentages, and the reason is that a scam score is a policy decision:
//! "how much does asking for a registration fee tell us" is a judgement about the
//! world, not a computation, so it belongs in a config file rather than in the
//! rule implementations.
//!
//! What this deliberately does not do: no machine learning, no required reputation
//! service, no LLM call. A scam verdict the user cannot trace back to "this
//! message asked for a fee, +45" is not a verdict they will act on.

#![forbid(unsafe_code)]

pub mod config;
pub mod domain;
pub mod llm;
pub mod rules;
pub mod ssrf;
pub mod types;

use chrono::Utc;

pub use domain::{DomainCache, ReputationProviders};
pub use llm::{Assisted, ExplanationSource, LlmConfig, LlmError};
pub use types::{
    AnalyzeRequest, AnalyzeResponse, DomainReport, Evidence, Reason, RulePackInfo, Verdict,
};

/// Score a message using the content rules only.
///
/// The whole engine reduces to this. `checked_at` is the only non-deterministic
/// part of the response, and it is metadata rather than a verdict input.
pub fn score(req: &AnalyzeRequest) -> AnalyzeResponse {
    let reasons = rules::evaluate(req);
    build_response(reasons, None, false)
}

/// Score a message and, if a URL was supplied, its domain.
///
/// Never returns an error. A URL that cannot be checked -- blocked as an SSRF
/// target, an unresolvable host, a timeout -- produces `domain_incomplete: true`
/// so the caller can tell the user that the content-only score is not the whole
/// picture. Failing the whole request instead would mean a scammer could neuter
/// the strongest part of the analysis by supplying a URL the server refuses to
/// fetch.
pub async fn analyze(
    req: &AnalyzeRequest,
    cache: &DomainCache,
    rep: &ReputationProviders,
) -> AnalyzeResponse {
    let mut reasons = rules::evaluate(req);

    let Some(url) = req.url.as_deref().filter(|u| !u.trim().is_empty()) else {
        return build_response(reasons, None, false);
    };

    match domain::inspect(url, cache, rep).await {
        Ok(Some(report)) => {
            // Domain findings are merged in, then re-sorted: a registrar with a
            // three-day-old domain and no DMARC outweighs any single keyword.
            reasons.extend(report.findings.iter().cloned());
            reasons.sort_by_key(|x| std::cmp::Reverse(x.weight));
            build_response(reasons, Some(report), false)
        }
        // Blocked or failed. `None` because there is no report to show.
        Ok(None) => build_response(reasons, None, true),
        Err(_) => build_response(reasons, None, true),
    }
}

/// Sum the weights, clamp to 0..=100, and pick a verdict.
fn build_response(
    reasons: Vec<Reason>,
    domain: Option<DomainReport>,
    domain_incomplete: bool,
) -> AnalyzeResponse {
    // Saturating add: the cap is a property of the wire type, so there is no way
    // to emit score 347 even if someone sets a weight to u16::MAX in config.
    let raw: u32 = reasons.iter().map(|r| r.weight as u32).sum();
    let score = raw.min(100) as u16;
    let verdict = verdict_for(score, !reasons.is_empty());
    let explanation = explain(&reasons, verdict);
    AnalyzeResponse {
        verdict,
        score,
        reasons,
        explanation,
        checked_at: Utc::now().to_rfc3339(),
        domain,
        domain_incomplete,
        rule_pack: types::RulePackInfo {
            version: config::rule_pack::VERSION.to_string(),
            updated: config::rule_pack::UPDATED.to_string(),
            rules: 9,
        },
    }
}

/// Map a score to a verdict using `config::verdict`.
///
/// The `has_reasons` flag is not decoration. Without it, a message whose only
/// signal is a 10-point urgency phrase scores 10 and reports `safe` -- while the
/// same response lists a reason telling the user to look again. That is
/// self-contradictory, and it is worse than a slightly conservative verdict: a
/// client that keys its UI colour off `verdict` would render that message as
/// clean.
///
/// So the rule is: `safe` means "no rule fired", full stop. Once anything has
/// fired, the floor is `cautious` and the score still reports the evidence
/// weight honestly rather than being inflated to reach the threshold.
pub fn verdict_for(score: u16, has_reasons: bool) -> Verdict {
    if score >= config::verdict::SCAM {
        Verdict::Scam
    } else if score >= config::verdict::SUSPICIOUS {
        Verdict::Suspicious
    } else if score >= config::verdict::CAUTIOUS || has_reasons {
        Verdict::Cautious
    } else {
        Verdict::Safe
    }
}

/// Compose a one-or-two-sentence explanation from the reasons.
///
/// Built from the top reasons rather than a fixed string per verdict, because the
/// point is to tell the user *why*. Falls back to a positive statement for a clean
/// message so `explanation` is never empty.
fn explain(reasons: &[Reason], verdict: Verdict) -> String {
    if reasons.is_empty() {
        return match verdict {
            Verdict::Safe => {
                "No scam indicators found. This message shows none of the patterns we check for."
                    .into()
            }
            _ => "No specific indicators, but the score warrants a second look.".into(),
        };
    }
    let lead = match verdict {
        Verdict::Scam => "High risk. ",
        Verdict::Suspicious => "Treat with caution. ",
        Verdict::Cautious => "Worth checking. ",
        Verdict::Safe => "",
    };
    // Up to three, because past that it stops being readable and the UI shows the
    // full list anyway.
    let top: Vec<String> = reasons.iter().take(3).map(|r| r.detail.clone()).collect();
    let more = if reasons.len() > top.len() {
        format!(" (+{} more)", reasons.len() - top.len())
    } else {
        String::new()
    };
    format!("{lead}{}{more}", top.join(" "))
}

#[cfg(test)]
mod rule_pack_tests {
    use super::*;

    #[test]
    fn every_verdict_reports_the_rule_pack() {
        let response = score(&AnalyzeRequest::default());
        assert_eq!(response.rule_pack.version, config::rule_pack::VERSION);
        assert_eq!(response.rule_pack.rules, 9);
    }
}
