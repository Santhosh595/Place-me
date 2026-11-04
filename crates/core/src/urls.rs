//! URL canonicalization (F-36).
//!
//! Dedupe depends entirely on this being stable, so the rules are explicit and
//! deliberately conservative: when in doubt we keep more of the URL rather than
//! risk two genuinely different pages collapsing into one.
//!
//! What gets stripped:
//!  - scheme (http and https are the same page)
//!  - `www.` prefix
//!  - default ports
//!  - tracking parameters (`utm_*`, `ref`, `source`, `fbclid`, `gclid`, ...)
//!  - trailing slash (but **not** for the bare root, where `/` is the page)
//!  - fragment (never sent to the server, never identifies a distinct page)
//!
//! What is deliberately **kept**, because dropping it merges different pages:
//!  - the path, including case
//!  - non-tracking query parameters
//!  - trailing slashes on non-root paths that the site itself treats as
//!    distinct are preserved after the above stripping

use std::collections::BTreeMap;

/// Query parameters that never identify a distinct page.
const TRACKING_PARAMS: &[&str] = &[
    "fbclid",
    "gclid",
    "gbraid",
    "wbraid",
    "msclkid",
    "mc_cid",
    "mc_eid",
    "igshid",
    "ref",
    "referrer",
    "source",
    "src",
    "via",
    "trk",
    "trkCampaign",
];

/// Whether a query key is tracking noise rather than content.
fn is_tracking(key: &str) -> bool {
    let k = key.to_ascii_lowercase();
    k.starts_with("utm_") || TRACKING_PARAMS.iter().any(|t| t.eq_ignore_ascii_case(&k))
}

/// Canonicalizes a URL for dedupe purposes.
///
/// Never fails: a string that cannot be parsed as a URL is returned lowercased
/// and trimmed, because a garbage URL still needs to round-trip through the
/// rejects table rather than panic a connector.
pub fn canonicalize(input: &str) -> String {
    let raw: &str = &strip_credentials(input.trim());
    if raw.is_empty() {
        return String::new();
    }

    // An opaque scheme (`mailto:`, `tel:`, `javascript:`, ...) is not an
    // authority and not a page, so it is returned whole rather than being folded
    // into an `https://host/...` shape. `://` is the usual marker but not the
    // only one, and mistaking `mailto:a@b.com` for a schemeless host is how a
    // credential-looking `@` ends up stripping half the address.
    if let Some(scheme) = opaque_scheme(raw) {
        let body = strip_fragment(&raw[scheme.len() + 1..]);
        return format!("{}:{}", scheme, body.to_ascii_lowercase());
    }

    let (found_scheme, rest) = match raw.split_once("://") {
        Some((s, r)) => (s.to_ascii_lowercase(), r.to_string()),
        None => (String::new(), raw.to_string()),
    };

    // Only http/https are canonicalized. `http` and `https` are folded together
    // deliberately: most sites serve the same listing on both, and two keys for
    // one page means the user sees every opportunity twice. The canonical form
    // normalizes to `https`.
    //
    // Any other scheme (mailto:, javascript:, tel:) is not a page; it is
    // lowercased and returned whole so it still groups consistently.
    let scheme = match found_scheme.as_str() {
        "" | "http" | "https" => "https",
        other => {
            let body = strip_fragment(&rest);
            return format!("{}:{}", other, body.to_ascii_lowercase());
        }
    };

    let authority_and_path = strip_fragment(&rest);

    let (authority, path_and_query) = match authority_and_path.find('/') {
        Some(idx) => (&authority_and_path[..idx], &authority_and_path[idx..]),
        None => (authority_and_path, ""),
    };

    let (path, query) = match path_and_query.split_once('?') {
        Some((p, q)) => (p, Some(q)),
        None => (path_and_query, None),
    };

    let authority = canonical_authority(authority);
    let path = canonical_path(path);
    let query = query.map(canonical_query_string).filter(|q| !q.is_empty());

    match query {
        Some(q) => format!("{scheme}://{authority}{path}?{q}"),
        None => format!("{scheme}://{authority}{path}"),
    }
}

/// Everything before the `#`. A fragment is a client-side anchor: it is never
/// sent to a server and never identifies a distinct page.
fn strip_fragment(input: &str) -> &str {
    input.split('#').next().unwrap_or(input)
}

/// Removes a `user:password@` prefix from a URL.
///
/// Returns the input unchanged when there is no userinfo. One allocation, which
/// is fine: canonicalization runs once per ingested item, not on a request path.
///
/// The `@` only counts as userinfo when it precedes the first `/`, `?` or `#`;
/// otherwise `mailto:a@b.com` would lose its entire body. This is a pre-pass on
/// purpose: an `@` inside the authority cannot be told apart from one inside the
/// path or query until the scheme has been split off.
fn strip_credentials(input: &str) -> String {
    match input.split_once("://") {
        Some((scheme, rest)) => match strip_at_boundary(rest) {
            Some(tail) => format!("{scheme}://{tail}"),
            None => input.to_string(),
        },
        None => {
            // `mailto:a@b.com`, `tel:+123`, `news:comp.lang` and friends are
            // opaque schemes, not authority+path: their `@` is part of the body
            // and must survive. A leading `<scheme>:` before the first `/`
            // distinguishes them from a schemeless `user@host` authority.
            if let Some(colon) = input.find(':') {
                let scheme_candidate = &input[..colon];
                let looks_like_a_scheme = !scheme_candidate.is_empty()
                    && !scheme_candidate.contains('/')
                    && scheme_candidate
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
                if looks_like_a_scheme {
                    return input.to_string();
                }
            }

            match strip_at_boundary(input) {
                Some(tail) => tail.to_string(),
                None => input.to_string(),
            }
        }
    }
}

/// The opaque scheme of a URL, if it has one.
///
/// An opaque scheme is a letter-led prefix followed by `:` with no `//` and no
/// `/` before it, and the set below is the closed list of ones that can reach
/// `canonicalize` in practice. Restricting it to a known set is deliberate: a
/// bare `example.com:8080/x` also matches the general shape but is a host and
/// port, not a scheme, and guessing would corrupt it.
fn opaque_scheme(input: &str) -> Option<&str> {
    let colon = input.find(':')?;
    let candidate = &input[..colon];
    if candidate.is_empty() || candidate.contains('/') {
        return None;
    }
    if !candidate
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    {
        return None;
    }
    const OPAQUE: &[&str] = &[
        "mailto",
        "tel",
        "sms",
        "javascript",
        "data",
        "file",
        "magnet",
        "bitcoin",
        "news",
        "urn",
        "ssh",
        "ftp",
        "webcal",
    ];
    OPAQUE
        .iter()
        .find(|s| s.eq_ignore_ascii_case(candidate))
        .copied()
}

/// Drops everything up to and including an `@` that sits inside the authority,
/// returning `None` when the `@` is in the path or query instead.
///
/// The delimiter search deliberately excludes `@`: the boundary is the first
/// `/`, `?` or `#` *after* the credential, and including `@` would make the
/// boundary land on the `@` itself and eat the hostname.
fn strip_at_boundary(input: &str) -> Option<&str> {
    let at = input.find('@')?;
    let host_start = at + 1;
    let end_of_authority = input[host_start..]
        .find(['/', '?', '#'])
        .map(|off| host_start + off)
        .unwrap_or(input.len());
    // A host has to remain: `user@` or `@/` leaves nothing but delimiters.
    if end_of_authority > host_start {
        Some(&input[host_start..])
    } else {
        None
    }
}

/// Splits an authority into host and port, understanding bracketed IPv6
/// literals.
///
/// Naive `rsplit_once(':')` handles `[::1]:8080` correctly but turns a bare
/// `[::1]` into host `[:` and port `:1]` — which is how an IPv6 loopback URL
/// slips past an SSRF guard that only inspects the host string.
fn split_host_port(authority: &str) -> (String, Option<String>) {
    if authority.starts_with('[') {
        return match authority.split_once(']') {
            // The host keeps its closing bracket so the caller sees a valid IPv6
            // literal, and the colon after it is unambiguously the port
            // separator rather than part of the address.
            Some((host, after)) => match after.strip_prefix(':') {
                Some(port) if !port.is_empty() => (format!("{host}]"), Some(port.to_string())),
                _ => (authority.to_string(), None),
            },
            None => (authority.to_string(), None),
        };
    }

    match authority.rsplit_once(':') {
        Some((h, p)) if !p.is_empty() && !h.is_empty() => (h.to_string(), Some(p.to_string())),
        _ => (authority.to_string(), None),
    }
}

fn canonical_authority(authority: &str) -> String {
    let authority = authority.to_ascii_lowercase();

    // Drop credentials if a feed ever includes them — they must never reach a
    // dedupe key or a log line.
    let host_and_port = match authority.rsplit_once('@') {
        Some((_, host)) => host.to_string(),
        None => authority,
    };

    let (host, port) = split_host_port(&host_and_port);

    // `www.` is only stripped from DNS names, never from an IPv6 literal.
    let host = if host.starts_with('[') {
        host
    } else {
        host.strip_prefix("www.").unwrap_or(&host).to_string()
    };

    match port.as_deref() {
        // Both default ports drop, and the scheme has already been folded to
        // https, so neither is ever re-emitted.
        Some("80") | Some("443") | None => host,
        Some(p) => format!("{host}:{p}"),
    }
}

fn canonical_path(path: &str) -> String {
    if path.is_empty() {
        // Bare host: canonicalize to `/` so `example.com` and `example.com/`
        // are the same key.
        return "/".to_string();
    }
    // Collapse a trailing slash on a non-root path.
    if path.len() > 1 {
        path.trim_end_matches('/').to_string()
    } else {
        path.to_string()
    }
}

/// Rebuilds a query string with tracking params removed and the rest sorted, so
/// `?b=2&a=1` and `?a=1&b=2` produce the same key.
fn canonical_query_string(query: &str) -> String {
    let mut kept: BTreeMap<String, String> = BTreeMap::new();

    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (k, v) = match pair.split_once('=') {
            Some((k, v)) => (k, v),
            None => (pair, ""),
        };
        if is_tracking(k) {
            continue;
        }
        kept.insert(k.to_string(), v.to_string());
    }

    kept.into_iter()
        .map(|(k, v)| if v.is_empty() { k } else { format!("{k}={v}") })
        .collect::<Vec<_>>()
        .join("&")
}

/// Whether a URL is safe to fetch (SSRF guard, F-47, Section 11).
///
/// This is a *syntactic* first pass: it rejects obvious non-HTTP schemes,
/// credentials in the URL, and hosts that are literally a loopback/link-local
/// name or address. The real protection is re-checking the resolved IP after
/// redirects in `career-os-connectors`; DNS rebinding cannot be defeated by
/// string inspection alone, so this function is explicitly not sufficient on
/// its own.
pub fn is_obviously_unsafe_url(input: &str) -> bool {
    let raw = input.trim().to_ascii_lowercase();

    if !raw.starts_with("http://") && !raw.starts_with("https://") {
        return true;
    }

    let rest = &raw[raw.find("://").map(|i| i + 3).unwrap_or(0)..];
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");

    if authority.contains('@') {
        return true;
    }

    let (host, _) = split_host_port(authority);
    // Brackets are IPv6 syntax, not part of the address.
    let bare = host
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_string();

    // Literal addresses that must never be reachable.
    if bare == "localhost"
        || bare.ends_with(".localhost")
        || bare.ends_with(".local")
        || bare.ends_with(".internal")
        || bare == "::1"
        || bare == "::"
        || bare == "0.0.0.0"
        || bare.starts_with("127.")
        || bare.starts_with("10.")
        || bare.starts_with("192.168.")
        || bare.starts_with("169.254.")
        || bare.starts_with("fe80:")
        || bare.starts_with("fc")
        || bare.starts_with("fd")
        // 100.64.0.0/10 carrier-grade NAT, also not public.
        || bare.starts_with("100.64.")
    {
        return true;
    }

    // Cloud metadata endpoints.
    if host == "169.254.169.254" || host == "metadata.google.internal" {
        return true;
    }

    false
}

/// Host portion of a URL, lowercased, for display and grouping.
pub fn host_of(input: &str) -> String {
    let raw = input.trim();
    let rest = match raw.split_once("://") {
        Some((_, r)) => r,
        None => raw,
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let (host, _) = split_host_port(authority);
    let host = host.to_ascii_lowercase();
    if host.starts_with('[') {
        return host;
    }
    host.strip_prefix("www.").unwrap_or(&host).to_string()
}

/// Whether two hosts are the same registrable domain, used to merge sources
/// that publish the same listing on a careers subdomain.
pub fn same_registrable_domain(a: &str, b: &str) -> bool {
    let ha = host_of(a);
    let hb = host_of(b);
    if ha.is_empty() || hb.is_empty() {
        return false;
    }
    ha == hb || ha.ends_with(&format!(".{hb}")) || hb.ends_with(&format!(".{ha}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scheme_is_normalized_to_lowercase() {
        assert_eq!(
            canonicalize("HTTPS://Example.com/x"),
            "https://example.com/x"
        );
    }

    #[test]
    fn http_and_https_collapse_to_one_key() {
        // Both schemes serve the same listing on most sites, and two keys for one
        // page means the user sees the same opportunity twice.
        assert_eq!(
            canonicalize("http://example.com/jobs/1"),
            canonicalize("https://example.com/jobs/1")
        );
    }

    #[test]
    fn missing_scheme_is_assumed_https() {
        assert_eq!(canonicalize("example.com/x"), "https://example.com/x");
    }

    #[test]
    fn www_is_stripped() {
        assert_eq!(
            canonicalize("https://www.example.com/a"),
            "https://example.com/a"
        );
        assert_eq!(
            canonicalize("https://www.example.com/"),
            "https://example.com/"
        );
    }

    #[test]
    fn default_ports_are_dropped() {
        assert_eq!(
            canonicalize("https://example.com:443/a"),
            "https://example.com/a"
        );
        // The scheme folds to https, so an http URL on the default port loses
        // both.
        assert_eq!(
            canonicalize("http://example.com:80/a"),
            "https://example.com/a"
        );
    }

    #[test]
    fn non_default_ports_are_kept() {
        assert_eq!(
            canonicalize("https://example.com:8443/a"),
            "https://example.com:8443/a"
        );
    }

    #[test]
    fn fragments_are_dropped() {
        assert_eq!(
            canonicalize("https://example.com/a#section"),
            "https://example.com/a"
        );
    }

    #[test]
    fn tracking_params_are_dropped_and_order_normalized() {
        assert_eq!(
            canonicalize("https://example.com/a?utm_source=x&b=2&a=1&fbclid=zz"),
            "https://example.com/a?a=1&b=2"
        );
    }

    #[test]
    fn trailing_slash_is_normalized_except_at_root() {
        assert_eq!(
            canonicalize("https://example.com/a/"),
            "https://example.com/a"
        );
        assert_eq!(canonicalize("https://example.com"), "https://example.com/");
    }

    #[test]
    fn path_case_is_preserved() {
        // Distinct pages on case-sensitive servers.
        assert_ne!(
            canonicalize("https://example.com/Apply"),
            canonicalize("https://example.com/apply")
        );
    }

    #[test]
    fn credentials_are_stripped() {
        assert_eq!(
            canonicalize("https://user:pass@example.com/a"),
            "https://example.com/a"
        );
    }

    #[test]
    fn non_http_schemes_survive_without_a_host_split() {
        // A `mailto:` is not a page; it is kept whole and lowercased so it still
        // groups consistently rather than being mangled into a fake host.
        assert_eq!(canonicalize("mailto:a@b.com"), "mailto:a@b.com");
        assert_eq!(canonicalize("JavaScript:void(0)"), "javascript:void(0)");
    }

    #[test]
    fn ipv6_hosts_are_parsed_not_mangled() {
        assert_eq!(
            canonicalize("http://[::1]:8080/x"),
            "https://[::1]:8080/x",
            "the bracketed literal and its port both survive"
        );
        assert!(is_obviously_unsafe_url("http://[::1]:8080/x"));
        assert!(is_obviously_unsafe_url("http://[fd00::1]/x"));
        assert_eq!(host_of("http://[::1]:8080/x"), "[::1]");
    }

    #[test]
    fn the_obvious_variants_of_one_url_collapse_to_one_key() {
        let variants = [
            "https://www.example.com/jobs/123/?utm_source=newsletter",
            "http://example.com/jobs/123",
            "https://example.com:443/jobs/123#top",
            "https://EXAMPLE.com/jobs/123",
        ];
        let keys: Vec<String> = variants.iter().map(|v| canonicalize(v)).collect();
        for k in &keys {
            assert_eq!(k, &keys[0], "{k} should equal {}", keys[0]);
        }
    }

    #[test]
    fn genuinely_different_urls_do_not_collapse() {
        assert_ne!(
            canonicalize("https://example.com/jobs/123"),
            canonicalize("https://example.com/jobs/124")
        );
        assert_ne!(
            canonicalize("https://example.com/jobs/123"),
            canonicalize("https://other.com/jobs/123")
        );
    }

    #[test]
    fn loopback_and_private_ranges_are_rejected() {
        for bad in [
            "http://localhost/x",
            "http://127.0.0.1:8080/x",
            "http://10.0.0.5/x",
            "http://192.168.1.1/x",
            "http://169.254.169.254/latest/meta-data/",
            "http://[::1]/x",
            "http://metadata.google.internal/x",
            "file:///etc/passwd",
            "http://user:pass@evil.example/x",
        ] {
            assert!(is_obviously_unsafe_url(bad), "{bad} should be rejected");
        }
    }

    #[test]
    fn public_urls_pass_the_ssrf_prescreen() {
        for ok in [
            "https://github.com/SimplifyJobs/Summer2026-Internships",
            "https://boards.greenhouse.io/acme/jobs/1",
            "https://example.com:8443/x",
        ] {
            assert!(!is_obviously_unsafe_url(ok), "{ok} should be allowed");
        }
    }

    #[test]
    fn host_extraction_strips_www_and_ports() {
        assert_eq!(host_of("https://www.Example.com:443/x"), "example.com");
        assert_eq!(host_of("example.com/x"), "example.com");
    }

    #[test]
    fn subdomain_matching_is_symmetric() {
        assert!(same_registrable_domain(
            "https://careers.example.com/x",
            "https://example.com/y"
        ));
        assert!(same_registrable_domain(
            "https://example.com/y",
            "https://careers.example.com/x"
        ));
        assert!(!same_registrable_domain(
            "https://example.com/",
            "https://notexample.com/"
        ));
    }
}
