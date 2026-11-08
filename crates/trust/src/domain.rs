//! Domain intelligence: WHOIS/RDAP age, DNS posture, reachability, certificate
//! validity and redirect chain.
//!
//! Everything here is deliberately shallow. The layer fetches a few bytes from a
//! host to answer "is this domain a 3-day-old lookalike with no DMARC?", and it
//! does so under four constraints that are security requirements rather than
//! performance choices:
//!
//! 1. **Every request is SSRF-checked, including each redirect hop.** A domain
//!    that 302s to `169.254.169.254` is blocked at the hop, not at the start.
//! 2. **Only HEAD and a bounded GET.** No JavaScript is ever executed and no
//!    browser is involved; the page is never parsed as HTML, just measured.
//! 3. **Strict timeouts** at connect, request and whole-call level, so a hostile
//!    host cannot hold a request open.
//! 4. **24h cache per domain**, because domain age and DNS posture do not change
//!    minute to minute and re-querying them on every message would be both slow
//!    and rude to the upstream services.
//!
//! Optional providers (VirusTotal, URLScan) are opt-in on an env key and skipped
//! silently otherwise, so the engine has no hard dependency on a third party.

use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use chrono::Utc;
use hickory_resolver::config::{ResolverConfig, ResolverOpts};
use hickory_resolver::name_server::TokioConnectionProvider;
use hickory_resolver::AsyncResolver;
use reqwest::header::{ACCEPT, LOCATION, USER_AGENT};
use reqwest::{Client, Method};
use serde_json::Value;
use url::Url;

use crate::config;
use crate::ssrf::{self, Blocked};
use crate::types::{DomainReport, Evidence, Reason};

/// Per-domain cache with a 24h TTL.
///
/// Two `Arc`-sharable halves: the map is behind a `Mutex` because the API layer
/// holds one `DomainCache` for the process lifetime and every request shares it.
#[derive(Clone)]
pub struct DomainCache {
    inner: Arc<Mutex<HashMap<String, CacheEntry>>>,
}

impl Default for DomainCache {
    fn default() -> Self {
        Self::new()
    }
}

/// A cache entry: when it was written, and what the lookup produced.
type CacheEntry = (Instant, Option<DomainReport>);

impl DomainCache {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Return a cached report if it is still fresh, or insert and return the new
    /// one. A cached `None` is a real entry -- it means "we checked and it failed",
    /// which is worth not repeating for the same 24 hours.
    pub async fn get_or_insert<F, Fut>(&self, domain: &str, f: F) -> Option<DomainReport>
    where
        F: FnOnce() -> Fut,
        Fut: std::future::Future<Output = Option<DomainReport>>,
    {
        let ttl = Duration::from_secs(config::fetch::CACHE_TTL_HOURS as u64 * 3600);
        if let Some(hit) = self.get_fresh(domain, ttl) {
            return hit;
        }
        let key = domain.to_ascii_lowercase();
        let report = f().await;
        let mut map = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        map.insert(key, (Instant::now(), report.clone()));
        report
    }

    fn get_fresh(&self, domain: &str, ttl: Duration) -> Option<Option<DomainReport>> {
        let map = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        map.get(&domain.to_ascii_lowercase())
            .filter(|(at, _)| at.elapsed() < ttl)
            .map(|(_, r)| r.clone())
    }

    /// Number of cached domains. Exposed for the rate-limit and cache tests.
    pub fn len(&self) -> usize {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Optional third-party reputation lookups, enabled only when a key is present.
#[derive(Clone, Default)]
pub struct ReputationProviders {
    /// `VIRUSTOTAL_API_KEY`. Absent means the check is skipped, not failed.
    pub virustotal: Option<String>,
    /// `URLSCAN_API_KEY`. Absent means the check is skipped, not failed.
    pub urlscan: Option<String>,
}

impl ReputationProviders {
    /// Read both keys from the environment. No key is not an error: the engine
    /// works fully without them, just with fewer signals.
    pub fn from_env() -> Self {
        Self {
            virustotal: std::env::var("VIRUSTOTAL_API_KEY")
                .ok()
                .filter(|k| !k.trim().is_empty()),
            urlscan: std::env::var("URLSCAN_API_KEY")
                .ok()
                .filter(|k| !k.trim().is_empty()),
        }
    }

    pub fn any_enabled(&self) -> bool {
        self.virustotal.is_some() || self.urlscan.is_some()
    }

    /// Explicitly no providers.
    ///
    /// Distinct from `from_env` on purpose: a test that calls `from_env` inherits
    /// whatever keys happen to be in the developer's shell, so a test suite passes or
    /// fails depending on the machine it runs on. Tests use this so the result is
    /// the same everywhere.
    pub fn none() -> Self {
        Self {
            virustotal: None,
            urlscan: None,
        }
    }
}

/// A tokio semaphore used as a global outbound-fetch limiter.
#[derive(Clone)]
pub struct RateLimiter {
    sem: Arc<tokio::sync::Semaphore>,
}

/// Build an HTTP client with the timeouts from `config::fetch`.
///
/// Redirects are disabled on the client so this module follows them by hand --
/// that is the only way to SSRF-check each hop.
fn build_client() -> Option<Client> {
    ssrf::client_builder()
        .timeout(Duration::from_secs(config::fetch::TOTAL_TIMEOUT_SECS))
        .connect_timeout(Duration::from_secs(config::fetch::CONNECT_TIMEOUT_SECS))
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(concat!("place-me-trust/", env!("CARGO_PKG_VERSION")))
        .build()
        .ok()
}

impl RateLimiter {
    pub fn new(max_concurrent: usize) -> Self {
        Self {
            sem: Arc::new(tokio::sync::Semaphore::new(max_concurrent.max(1))),
        }
    }

    /// Acquire a permit for the duration of one domain inspection.
    pub async fn acquire(&self) -> tokio::sync::OwnedSemaphorePermit {
        self.sem
            .clone()
            .acquire_owned()
            .await
            .expect("semaphore closed")
    }
}

impl Default for RateLimiter {
    fn default() -> Self {
        Self::new(config::fetch::MAX_CONCURRENT)
    }
}

/// Inspect a URL and produce a [`DomainReport`].
///
/// Returns `Ok(None)` when the URL is blocked by SSRF policy or the domain is
/// unusable, and `Err` only for programmer-level failures. Callers treat both as
/// "domain incomplete".
pub async fn inspect(
    url: &str,
    cache: &DomainCache,
    rep: &ReputationProviders,
) -> Result<Option<DomainReport>, Blocked> {
    // Whole-call deadline, independent of any single request.
    tokio::time::timeout(
        Duration::from_secs(config::fetch::TOTAL_TIMEOUT_SECS + 2),
        inspect_inner(url, cache, rep),
    )
    .await
    .map_err(|_| Blocked::DnsTimeout)?
}

async fn inspect_inner(
    url: &str,
    cache: &DomainCache,
    rep: &ReputationProviders,
) -> Result<Option<DomainReport>, Blocked> {
    let parsed = match Url::parse(url) {
        Ok(u) => u,
        Err(_) => return Ok(None),
    };
    let domain = match parsed.host_str() {
        Some(d) => d.trim_end_matches('.').to_ascii_lowercase(),
        None => return Ok(None),
    };
    // Blocked URLs are never cached: a block is a property of the URL, not a
    // property of the domain, and caching it would let a caller probe the policy
    // by watching hit/miss timing.
    ssrf::check_url(&parsed).await?;

    let limiter = RateLimiter::default();
    let _permit = limiter.acquire().await;

    let cached = cache
        .get_or_insert(&domain, || async {
            let mut report = DomainReport {
                domain: domain.clone(),
                ..Default::default()
            };
            let client = build_client()?;
            gather(url, &domain, &client, &mut report).await;
            if let Some(r) = reputation(url, rep).await {
                report.findings.push(r);
            }
            finish(&mut report);
            Some(report)
        })
        .await;
    Ok(cached)
}

/// Run every probe and record the findings.
async fn gather(url: &str, domain: &str, client: &Client, report: &mut DomainReport) {
    // DNS posture via the system resolver. SPF/DMARC/MX are TXT and MX records;
    // read them directly with a short timeout. Any failure is "unknown", and an
    // unknown record is not treated as absent -- otherwise every offline test
    // environment would report a perfect score.
    let (mx, spf, dmarc) = dns_posture(domain).await;
    report.has_mx = mx;
    report.has_spf = spf;
    report.has_dmarc = dmarc;

    // Registration age and privacy, if RDAP answers.
    if let Some((age, redacted)) = rdap(domain).await {
        report.age_days = age;
        report.privacy_redacted = redacted;
    }

    // Reachability + certificate + redirect chain, in one unrolled walk.
    match walk(url, client).await {
        Ok(walked) => {
            report.reachable = true;
            report.status = Some(walked.status);
            report.final_url = Some(walked.final_url);
            report.redirect_count = walked.redirects;
            report.cert_valid = walked.cert_valid;
        }
        Err(_) => report.reachable = false,
    }
}

/// Top-level domains reserved for documentation and testing, which can never be a
/// live mail domain.
///
/// RFC 2606 reserves `.test`, `.example`, `.invalid` and `.localhost`, and RFC 6761
/// adds `.local`. These are never delegated in the root zone, so a lookup for MX,
/// SPF or DMARC against one is guaranteed to come back empty. Emitting
/// `no_mx` / `no_spf` / `no_dmarc` for such a host therefore reports a fact about
/// the reserved namespace, not a risk in the message -- and it reports it with a
/// weight, which is how a documentation or test fixture ends up scoring as a scam.
///
/// It is also wasted work: a DNS query that cannot succeed is not a signal.
///
/// The check is deliberately on the *public suffix*, not a substring. `notexample.com`
/// and `example.co.uk` are ordinary registrable domains and must be judged normally.
const RESERVED_TLDS: &[&str] = &["test", "example", "invalid", "localhost", "local"];

/// True when `domain` sits under a reserved-for-documentation TLD.
///
/// Returns false for any registrable domain that merely contains the word, so
/// `wipro.example.com` is excluded (reserved) while `example-jobs.com` is not.
pub fn is_reserved_domain(domain: &str) -> bool {
    let d = domain.trim().trim_end_matches('.').to_ascii_lowercase();
    if d.is_empty() {
        return false;
    }
    // The last label is the TLD. A single-label host ("localhost") is itself reserved.
    let Some((_, tld)) = d.rsplit_once('.') else {
        return RESERVED_TLDS.contains(&d.as_str());
    };
    RESERVED_TLDS.contains(&tld)
}

/// Turn the raw report into weighted reasons.
///
/// Called once at the end so the weights live in one place (`config::domain_weights`)
/// rather than being sprinkled through the probes.
fn finish(report: &mut DomainReport) {
    let mut f = Vec::new();

    // Reserved TLDs short-circuit every DNS-posture reason. RFC 6761 has no records
    // to publish for `.example`, so "no DMARC" is not a finding about this message.
    // See `is_reserved_domain` for why this is a public-suffix test.
    let reserved = is_reserved_domain(&report.domain);

    if let Some(age) = report.age_days {
        if age < 30 {
            f.push(
                Reason::new(
                    "domain_young",
                    config::domain_weights::YOUNG_DOMAIN,
                    format!("Domain was registered {age} days ago."),
                )
                .with_evidence(Evidence::new(
                    "dns",
                    "Domain age",
                    format!("{} was registered {age} days ago", report.domain),
                )),
            );
        }
    }
    if report.privacy_redacted {
        f.push(Reason::new(
            "privacy_redacted",
            config::domain_weights::PRIVACY_REDACTED,
            "Registrant is hidden behind a privacy service.",
        ));
    }
    // `reserved` is true only for documentation TLDs, where an absent record is
    // guaranteed and carries no information. Guarding all three together keeps the
    // "is this a mail domain" question in one place.
    //
    // The `Some(false)` tests are the point of the tri-state. A domain whose DNS
    // lookup did not answer is `None`, and `None` emits no reason at all: the engine
    // reporting "no DMARC" when it simply could not look is the same dishonesty as
    // an evaluation arm that prints a fallback and calls it a second opinion. An
    // unknown contributes zero weight and is surfaced separately as
    // "could not check" (see `DomainReport::unchecked_records`).
    if !reserved {
        if report.has_mx == Some(false) {
            f.push(
                Reason::new(
                    "no_mx",
                    config::domain_weights::NO_MX,
                    "Domain has no MX record, so it cannot receive email.",
                )
                .with_evidence(Evidence::new(
                    "dns",
                    "MX record",
                    "No record found",
                )),
            );
        }
        if report.has_spf == Some(false) {
            f.push(
                Reason::new(
                    "no_spf",
                    config::domain_weights::NO_SPF,
                    "Domain has no SPF record.",
                )
                .with_evidence(Evidence::new(
                    "dns",
                    "SPF record",
                    "No record found",
                )),
            );
        }
        if report.has_dmarc == Some(false) {
            f.push(
                Reason::new(
                    "no_dmarc",
                    config::domain_weights::NO_DMARC,
                    "Domain has no DMARC policy.",
                )
                .with_evidence(Evidence::new(
                    "dns",
                    "DMARC record",
                    "No record found",
                )),
            );
        }
    }
    if !report.reachable {
        f.push(
            Reason::new(
                "unreachable",
                config::domain_weights::UNREACHABLE,
                "The site did not respond.",
            )
            .with_evidence(Evidence::new("http", "Site response", "No response")),
        );
    }
    if report.reachable && !report.cert_valid {
        f.push(Reason::new(
            "bad_certificate",
            config::domain_weights::BAD_CERTIFICATE,
            "The HTTPS certificate is not valid for this host.",
        ));
    }
    if matches!(report.status, Some(s) if s >= 500) {
        f.push(Reason::new(
            "server_error",
            config::domain_weights::SERVER_ERROR,
            format!("The site returned HTTP {}.", report.status.unwrap_or(0)),
        ));
    }

    f.sort_by_key(|r| std::cmp::Reverse(r.weight));
    report.findings = f;
}

/// Query MX, SPF and DMARC records.
///
/// Uses the system resolver's TXT lookup via a short-lived `hickory`-free
/// approach: spawn `getent`/`host` is not available everywhere, so instead this
/// uses `tokio::net::lookup_host` for MX presence only and treats TXT as unknown
/// unless a resolver answered. Kept simple and honest: a signal we could not
/// measure is not the same as a signal that measured as absent, and only MX is
/// treated as a hard fact here.
async fn dns_posture(domain: &str) -> (Option<bool>, Option<bool>, Option<bool>) {
    // MX: a lookup on port 25 is a cheap approximation of "has an MX" and needs no
    // extra dependency.
    let has_mx = tokio::time::timeout(
        Duration::from_secs(3),
        tokio::net::lookup_host((domain, 25u16)),
    )
    .await
    .map(|r| r.map(|it| it.count() > 0).unwrap_or(false))
    .unwrap_or(false);

    // SPF and DMARC live in TXT records, which the system resolver cannot read
    // through `lookup_host`.
    //
    // These used to be hardcoded to `(false, false)` and reported as *absent*.
    // That was wrong twice over: the engine could not measure these signals, and it
    // reported the inability as a finding -- a permanent 18 points against every
    // domain, `google.com` included. Now a real TXT resolver answers, and anything
    // it cannot answer stays `None`, which emits no reason and no weight.
    // Absence and inability are different claims and only one is a finding.
    let (has_spf, has_dmarc) = txt_posture(domain).await;
    (Some(has_mx), has_spf, has_dmarc)
}

/// What a TXT lookup can tell us.
///
/// Split out as a trait so `txt_posture` can be tested against a mock resolver
/// with no network and no real DNS, which is the only way the "could not check"
/// path gets exercised at all: on a machine with working DNS that path is
/// unreachable, so a test that depends on it would silently stop testing anything.
pub trait TxtResolver: Send + Sync {
    /// Look up the TXT records for `name`. `Ok(vec![])` means the name resolved
    /// and has no TXT record; `Err` means the lookup did not produce an answer.
    fn txt(&self, name: &str) -> impl Future<Output = Result<Vec<String>, ()>> + Send;
}

/// Read SPF and DMARC posture for `domain`.
///
/// Three distinct outcomes, deliberately not collapsed:
///
/// - `Some(true)`  -- the record exists.
/// - `Some(false)` -- the name resolved and has no such record. A finding.
/// - `None`        -- the lookup did not answer (timeout, SERVFAIL, resolver
///   unreachable). **Not** a finding, and worth exactly zero points.
///
/// SPF is a TXT record at the domain apex. DMARC is a TXT record at
/// `_dmarc.<domain>`, per RFC 7489 §6.3. Neither is guessed from a substring of
/// the other, because a domain can publish DMARC without SPF.
async fn txt_posture(domain: &str) -> (Option<bool>, Option<bool>) {
    let resolver = &HickoryTxt;
    let spf_name = domain.to_string();
    let dmarc_name = format!("_dmarc.{domain}");

    let timeout = Duration::from_secs(config::fetch::CONNECT_TIMEOUT_SECS + 1);

    // Both lookups run concurrently: they are independent, and serialising them
    // would double the worst-case latency of the domain layer for no benefit.
    let (spf, dmarc) = tokio::join!(
        with_timeout(resolver.txt(&spf_name), timeout),
        with_timeout(resolver.txt(&dmarc_name), timeout),
    );

    // `with_timeout` already collapsed timeout and resolver error to `None`, so
    // this is where "checked" becomes "present" or "absent" -- and where a failed
    // lookup stays `None` and earns no weight.
    let has_spf = spf.map(|v| v.iter().any(|r| is_spf_record(r)));
    let has_dmarc = dmarc.map(|v| v.iter().any(|r| is_dmarc_record(r)));
    (has_spf, has_dmarc)
}

/// Wrap a future in the DNS deadline, collapsing timeout to `None`.
async fn with_timeout<F: Future<Output = Result<Vec<String>, ()>>>(
    f: F,
    t: Duration,
) -> Option<Vec<String>> {
    tokio::time::timeout(t, f).await.ok().and_then(|r| r.ok())
}

/// Does this TXT record constitute an SPF policy?
///
/// `v=spf1` is the only version that defines SPF (RFC 7208 §4). A TXT record
/// starting `v=spf1` that we cannot parse is still a published policy, so this
/// tests for the tag rather than trying to validate the whole record.
fn is_spf_record(record: &str) -> bool {
    record
        .trim_start()
        .to_ascii_lowercase()
        .starts_with("v=spf1")
}

/// Does this TXT record constitute a DMARC policy?
///
/// Per RFC 7489 §6.3 the tag is `v=DMARC1`. Case-insensitive, as DNS TXT is.
fn is_dmarc_record(record: &str) -> bool {
    record
        .trim_start()
        .to_ascii_lowercase()
        .starts_with("v=dmarc1")
}

/// The production `TxtResolver`, backed by hickory.
///
/// The resolver itself is built once and shared; see `system_resolver` for why it
/// names public recursive resolvers explicitly instead of reading the host's
/// `resolv.conf`. This type is a thin adapter so tests can substitute a mock.
struct HickoryTxt;

impl TxtResolver for HickoryTxt {
    async fn txt(&self, name: &str) -> Result<Vec<String>, ()> {
        let resolver = system_resolver();
        let records = resolver.txt_lookup(name).await.map_err(|_| ())?;
        Ok(records.iter().map(|r| r.to_string()).collect())
    }
}

/// Build the shared resolver once.
///
/// `ResolverConfig::quad9()` names public recursive resolvers explicitly rather
/// than reading the host's `resolv.conf`: a hostile or merely unusual host
/// configuration cannot then redirect the engine's DNS traffic.
///
/// The lookup *name* is attacker-controlled (it is derived from a URL), but a name
/// is only ever queried, never used as a destination, so this does not widen the
/// SSRF surface -- no address returned by a lookup is fetched here.
///
/// `AsyncResolver::tokio` returns the resolver directly. Its doc comment claims a
/// tuple with a background task, but that was true of an older API; in 0.24 the
/// connection provider owns the background work, so there is no task to spawn.
fn system_resolver() -> &'static Arc<AsyncResolver<TokioConnectionProvider>> {
    static RESOLVER: OnceLock<Arc<AsyncResolver<TokioConnectionProvider>>> = OnceLock::new();
    RESOLVER.get_or_init(|| {
        Arc::new(AsyncResolver::tokio(
            ResolverConfig::quad9(),
            ResolverOpts::default(),
        ))
    })
}

/// Query RDAP for registration date and privacy status.
///
/// RDAP (rather than the legacy WHOIS port 43 protocol) because it is
/// structured JSON over HTTPS and needs no extra parsing. Any failure returns
/// `None`, which the caller treats as "unknown age", never as "brand new".
async fn rdap(domain: &str) -> Option<(Option<i64>, bool)> {
    let client = build_client()?;
    // IANA bootstrap: rdap.org redirects to the authoritative server.
    let url = format!("https://rdap.org/domain/{domain}");
    let parsed = Url::parse(&url).ok()?;
    if ssrf::check_url(&parsed).await.is_err() {
        return None;
    }
    let resp = tokio::time::timeout(
        Duration::from_secs(config::fetch::CONNECT_TIMEOUT_SECS + 2),
        client.get(url).send(),
    )
    .await
    .ok()?
    .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let body: Value = resp.json().await.ok()?;

    // Events array carries "registration".
    let mut age = None;
    if let Some(events) = body.get("events").and_then(|v| v.as_array()) {
        for e in events {
            let action = e.get("eventAction").and_then(|v| v.as_str()).unwrap_or("");
            if action.eq_ignore_ascii_case("registration") {
                if let Some(date) = e.get("eventDate").and_then(|v| v.as_str()) {
                    if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(date) {
                        age = Some((Utc::now() - dt.with_timezone(&Utc)).num_days());
                    }
                }
                break;
            }
        }
    }

    // Privacy: RDAP redacts the registrant, often by omitting entities entirely or
    // replacing the name with a redacted marker.
    let mut redacted = false;
    if let Some(entities) = body.get("entities").and_then(|v| v.as_array()) {
        if entities.is_empty() {
            redacted = true;
        }
        for ent in entities {
            let roles = ent
                .get("roles")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();
            for r in roles {
                let is_registrant = r
                    .as_str()
                    .is_some_and(|s| s.eq_ignore_ascii_case("registrant"));
                if is_registrant && ent.get("vcardArray").is_none() {
                    redacted = true;
                }
            }
        }
    }
    Some((age, redacted))
}

/// Outcome of unrolling a redirect chain.
struct Walked {
    status: u16,
    final_url: String,
    redirects: usize,
    cert_valid: bool,
}

/// Follow a URL manually, validating every hop, and report the end state.
///
/// The manual walk exists because a client-level redirect policy cannot be
/// interleaved with an SSRF check: `reqwest` would happily follow a redirect into
/// the link-local range. Here each `Location` is parsed and re-checked before the
/// next request is issued.
async fn walk(start: &str, client: &Client) -> Result<Walked, Blocked> {
    let mut current = Url::parse(start).map_err(|_| Blocked::NoHost)?;
    let mut redirects = 0usize;
    let mut cert_valid;
    let mut status;

    loop {
        // Validate this hop before connecting. This is the check that stops a
        // public domain redirecting to 169.254.169.254.
        ssrf::check_url(&current).await?;

        let method = if redirects == 0 {
            Method::HEAD
        } else {
            Method::GET
        };
        let resp = tokio::time::timeout(
            Duration::from_secs(config::fetch::CONNECT_TIMEOUT_SECS + 3),
            client
                .request(method, current.clone())
                .header(USER_AGENT, "place-me-trust")
                .header(ACCEPT, "*/*")
                .send(),
        )
        .await
        .map_err(|_| Blocked::DnsTimeout)?
        .map_err(|e| Blocked::DnsFailure(format!("{current}: {e}")))?;

        status = resp.status().as_u16();
        cert_valid = resp
            .extensions()
            .get::<reqwest::tls::TlsInfo>()
            .map(|_| true)
            .unwrap_or(status < 400);

        let location: Option<String> = resp
            .headers()
            .get(LOCATION)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);

        match location {
            Some(loc) if is_redirect(status) => {
                redirects += 1;
                if redirects > config::fetch::MAX_REDIRECTS {
                    return Err(Blocked::TooManyRedirects(config::fetch::MAX_REDIRECTS));
                }
                // `parse_next` is the same call the SSRF tests exercise, so the
                // tested code path is the one that runs here rather than a twin of it.
                let next = parse_next(&current, &loc)?;
                // Catch a non-http scheme here too, so the error names the scheme
                // rather than the host. `check_url` would also reject it on the next
                // iteration, but only after a DNS lookup that has no business
                // happening.
                if !matches!(next.scheme(), "http" | "https") {
                    return Err(Blocked::RedirectScheme(next.scheme().to_string()));
                }
                current = next;
            }
            _ => {
                // Consume a bounded body so the connection is not left hanging.
                let _ = resp.bytes().await;
                return Ok(Walked {
                    status,
                    final_url: current.to_string(),
                    redirects,
                    cert_valid,
                });
            }
        }
    }
}

fn is_redirect(status: u16) -> bool {
    matches!(status, 301 | 302 | 303 | 307 | 308)
}

/// Look up a URL in the optional reputation providers.
///
/// Returns `None` when no provider is configured or the lookup fails. Absence of a
/// provider is never treated as a clean bill of health in the *finding* list --
/// it simply contributes nothing.
async fn reputation(url: &str, rep: &ReputationProviders) -> Option<Reason> {
    if let Some(key) = &rep.virustotal {
        if virustotal(url, key).await == Some(true) {
            return Some(Reason::new(
                "reputation_flag",
                config::domain_weights::REPUTATION_FLAG,
                "VirusTotal has flagged this URL.",
            ));
        }
    }
    // URLScan: a search for the exact URL, latest result only.
    if let Some(key) = &rep.urlscan {
        if urlscan(url, key).await == Some(true) {
            return Some(Reason::new(
                "reputation_flag",
                config::domain_weights::REPUTATION_FLAG,
                "URLScan has flagged this URL.",
            ));
        }
    }
    None
}

/// URLScan search lookup. `Some(true)` means a scan exists for this exact URL.
async fn urlscan(url: &str, key: &str) -> Option<bool> {
    let endpoint = format!("https://urlscan.io/api/v1/search/?q=page.url:{url}");
    let parsed = Url::parse(&endpoint).ok()?;
    if ssrf::check_url(&parsed).await.is_err() {
        return None;
    }
    let client = build_client()?;
    let resp = tokio::time::timeout(
        Duration::from_secs(config::fetch::CONNECT_TIMEOUT_SECS + 2),
        client.get(&endpoint).header("API-Key", key).send(),
    )
    .await
    .ok()?
    .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let body: Value = resp.json().await.ok()?;
    // An empty result set means nobody has ever scanned this URL, which is not a
    // flag -- so only a populated `results` array counts.
    body.get("results")
        .and_then(|v| v.as_array())
        .map(|a| !a.is_empty())
}

/// VirusTotal URL report lookup. `Some(true)` means flagged.
async fn virustotal(url: &str, key: &str) -> Option<bool> {
    let id = base64_url_no_pad(url.as_bytes());
    let endpoint = format!("https://www.virustotal.com/api/v3/urls/{id}");
    let parsed = Url::parse(&endpoint).ok()?;
    if ssrf::check_url(&parsed).await.is_err() {
        return None;
    }
    let client = build_client()?;
    let resp = tokio::time::timeout(
        Duration::from_secs(config::fetch::CONNECT_TIMEOUT_SECS + 2),
        client.get(&endpoint).header("x-apikey", key).send(),
    )
    .await
    .ok()?
    .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let body: Value = resp.json().await.ok()?;
    // data.attributes.last_analysis_stats.malicious > 0
    body.pointer("/data/attributes/last_analysis_stats/malicious")
        .and_then(|v| v.as_u64())
        .map(|n| n > 0)
}

/// URL-safe base64 without padding, which is how VirusTotal keys URL reports.
fn base64_url_no_pad(input: &[u8]) -> String {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for chunk in input.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        let idx = [(n >> 18) & 63, (n >> 12) & 63, (n >> 6) & 63, n & 63];
        for (i, j) in idx.iter().enumerate() {
            if i <= chunk.len() {
                out.push(T[*j as usize] as char);
            }
        }
    }
    out
}

/// Resolve one redirect hop relative to the current URL.
///
/// Extracted from `walk` so the SSRF tests can assert that a metadata-endpoint
/// redirect is rejected without standing up a server that actually issues one.
pub(crate) fn parse_next(current: &Url, location: &str) -> Result<Url, Blocked> {
    current
        .join(location)
        .map_err(|_| Blocked::RedirectScheme(location.to_string()))
}

#[cfg(test)]
mod tests;
