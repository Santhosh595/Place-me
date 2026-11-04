//! Regressions for two currency/negation defects found during evaluation.
//!
//! Both were left unfixed while the baseline was recorded, because tuning rules
//! until the evaluation set scores better is test-set contamination. These tests
//! pin the defects so they cannot come back.
//!
//! Every case goes through the public `score()` entry point rather than calling
//! `first_amount` directly, so the test covers the same path production uses.

use career_os_trust::{score, AnalyzeRequest, Verdict};

/// Score a bare message with no envelope, which is what a pasted text hits.
fn verdict_of(message: &str) -> Verdict {
    let response = score(&AnalyzeRequest {
        message: message.to_string(),
        ..Default::default()
    });
    response.verdict
}

/// The reason codes that fired.
fn reasons_of(message: &str) -> Vec<String> {
    let response = score(&AnalyzeRequest {
        message: message.to_string(),
        ..Default::default()
    });
    response.reasons.into_iter().map(|r| r.code).collect()
}

#[test]
fn a_rupee_ctc_is_not_read_as_dollars() {
    // "INR 18,00,000 per annum" is a normal Indian graduate CTC. Before the fix the
    // scanner could not start on `i`, so it began at the `r` of `INR`, `tail` was
    // "r 18" and neither "rs" nor "inr" matched. The amount fell through to the
    // unknown-symbol branch, became USD, and was compared against the monthly
    // plausible bar at 83x its real value -- a false positive on a normal offer.
    let msg = "Compensation for this role: INR 18,00,000 per annum CTC.";
    let codes = reasons_of(msg);

    assert!(
        !codes.iter().any(|c| c == "implausible_stipend"),
        "a normal INR CTC must not be flagged implausible, got {codes:?}"
    );
}

#[test]
fn the_spellings_of_rupees_all_reach_the_inr_branch() {
    // Three surface forms of the same currency. Each must be read as INR; if any
    // regresses to USD the amount inflates 83x and trips implausible_stipend.
    for msg in [
        "Stipend: INR 8,00,000 per annum.",
        "Stipend: Rs 8,00,000 per annum.",
        "Stipend: ₹8,00,000 per annum.",
    ] {
        let codes = reasons_of(msg);
        assert!(
            !codes.iter().any(|c| c == "implausible_stipend"),
            "{msg:?} was read as USD: {codes:?}"
        );
    }
}

#[test]
fn a_genuinely_implausible_rupee_amount_still_fires() {
    // The fix must not simply disable the rule for INR. 8 crore per annum is
    // roughly $960,000 and should still be caught, which means the INR branch
    // really is being entered and the conversion is really being applied.
    let codes = reasons_of("Compensation: INR 8,00,00,000 per annum CTC.");
    assert!(
        codes.iter().any(|c| c == "implausible_stipend"),
        "an 8 crore CTC should still be implausible, got {codes:?}"
    );
}

#[test]
fn adding_a_start_character_does_not_make_ordinary_numbers_money() {
    // `i` became a legal scan start so the `inr` branch could be reached. The risk
    // of that is any word starting with "i" followed by a number being parsed as
    // an amount -- "internship 5 years" must not become money.
    for msg in [
        "You will have 6 internship 5 years of experience.",
        "The intern role runs 12 weeks.",
    ] {
        let codes = reasons_of(msg);
        assert!(
            !codes.iter().any(|c| c == "implausible_stipend"),
            "{msg:?} should not parse as money: {codes:?}"
        );
    }
}

#[test]
fn a_negated_fee_is_not_reported_as_a_fee_demand() {
    // Each of these matches a PATTERN ("registration fee" / "application fee")
    // while the reassurance sits in the 60-character window. Verified to fire 45
    // points before the widening: NEGATIONS listed "never ask" and "no
    // application fee" but not "never be asked", "do not require" or "not
    // required", which is how employers actually word it.
    //
    // Note the first phrase is deliberately *not* "no application fee" -- that
    // negation already existed, so a test using it would have passed before the
    // fix and proved nothing.
    for msg in [
        "Our policy is that candidates are never be asked to pay a registration fee.",
        "We do not require a registration fee for any role.",
        "Candidates will never be required to pay a registration fee at any stage.",
        "Applicants are not required to pay an application fee.",
    ] {
        let codes = reasons_of(msg);
        assert!(
            !codes.iter().any(|c| c == "fee_or_payment"),
            "an explicit reassurance about fees must not fire: {msg:?} -> {codes:?}"
        );
    }
}

#[test]
fn a_real_fee_demand_still_fires_after_the_negation_widening() {
    // Widening NEGATIONS is the risky half of this change: it must not let a
    // genuine demand through. A scam message can contain any of these phrases.
    for msg in [
        "You must pay the registration fee of Rs 999 to confirm your seat.",
        "A refundable security deposit of Rs 2500 is required before onboarding.",
        "Kindly make payment of the processing fee to the account below.",
    ] {
        let codes = reasons_of(msg);
        assert!(
            codes.iter().any(|c| c == "fee_or_payment"),
            "{msg:?} should still fire fee_or_payment, got {codes:?}"
        );
    }
}

#[test]
fn a_negation_elsewhere_in_the_message_does_not_excuse_a_real_demand() {
    // The negation window is 60 characters before the pattern. A reassurance in
    // one paragraph must not suppress a demand 500 characters later.
    let codes = reasons_of(
        "We have no application fee for any role in our programme. \
         Our process is transparent and we never charge for onboarding materials. \
         However, to reserve your seat this quarter you must pay the \
         registration fee of Rs 999 to the account provided below.",
    );
    assert!(
        codes.iter().any(|c| c == "fee_or_payment"),
        "a distant real demand must still fire, got {codes:?}"
    );
}

#[test]
fn a_genuine_offer_with_no_scam_language_stays_safe() {
    // The end-to-end shape the demo script asserts.
    let verdict = verdict_of(
        "Our interview process has four stages: application, screening, technical \
         interview and offer. Our policy is that candidates are never be asked to \
         pay a registration fee or for equipment. You will be provided a laptop \
         on your first day.",
    );
    assert_eq!(verdict, Verdict::Safe);
}
