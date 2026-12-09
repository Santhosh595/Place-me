//! The seven deterministic content rules.
//!
//! Each rule is a pure function over the message text plus whatever the caller
//! knows (sender domain, claimed company, known-company list). No rule performs
//! I/O, so the whole set is testable without a network and -- more importantly --
//! *explainable*: for any score, the list of reasons is exactly the list of rules
//! that fired, and each one's weight is a constant from `config`.
//!
//! Nothing here is a keyword match on its own except where the pattern genuinely
//! is a keyword. The two rules most likely to produce false positives (urgency and
//! stipend) are the two that got real logic instead:
//!
//! - Urgency alone is normal in a job market, so it is worth little and needs a
//!   company claim to be interesting.
//! - A stipend rule that matched the string "stipend" would fire on every honest
//!   internship offer that mentions one, so it parses the amount and compares it
//!   against `config::stipend::PLAUSIBLE_MONTHLY_MAX`.

use chrono::{DateTime, NaiveDate, Utc};
use unicode_normalization::UnicodeNormalization;
use url::Url;

use crate::config;
use crate::types::{AnalyzeRequest, Evidence, Reason};

/// Normalise text for keyword searching: lowercase, collapse whitespace.
///
/// Applied once per rule rather than once per message because each rule scans
/// differently, but the cost is trivial and it keeps the rules independent.
fn norm(s: &str) -> String {
    // Lowercase + NFKC, then undo the cheap obfuscations scam pastes use to
    // slip keyword filters: zero-width/format characters inserted inside
    // words, letter-spacing ("r e g i s t r a t i o n   f e e"), and
    // leetspeak in payment vocabulary ("f33", "d3p0sit"). Without this a
    // long message can hide its fee demand in plain sight; with it the
    // clause-scoped negation logic still decides false cases honestly.
    let lowered = s.to_lowercase().nfkc().collect::<String>();
    let mut cleaned = String::with_capacity(lowered.len());
    for ch in lowered.chars() {
        if matches!(
            ch,
            '\u{200b}' | '\u{200c}' | '\u{200d}' | '\u{2060}' | '\u{feff}'
        ) {
            continue;
        }
        let mapped = ch;
        if mapped.is_whitespace() {
            if !cleaned.ends_with(' ') && !cleaned.is_empty() {
                cleaned.push(' ');
            }
        } else {
            cleaned.push(mapped);
        }
    }
    let deleeted = cleaned
        .split(' ')
        .map(|word| {
            if word.chars().any(|c| c.is_alphabetic()) {
                word.chars()
                    .map(|c| match c {
                        '0' => 'o',
                        '1' => 'i',
                        '3' => 'e',
                        '4' => 'a',
                        '5' => 's',
                        '7' => 't',
                        '$' => 's',
                        '@' => 'a',
                        _ => c,
                    })
                    .collect::<String>()
            } else {
                word.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    collapse_spaced_words(deleeted.trim())
}

/// Collapse runs of single-letter "words" back into words: scammers space
/// out fee demands ("r e g i s t r a t i o n f e e") to defeat substring
/// filters. A run is 3+ consecutive single-character tokens; shorter runs
/// (initials, "a", "I") are left alone so honest text is untouched.
fn collapse_spaced_words(s: &str) -> String {
    let tokens: Vec<&str> = s.split(' ').collect();
    let mut out: Vec<String> = Vec::with_capacity(tokens.len());
    let mut i = 0;
    while i < tokens.len() {
        let mut j = i;
        while j < tokens.len()
            && tokens[j].chars().count() == 1
            && tokens[j].chars().all(|c| c.is_ascii_alphabetic())
        {
            j += 1;
        }
        if j - i >= 3 {
            out.push(tokens[i..j].concat());
        } else if j > i {
            out.extend(tokens[i..j].iter().map(|t| t.to_string()));
        } else {
            // Single non-alphabetic token: emit verbatim and advance, or
            // this loop never terminates.
            out.push(tokens[i].to_string());
            j = i + 1;
        }
        i = j;
    }
    out.join(" ")
}

/// Truncate to the scan budget so a huge paste cannot blow up the work.
fn bounded(s: &str) -> &str {
    match s.char_indices().nth(config::limits::MAX_SCAN_CHARS) {
        Some((i, _)) => &s[..i],
        None => s,
    }
}

/// A short, whitespace-collapsed excerpt around a match.
///
/// Evidence cards quote the phrase that fired rather than the whole message: the
/// reader needs to recognise it, and the full text may contain personal details
/// that should not travel into a stored report.
fn excerpt(hay: &str, idx: usize, len: usize) -> String {
    let start = floor_boundary(hay, idx.saturating_sub(40));
    let end = ceil_boundary(hay, (idx + len + 40).min(hay.len()));
    let mut out = String::new();
    let mut prev_space = false;
    for ch in hay[start..end].chars() {
        if ch.is_whitespace() {
            if !prev_space && !out.is_empty() {
                out.push(' ');
            }
            prev_space = true;
        } else {
            out.push(ch);
            prev_space = false;
        }
    }
    let out = out.trim().to_string();
    if start > 0 {
        format!("...{out}")
    } else if end < hay.len() {
        format!("{out}...")
    } else {
        out
    }
}

/// Run every content rule, returning the reasons in descending weight order.
pub fn evaluate(req: &AnalyzeRequest) -> Vec<Reason> {
    let text = bounded(&req.message);
    let hay = norm(text);

    let mut reasons = Vec::new();

    fee_or_payment(&hay, &mut reasons);
    free_mail_claiming_company(req, &hay, &mut reasons);
    sender_domain_mismatch(req, &mut reasons);
    urgency_language(req, &hay, &mut reasons);
    implausible_stipend(&hay, &mut reasons);
    lookalike_domain(req, &mut reasons);
    selected_without_process(&hay, &mut reasons);
    scarcity_pressure(&hay, &mut reasons);
    stale_posting(req, &mut reasons);
    reposted_posting(req, &mut reasons);

    // Strongest evidence first, so a UI that renders the first three reasons shows
    // the three that decided the verdict.
    reasons.sort_by_key(|x| std::cmp::Reverse(x.weight));
    reasons
}

/// Rule 1: a fee or payment is demanded.
///
/// The strongest single signal, and the one with no legitimate counterexample. The
/// phrasing list is deliberately broad because this rule is allowed to be
/// aggressive: a false positive here costs the user one email, while a false
/// negative can cost them money.
fn fee_or_payment(hay: &str, out: &mut Vec<Reason>) {
    // (pattern, human phrasing)
    const PATTERNS: &[(&str, &str)] = &[
        ("registration fee", "a registration fee"),
        ("application fee", "an application fee"),
        ("training fee", "a training fee"),
        ("security deposit", "a security deposit"),
        ("processing fee", "a processing fee"),
        ("service charge", "a service charge"),
        ("pay to", "an instruction to pay"),
        ("pay a fee", "a fee"),
        ("pay Rs", "an amount to pay"),
        ("pay ₹", "an amount to pay"),
        ("pay $", "an amount to pay"),
        ("pay €", "an amount to pay"),
        ("payment required", "a payment requirement"),
        ("payment of", "a specified payment"),
        ("pay for the kit", "a kit purchase"),
        ("kit cost", "a kit cost"),
        ("buy the kit", "a kit purchase"),
        ("purchase the kit", "a kit purchase"),
        ("complete payment", "a payment instruction"),
        ("make payment", "a payment instruction"),
        ("processing charges", "processing charges"),
        ("payable to", "a payable amount"),
        ("deposit the amount", "a deposit"),
        ("deposit Rs", "a deposit"),
        ("deposit ₹", "a deposit"),
        ("invoice for", "an invoice"),
        ("send rs", "an amount to send"),
        ("send ₹", "an amount to send"),
        ("send $", "an amount to send"),
        ("transfer rs", "an amount to transfer"),
        ("transfer ₹", "an amount to transfer"),
        ("transfer $", "an amount to transfer"),
        ("fee of rs", "a specified fee"),
        ("fee of ₹", "a specified fee"),
        ("fee of $", "a specified fee"),
        ("admission fee", "an admission fee"),
        ("enrollment fee", "an enrollment fee"),
        ("refundable deposit", "a refundable deposit"),
        ("security amount", "a security amount"),
        ("joining fee", "a joining fee"),
    ];

    // Reassurance language is scoped to the same clause as the matched demand.
    // This prevents a nearby denial from masking a separate payment request.
    const NEGATIONS: &[&str] = &[
        "never ask",
        "never be asked",
        "never requires",
        "never require",
        "never be required",
        "never required",
        "do not ask",
        "do not require",
        "don't ask",
        "does not ask",
        "does not require",
        "not required",
        "no application fee",
        "no registration fee",
        "never charge",
        "do not charge",
        "without any fee",
        "free of charge",
        "free of cost",
        "no fee",
        "no application or registration fee",
        "fee is waived",
        "fees are waived",
        "fee waived",
    ];

    for (pat, phrasing) in PATTERNS {
        for (idx, _) in hay.match_indices(pat) {
            let start = hay[..idx]
                .rfind(['.', '!', '?', ';', '\n'])
                .map_or(0, |i| i + 1);
            let end = hay[idx + pat.len()..]
                .find(['.', '!', '?', ';', '\n'])
                .map_or(hay.len(), |i| idx + pat.len() + i);
            let clause = &hay[start..end];
            let bounded_clause = clause
                .split([','])
                .flat_map(|part| part.split(" but "))
                .flat_map(|part| part.split(" however "))
                .find(|part| part.contains(pat))
                .unwrap_or(clause);
            if NEGATIONS.iter().any(|n| bounded_clause.contains(n)) {
                continue;
            }
            out.push(
                Reason::new(
                    "fee_or_payment",
                    config::weights::FEE_OR_PAYMENT,
                    format!("Message demands {phrasing}."),
                )
                .with_evidence(Evidence::new(
                    "message",
                    "Payment request",
                    excerpt(hay, idx, pat.len()),
                )),
            );
            return; // One unnegated hit is enough; contribute the weight once.
        }
    }
}

/// Rule 2: a free-mail provider on a message claiming to speak for a company.
///
/// Scored from the *sender domain*, not the message body, because a message can
/// legitimately mention gmail.com in a sign-off. When no sender domain is known
/// the rule cannot fire -- "no evidence" is not "evidence of absence".
fn free_mail_claiming_company(req: &AnalyzeRequest, hay: &str, out: &mut Vec<Reason>) {
    let claimed = req.company.as_deref().filter(|c| !c.trim().is_empty());
    let Some(_claimed) = claimed else { return };
    if !message_speaks_for_company(hay) {
        return;
    }
    let Some(domain) = sender_domain(req) else {
        return;
    };
    if !is_free_mail(&domain) {
        return;
    }
    out.push(
        Reason::new(
            "free_mail_claiming_company",
            config::weights::FREE_MAIL_CLAIMING_COMPANY,
            format!(
                "Claims to represent a company but is sent from the free-mail domain {domain}."
            ),
        )
        .with_evidence(Evidence::new("sender", "Sender domain", domain)),
    );
}

/// Rule 3: the sender's domain does not match the claimed company.
///
/// `recruiter@totally-unrelated.com` claiming to be from "Google". Compared
/// against the *apex* domain so `careers.google.com` is accepted for Google and
/// `google-secure-login.com` is not.
fn sender_domain_mismatch(req: &AnalyzeRequest, out: &mut Vec<Reason>) {
    let Some(company) = req
        .company
        .as_deref()
        .map(str::trim)
        .filter(|c| !c.is_empty())
    else {
        return;
    };
    let Some(sender) = sender_domain(req) else {
        return;
    };

    let claimed_key = normalize_company(company);
    if claimed_key.is_empty() {
        return;
    }
    // Compare the company name against the sender's *apex label*, not its full
    // apex domain. `careers.microsoft.com` has apex label "microsoft" and claimed
    // company "Microsoft" normalises to "microsoft", so they match. Comparing
    // against the full "microsoft.com" would flag every real subdomain, which is
    // what the first version did and what its negative test caught.
    let sender_label = apex_label(&sender);
    if sender_label.is_empty() {
        return;
    }
    let matches_claim = sender_label == claimed_key
        // A longer label that contains the company name is still that company's
        // domain: "googlecloud" for "Google", "linkedin" on "linkedin.jobs".
        || (sender_label.len() > claimed_key.len() && sender_label.starts_with(&claimed_key))
        // "Meta" legitimately lives on meta.platform / about.meta.com.
        || (claimed_key.len() > sender_label.len() && claimed_key.ends_with(&sender_label));
    if matches_claim {
        return;
    }
    out.push(
        Reason::new(
            "sender_domain_mismatch",
            config::weights::SENDER_DOMAIN_MISMATCH,
            format!("Sender domain {sender_label} does not match the claimed company {company}."),
        )
        .with_evidence(
            Evidence::new("sender", "Claimed company", company)
                .with_url(req.url.clone().unwrap_or_default()),
        ),
    );
}

/// Rule 4: urgency language.
///
/// Deliberately low weight, and it only fires when the message also purports to be
/// from a company: "urgent" in a personal message is not a scam signal. A job
/// posting that says "apply today" is pushy, not fraudulent, and the weight is
/// sized so urgency alone lands in `cautious` and never reaches `suspicious`.
fn urgency_language(req: &AnalyzeRequest, hay: &str, out: &mut Vec<Reason>) {
    const PATTERNS: &[(&str, &str)] = &[
        ("within 24 hours", "a 24-hour deadline"),
        ("within 2 hours", "a 2-hour deadline"),
        ("within 48 hours", "a 48-hour deadline"),
        ("24 hours", "a 24-hour deadline"),
        ("48 hours", "a 48-hour deadline"),
        ("immediately", "an instruction to act immediately"),
        ("right away", "an instruction to act right away"),
        ("asap", "an instruction to act immediately"),
        ("urgent", "urgent language"),
        ("act now", "an instruction to act now"),
        ("today only", "a today-only claim"),
        ("expires tonight", "a tonight deadline"),
        ("before it is gone", "a vanishing-opportunity claim"),
        ("no second chance", "a no-second-chance claim"),
        ("last chance", "last-chance language"),
        ("final warning", "threatening urgency"),
        ("expires today", "a same-day deadline"),
        ("expires in", "an expiring deadline"),
        ("before midnight", "a midnight deadline"),
        ("limited time", "a limited-time claim"),
        ("hurry", "an instruction to hurry"),
        ("don't miss", "a fear-of-missing-out phrase"),
        ("do not miss", "a fear-of-missing-out phrase"),
        ("offer expiring", "an expiring offer"),
    ];

    // Only count when there is a company claim; see fn docs.
    let has_company_claim = req.company.as_deref().is_some_and(|c| !c.trim().is_empty())
        || message_speaks_for_company(hay);
    if !has_company_claim {
        return;
    }

    for (pat, phrasing) in PATTERNS {
        if let Some(idx) = hay.find(pat) {
            out.push(
                Reason::new(
                    "urgency_language",
                    config::weights::URGENCY_LANGUAGE,
                    format!("Uses {phrasing}."),
                )
                .with_evidence(Evidence::new(
                    "message",
                    "Urgency wording",
                    excerpt(hay, idx, pat.len()),
                )),
            );
            return;
        }
    }
}

/// Add low-weight pressure only when a separate trust rule already provides
/// evidence. A deadline or even aggressive scarcity copy by itself is not enough
/// to flag an otherwise clean opportunity.
fn scarcity_pressure(hay: &str, out: &mut Vec<Reason>) {
    if out.is_empty() || !has_scarcity_claim(hay) {
        return;
    }

    let pressured_action = [
        "confirm within 24 hours",
        "confirm within 48 hours",
        "confirm today",
        "register today",
        "register within 24 hours",
    ]
    .iter()
    .any(|phrase| hay.contains(phrase));
    let loss_consequence = [
        "avoid losing your slot",
        "losing your slot",
        "lose your slot",
        "forfeit your place",
        "losing your place",
        "lose your place",
    ]
    .iter()
    .any(|phrase| hay.contains(phrase));

    if pressured_action && loss_consequence {
        out.push(
            Reason::new(
                "scarcity_pressure",
                config::weights::SCARCITY_PRESSURE,
                "Combines limited seats or slots with a pressured deadline and a threat of losing the place.",
            )
            .with_evidence(Evidence::new(
                "message",
                "Scarcity and deadline",
                "Limited seats or slots plus a pressured deadline and a loss threat.",
            )),
        );
    }
}

fn has_scarcity_claim(hay: &str) -> bool {
    // The deliberately narrow form covers explicit numeric seat/slot claims,
    // while ordinary closing dates and application windows remain unclassified.
    (1..=99).any(|count| {
        ["seat", "seats", "slot", "slots"].iter().any(|unit| {
            ["left", "remaining"]
                .iter()
                .any(|status| hay.contains(&format!("only {count} {unit} {status}")))
        })
    })
}

/// Rule 8: the listing itself is old.
///
/// Age is not fraud. It is the most common reason a plausible-looking application
/// goes nowhere, because the role was filled weeks ago and the aggregator never
/// took it down. The detail says exactly which date was used and how old it is, so
/// the reader can check the employer's page instead of trusting the label.
fn stale_posting(req: &AnalyzeRequest, out: &mut Vec<Reason>) {
    const STALE_AFTER_DAYS: i64 = 45;
    let (age, basis, raw) = match age_days(req.posted_at.as_deref()) {
        Some((age, raw)) => (age, "posted", raw),
        None => match age_days(req.first_seen_at.as_deref()) {
            Some((age, raw)) => (age, "first seen by this app", raw),
            None => return,
        },
    };
    if age < STALE_AFTER_DAYS {
        return;
    }
    let source = req
        .source
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("the source");
    out.push(
        Reason::new(
            "stale_posting",
            config::weights::STALE_POSTING,
            format!(
                "{source} says this role was {basis} {age} days ago. Stale listings are often already filled, so confirm it is still open on the employer's own careers page."
            ),
        )
        .with_evidence(
            Evidence::new("posting", "Listing date", format!("{raw} ({age} days old)"))
                .with_url(req.url.clone().unwrap_or_default()),
        ),
    );
}

/// Rule 9: the same role has been syndicated or re-listed.
///
/// A count of one is normal and silent. Two or more is worth surfacing because it
/// changes where the reader should apply: the employer's page, not the repost.
fn reposted_posting(req: &AnalyzeRequest, out: &mut Vec<Reason>) {
    let Some(count) = req.duplicate_count else {
        return;
    };
    if count < 2 {
        return;
    }
    out.push(
        Reason::new(
            "reposted_posting",
            config::weights::REPOSTED_POSTING,
            format!(
                "The same role appears on {count} sources. Reposts can be legitimate, but applying on the employer's own page avoids a stale or duplicate listing."
            ),
        )
        .with_evidence(Evidence::new("posting", "Source count", format!("{count} sources"))),
    );
}

/// Age in whole days for a date or instant, with the original text for evidence.
///
/// Accepts RFC 3339 instants and plain `YYYY-MM-DD` dates. Anything else returns
/// `None`: an unparseable date is missing evidence, not "today".
fn age_days(raw: Option<&str>) -> Option<(i64, String)> {
    let raw = raw?.trim();
    if raw.is_empty() {
        return None;
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(raw) {
        let age = (Utc::now() - dt.with_timezone(&Utc)).num_days();
        return (age >= 0).then_some((age, raw.to_string()));
    }
    if let Ok(date) = NaiveDate::parse_from_str(raw, "%Y-%m-%d") {
        let age = (Utc::now().date_naive() - date).num_days();
        return (age >= 0).then_some((age, raw.to_string()));
    }
    None
}

/// Rule 5: a stipend that does not survive arithmetic.
///
/// The only rule that parses a number out of prose. Two jobs:
///
/// 1. Find the amount near a stipend/compensation word.
/// 2. Judge it against `PLAUSIBLE_MONTHLY_MAX`, converting an obviously-annual
///    figure first so `$600,000 per year` is not flagged 100x too hard.
fn implausible_stipend(hay: &str, out: &mut Vec<Reason>) {
    const AMOUNT_WORDS: &[&str] = &[
        "stipend",
        "salary",
        "compensation",
        "pay per month",
        "monthly pay",
        "payout",
        "package",
        "ctc",
    ];

    let lower = hay;
    for word in AMOUNT_WORDS {
        let Some(idx) = lower.find(word) else {
            continue;
        };
        // Window: the amount usually follows the word, sometimes precedes it.
        // `idx` is a valid UTF-8 boundary because `find` returned it, but a
        // fixed byte offset around it is not: prose contains pound signs, curly
        // quotes and em dashes. Snapping each edge to a boundary keeps a
        // multi-byte character from panicking the whole sync job.
        let window_start = floor_boundary(lower, idx.saturating_sub(40));
        let window_end = ceil_boundary(lower, (idx + word.len() + 40).min(lower.len()));
        let window = &lower[window_start..window_end];

        let Some(amount) = first_amount(window) else {
            continue;
        };
        if !amount_is_implausible(lower, window, &amount) {
            continue;
        }
        out.push(
            Reason::new(
                "implausible_stipend",
                config::weights::IMPLAUSIBLE_STIPEND,
                format!(
                    "Stated compensation of {} is far above plausible for a student role.",
                    amount.raw
                ),
            )
            .with_evidence(Evidence::new(
                "message",
                "Stated compensation",
                amount.raw.clone(),
            )),
        );
        return;
    }
}

/// Largest char boundary at or below `at`.
fn floor_boundary(s: &str, mut at: usize) -> usize {
    while at > 0 && !s.is_char_boundary(at) {
        at -= 1;
    }
    at
}

/// Smallest char boundary at or above `at`, capped at the string's length.
fn ceil_boundary(s: &str, mut at: usize) -> usize {
    let len = s.len();
    while at < len && !s.is_char_boundary(at) {
        at += 1;
    }
    at
}

/// A parsed money amount and the text it came from.
struct Amount {
    /// Numeric value in the *original* currency.
    value: f64,
    /// The matched substring, for the reason detail.
    raw: String,
    /// ISO code inferred from the symbol or the word before the number.
    currency: &'static str,
    /// Whether the text indicates a per-year figure.
    annual: bool,
    /// Whether the text indicates a per-week figure.
    weekly: bool,
}

/// Extract the first plausible money amount from a window of text.
///
/// Deliberately conservative about what counts as a number: a bare `5` in
/// "experience 5 years" is not money. The caller only passes windows centred on a
/// compensation word, which is what keeps this from misfiring on unrelated digits.
fn first_amount(window: &str) -> Option<Amount> {
    let bytes: Vec<char> = window.chars().collect();
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        // `i` is a start character so the `inr` branch below is reachable. Without
        // it the scan began at the `r` of `INR`, so `tail` was "r 18" and neither
        // "rs" nor "inr" matched -- the amount then fell through to the unknown-
        // symbol branch, became USD, and a rupee figure was compared against the
        // monthly bar at 83x its real value. "INR 18,00,000/annum" scored 25
        // `implausible_stipend` on a perfectly normal CTC.
        if !(c.is_ascii_digit() || matches!(c, '$' | '\u{20b9}' | '€' | '£' | 'r' | 'i')) {
            i += 1;
            continue;
        }
        let start = i;
        let mut currency: &'static str = "USD";
        if !c.is_ascii_digit() {
            // A spelled-out `Rs` / `INR`, or a currency symbol.
            let tail: String = bytes[i..(i + 4).min(bytes.len())]
                .iter()
                .collect::<String>()
                .to_ascii_lowercase();
            if tail.starts_with("rs") {
                currency = "INR";
                i += 2;
                if i < bytes.len() && bytes[i] == '.' {
                    i += 1;
                }
            } else if tail.starts_with("inr") {
                currency = "INR";
                i += 3;
            } else {
                currency = config::stipend::currency_of(&c.to_string());
                i += 1;
            }
            while i < bytes.len() && bytes[i].is_whitespace() {
                i += 1;
            }
        }
        let num_start = i;
        while i < bytes.len()
            && (bytes[i].is_ascii_digit() || (bytes[i] == ',' && peek_digit(&bytes, i + 1)))
        {
            i += 1;
        }
        if i == num_start {
            i = start + 1;
            continue;
        }
        let digits: String = bytes[num_start..i].iter().filter(|c| **c != ',').collect();
        let Ok(mut value) = digits.parse::<f64>() else {
            i = start + 1;
            continue;
        };
        // Optional magnitude suffix.
        // Skip whitespace before reading the magnitude suffix.
        //
        // This was the actual cause of crore/lakh amounts reading as a bare "3" or
        // "5": the slice starts immediately after the digits, so the first
        // character is the space in "3 crore", and `starts_with("cr")` was false
        // against a string that began with a space. The mutation run caught this --
        // removing the crore branch entirely changed nothing because the branch was
        // unreachable.
        let mut tail_start = i;
        while tail_start < bytes.len() && bytes[tail_start].is_whitespace() {
            tail_start += 1;
        }
        let tail: String = bytes[tail_start.min(bytes.len())..(tail_start + 7).min(bytes.len())]
            .iter()
            .collect::<String>()
            .to_ascii_lowercase();
        if tail.starts_with('k') {
            value *= 1_000.0;
            i += 1;
        } else if tail.starts_with('m') {
            value *= 1_000_000.0;
            i += 1;
        } else if tail.starts_with("cr") || tail.starts_with("crore") {
            value *= 10_000_000.0;
            i += 2;
        } else if tail.starts_with('l') && tail[1..].starts_with('a') {
            value *= 100_000.0;
            i += 2;
        }
        let raw: String = bytes[start..i.min(bytes.len())].iter().collect();

        // Look a little further for a period qualifier.
        let qual: String = bytes[tail_start.min(bytes.len())..(tail_start + 24).min(bytes.len())]
            .iter()
            .collect::<String>()
            .to_ascii_lowercase();
        // The annual inference is done in USD, so a rupee figure is not mistaken for
        // an annual one purely because it is large in absolute terms.
        let usd = config::stipend::to_usd(value, currency);
        let annual = qual.contains("per annum")
            || qual.contains("/year")
            || qual.contains("per year")
            || qual.contains("annually")
            || qual.contains(" p.a")
            || (usd >= config::stipend::ANNUAL_THRESHOLD_USD && !qual.contains("month"));
        let weekly = qual.contains("per week")
            || qual.contains("/week")
            || qual.contains("weekly")
            || qual.contains("a week");

        return Some(Amount {
            value,
            raw,
            currency,
            annual,
            weekly,
        });
    }
    None
}

fn peek_digit(b: &[char], i: usize) -> bool {
    b.get(i).is_some_and(|c| c.is_ascii_digit())
}

/// Convert an amount to a USD monthly-equivalent for comparison.
fn monthly_equivalent_usd(a: &Amount) -> f64 {
    let usd = config::stipend::to_usd(a.value, a.currency);
    if a.annual {
        usd / 12.0
    } else if a.weekly {
        usd * 52.0 / 12.0
    } else {
        usd
    }
}

/// True when the amount is too large to be a plausible student stipend.
fn amount_is_implausible(_hay: &str, window: &str, a: &Amount) -> bool {
    if monthly_equivalent_usd(a) > config::stipend::PLAUSIBLE_MONTHLY_USD {
        return true;
    }
    // A weekly figure above the monthly bar is implausible on its face: it means
    // more than a month of the already-maximum plausible stipend, every week.
    if a.weekly
        && config::stipend::to_usd(a.value, a.currency) > config::stipend::PLAUSIBLE_MONTHLY_USD
    {
        return true;
    }
    let _ = window;
    false
}

/// Rule 6: a domain impersonating a known company.
///
/// Two techniques, both checked:
///
/// - **Lookalike spelling**: `goog1e.com`, `g00gle.com`, `linkedin-jobs.co` --
///   the edit distance from a known name is small but the TLD is wrong, or a
///   prefix/suffix was bolted on.
/// - **Homoglyph characters**: Cyrillic `а` in `gооgle.com` (U+0430), or a
///   fullwidth character. Detected by normalising to NFKC and comparing: if
///   normalisation *changes* the domain, it contained characters chosen to look
///   like ASCII.
///
/// The caller supplies the known-company list per request, so the verdict depends
/// only on input the caller can see.
fn lookalike_domain(req: &AnalyzeRequest, out: &mut Vec<Reason>) {
    let Some(raw) = req.url.as_deref() else {
        return;
    };
    let Some(host) = raw_host(raw) else { return };
    if host.is_empty() {
        return;
    }
    let refs: Vec<String> = req
        .known_companies
        .iter()
        .map(|c| normalize_company(c))
        .collect();
    if refs.is_empty() {
        return;
    }

    // The raw host, before `Url::parse` has run it through IDNA.
    //
    // This ordering matters and the bug is instructive: `Url::parse` punycodes a
    // Cyrillic lookalike to `xn--ggle-55ga.com`, so a check placed after parsing
    // sees a perfectly ordinary-looking ASCII host and finds nothing. Homoglyph
    // detection has to look at the bytes the user actually typed.
    if !host.is_ascii() {
        let normalized: String = host.chars().nfkc().collect();
        if normalized != host {
            out.push(
                Reason::new(
                    "lookalike_domain",
                    config::weights::LOOKALIKE_DOMAIN,
                    format!(
                        "Domain {host} uses lookalike characters and normalises to {normalized}."
                    ),
                )
                .with_evidence(Evidence::new(
                    "domain",
                    "Lookalike domain",
                    host.clone(),
                )),
            );
            return;
        }
        out.push(
            Reason::new(
                "lookalike_domain",
                config::weights::LOOKALIKE_DOMAIN / 2,
                format!("Domain {host} contains non-ASCII characters."),
            )
            .with_evidence(Evidence::new("domain", "Non-ASCII domain", host.clone())),
        );
        return;
    }

    let domain = host;
    let apex = apex_of(&domain);
    let label = apex_label(&domain);

    for known in &refs {
        if known.is_empty() || known.len() < 4 {
            continue; // Too short to compare meaningfully.
        }
        // 6a. Apex label *equals* a known name but the TLD is unusual or there are
        //     extra labels.
        if label == *known && extra_labels_or_odd_tld(&apex) {
            out.push(
                Reason::new(
                    "lookalike_domain",
                    config::weights::LOOKALIKE_DOMAIN,
                    format!("Domain {apex} impersonates {known}."),
                )
                .with_evidence(Evidence::new("domain", "Lookalike domain", apex.clone()))
                .with_evidence(Evidence::new(
                    "domain",
                    "Known company",
                    known.clone(),
                )),
            );
            return;
        }
        // 6b. Small edit distance from a known name (digit-for-letter swaps).
        if label != *known && edit_distance_at_most(&label, known, 2) {
            out.push(
                Reason::new(
                    "lookalike_domain",
                    config::weights::LOOKALIKE_DOMAIN,
                    format!("Domain label {label} is a near-miss for the company {known}."),
                )
                .with_evidence(Evidence::new("domain", "Lookalike label", label.clone()))
                .with_evidence(Evidence::new(
                    "domain",
                    "Known company",
                    known.clone(),
                )),
            );
            return;
        }
        // 6c. Known name bolted onto extra words: `linkedin-jobs.com`,
        //     `googlecareers-apply.com`.
        if label.contains(&format!("-{known}"))
            || label.starts_with(&format!("{known}-"))
            || label.ends_with(&format!("-{known}"))
        {
            out.push(
                Reason::new(
                    "lookalike_domain",
                    config::weights::LOOKALIKE_DOMAIN,
                    format!("Domain {apex} uses the company name {known} with extra parts."),
                )
                .with_evidence(Evidence::new("domain", "Lookalike domain", apex.clone()))
                .with_evidence(Evidence::new(
                    "domain",
                    "Known company",
                    known.clone(),
                )),
            );
            return;
        }
    }
}

/// True when an apex domain has extra labels or an unusual TLD, given that its
/// first label exactly matches a known company name.
fn extra_labels_or_odd_tld(apex: &str) -> bool {
    // `google.com` -> com, two labels, normal. `google.co.uk` -> co.uk, still fine.
    const NORMAL_TLDS: &[&str] = &["com", "co", "org", "net", "io", "in", "edu", "gov", "ac"];
    let last = apex.rsplit('.').next().unwrap_or("");
    // If the TLD is unusual, or there are more than 3 labels (a.b.tld), flag it.
    !NORMAL_TLDS.contains(&last) || apex.split('.').count() > 3
}

/// Levenshtein distance, early-exiting once it exceeds `max`.
fn edit_distance_at_most(a: &str, b: &str, max: usize) -> bool {
    let ac: Vec<char> = a.chars().collect();
    let bc: Vec<char> = b.chars().collect();
    if ac.len().abs_diff(bc.len()) > max {
        return false;
    }
    let mut prev: Vec<usize> = (0..=bc.len()).collect();
    let mut cur = vec![0usize; bc.len() + 1];
    for i in 1..=ac.len() {
        cur[0] = i;
        for j in 1..=bc.len() {
            let cost = usize::from(ac[i - 1] != bc[j - 1]);
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
        }
        if cur.iter().min().copied().unwrap_or(usize::MAX) > max {
            return false;
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[bc.len()] <= max
}

/// Rule 7: "you have been selected" with no application process.
///
/// The tell is the *absence* of process language. A genuine selection follows an
/// application, an assessment, or an interview; this message has none of those, so
/// the selection claim has nothing behind it.
fn selected_without_process(hay: &str, out: &mut Vec<Reason>) {
    const SELECTED: &[&str] = &[
        "you have been selected",
        "you've been selected",
        "you are selected",
        "you've been chosen",
        "you have been chosen",
        "you are chosen",
        "congratulations, you",
        "congratulations you",
        "you are the chosen",
        "you are the selected",
        "you have won",
        "you are the winner",
        "lucky winner",
        "lucky you",
    ];
    // Any of these would make the selection legitimate.
    const PROCESS: &[&str] = &[
        "application",
        "applied",
        "apply",
        "interview",
        "assessment",
        "test",
        "shortlist",
        "screening",
        "your resume",
        "your cv",
        "recruiter will",
        "next round",
        "panel",
        "hr will contact",
    ];

    let selected = SELECTED.iter().any(|p| hay.contains(p));
    if !selected {
        return;
    }
    if PROCESS.iter().any(|p| hay.contains(p)) {
        return; // There is a process; not this pattern.
    }
    let quote = SELECTED
        .iter()
        .find_map(|p| hay.find(p).map(|i| excerpt(hay, i, p.len())))
        .unwrap_or_else(|| "Selection claim with no process language.".to_string());
    out.push(
        Reason::new(
            "selected_without_process",
            config::weights::SELECTED_WITHOUT_PROCESS,
            "Claims you were selected without any application, test or interview step.",
        )
        .with_evidence(Evidence::new("message", "Selection claim", quote)),
    );
}

// ---------- shared helpers ----------

/// Does the text present itself as official company correspondence?
fn message_speaks_for_company(hay: &str) -> bool {
    const MARKERS: &[&str] = &[
        "on behalf of",
        "we are hiring",
        "our company",
        "careers",
        "human resources",
        "hr team",
        "recruitment team",
        "talent acquisition",
        "official",
        "representing",
        "official hiring",
    ];
    MARKERS.iter().any(|m| hay.contains(m))
}

/// The domain the message came from.
///
/// Order matters: an explicit `sender_email` header beats the link in the body,
/// because a scam message routinely contains a legitimate company's URL while
/// being delivered from the attacker's domain. Only if no header is available do
/// we fall back to the URL, and only then to an address scraped from the text.
fn sender_domain(req: &AnalyzeRequest) -> Option<String> {
    if let Some(e) = req.sender_email.as_deref() {
        if let Some(d) = parse_email_domain(e) {
            return Some(d);
        }
    }
    if let Some(u) = req.url.as_deref() {
        if let Some(h) = parse_host(u) {
            if !h.is_empty() {
                return Some(h);
            }
        }
    }
    parse_email_domain(&req.message)
}

/// Extract the host from the *raw* URL string, before any IDNA conversion.
///
/// `Url::parse` normalises a Unicode host to its punycode form, which is correct
/// for connecting and useless for spotting a homoglyph: `Url::parse` turns a
/// Cyrillic lookalike into `xn--ggle-55ga.com`, so a check placed after parsing
/// sees a perfectly ordinary ASCII host and finds nothing. Homoglyph detection has
/// to read the bytes the user actually typed.
fn raw_host(u: &str) -> Option<String> {
    // Trim a scheme if present, then take the authority up to the first /, ? or #.
    let after_scheme = match u.find("://") {
        Some(i) => &u[i + 3..],
        None => u,
    };
    let authority = after_scheme
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("")
        .trim();
    // Drop any userinfo.
    let host_port = match authority.rfind('@') {
        Some(i) => &authority[i + 1..],
        None => authority,
    };
    // Strip the port, and unwrap IPv6 brackets.
    let host = if let Some(rest) = host_port.strip_prefix('[') {
        rest.split(']').next().unwrap_or("")
    } else {
        host_port.split(':').next().unwrap_or("")
    };
    let h = host.trim_end_matches('.').to_lowercase();
    if h.is_empty() {
        None
    } else {
        Some(h)
    }
}

/// Extract the host from a URL, or treat a bare token as a domain.
fn parse_host(u: &str) -> Option<String> {
    if let Ok(parsed) = Url::parse(u) {
        return parsed
            .host_str()
            .map(|h| h.trim_end_matches('.').to_lowercase());
    }
    raw_host(u).filter(|t| t.contains('.'))
}

/// The registrable label of an apex domain: `careers.microsoft.com` -> `microsoft`.
fn apex_label(domain: &str) -> String {
    let apex = apex_of(domain);
    apex.split('.').next().unwrap_or("").to_string()
}

/// Find the domain of the first email address in the text.
fn parse_email_domain(text: &str) -> Option<String> {
    // Look for `local@domain`.
    for token in text.split_whitespace() {
        let t = token.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '@' && c != '.');
        if let Some(at) = t.find('@') {
            let dom = &t[at + 1..];
            if dom.contains('.') && !dom.contains('@') {
                return Some(dom.to_lowercase());
            }
        }
    }
    None
}

/// True if the domain is a known free-mail provider.
pub fn is_free_mail(domain: &str) -> bool {
    let d = apex_of(domain);
    config::free_mail::DOMAINS.contains(&d.as_str())
}

/// Reduce a host to its apex (`mail.google.com` -> `google.com`).
///
/// Handles the common two-level public suffixes (`co.uk`, `com.au`, `co.in`)
/// without pulling in the public-suffix list, because the free-mail and
/// known-company checks only need to avoid treating `google.com` and
/// `mail.google.com` as unrelated.
fn apex_of(domain: &str) -> String {
    let d = domain.trim_end_matches('.').to_lowercase();
    let labels: Vec<&str> = d.split('.').collect();
    if labels.len() <= 2 {
        return d;
    }
    const TWO_LEVEL: &[&str] = &[
        "co.uk", "com.au", "co.in", "co.nz", "co.za", "com.br", "co.jp",
    ];
    let last2 = labels[labels.len() - 2..].join(".");
    if TWO_LEVEL.contains(&last2.as_str()) && labels.len() >= 3 {
        return labels[labels.len() - 3..].join(".");
    }
    labels[labels.len() - 2..].join(".")
}

/// Normalise a company name to a comparable key: lowercase, strip punctuation and
/// spaces, drop a legal suffix.
fn normalize_company(name: &str) -> String {
    let lowered = name.to_lowercase();
    let mut out = String::with_capacity(lowered.len());
    for ch in lowered.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
        }
    }
    for suffix in [
        "pvt",
        "ltd",
        "llc",
        "inc",
        "technologies",
        "systems",
        "corp",
        "co",
    ] {
        // Strip as a trailing token only.
        let s = suffix.to_string();
        if out.ends_with(&s) && out.len() > s.len() + 1 {
            let trimmed = &out[..out.len() - s.len()];
            if trimmed.ends_with(|c: char| c.is_ascii_alphanumeric()) {
                out = trimmed.to_string();
            }
        }
    }
    out
}

#[cfg(test)]
mod pressure_tests {
    use super::*;

    fn reasons(message: &str) -> Vec<Reason> {
        evaluate(&AnalyzeRequest {
            message: message.to_string(),
            ..AnalyzeRequest::default()
        })
    }

    fn has_pressure(reasons: &[Reason]) -> bool {
        reasons.iter().any(|r| r.code == "scarcity_pressure")
    }

    #[test]
    fn numeric_scarcity_deadline_and_loss_add_twelve_only_with_another_signal() {
        for message in [
            "Only 2 seats left, confirm within 24 hours to avoid losing your slot. Pay a registration fee of Rs 2000.",
            "Only 3 slots remaining; register today or forfeit your place. Pay a registration fee of Rs 2000.",
        ] {
            let result = reasons(message);
            assert!(has_pressure(&result), "{message}");
            assert!(result.iter().any(|r| {
                r.code == "scarcity_pressure" && r.weight == config::weights::SCARCITY_PRESSURE
            }));
        }
    }

    #[test]
    fn urgency_only_does_not_flag_without_an_independent_signal() {
        let result =
            reasons("Only 2 seats left, confirm within 24 hours to avoid losing your slot.");
        assert!(!has_pressure(&result));
        assert!(result.is_empty(), "{result:?}");
    }

    #[test]
    fn ordinary_application_deadlines_do_not_trigger_scarcity_pressure() {
        for message in [
            "Apply by 15 Nov. Pay a registration fee of Rs 2000.",
            "Applications close in 3 days. Pay a registration fee of Rs 2000.",
        ] {
            assert!(!has_pressure(&reasons(message)), "{message}");
        }
    }
}

#[cfg(test)]
mod fee_negation_tests {
    use super::*;

    fn has_fee(message: &str) -> bool {
        evaluate(&AnalyzeRequest {
            message: message.to_string(),
            ..AnalyzeRequest::default()
        })
        .iter()
        .any(|r| r.code == "fee_or_payment")
    }

    #[test]
    fn explicit_fee_reassurances_do_not_fire() {
        for message in [
            "No fee is required.",
            "No registration fee is required.",
            "Without any fee, candidates can apply.",
            "Training is free of charge.",
            "There is no fee for this application.",
            "No application or registration fee is required.",
            "No application fee is charged.",
            "Our application fee is waived for all roles. You will never be asked to pay a registration fee.",
        ] {
            assert!(!has_fee(message), "unexpected fee signal: {message}");
        }
    }

    #[test]
    fn an_affirmative_payment_in_a_later_clause_still_fires() {
        assert!(has_fee(
            "No registration fee, but pay a refundable security deposit to reserve the seat."
        ));
    }

    #[test]
    fn affirmative_payment_requests_still_fire() {
        for message in [
            "Pay a registration fee of Rs 999.",
            "A refundable security deposit is required before onboarding.",
            "Pay the processing fee today.",
        ] {
            assert!(has_fee(message), "fee signal did not fire: {message}");
        }
    }
}

#[cfg(test)]
mod unicode_window_tests {
    use super::*;

    /// A live Arbeitnow row put a pound sign inside the 40-byte window around
    /// "stipend". Byte-slicing there panicked the sync worker; the fix snaps the
    /// window edges to UTF-8 boundaries.
    #[test]
    fn a_multi_byte_character_near_the_amount_does_not_panic() {
        let message = format!(
            "{} stipend \u{00a3}5,000,000 per month",
            "\u{00e9}".repeat(30)
        );
        let _ = evaluate(&AnalyzeRequest {
            message,
            ..AnalyzeRequest::default()
        });
    }
}

#[cfg(test)]
mod evidence_and_posting_tests {
    use super::*;

    fn reasons(req: AnalyzeRequest) -> Vec<Reason> {
        evaluate(&req)
    }

    #[test]
    fn payment_reason_carries_the_quoted_request() {
        let result = reasons(AnalyzeRequest {
            message: "Please pay the registration fee of Rs 2500 to confirm your seat.".into(),
            ..AnalyzeRequest::default()
        });
        let fee = result
            .iter()
            .find(|r| r.code == "fee_or_payment")
            .expect("fee rule should fire");
        assert_eq!(fee.evidence.len(), 1);
        assert_eq!(fee.evidence[0].kind, "message");
        assert!(fee.evidence[0].value.contains("registration fee"));
    }

    #[test]
    fn a_long_stale_listing_is_flagged_with_its_age() {
        let posted = (Utc::now() - chrono::Duration::days(90))
            .format("%Y-%m-%d")
            .to_string();
        let result = reasons(AnalyzeRequest {
            message: "We are hiring a backend intern.".into(),
            posted_at: Some(posted),
            source: Some("Example board".into()),
            ..AnalyzeRequest::default()
        });
        let stale = result
            .iter()
            .find(|r| r.code == "stale_posting")
            .expect("stale posting should fire");
        assert_eq!(stale.weight, config::weights::STALE_POSTING);
        assert!(stale.detail.contains("90 days"));
        assert_eq!(stale.evidence[0].kind, "posting");
    }

    #[test]
    fn a_recent_or_unknown_listing_is_not_called_stale() {
        let recent = (Utc::now() - chrono::Duration::days(3))
            .format("%Y-%m-%d")
            .to_string();
        for posted_at in [Some(recent), None] {
            let result = reasons(AnalyzeRequest {
                message: "We are hiring a backend intern.".into(),
                posted_at,
                ..AnalyzeRequest::default()
            });
            assert!(!result.iter().any(|r| r.code == "stale_posting"));
        }
    }

    #[test]
    fn a_syndicated_listing_is_a_prompt_not_a_verdict() {
        let result = reasons(AnalyzeRequest {
            message: "We are hiring a backend intern.".into(),
            duplicate_count: Some(3),
            ..AnalyzeRequest::default()
        });
        let repost = result
            .iter()
            .find(|r| r.code == "reposted_posting")
            .expect("repost signal should fire");
        assert_eq!(repost.weight, config::weights::REPOSTED_POSTING);
        assert!(score_for(&result) < config::verdict::SUSPICIOUS);
    }

    #[test]
    fn a_single_source_is_not_a_repost() {
        let result = reasons(AnalyzeRequest {
            message: "We are hiring a backend intern.".into(),
            duplicate_count: Some(1),
            ..AnalyzeRequest::default()
        });
        assert!(!result.iter().any(|r| r.code == "reposted_posting"));
    }

    #[test]
    fn spaced_out_fee_demand_is_caught_in_a_long_message() {
        // Regression for the long-paste evasion: the demand hides at the
        // end of a long, polite message with letter-spacing.
        let mut message = "Dear candidate, thank you for applying. ".repeat(120);
        message.push_str("To proceed, pay a r e g i s t r a t i o n   f e e of Rs 499 today.");
        let result = reasons(AnalyzeRequest {
            message,
            company: Some("Acme".into()),
            ..AnalyzeRequest::default()
        });
        assert!(
            result.iter().any(|r| r.code == "fee_or_payment"),
            "spaced fee demand must fire: {result:?}"
        );
    }

    #[test]
    fn zero_width_and_leet_obfuscation_do_not_hide_a_fee_demand() {
        let result = reasons(AnalyzeRequest {
            message: "Please complete pay\u{200b}ment of Rs 999 via the link.".into(),
            ..AnalyzeRequest::default()
        });
        assert!(
            result.iter().any(|r| r.code == "fee_or_payment"),
            "{result:?}"
        );
        let leet = reasons(AnalyzeRequest {
            message: "A small registration f33 applies. Pay $49 to confirm.".into(),
            ..AnalyzeRequest::default()
        });
        assert!(leet.iter().any(|r| r.code == "fee_or_payment"), "{leet:?}");
    }

    #[test]
    fn honest_no_fee_long_message_stays_clean() {
        let mut message = "We never ask for any payment. ".repeat(60);
        message.push_str("There is no fee for this role. Apply on our careers page.");
        let result = reasons(AnalyzeRequest {
            message,
            company: Some("Acme".into()),
            ..AnalyzeRequest::default()
        });
        assert!(
            !result.iter().any(|r| r.code == "fee_or_payment"),
            "negated fees must not fire: {result:?}"
        );
    }

    fn score_for(reasons: &[Reason]) -> u16 {
        reasons
            .iter()
            .map(|r| r.weight as u32)
            .sum::<u32>()
            .min(100) as u16
    }
}
