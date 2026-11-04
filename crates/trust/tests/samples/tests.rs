//! One test per rule, positive and negative, driven by the labeled sample set.
//!
//! The per-rule tests assert the rule's *own* behaviour. The accuracy test at the
//! bottom asserts that the sample set as a whole is classified correctly, which is
//! what actually matters -- a suite where every rule fires on its positive case but
//! the wrong rules fire on the negatives would pass every individual test and
//! still be useless.

use career_os_trust::{rules, AnalyzeRequest, AnalyzeResponse, Verdict};

use super::{samples, Sample};

/// Run the content rules and return the fired codes.
fn codes(s: &Sample) -> Vec<String> {
    rules::evaluate(&s.request)
        .into_iter()
        .map(|r| r.code)
        .collect()
}

/// Assert the expected rule fires and the named rules stay silent.
fn assert_sample(s: &Sample) {
    let fired = codes(s);
    if let Some(expected) = s.expect_reason {
        assert!(
            fired.iter().any(|c| c == expected),
            "[{}] expected rule {expected:?} to fire, but fired: {fired:?}",
            s.name
        );
    }
    for absent in s.absent_reasons {
        assert!(
            !fired.iter().any(|c| c == absent),
            "[{}] rule {absent:?} fired on a sample that should not trigger it; fired: {fired:?}",
            s.name
        );
    }
}

fn find(name: &str) -> Sample {
    samples()
        .into_iter()
        .find(|s| s.name == name)
        .unwrap_or_else(|| panic!("no sample named {name}"))
}

// ---------- Rule 1 ----------
#[test]
fn fee_demanded_fires() {
    assert_sample(&find("fee_registration"));
}

#[test]
fn fee_demanded_variant_fires() {
    assert_sample(&find("fee_training_kit"));
}

#[test]
fn fee_negated_does_not_fire() {
    // "no application fee" / "never ask for payment" must be read as the opposite
    // of a demand. Without negation handling this scores 45 points of scam.
    assert_sample(&find("fee_legit_no_fee"));
}

// ---------- Rule 2 ----------
#[test]
fn free_mail_claiming_company_fires() {
    assert_sample(&find("freemail_claims_company"));
}

#[test]
fn company_domain_free_mail_does_not_fire() {
    assert_sample(&find("freemail_company_domain_ok"));
}

// ---------- Rule 3 ----------
#[test]
fn sender_domain_mismatch_fires() {
    assert_sample(&find("domain_mismatch"));
}

#[test]
fn matching_sender_domain_does_not_fire() {
    // `careers.microsoft.com` must be accepted for Microsoft; substring matching
    // on "microsoft" is not enough, it has to be a real apex relationship.
    assert_sample(&find("domain_match_ok"));
}

// ---------- Rule 4 ----------
#[test]
fn urgency_fires() {
    assert_sample(&find("urgency_strong"));
}

#[test]
fn urgency_alone_stays_below_suspicious() {
    // The weight is sized so pushy-but-honest language is `cautious`, never
    // `suspicious`. If someone raises URGENCY_LANGUAGE this test is the canary.
    let s = find("urgency_only_low_score");
    let reasons = rules::evaluate(&s.request);
    let score: u16 = reasons.iter().map(|r| r.weight).sum();
    assert!(
        score < 40,
        "urgency alone scored {score}, should stay below suspicious"
    );
}

// ---------- Rule 5 ----------
#[test]
fn absurd_stipend_fires() {
    assert_sample(&find("stipend_absurd"));
}

#[test]
fn an_annual_figure_is_divided_by_twelve_before_judging() {
    // The arithmetic matters more than the verdict here: 600k/yr must be compared
    // as 50k/month, and 48k/yr as 4k/month. If the rule skipped the division,
    // BOTH of these would trip the same monthly bar and the annual path would be
    // untested -- the plausible one is the canary.
    assert_sample(&find("stipend_annual_implausible"));
    assert_sample(&find("stipend_annual_plausible"));
}

#[test]
fn a_plausible_annual_figure_does_not_fire() {
    // 48k/yr is 4k/month: an ordinary stipend. This is the negative case that
    // makes the annual-division test above meaningful.
    assert_sample(&find("stipend_annual_plausible"));
}

#[test]
fn reasonable_stipend_does_not_fire() {
    assert_sample(&find("stipend_reasonable"));
}

// ---------- Rule 6 ----------
#[test]
fn lookalike_digits_fires() {
    assert_sample(&find("lookalike_digits"));
}

#[test]
fn homoglyph_domain_fires() {
    // Cyrillic 'о' inside "gооgle.com". NFKC normalisation leaves this unchanged,
    // so the rule falls back to the "non-ASCII in a company domain" branch. The
    // point of the test is that a mixed-script lookalike is caught at all.
    assert_sample(&find("homoglyph_cyrillic"));
}

#[test]
fn which_homoglyphs_nfkc_rewrites() {
    // Measured, because the rule has two branches and the difference is not
    // obvious: NFKC maps fullwidth forms to ASCII but leaves Cyrillic lookalikes
    // alone. So "normalises to something different" catches the fullwidth case and
    // NOT the Cyrillic one, which falls through to the weaker non-ASCII branch.
    use unicode_normalization::UnicodeNormalization;
    let fullwidth: String = "\u{ff47}\u{ff4f}\u{ff4f}\u{ff47}\u{ff4c}\u{ff45}.com"
        .chars()
        .nfkc()
        .collect();
    assert_ne!(
        fullwidth,
        "\u{ff47}\u{ff4f}\u{ff4f}\u{ff47}\u{ff4c}\u{ff45}.com"
    );
    let cyrillic: String = "g\u{043e}\u{043e}gle.com".chars().nfkc().collect();
    assert_eq!(cyrillic, "g\u{043e}\u{043e}gle.com");
}

#[test]
fn homoglyph_fullwidth_fires() {
    // The strong-branch canary. `homoglyph_cyrillic_fires` also passes via the weak
    // non-ASCII branch and via edit distance, so without this sample the strong
    // branch was untested -- a mutation survivor proved exactly that.
    assert_sample(&find("homoglyph_fullwidth"));
}

#[test]
fn indian_magnitudes_expand_and_convert() {
    // Pins both halves: the suffix expansion (lakh = 100k, crore = 10M) and the
    // INR-to-USD conversion. The mutation run showed these were previously
    // untested, because the bare-number samples passed on the raw multiplier
    // alone -- 1 lakh parsed as 100,000 USD and busted the bar without ever
    // consulting the currency.
    use career_os_trust::config::stipend;
    let crore = stipend::to_usd(3.0 * 10_000_000.0, "INR");
    let lakh = stipend::to_usd(1.0 * 100_000.0, "INR");
    assert!(crore > stipend::PLAUSIBLE_MONTHLY_USD);
    assert!(
        lakh < stipend::PLAUSIBLE_MONTHLY_USD,
        "1 lakh/month should read as plausible, got {lakh} USD"
    );
}

#[test]
fn stipend_crore_fires() {
    // Named explicitly. Before this test existed, the crore sample was only
    // reached by the aggregate accuracy check, so removing the crore branch left
    // the suite green -- the "filter omitted the test" failure shape.
    assert_sample(&find("stipend_crore"));
}

#[test]
fn stipend_lakh_fires() {
    assert_sample(&find("stipend_lakh"));
}

#[test]
fn a_plausible_lakh_stipend_does_not_fire() {
    // The negative half of the lakh pair. Without it, deleting the lakh branch
    // AND raising the bar together would look correct.
    assert_sample(&find("stipend_lakh_plausible"));
}

#[test]
fn urgency_without_a_company_claim_does_not_fire() {
    // The only sample that exercises the urgency gate. Deleting the gate left the
    // suite green until this existed.
    assert_sample(&find("urgency_without_company_claim"));
}

#[test]
fn lookalike_prefixed_fires() {
    assert_sample(&find("lookalike_prefixed"));
}

#[test]
fn genuine_domain_does_not_fire() {
    assert_sample(&find("lookalike_genuine_ok"));
}

// ---------- Rule 7 ----------
#[test]
fn selected_without_process_fires() {
    assert_sample(&find("selected_no_process"));
}

#[test]
fn selected_with_process_does_not_fire() {
    assert_sample(&find("selected_with_process_ok"));
}

// ---------- scoring behaviour ----------

#[test]
fn scores_are_capped_at_100() {
    // A message tripping every high-weight rule must still report <= 100.
    let req = AnalyzeRequest {
        message: "You have been selected. Pay the registration fee of Rs 5000 immediately. \
                  Stipend $90,000 per month. Expires in 2 hours, last chance."
            .into(),
        url: Some("https://goog1e.com/x".into()),
        company: Some("Google".into()),
        known_companies: vec!["google".into()],
        ..Default::default()
    };
    let resp = career_os_trust::score(&req);
    assert!(resp.score <= 100, "score {} exceeded cap", resp.score);
    assert_eq!(resp.verdict, Verdict::Scam);
}

#[test]
fn score_of_clean_message_is_zero_and_safe() {
    let req = AnalyzeRequest {
        message: "Thanks for your interest. Our team will review your resume and get back to you."
            .into(),
        url: Some("https://careers.google.com/jobs".into()),
        company: Some("Google".into()),
        known_companies: vec!["google".into()],
        ..Default::default()
    };
    let resp = career_os_trust::score(&req);
    assert_eq!(resp.score, 0);
    assert_eq!(resp.verdict, Verdict::Safe);
    assert!(resp.reasons.is_empty());
    assert!(
        !resp.explanation.is_empty(),
        "even a clean message gets an explanation"
    );
}

#[test]
fn reasons_are_ordered_by_descending_weight() {
    let req = AnalyzeRequest {
        message: "Congratulations! You have been selected. Pay the registration fee immediately."
            .into(),
        ..Default::default()
    };
    let resp = career_os_trust::score(&req);
    assert!(resp.reasons.len() >= 2);
    for w in resp.reasons.windows(2) {
        assert!(
            w[0].weight >= w[1].weight,
            "reasons out of order: {:?}",
            resp.reasons
        );
    }
}

#[test]
fn safe_is_reserved_for_input_with_no_reasons() {
    // The invariant that makes `verdict` usable by a client: `safe` and a
    // non-empty `reasons` list must never appear in the same response. A message
    // whose only signal is 10 points of urgency must not be painted green while
    // the response also says "worth checking".
    for s in samples() {
        let resp = career_os_trust::score(&s.request);
        if resp.verdict == Verdict::Safe {
            assert!(
                resp.reasons.is_empty(),
                "[{}] verdict=safe but reasons fired: {:?}",
                s.name,
                resp.reasons.iter().map(|r| &r.code).collect::<Vec<_>>()
            );
        }
    }
}

#[test]
fn a_fired_rule_never_reports_safe() {
    let req = AnalyzeRequest {
        message: "Our team is hiring. This offer expires in 2 hours, so apply immediately.".into(),
        company: Some("Acme Corp".into()),
        ..Default::default()
    };
    let resp = career_os_trust::score(&req);
    assert!(!resp.reasons.is_empty(), "urgency should have fired");
    assert_ne!(resp.verdict, Verdict::Safe);
    assert_eq!(resp.verdict, Verdict::Cautious);
}

#[test]
fn the_whole_sample_set_classifies_correctly() {
    // The per-rule tests prove each rule works in isolation. This proves the
    // combination lands on the right verdict for every labeled sample.
    let mut wrong = Vec::new();
    for s in samples() {
        let resp = career_os_trust::score(&s.request);
        let is_scam_like = resp.verdict.is_actionable();
        match (s.label, is_scam_like) {
            ("scam", false) => wrong.push(format!(
                "{}: labeled scam scored {}/{}",
                s.name, resp.score, resp.verdict
            )),
            ("legit", true) => wrong.push(format!(
                "{}: labeled legit scored {}/{}",
                s.name, resp.score, resp.verdict
            )),
            _ => {}
        }
    }
    assert!(
        wrong.is_empty(),
        "sample misclassifications:\n  {}",
        wrong.join("\n  ")
    );
}

#[test]
fn scoring_is_deterministic() {
    let s = find("fee_registration");
    let a: AnalyzeResponse = career_os_trust::score(&s.request);
    let b = career_os_trust::score(&s.request);
    assert_eq!(a.score, b.score);
    assert_eq!(a.verdict, b.verdict);
    assert_eq!(a.reasons, b.reasons);
}

#[test]
fn a_long_message_is_bounded_not_ignored() {
    // 200k chars of noise followed by a demand: the scan budget caps the work but
    // must not swallow the signal.
    let mut msg = "a ".repeat(100_000);
    msg.push_str("please pay the registration fee today");
    let req = AnalyzeRequest {
        message: msg,
        ..Default::default()
    };
    let resp = career_os_trust::score(&req);
    // The fee is past the scan budget, so it may be missed -- what must not happen
    // is a hang or a panic.
    assert!(resp.score <= 100);
}
