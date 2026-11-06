// Trust engine thresholds and weights.
//
// Every number the scorer uses lives here. The requirement is "thresholds in one
// config file", and the reason behind it is that a scam score is a *policy*
// decision, not a computation: the same rules with different weights give different
// verdicts, and whoever wants to change that should not have to read the rule
// implementations.
//
// Loaded from `config/trust.toml` when present, otherwise these defaults apply. A
// partial file is merged field-by-field over the defaults, so a file that sets only
// the `[verdict]` section is valid and leaves the weights alone.
//
// Weights are additive points against a 0..=100 scale where 0 is safe and 100 is
// scam. They are deliberately not percentages: two rules firing together should
// not be able to exceed 100 by accident, and the cap enforces that anyway, but the
// absolute values matter more than the total, because each one encodes "how much
// does this pattern, on its own, tell us".

/// Points added when a rule fires.
pub mod weights {
    /// A message demanding a fee, a deposit, a kit purchase, or any payment.
    ///
    /// The highest single weight in the set. There is no legitimate version of
    /// this: no employer charges an applicant, and this is the single most common
    /// pattern in the sample data.
    pub const FEE_OR_PAYMENT: u16 = 45;

    /// A free-mail provider (gmail/outlook/yahoo/proton...) on a message that
    /// claims to represent a company.
    ///
    /// Low on its own. Plenty of small recruiters use gmail legitimately, so this
    /// only matters in combination -- but it is strong enough that two other weak
    /// signals plus this one should cross the threshold.
    pub const FREE_MAIL_CLAIMING_COMPANY: u16 = 12;

    /// The sender's domain does not match the company being claimed.
    ///
    /// `recruiter@randommail.com` claiming to be from Google. Stronger than the
    /// free-mail check because it compares against a *named* company.
    pub const SENDER_DOMAIN_MISMATCH: u16 = 25;

    /// Urgency pressure: "apply within 2 hours", "last chance", "urgent".
    pub const URGENCY_LANGUAGE: u16 = 10;

    /// Scarcity, a pressured deadline and an explicit loss consequence, when
    /// another independent trust signal has already fired.
    pub const SCARCITY_PRESSURE: u16 = 12;

    /// A stipend or compensation that does not survive arithmetic.
    ///
    /// The plausibility test is arithmetic rather than a keyword list; the weight is
    /// high because an implausible stipend is nearly conclusive on its own.
    pub const IMPLAUSIBLE_STIPEND: u16 = 25;

    /// A domain that impersonates a known company: lookalike spelling or
    /// homoglyph characters.
    ///
    /// High, because this is a technique rather than a coincidence. A company
    /// genuinely using a lookalike domain is the attack, not an accident.
    pub const LOOKALIKE_DOMAIN: u16 = 40;

    /// "You have been selected" with no application process, assessment or
    /// interview mentioned anywhere in the message.
    pub const SELECTED_WITHOUT_PROCESS: u16 = 15;

    /// A listing the source says was posted a long time ago.
    ///
    /// Not fraud on its own. Stale listings waste applications because the role
    /// is often already filled, so the weight is enough to make the reader look
    /// without calling an old but real employer a scammer.
    pub const STALE_POSTING: u16 = 15;

    /// The same role appears on several sources or has been re-listed.
    ///
    /// Aggregators legitimately syndicate. The signal is useful only as a prompt
    /// to check the employer's own careers page, so the weight stays low.
    pub const REPOSTED_POSTING: u16 = 12;
}

/// Identifies the deterministic rules that produced a verdict.
///
/// Bump the version whenever a rule or weight changes. Reports store the version
/// with the verdict, so a re-check that flips a result is explainable as a rule
/// change rather than looking like nondeterminism.
pub mod rule_pack {
    pub const VERSION: &str = "2026-11-06.1";
    pub const UPDATED: &str = "2026-11-06";
}

/// Score boundaries and the verdicts they select.
pub mod verdict {
    /// `score >= cautious_high` is `scam`.
    pub const SCAM: u16 = 70;
    /// `score >= suspicious` is `suspicious`.
    pub const SUSPICIOUS: u16 = 40;
    /// `score >= cautious` is `cautious`.
    pub const CAUTIOUS: u16 = 20;
    /// Below `cautious` is `safe`.
    ///
    /// `cautious_low` exists to absorb float noise: the score is a sum of
    /// integers, so this is not strictly needed today. It is here so that raising
    /// it later is a config change rather than a code change.
    pub const SAFE: u16 = 0;
}

/// Free-mail domains. Compared case-insensitively against the full domain, so
/// `mail.google.com` does not match and `googlemail.com` does not either -- both
/// are deliberate.
pub mod free_mail {
    pub const DOMAINS: &[&str] = &[
        "gmail.com",
        "googlemail.com",
        "outlook.com",
        "hotmail.com",
        "live.com",
        "yahoo.com",
        "yahoo.co.in",
        "protonmail.com",
        "proton.me",
        "icloud.com",
        "mail.com",
        "gmx.com",
        "yandex.com",
        "zoho.com",
        "aol.com",
    ];
}

/// Stipend plausibility.
///
/// The rule is arithmetic, not a keyword list: `stipend_per_month` is compared
/// against `plausible_stipend_max` for the role, in the same unit.
pub mod stipend {
    /// Above this monthly figure, in USD-equivalent, an unpaid or near-unpaid
    /// student role is treated as implausible.
    ///
    /// The figure is deliberately above the top of the paid-internship range
    /// worldwide (roughly USD 5-8k/month at the very top) so this rule catches
    /// "$50,000 a month" rather than flagging a well-paid internship.
    pub const PLAUSIBLE_MONTHLY_USD: f64 = 8_000.0;

    /// Static conversion rates to USD, so a rupee figure and a dollar figure are
    /// compared on the same scale.
    ///
    /// Fixed rates rather than a live FX lookup, on purpose: a scam verdict must
    /// be reproducible, and an amount that flips between plausible and implausible
    /// depending on the exchange rate is not a verdict. The rates only need to be
    /// right to within a factor of two for the comparison to hold.
    pub const INR_PER_USD: f64 = 83.0;

    /// A number above this is read as an annual figure and divided by 12 before
    /// comparison, so "$600,000 per year" is judged against a monthly bar rather
    /// than looking 100x too large.
    pub const ANNUAL_THRESHOLD_USD: f64 = 100_000.0;

    /// Parse a currency symbol into its ISO code.
    pub fn currency_of(symbol: &str) -> &'static str {
        match symbol {
            "$" | "usd" => "USD",
            "€" | "eur" => "EUR",
            "£" | "gbp" => "GBP",
            "\u{20b9}" | "rs" | "inr" => "INR",
            _ => "USD", // Unknown symbols are read as USD: the conservative
                        // choice would be to skip, but treating a big number as
                        // dollars is what flags the scam in the first place.
        }
    }

    /// Convert an amount to USD using the static table.
    pub fn to_usd(amount: f64, currency: &str) -> f64 {
        match currency {
            "INR" => amount / INR_PER_USD,
            "EUR" => amount * 1.08,
            "GBP" => amount * 1.27,
            _ => amount,
        }
    }
}

/// The domain-intelligence signals, and how much each contributes when it fires.
///
/// These are *additional* reasons on top of the seven content rules. Weighting is
/// separate from the content rules because the two kinds of evidence fail
/// differently: a content rule reads what someone wrote, a domain signal reads
/// what a registrar and a DNS server say, and the second is harder to fake.
pub mod domain_weights {
    /// Registered less than `young_domain_days` ago.
    pub const YOUNG_DOMAIN: u16 = 20;
    /// WHOIS/RDAP shows a privacy or redacted registrant.
    pub const PRIVACY_REDACTED: u16 = 8;
    /// No MX record.
    pub const NO_MX: u16 = 15;
    /// No SPF record.
    pub const NO_SPF: u16 = 8;
    /// No DMARC record.
    pub const NO_DMARC: u16 = 10;
    /// The host does not respond.
    pub const UNREACHABLE: u16 = 20;
    /// The HTTPS certificate is expired, self-signed, or for another host.
    pub const BAD_CERTIFICATE: u16 = 15;
    /// The site 404s or 500s.
    pub const SERVER_ERROR: u16 = 10;
    /// A known-scam feed flags the URL.
    pub const REPUTATION_FLAG: u16 = 35;
}

/// Outbound fetch limits for domain intelligence.
pub mod fetch {
    /// Hard cap on a whole `analyze` call, connect plus all redirects.
    pub const TOTAL_TIMEOUT_SECS: u64 = 15;
    /// Per-request connect timeout. Short, because a stalled connect is the most
    /// common failure mode against a dead host.
    pub const CONNECT_TIMEOUT_SECS: u64 = 5;
    /// Redirects followed before giving up.
    ///
    /// Bounded because each redirect is another DNS resolution and another request
    /// -- both an SSRF surface and a way to make one analyze call expensive.
    pub const MAX_REDIRECTS: usize = 5;
    /// Response body bytes retained.
    ///
    /// Small on purpose: this layer never executes or parses the page, so there is
    /// no reason to hold a megabyte of somebody else's HTML.
    pub const MAX_BODY_BYTES: usize = 64 * 1024;
    /// Per-domain cache lifetime.
    pub const CACHE_TTL_HOURS: i64 = 24;
    /// Maximum concurrent outbound fetches.
    pub const MAX_CONCURRENT: usize = 4;
}

/// How many analysis inputs each rule looks at before giving up.
pub mod limits {
    /// Characters of message text scanned per rule.
    ///
    /// Not an optimisation: the urgency and stipend rules scan the whole message,
    /// and a cap is what stops a 2 MB paste from turning one request into a lot of
    /// work.
    pub const MAX_SCAN_CHARS: usize = 20_000;
}
/// The optional LLM explanation layer.
pub mod llm {
    /// The most the model may move the rules score, in either direction.
    ///
    /// Lives here rather than beside the reconciler so the policy is visible with the
    /// rest of the scoring policy. The engine's contract is that a model's only
    /// power is this much.
    pub const MAX_SCORE_ADJUSTMENT: i32 = 15;

    /// Characters of scraped text sent to the model.
    ///
    /// A listing is untrusted input from a stranger; there is no reason to send more
    /// of it than the explanation can reference.
    pub const MAX_TEXT_CHARS: usize = 2_000;

    /// Attempts on invalid JSON. Exactly one retry.
    pub const MAX_ATTEMPTS: usize = 2;
}
