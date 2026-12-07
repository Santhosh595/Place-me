//! Shared robots.txt fetching, parsing and evaluation.
//!
//! Why this is its own module and not a helper inside each connector: a robots
//! check that is re-implemented per connector is a robots check that will be
//! correct in one connector and missing in another, and the failure mode is silent
//! — the connector just keeps working while violating the site's terms.
//!
//! The implementation is deliberately conservative in one direction only: when the
//! rules are *ambiguous or unfetchable*, we allow. That is a deliberate trade, and
//! it is documented below, because the alternative (fail closed) would mean a
//! robots.txt timeout silently disables every connector.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::Mutex;

use place_me_core::traits::Ctx;

/// How long to wait for robots.txt itself.
const ROBOTS_TIMEOUT: Duration = Duration::from_secs(10);

/// Cached per origin, keyed `scheme://host:port`.
///
/// robots.txt is fetched once per process and reused. Re-fetching it on every poll
/// would multiply our request rate against the site for no informational gain, which
/// is the opposite of what a polite client does.
#[derive(Clone, Debug, Default)]
pub struct RobotsCache {
    map: Arc<Mutex<HashMap<String, Arc<Rules>>>>,
}

impl RobotsCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether `url` may be fetched by us.
    ///
    /// Checks the most specific matching `User-agent` group first, exactly as the
    /// robots exclusion protocol specifies, and falls back to `*`.
    pub async fn allowed(&self, _ctx: &Ctx, url: &str) -> bool {
        let Ok(parsed) = url::Url::parse(url) else {
            // An unparseable URL is not a robots question; the HTTP layer's SSRF
            // guard already refuses these.
            return true;
        };
        let origin = format!(
            "{}://{}:{}",
            parsed.scheme(),
            parsed.host_str().unwrap_or_default(),
            parsed.port_or_known_default().unwrap_or(0)
        );

        // Register once per origin.
        let rules = {
            let mut guard = self.map.lock().await;
            match guard.get(&origin) {
                Some(r) => Arc::clone(r),
                None => {
                    let fetched = Arc::new(fetch_rules(&origin).await);
                    guard.insert(origin.clone(), Arc::clone(&fetched));
                    fetched
                }
            }
        };

        rules.allows(&parsed)
    }
}

/// The parsed rule set for one origin.
#[derive(Debug, Default, Clone)]
pub struct Rules {
    /// Per-agent groups. An empty vec means "no rules", i.e. everything is allowed.
    groups: Vec<Group>,
    /// Sitemaps, recorded for diagnostics. Not fetched: a connector that wanted
    /// one would be a crawler, not a feed reader.
    pub sitemaps: Vec<String>,
}

#[derive(Debug, Default, Clone)]
struct Group {
    agents: Vec<String>,
    rules: Vec<Directive>,
}

#[derive(Debug, Clone)]
enum Directive {
    Allow(String),
    Disallow(String),
}

impl Rules {
    fn allows(&self, url: &url::Url) -> bool {
        self.allows_agent(url, "place-me")
    }

    /// Whether `agent` may fetch `url`.
    ///
    /// Split out from [`Rules::allows`] so a test can check another agent's group
    /// without a live network fetch, and so the agent name is decided in one place.
    pub fn allows_agent(&self, url: &url::Url, agent: &str) -> bool {
        let Some(group) = self.group_for(agent) else {
            return true;
        };

        // The specification matches against the path *and* the query string.
        // Dropping the query makes `Disallow: /*?*` unmatchable, which is precisely
        // the rule that stops us crawling a site's search URLs -- so this is a
        // correctness bug, not a style preference.
        let mut target = url.path().to_string();
        if let Some(q) = url.query() {
            target.push('?');
            target.push_str(q);
        }
        // Longest-match wins, and Allow beats Disallow on a tie. This is the
        // standard rule and the reason `Disallow: /` plus `Allow: /hackathons/`
        // works the way a site owner intends.
        let mut best: Option<(usize, bool)> = None;
        for d in &group.rules {
            let (pattern, allow) = match d {
                Directive::Allow(p) => (p, true),
                Directive::Disallow(p) => (p, false),
            };
            if matches_path(&target, pattern) {
                let len = pattern.len();
                let better = match best {
                    None => true,
                    Some((best_len, best_allow)) => {
                        len > best_len || (len == best_len && allow && !best_allow)
                    }
                };
                if better {
                    best = Some((len, allow));
                }
            }
        }

        // An empty `Disallow:` means allow everything. Handled by the parser, which
        // drops empty patterns; reaching here with no match means allowed.
        best.map(|(_, allow)| allow).unwrap_or(true)
    }

    fn group_for(&self, agent: &str) -> Option<&Group> {
        let agent = agent.to_ascii_lowercase();
        // Exact (case-insensitive) agent match wins over the `*` group.
        self.groups
            .iter()
            .find(|g| g.agents.iter().any(|a| a == &agent))
            .or_else(|| {
                self.groups
                    .iter()
                    .find(|g| g.agents.iter().any(|a| a == "*"))
            })
    }
}

/// Match a robots path pattern.
///
/// Supports the two wildcards the specification defines: `*` (any run of characters)
/// and `$` (end of path). Enough for real-world robots files; anything richer would
/// be guesswork.
fn matches_path(path: &str, pattern: &str) -> bool {
    if pattern.is_empty() {
        return false;
    }
    let anchored_end = pattern.ends_with('$');
    let pat = if anchored_end {
        &pattern[..pattern.len() - 1]
    } else {
        pattern
    };

    // Simple glob match with backtracking on `*`.
    fn glob(p: &[u8], s: &[u8]) -> bool {
        if p.is_empty() {
            return s.is_empty();
        }
        if p[0] == b'*' {
            for i in 0..=s.len() {
                if glob(&p[1..], &s[i..]) {
                    return true;
                }
            }
            return false;
        }
        if !s.is_empty() && p[0] == s[0] {
            return glob(&p[1..], &s[1..]);
        }
        false
    }

    // An unanchored pattern is a PREFIX match: `Disallow: /api/` must block
    // `/api/v1/x` without matching `/apixyz`. `$` anchors the end instead.
    if anchored_end {
        glob(pat.as_bytes(), path.as_bytes())
    } else {
        path.as_bytes().starts_with(pat.as_bytes()) || glob(pat.as_bytes(), path.as_bytes())
    }
}

/// Fetch and parse `<origin>/robots.txt`.
///
/// A 404 means "no restrictions" per the specification, which is a `Rules` with no
/// groups. Any other failure also yields permissive rules, and logs — see the module
/// docs for why failing closed would be worse.
async fn fetch_rules(origin: &str) -> Rules {
    let url = format!("{origin}/robots.txt");

    // Safe resolver: the origin comes from a user-configured source URL, so a
    // private/loopback target must be refused at resolve time, not just
    // textually. A refusal lands in the Err arm below and yields permissive
    // rules — same as any other unfetchable robots.txt.
    let client = match place_me_trust::ssrf::client_builder()
        .timeout(ROBOTS_TIMEOUT)
        .user_agent(concat!(
            "place-me/",
            env!("CARGO_PKG_VERSION"),
            " (personal job tracker)"
        ))
        .build()
    {
        Ok(c) => c,
        Err(e) => {
            tracing::warn!(error = %e, "could not build a robots client; allowing");
            return Rules::default();
        }
    };

    match client.get(&url).send().await {
        Ok(resp) if resp.status() == reqwest::StatusCode::NOT_FOUND => {
            tracing::debug!(origin, "no robots.txt; treating as unrestricted");
            Rules::default()
        }
        Ok(resp) if resp.status().is_success() => match resp.text().await {
            Ok(body) => parse(&body),
            Err(e) => {
                tracing::warn!(origin, error = %e, "robots.txt unreadable; allowing");
                Rules::default()
            }
        },
        Ok(resp) => {
            tracing::warn!(origin, status = %resp.status(), "robots.txt fetch failed; allowing");
            Rules::default()
        }
        Err(e) => {
            tracing::warn!(origin, error = %e, "robots.txt unreachable; allowing");
            Rules::default()
        }
    }
}

/// Parse a robots.txt body.
///
/// Deliberately tolerant: real files contain comment styles, blank lines, repeated
/// `User-agent` lines that group several agents, and stray punctuation. A parser
/// that rejects a file makes us permissive by accident; one that accepts garbage just
/// ignores the garbage.
pub fn parse(body: &str) -> Rules {
    let mut groups: Vec<Group> = Vec::new();
    let mut sitemaps = Vec::new();
    // `User-agent` lines that follow each other (with no rule between) all belong to
    // the same group, which is how one group can serve several agents.
    let mut pending_agents: Vec<String> = Vec::new();

    for raw in body.lines() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let Some((field, value)) = line.split_once(':') else {
            continue;
        };
        let field = field.trim().to_ascii_lowercase();
        let value = value.trim();

        match field.as_str() {
            "user-agent" => {
                let a = value.to_ascii_lowercase();
                if !a.is_empty() {
                    pending_agents.push(a);
                }
            }
            "allow" | "disallow" => {
                // The first rule after a run of User-agent lines opens the group.
                if !pending_agents.is_empty() {
                    groups.push(Group {
                        agents: std::mem::take(&mut pending_agents),
                        rules: Vec::new(),
                    });
                }
                // An empty Disallow means "allow everything" and carries no
                // restriction, so it is dropped rather than stored as a pattern that
                // would match nothing anyway.
                if value.is_empty() {
                    continue;
                }
                if let Some(g) = groups.last_mut() {
                    g.rules.push(if field == "allow" {
                        Directive::Allow(value.to_string())
                    } else {
                        Directive::Disallow(value.to_string())
                    });
                }
            }
            "sitemap" => sitemaps.push(value.to_string()),
            _ => {}
        }
    }

    // `Crawl-delay` is parsed but not stored: we are not a bulk crawler, and a
    // one-request-per-poll connector does not need it. Recognised so it does not
    // confuse the group boundaries above.
    Rules { groups, sitemaps }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_group_allows_everything() {
        let r = parse("User-agent: SomeOtherBot\nDisallow: /\n");
        let u = url::Url::parse("https://x.test/anything").unwrap();
        assert!(r.allows(&u), "a non-matching agent is unrestricted");
    }

    #[test]
    fn disallow_root_blocks_everything_for_the_wildcard_agent() {
        let r = parse("User-agent: *\nDisallow: /\n");
        let u = url::Url::parse("https://x.test/secret").unwrap();
        assert!(!r.allows(&u));
    }

    #[test]
    fn a_more_specific_allow_beats_a_broader_disallow() {
        // This is the Internshala case: broad rules, narrow allowances.
        let r = parse("User-agent: *\nDisallow: /\nAllow: /hackathons/\nAllow: /api/public/*\n");
        assert!(r.allows(&url::Url::parse("https://x.test/hackathons/list").unwrap()));
        assert!(r.allows(&url::Url::parse("https://x.test/api/public/x").unwrap()));
        assert!(!r.allows(&url::Url::parse("https://x.test/private/x").unwrap()));
    }

    #[test]
    fn an_exact_agent_group_wins_over_the_wildcard() {
        let body = "User-agent: *\nDisallow: /\n\nUser-agent: place-me\nDisallow: /nope\n";
        let r = parse(body);
        assert!(r.allows(&url::Url::parse("https://x.test/ok").unwrap()));
        assert!(!r.allows(&url::Url::parse("https://x.test/nope").unwrap()));
    }

    #[test]
    fn several_agents_can_share_one_group() {
        // Two consecutive `User-agent` lines with no rule between them are ONE group,
        // so both named agents are restricted by the single `Disallow: /`.
        let body = "User-agent: GPTBot\nUser-agent: Claude-Web\nDisallow: /\n";
        let r = parse(body);
        let u = url::Url::parse("https://x.test/a").unwrap();
        assert!(!r.allows_agent(&u, "gptbot"), "GPTBot is in the group");
        assert!(
            !r.allows_agent(&u, "claude-web"),
            "Claude-Web shares the group"
        );
        // And an agent nobody named is unaffected, which is the point of grouping.
        assert!(r.allows(&u), "place-me is not named, so it is unrestricted");
    }

    #[test]
    fn an_empty_disallow_is_not_a_restriction() {
        // The single most misparsed line in robots.txt.
        let r = parse("User-agent: *\nDisallow:\n");
        assert!(r.allows(&url::Url::parse("https://x.test/anything").unwrap()));
    }

    #[test]
    fn star_and_dollar_wildcards_are_honoured() {
        let r = parse("User-agent: *\nDisallow: /*.pdf$\nDisallow: /tmp/*/secret\n");
        assert!(!r.allows(&url::Url::parse("https://x.test/a/b.pdf").unwrap()));
        assert!(r.allows(&url::Url::parse("https://x.test/a/b.pdf.html").unwrap()));
        assert!(!r.allows(&url::Url::parse("https://x.test/tmp/x/secret").unwrap()));
        assert!(r.allows(&url::Url::parse("https://x.test/tmp/x/public").unwrap()));
    }

    #[test]
    fn comments_and_blank_lines_do_not_break_grouping() {
        let body = "# leading comment\n\nUser-agent: *   # trailing\nDisallow: /admin\n\n";
        let r = parse(body);
        assert!(!r.allows(&url::Url::parse("https://x.test/admin/x").unwrap()));
        assert!(r.allows(&url::Url::parse("https://x.test/public").unwrap()));
    }

    #[test]
    fn sitemaps_are_collected_but_not_fetched() {
        let r = parse("Sitemap: https://x.test/sitemap.xml\nUser-agent: *\nDisallow:\n");
        assert_eq!(r.sitemaps, vec!["https://x.test/sitemap.xml".to_string()]);
    }

    #[test]
    fn the_real_internshala_rules_permit_the_paths_we_use() {
        // The measured rules from internshala.com/robots.txt. This test exists so a
        // future edit to the matcher cannot silently start blocking or permitting the
        // wrong thing without the suite noticing.
        let body = "User-Agent: *\nDisallow: /*,*\nDisallow: /*?*\nDisallow: /api/\n\
                    Disallow: /internship/details/\nDisallow: /internship/search/\n";
        let r = parse(body);
        // What the connector fetches:
        assert!(r.allows(&url::Url::parse("https://internshala.com/internships/").unwrap()));
        assert!(
            r.allows(&url::Url::parse("https://internshala.com/internship/detail/x/1/").unwrap())
        );
        // What it must never fetch:
        assert!(!r.allows(&url::Url::parse("https://internshala.com/internship/search/").unwrap()));
        assert!(!r.allows(&url::Url::parse("https://internshala.com/api/v1/x").unwrap()));
        assert!(!r.allows(&url::Url::parse("https://internshala.com/internships/?q=rust").unwrap()));
    }
}
