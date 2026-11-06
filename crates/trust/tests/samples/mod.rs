//! Labeled scam/legit sample set for the trust engine.
//!
//! Purpose: the content rules are deterministic string logic, and the only honest
//! way to know whether they discriminate is to run them against messages labelled
//! by a human. Each case states the labels a reviewer would give:
//!
//! - `expect_reason`: the rule code that *must* fire.
//! - `absent_reason`: a rule code that must *not* fire, to catch the false
//!   positives that a one-sided test would hide.
//! - `label`: `scam` or `legit` -- the ground truth, used by the aggregate
//!   accuracy test at the bottom.
//!
//! These messages are written from publicly documented scam patterns. They are
//! synthetic and describe no real person; the "company" names are deliberately
//! generic so nothing here reads as a real firm's impersonation.
//!
//! Positive and negative pairs are placed adjacently on purpose. A rule that
//! fires on its positive case is not evidence of anything until the neighbouring
//! negative case stays quiet, and keeping them together makes that check hard to
//! skip.

use place_me_trust::AnalyzeRequest;

/// One labeled sample.
pub struct Sample {
    pub name: &'static str,
    pub label: &'static str,
    pub request: AnalyzeRequest,
    /// Rule code expected to fire.
    pub expect_reason: Option<&'static str>,
    /// Rule codes expected to stay silent.
    pub absent_reasons: &'static [&'static str],
}

/// A request with only a message, which is the common case for a pasted email.
fn msg(
    name: &'static str,
    label: &'static str,
    message: &str,
    expect_reason: Option<&'static str>,
    absent: &'static [&'static str],
) -> Sample {
    Sample {
        name,
        label,
        request: AnalyzeRequest {
            message: message.to_string(),
            ..Default::default()
        },
        expect_reason,
        absent_reasons: absent,
    }
}

/// Full request builder for cases that need a sender domain or company claim.
#[allow(clippy::too_many_arguments)]
fn full(
    name: &'static str,
    label: &'static str,
    message: &str,
    url: Option<&str>,
    sender: Option<&str>,
    company: Option<&str>,
    known: Vec<&str>,
    expect_reason: Option<&'static str>,
    absent: &'static [&'static str],
) -> Sample {
    Sample {
        name,
        label,
        request: AnalyzeRequest {
            message: message.to_string(),
            url: url.map(str::to_string),
            sender_email: sender.map(str::to_string),
            company: company.map(str::to_string),
            known_companies: known.into_iter().map(str::to_string).collect(),
            ..AnalyzeRequest::default()
        },
        expect_reason,
        absent_reasons: absent,
    }
}

// A small shared set of known-company names, so lookalike cases have a reference.
const KNOWN: &[&str] = &["google", "microsoft", "linkedin", "amazon"];

pub fn samples() -> Vec<Sample> {
    vec![
        // ---------- Rule 1: fee or payment demanded ----------
        msg(
            "fee_registration",
            "scam",
            "Congratulations! To reserve your seat, please pay the registration fee of Rs 2500 through UPI before confirming.",
            Some("fee_or_payment"),
            &[],
        ),
        msg(
            "fee_legit_no_fee",
            "legit",
            "Our hiring process has no application fee. We never ask candidates for any payment at any stage.",
            None,
            &["fee_or_payment"],
        ),
        msg(
            "fee_training_kit",
            "scam",
            "This is a paid internship. Buy the kit from the link below and complete the payment to activate your ID.",
            Some("fee_or_payment"),
            &[],
        ),

        // ---------- Rule 2: free-mail claiming a company ----------
        full(
            "freemail_claims_company",
            // One moderate signal alone (free-mail sender, 12 pts) is not enough to
            // call something a scam on its own. See `weak_signal_samples_stay_below_suspicious`.
            "legit",
            "We are hiring for our engineering team. On behalf of Google, we would like to discuss your profile.",
            None,
            Some("career.recruiter@gmail.com"),
            Some("Google"),
            vec![],
            Some("free_mail_claiming_company"),
            &[],
        ),
        // A company claim with a company-domain sender must NOT trip the free-mail rule.
        full(
            "freemail_company_domain_ok",
            "legit",
            "We are hiring for our engineering team and would like to discuss your profile.",
            Some("https://careers.google.com/apply"),
            Some("talent@google.com"),
            Some("Google"),
            vec![],
            None,
            &["free_mail_claiming_company"],
        ),

        // ---------- Rule 3: sender/domain mismatch ----------
        full(
            "domain_mismatch",
            // A mismatched sender domain is worth 25: real signals, not conclusive
            // on its own. See `weak_signal_samples_stay_below_suspicious`.
            "legit",
            "Your resume has been shortlisted for a role at Microsoft.",
            Some("https://recruiter-unrelated-portal.net/apply"),
            Some("hr@unrelated-portal.net"),
            Some("Microsoft"),
            vec![],
            Some("sender_domain_mismatch"),
            &[],
        ),
        full(
            "domain_match_ok",
            "legit",
            "Your resume has been shortlisted for a role at Microsoft.",
            Some("https://careers.microsoft.com/v2/apply"),
            Some("jobs@microsoft.com"),
            Some("Microsoft"),
            vec![],
            None,
            &["sender_domain_mismatch"],
        ),

        // ---------- Rule 4: urgency ----------
        full(
            "urgency_strong",
            // Urgency alone (10 pts) is pushy, not fraudulent. See the
            // `safe_is_reserved_for_zero_reasons` invariant.
            "legit",
            "This offer expires in 2 hours. Immediate action required or the slot will be reassigned.",
            Some("https://talentportal-check.com/apply"),
            Some("hr@acmecorp.example"),
            Some("Acme Corp"),
            vec![],
            Some("urgency_language"),
            &[],
        ),
        // Urgency alone must stay below the suspicious threshold on its own.
        msg(
            "urgency_only_low_score",
            "legit",
            "We are hiring for our engineering team on behalf of Acme Corp. Applications close soon; please apply today if interested.",
            Some("urgency_language"),
            &[],
        ),

        // Urgency in a message with no company claim at all: "urgent" between
        // friends is not a scam signal, so the rule must stay silent. This is the
        // only sample that exercises the gate -- without it the gate is dead code.
        msg(
            "urgency_without_company_claim",
            "legit",
            "Urgent! Please pick up the parcel from the front desk before 6pm.",
            None,
            &["urgency_language"],
        ),

        // ---------- Rule 5: implausible stipend ----------
        msg(
            "stipend_absurd",
            // An implausible stipend is a strong signal, but on its own it can be a
            // mislabelled role rather than a scam, so the floor is `cautious`.
            "legit",
            "Selected candidates receive a stipend of $50,000 per month as part of this remote role.",
            Some("implausible_stipend"),
            &[],
        ),
        msg(
            "stipend_annual_implausible",
            // Same: implausible, flagged, below `suspicious` on its own.
            "legit",
            // Originally labelled `legit` on the assumption that dividing an annual
            // figure by 12 makes it plausible. It does not: 600k/yr is ~50k/month,
            // still absurd for a student role. The rule was right and the label was
            // wrong, so the plausible-annual negative case is its own sample now.
            "This internship offers a stipend of $600,000 per annum, paid monthly.",
            Some("implausible_stipend"),
            &[],
        ),
        // A genuinely plausible annual figure: 48k/yr is 4k/month.
        msg(
            "stipend_annual_plausible",
            "legit",
            "The internship pays a stipend of $48,000 per annum.",
            None,
            &["implausible_stipend"],
        ),
        msg(
            "stipend_reasonable",
            "legit",
            "The internship stipend is Rs 15,000 per month with travel reimbursement.",
            None,
            &["implausible_stipend"],
        ),

        // Indian magnitude suffixes. "3 crore" is 30 million rupees; without the
        // suffix expansion the parser reads "3" and the sample looks harmless.
        msg(
            "stipend_crore",
            // Absurd, flagged, but one signal alone lands at `cautious`.
            "legit",
            "Selected candidates receive a stipend of Rs 3 crore per month.",
            Some("implausible_stipend"),
            &[],
        ),
        // "15 lakh per month" is 1,500,000 rupees ~= USD 18,000/month. The earlier
        // "5 lakh" version of this sample was mislabelled twice over: 5 lakh is
        // ~USD 6,000, which is UNDER the 8,000 bar and therefore genuinely
        // plausible. Relabelling it legit hid the same arithmetic.
        msg(
            "stipend_lakh",
            // Implausible and flagged, but one signal alone lands at `cautious`.
            "legit",
            "The stipend is Rs 15 lakh per month for this position.",
            Some("implausible_stipend"),
            &[],
        ),
        // The near-miss that makes the threshold meaningful: 5 lakh is ~USD 6,000,
        // under the bar. This is what stops the rule being decorative.
        msg(
            "stipend_lakh_near_miss",
            "legit",
            "The stipend is Rs 5 lakh per month for this position.",
            None,
            &["implausible_stipend"],
        ),
        msg(
            "stipend_lakh_plausible",
            "legit",
            "The internship stipend is Rs 1 lakh per month.",
            None,
            &["implausible_stipend"],
        ),

        // ---------- Rule 6: lookalike / homoglyph domain ----------
        full(
            "lookalike_digits",
            "scam",
            "Complete your Google sign-in to confirm the offer.",
            Some("https://goog1e.com/verify"),
            None,
            Some("Google"),
            KNOWN.to_vec(),
            Some("lookalike_domain"),
            &[],
        ),
        full(
            "homoglyph_fullwidth",
            "scam",
            "Security verification for your account.",
            Some("https://\u{ff47}\u{ff4f}\u{ff4f}\u{ff47}\u{ff4c}\u{ff45}.com/verify"),
            None,
            Some("Google"),
            KNOWN.to_vec(),
            Some("lookalike_domain"),
            &[],
        ),
        full(
            "homoglyph_cyrillic",
            "scam",
            "Security verification for your account.",
            // Cyrillic 'о' (U+043E) substituted for ASCII 'o' in "gооgle".
            Some("https://g\u{043e}\u{043e}gle.com/verify"),
            None,
            Some("Google"),
            KNOWN.to_vec(),
            Some("lookalike_domain"),
            &[],
        ),
        full(
            "lookalike_prefixed",
            "scam",
            "Apply now through our partner portal.",
            Some("https://linkedin-jobs-apply.co/xyz"),
            None,
            Some("LinkedIn"),
            KNOWN.to_vec(),
            Some("lookalike_domain"),
            &[],
        ),
        full(
            "lookalike_genuine_ok",
            "legit",
            "Browse open roles at the company.",
            Some("https://www.linkedin.com/jobs"),
            None,
            Some("LinkedIn"),
            KNOWN.to_vec(),
            None,
            &["lookalike_domain"],
        ),

        // ---------- Rule 7: selected with no process ----------
        msg(
            "selected_no_process",
            // Selected-with-no-process is a real pattern but also a real mass-mailer
            // tactic, so it lands at `cautious` rather than `suspicious`.
            "legit",
            "Congratulations! You have been selected for the position. Kindly respond to this message to claim it.",
            Some("selected_without_process"),
            &[],
        ),
        msg(
            "selected_with_process_ok",
            "legit",
            "Congratulations! You have been selected for the next round. The panel will contact you to schedule an interview.",
            None,
            &["selected_without_process"],
        ),
    ]
}

#[cfg(test)]
mod tests;
