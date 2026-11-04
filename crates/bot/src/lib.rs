//! Deciding what the bot should do with an incoming update, and what to say.
//!
//! Everything here is pure: no network, no clock, no database. The Telegram
//! polling loop in [`transport`](crate::transport) owns all I/O, and the routes
//! in [`deadlines`](crate::deadlines) own the query. That split is deliberate --
//! the security-relevant decisions (is this user allowed, is this URL safe to
//! fetch, what does the verdict say) are the decisions worth unit-testing, and
//! they are testable without a bot token or a live Telegram connection.

pub mod deadlines;
pub mod transport;

use career_os_trust::{AnalyzeResponse, Verdict};

/// Who may talk to the bot.
///
/// The default is **closed**: with no allowlist configured, nobody is allowed.
/// An open-by-default bot with a working trust analyzer is an unauthenticated
/// endpoint that will fetch URLs an attacker chooses, so "no allowlist" means
/// "nobody", not "everybody".
#[derive(Debug, Clone, Default)]
pub struct Allowlist {
    ids: Vec<i64>,
    configured: bool,
}

impl Allowlist {
    /// Build from a comma-separated env value.
    ///
    /// An empty or whitespace-only string is treated as *not configured*, which
    /// means closed. That is the safe reading of `TELEGRAM_ALLOWED_USERS=` and it
    /// is also what a user who simply forgot the variable gets.
    pub fn from_env(raw: Option<&str>) -> Self {
        let Some(raw) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
            return Self::default();
        };
        let ids = raw
            .split(',')
            .filter_map(|p| p.trim().parse::<i64>().ok())
            .collect();
        Self {
            ids,
            configured: true,
        }
    }

    pub fn is_configured(&self) -> bool {
        self.configured
    }

    /// Whether this user may use the bot.
    ///
    /// An unconfigured allowlist rejects everyone; a configured one rejects
    /// anyone not on it. There is deliberately no third "allow all" case.
    pub fn permits(&self, user_id: i64) -> bool {
        self.configured && self.ids.contains(&user_id)
    }
}

/// What the bot decided to do with an update.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Nothing to do: a non-text update (a sticker, a contact). Answering these
    /// would be noise.
    Ignore,
    /// The user is not on the allowlist. The bot stays silent *and* does no
    /// work -- critically, it does not fetch the URL an unknown user sent.
    Denied { user_id: i64 },
    /// Reply with the trust verdict for the forwarded text.
    Analyze { text: String, url: Option<String> },
    /// Reply with items closing within the given window.
    Deadlines { days: i64 },
    /// Reply with usage.
    Help,
}

/// Parse one incoming message into an action.
///
/// `text` is Telegram's `text` field, which may be absent for non-text messages.
/// A message that is *only* a URL is still an analysis request: forwarding a job
/// link is the most common way this gets used, and the domain report is the most
/// valuable part of the verdict.
pub fn route(user_id: i64, text: Option<&str>, allow: &Allowlist) -> Action {
    // The allowlist is checked before anything else, including before the text is
    // inspected. An unknown user's message must not influence any work, and
    // parsing it first would create exactly that opportunity.
    if !allow.permits(user_id) {
        return Action::Denied { user_id };
    }

    let Some(raw) = text.map(str::trim).filter(|t| !t.is_empty()) else {
        return Action::Ignore;
    };

    // Commands. Matched on the first whitespace-delimited token, case-insensitively,
    // so `/Help` and `/help@my_bot` both work -- Telegram appends the bot name in
    // groups, and a command that only matches in private chat is a bad command.
    let (head, rest) = match raw.split_once(char::is_whitespace) {
        Some((h, r)) => (h, r.trim()),
        None => (raw, ""),
    };
    let cmd = head.trim_start_matches('/').split('@').next().unwrap_or("");

    match cmd.to_ascii_lowercase().as_str() {
        "help" | "start" => return Action::Help,
        "deadlines" => {
            // `/deadlines 14` overrides the default window. Parsed defensively:
            // a non-numeric or absurd argument falls back to the default rather
            // than erroring at a user.
            let days = rest
                .split_whitespace()
                .next()
                .and_then(|d| d.parse::<i64>().ok())
                .filter(|d| (1..=MAX_DEADLINE_DAYS).contains(d))
                .unwrap_or(DEFAULT_DEADLINE_DAYS);
            return Action::Deadlines { days };
        }
        _ => {}
    }

    let urls = extract_urls(raw);
    let text_without_urls = strip_urls(raw);
    Action::Analyze {
        // If the message was only a link, the remaining text is empty and the
        // domain report carries the whole verdict. Passing an empty message is
        // fine: the rules simply have nothing to match on the content side.
        text: text_without_urls,
        url: urls.into_iter().next(),
    }
}

/// Default window for `/deadlines`.
pub const DEFAULT_DEADLINE_DAYS: i64 = 7;

/// Upper bound on any user-supplied window, so `/deadlines 99999` cannot ask the
/// server to render an unbounded list.
pub const MAX_DEADLINE_DAYS: i64 = 90;

/// Find the first http(s) URL in a message.
///
/// Only `http` and `https` are recognised. A `javascript:`, `file:`, or `data:`
/// URL is not a job posting and must never be handed to the domain inspector --
/// and the trust crate's SSRF guard is the backstop, not the reason this is
/// filtered here.
pub fn extract_urls(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(pos) = rest.find("http") {
        let tail = &rest[pos..];
        // Stop at the first character that cannot be part of a URL, so trailing
        // punctuation from prose ("apply at https://x.com/ now") is excluded.
        let end = tail
            .find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '\'' | ')' | ']'))
            .unwrap_or(tail.len());
        let candidate = &tail[..end];
        let candidate = candidate.trim_end_matches(['.', ',', ';', ':', '!', '?']);
        if (candidate.starts_with("http://") || candidate.starts_with("https://"))
            && candidate.len() <= 2048
            && !out.iter().any(|u| u == candidate)
        {
            out.push(candidate.to_string());
        }
        rest = &tail[end.min(tail.len())..];
        if end >= tail.len() {
            break;
        }
    }
    out
}

fn strip_urls(text: &str) -> String {
    extract_urls(text)
        .iter()
        .fold(text.to_string(), |acc, u| acc.replace(u.as_str(), " "))
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Render a verdict as the reply text.
///
/// The reasons are the point. A bare "SCAM" is not actionable, so each fired
/// rule is listed with its weight -- which is the same evidence trail the web UI
/// shows, so a verdict learned here transfers.
pub fn format_verdict(resp: &AnalyzeResponse) -> String {
    let mut out = String::new();
    let icon = match resp.verdict {
        Verdict::Scam => "🚨 Scam",
        Verdict::Suspicious => "⚠️ Suspicious",
        Verdict::Cautious => "🔎 Cautious",
        Verdict::Safe => "✅ Looks legitimate",
    };
    out.push_str(&format!("{icon} (score {}/100)\n", resp.score));

    if resp.domain_incomplete {
        out.push_str("\n_i couldn't check the website, so this is content-only._\n");
    }
    if let Some(d) = &resp.domain {
        let mut facts = vec![format!("registered {} days ago", d.age_days.unwrap_or(-1))];
        match d.has_dmarc {
            Some(false) => facts.push("no DMARC".into()),
            None => facts.push("DMARC not checked".into()),
            Some(true) => {}
        }
        if !d.cert_valid {
            facts.push("invalid certificate".into());
        }
        out.push_str(&format!(
            "\n_domain_ `{}` — {}\n",
            d.domain,
            facts.join(", ")
        ));
    }

    if resp.reasons.is_empty() {
        out.push_str("\nNo rules fired.");
    } else {
        out.push_str("\n_Why:_\n");
        for r in resp.reasons.iter().take(8) {
            out.push_str(&format!("• {} (+{})\n", r.detail, r.weight));
        }
        if resp.reasons.len() > 8 {
            out.push_str(&format!("…and {} more\n", resp.reasons.len() - 8));
        }
    }

    if !resp.explanation.is_empty() {
        out.push_str(&format!("\n{}\n", resp.explanation));
    }
    out.push_str("\nNot saved. Forward it with a caption to add context, or check the app.");
    out
}

pub fn help_text() -> String {
    [
        "*Career OS bot*\n",
        "\n",
        "Forward me a job message or paste a link and I'll run the same scam checks the app uses.\n",
        "\n",
        "*Commands*\n",
        "/deadlines — items closing in the next 7 days (`/deadlines 30` for another window)\n",
        "/help — this message\n",
        "\n",
        "_Your verdict is never stored unless you explicitly save it in the app._",
    ]
    .concat()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn allow(ids: &[i64]) -> Allowlist {
        Allowlist::from_env(Some(
            &ids.iter()
                .map(|i| i.to_string())
                .collect::<Vec<_>>()
                .join(","),
        ))
    }

    /// The security default: an unconfigured allowlist must reject everyone.
    /// An open-by-default bot here is an unauthenticated URL fetcher.
    #[test]
    fn an_unconfigured_allowlist_permits_nobody() {
        for raw in [None, Some(""), Some("   ")] {
            let a = Allowlist::from_env(raw);
            assert!(!a.is_configured());
            assert!(!a.permits(42), "raw={raw:?} must not permit anyone");
        }
    }

    #[test]
    fn an_allowlist_permits_only_listed_users() {
        let a = allow(&[111, 222]);
        assert!(a.permits(111));
        assert!(!a.permits(333), "an unlisted user must be refused");
        assert!(!a.permits(-111), "sign must not be normalised away");
    }

    /// A denied user must produce no work at all -- and specifically must not
    /// have their URL extracted, because that is the only part that triggers a
    /// network fetch.
    #[test]
    fn a_denied_user_is_refused_before_their_message_is_interpreted() {
        let a = allow(&[111]);
        let action = route(333, Some("check https://evil.example"), &a);
        assert_eq!(action, Action::Denied { user_id: 333 });
        // Not merely "ignored": there must be no URL anywhere in the decision.
        assert!(!format!("{action:?}").contains("evil.example"));
    }

    #[test]
    fn a_permitted_user_gets_a_verdict_for_a_forwarded_message() {
        let a = allow(&[111]);
        let action = route(
            111,
            Some("Pay the registration fee of Rs 999 to confirm https://job.example/apply"),
            &a,
        );
        match action {
            Action::Analyze { text, url } => {
                assert_eq!(url.as_deref(), Some("https://job.example/apply"));
                assert!(text.contains("registration fee"));
                assert!(
                    !text.contains("http"),
                    "the URL must be stripped from the prose"
                );
            }
            other => panic!("expected Analyze, got {other:?}"),
        }
    }

    #[test]
    fn commands_are_recognised_in_groups_where_telegram_appends_the_bot_name() {
        let a = allow(&[111]);
        assert_eq!(route(111, Some("/help"), &a), Action::Help);
        assert_eq!(route(111, Some("/start"), &a), Action::Help);
        assert_eq!(route(111, Some("/Help@career_os_bot"), &a), Action::Help);
        assert_eq!(
            route(111, Some("  /DEADLINES  "), &a),
            Action::Deadlines { days: 7 }
        );
    }

    /// An absurd window must be clamped, not honoured: `/deadlines 99999` asking
    /// for an unbounded list is a denial-of-service lever.
    #[test]
    fn a_deadline_window_is_bounded_and_defaults_when_nonsense() {
        let a = allow(&[111]);
        assert_eq!(
            route(111, Some("/deadlines 30"), &a),
            Action::Deadlines { days: 30 }
        );
        assert_eq!(
            route(111, Some("/deadlines 99999"), &a),
            Action::Deadlines { days: 7 }
        );
        assert_eq!(
            route(111, Some("/deadlines -5"), &a),
            Action::Deadlines { days: 7 }
        );
        assert_eq!(
            route(111, Some("/deadlines banana"), &a),
            Action::Deadlines { days: 7 }
        );
        assert_eq!(
            route(111, Some("/deadlines 91"), &a),
            Action::Deadlines { days: 7 }
        );
    }

    #[test]
    fn non_text_updates_are_ignored_rather_than_answered() {
        let a = allow(&[111]);
        assert_eq!(route(111, None, &a), Action::Ignore);
        assert_eq!(route(111, Some("   "), &a), Action::Ignore);
    }

    /// A URL forwarded with no caption is the common case, and must still be
    /// analysed -- on the domain side, which is where the signal usually is.
    #[test]
    fn a_bare_link_is_still_an_analysis_request() {
        let a = allow(&[111]);
        match route(111, Some("https://totally-legit-offer.example/apply"), &a) {
            Action::Analyze { text, url } => {
                assert_eq!(
                    url.as_deref(),
                    Some("https://totally-legit-offer.example/apply")
                );
                assert_eq!(text, "");
            }
            other => panic!("expected Analyze, got {other:?}"),
        }
    }

    /// Only http(s) may reach the domain inspector. The trust crate's SSRF guard
    /// is the backstop; this is the first line, and it is the one that keeps
    /// `file:` and `data:` out of the request entirely.
    #[test]
    fn only_http_urls_are_recognised() {
        assert_eq!(extract_urls("see file:///etc/passwd"), Vec::<String>::new());
        assert_eq!(
            extract_urls("data:text/html,<script>"),
            Vec::<String>::new()
        );
        assert_eq!(
            extract_urls("javascript:alert(1)"),
            Vec::<String>::new(),
            "no http prefix, so not a URL"
        );
        assert_eq!(extract_urls("http://ok.example"), vec!["http://ok.example"]);
    }

    #[test]
    fn trailing_prose_punctuation_is_not_part_of_the_url() {
        assert_eq!(
            extract_urls("apply now at https://job.example/apply."),
            vec!["https://job.example/apply"]
        );
        assert_eq!(
            extract_urls("(see https://job.example/x)"),
            vec!["https://job.example/x"]
        );
    }

    #[test]
    fn the_first_url_is_used_and_duplicates_collapse() {
        let u = extract_urls("https://a.example and https://a.example and https://b.example");
        assert_eq!(u, vec!["https://a.example", "https://b.example"]);
    }

    #[test]
    fn a_verdict_reply_lists_its_reasons() {
        let resp = career_os_trust::score(&career_os_trust::AnalyzeRequest {
            message: "Pay the registration fee of Rs 999 to confirm your seat. Urgent.".into(),
            url: None,
            sender_email: None,
            company: None,
            known_companies: vec![],
        });
        let text = format_verdict(&resp);
        assert!(text.contains("score"), "{text}");
        assert!(text.contains("• "), "reasons must be itemised: {text}");
    }

    #[test]
    fn help_text_mentions_every_command_the_bot_answers() {
        let h = help_text();
        assert!(h.contains("/deadlines"));
        assert!(h.contains("/help"));
    }
}
