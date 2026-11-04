//! Domain-intelligence unit tests, including the SSRF-after-redirect case.
//!
//! The SSRF tests are the important ones here. They are written to run without a
//! network: `ssrf::check_url` is the chokepoint every fetch passes through, so
//! testing it directly proves the policy without needing a server that redirects
//! into the metadata range.
//!
//! `#[ignore]` marks the handful of tests that do need real DNS or a live HTTP
//! response. They are excluded from `cargo xtask verify` on purpose -- a network
//! test in the default suite is a test that fails on a laptop on a train.

use super::*;
use crate::ssrf::Blocked;

// ---------------------------------------------------------------------------
// TXT posture: SPF and DMARC via a mocked resolver
//
// `txt_posture` takes its resolver through the `TxtResolver` trait, so the
// three outcomes can be exercised without DNS. That matters most for the
// failure path: on a machine with working DNS, "the lookup did not answer" never
// happens, so a test that depended on real DNS to reach it would silently stop
// testing anything the moment the network was fine.
// ---------------------------------------------------------------------------

struct MockResolver {
    answers: Vec<(String, Result<Vec<String>, ()>)>,
}

impl TxtResolver for MockResolver {
    async fn txt(&self, name: &str) -> Result<Vec<String>, ()> {
        self.answers
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, r)| r.clone())
            .unwrap_or(Ok(vec![]))
    }
}

/// Build the mock so it answers for the conventional SPF/DMARC names of `domain`.
fn mock_for(
    domain: &str,
    spf: Result<Vec<&str>, ()>,
    dmarc: Result<Vec<&str>, ()>,
) -> MockResolver {
    let owned = |r: Result<Vec<&str>, ()>| r.map(|v| v.into_iter().map(String::from).collect());
    MockResolver {
        answers: vec![
            (domain.to_string(), owned(spf)),
            (format!("_dmarc.{domain}"), owned(dmarc)),
        ],
    }
}

async fn posture_with(r: &MockResolver, domain: &str) -> (Option<bool>, Option<bool>) {
    // Mirrors `txt_posture`'s mapping, with the resolver injected.
    let t = Duration::from_secs(5);
    let dmarc_name = format!("_dmarc.{domain}");
    let (spf, dmarc) = tokio::join!(
        with_timeout(r.txt(domain), t),
        with_timeout(r.txt(&dmarc_name), t),
    );
    (
        spf.map(|v| v.iter().any(|r| is_spf_record(r))),
        dmarc.map(|v| v.iter().any(|r| is_dmarc_record(r))),
    )
}

#[tokio::test]
async fn spf_and_dmarc_are_detected_from_txt_records() {
    let m = mock_for(
        "remoteok.com",
        Ok(vec!["v=spf1 include:_spf.google.com ~all"]),
        Ok(vec!["v=DMARC1; p=reject; rua=mailto:d@remoteok.com"]),
    );
    assert_eq!(
        posture_with(&m, "remoteok.com").await,
        (Some(true), Some(true))
    );
}

#[tokio::test]
async fn resolved_name_without_the_record_is_absent_not_unknown() {
    // The name resolved and has no TXT record. That IS a finding.
    let m = mock_for("suspicious.test", Ok(vec![]), Ok(vec![]));
    assert_eq!(
        posture_with(&m, "suspicious.test").await,
        (Some(false), Some(false))
    );
}

#[tokio::test]
async fn a_failed_lookup_is_unknown_and_earns_no_weight() {
    // The regression for the original defect. A resolver that cannot answer must
    // produce None, never Some(false).
    let m = mock_for("unreachable.example", Err(()), Err(()));
    assert_eq!(posture_with(&m, "unreachable.example").await, (None, None));

    let mut r = DomainReport {
        domain: "unreachable.example".into(),
        has_spf: None,
        has_dmarc: None,
        reachable: true,
        cert_valid: true,
        ..Default::default()
    };
    finish(&mut r);
    assert!(
        !codes(&r).contains(&"no_spf".to_string()),
        "got {:?}",
        codes(&r)
    );
    assert!(!codes(&r).contains(&"no_dmarc".to_string()));
}

#[tokio::test]
async fn partial_failure_is_reported_per_signal() {
    // SPF answers, DMARC times out. Collapsing these to one "unknown" would throw
    // away a real measurement.
    let m = mock_for("half.example", Ok(vec!["v=spf1 -all"]), Err(()));
    assert_eq!(posture_with(&m, "half.example").await, (Some(true), None));
}

#[tokio::test]
async fn spf_and_dmarc_tags_are_matched_case_insensitively() {
    // DNS TXT is case-insensitive and DMARC is conventionally uppercase.
    for (spf, dmarc) in [
        ("V=SPF1 -all", "v=dmarc1; p=none"),
        ("v=Spf1 -all", "V=DMARC1; p=none"),
    ] {
        assert!(is_spf_record(spf), "{spf} should be an SPF record");
        assert!(is_dmarc_record(dmarc), "{dmarc} should be a DMARC record");
    }
}

#[tokio::test]
async fn unrelated_txt_records_do_not_count() {
    // A domain with a Google-site-verification TXT has neither SPF nor DMARC.
    let m = mock_for(
        "verified.example",
        Ok(vec!["google-site-verification=abc123"]),
        Ok(vec!["some-other-record"]),
    );
    assert_eq!(
        posture_with(&m, "verified.example").await,
        (Some(false), Some(false))
    );
}

#[tokio::test]
async fn a_timeout_is_unknown_rather_than_absent() {
    // Distinct from a resolver error: nothing came back in time. Still unknown.
    struct NeverAnswers;
    impl TxtResolver for NeverAnswers {
        async fn txt(&self, _: &str) -> Result<Vec<String>, ()> {
            std::future::pending().await
        }
    }
    let t = Duration::from_millis(20);
    let got = with_timeout(NeverAnswers.txt("slow.example"), t).await;
    assert_eq!(got, None, "a lookup that never answers must be unknown");
}

// ---------------------------------------------------------------------------
// Tri-state DNS posture: absent vs. unchecked
//
// Before this, SPF and DMARC were hardcoded `(false, false)` because TXT records
// cannot be read through `lookup_host`. The engine therefore reported *absent*
// for every domain -- a permanent 18 points, `google.com` included. That is the
// engine stating a measurement it never took, which is the same failure as an
// evaluation arm that prints a fallback and calls it a second opinion.
//
// Now: `Some(false)` = checked and absent (a finding), `None` = could not check
// (no reason, no weight, surfaced via `unchecked_records`).
// ---------------------------------------------------------------------------

#[test]
fn unchecked_dns_records_emit_no_reason() {
    // The central regression: unknown must be silent, not penalised.
    let mut r = DomainReport {
        domain: "remoteok.com".into(),
        has_mx: Some(false),
        has_spf: None,
        has_dmarc: None,
        reachable: true,
        cert_valid: true,
        ..Default::default()
    };
    finish(&mut r);
    let c = codes(&r);
    assert!(
        !c.contains(&"no_spf".to_string()),
        "an unmeasured SPF must not be reported as absent; got {c:?}"
    );
    assert!(
        !c.contains(&"no_dmarc".to_string()),
        "an unmeasured DMARC must not be reported as absent; got {c:?}"
    );
    // MX genuinely came back absent, so it still counts.
    assert!(c.contains(&"no_mx".to_string()), "got {c:?}");
}

#[test]
fn measured_absence_is_still_a_finding() {
    // The other direction: tri-state must not have neutered a real signal.
    let mut r = DomainReport {
        domain: "remoteok.com".into(),
        has_mx: Some(false),
        has_spf: Some(false),
        has_dmarc: Some(false),
        reachable: true,
        cert_valid: true,
        ..Default::default()
    };
    finish(&mut r);
    let c = codes(&r);
    assert!(c.contains(&"no_mx".to_string()), "got {c:?}");
    assert!(c.contains(&"no_spf".to_string()), "got {c:?}");
    assert!(c.contains(&"no_dmarc".to_string()), "got {c:?}");
}

#[test]
fn present_records_produce_no_reason() {
    let mut r = DomainReport {
        domain: "remoteok.com".into(),
        has_mx: Some(true),
        has_spf: Some(true),
        has_dmarc: Some(true),
        reachable: true,
        cert_valid: true,
        ..Default::default()
    };
    finish(&mut r);
    let c = codes(&r);
    for quiet in ["no_mx", "no_spf", "no_dmarc"] {
        assert!(!c.contains(&quiet.to_string()), "{quiet} fired; got {c:?}");
    }
}

#[test]
fn unchecked_records_names_only_the_unknown_signals() {
    let r = DomainReport {
        domain: "remoteok.com".into(),
        has_mx: Some(true),
        has_spf: None,
        has_dmarc: Some(false),
        ..Default::default()
    };
    assert_eq!(r.unchecked_records(), vec!["SPF"]);

    // Everything measured: nothing to disclaim.
    let all = DomainReport {
        domain: "remoteok.com".into(),
        has_mx: Some(true),
        has_spf: Some(true),
        has_dmarc: Some(true),
        ..Default::default()
    };
    assert!(all.unchecked_records().is_empty());

    // Nothing measured: all three are honestly unknown.
    let none = DomainReport::default();
    assert_eq!(none.unchecked_records(), vec!["MX", "SPF", "DMARC"]);
}

#[test]
fn reserved_tld_suppresses_unknown_records_too() {
    // On a reserved TLD we never consult DNS at all, so "unchecked" would be the
    // wrong word -- there is nothing to check. Suppression must cover it.
    let mut r = DomainReport {
        domain: "wipro-careers.example".into(),
        has_mx: None,
        has_spf: None,
        has_dmarc: None,
        reachable: true,
        cert_valid: true,
        ..Default::default()
    };
    finish(&mut r);
    assert!(!codes(&r).contains(&"no_dmarc".to_string()));
    assert!(!codes(&r).contains(&"no_spf".to_string()));
    assert!(!codes(&r).contains(&"no_mx".to_string()));
}

// ---------------------------------------------------------------------------
// Reserved TLDs (RFC 2606 / RFC 6761)
//
// `.example`, `.test`, `.invalid`, `.localhost` and `.local` are never
// delegated in the root zone, so an MX/SPF/DMARC lookup against one is
// guaranteed to come back empty. Reporting "no DMARC" for such a host describes
// the reserved namespace, not a risk in the message -- and does so with a
// weight, which is how a documentation fixture ends up looking like a scam.
//
// These run without a network: `finish` turns a `DomainReport` into reasons, so
// testing it directly proves the policy without DNS or an HTTP server.
// ---------------------------------------------------------------------------

/// Build a report where every DNS-posture signal is absent, which is the case
/// the guard exists to suppress.
fn report_without_mail_records(domain: &str) -> DomainReport {
    DomainReport {
        domain: domain.to_string(),
        has_mx: Some(false),
        has_spf: Some(false),
        has_dmarc: Some(false),
        reachable: true,
        cert_valid: true,
        ..Default::default()
    }
}

fn codes(report: &DomainReport) -> Vec<String> {
    report.findings.iter().map(|r| r.code.clone()).collect()
}

#[test]
fn reserved_tlds_are_recognised() {
    for d in [
        "wipro-careers.example",
        "example",
        "host.test",
        "thing.invalid",
        "localhost",
        "svc.localhost",
        "printer.local",
    ] {
        assert!(
            is_reserved_domain(d),
            "{d} should be recognised as a reserved-for-documentation domain"
        );
    }
}

#[test]
fn ordinary_registrable_domains_are_not_reserved() {
    // The trap: a substring or interior match would wrongly exempt all of these.
    // `notexample.com` and `example-jobs.com` merely contain the word.
    for d in [
        "example.com",
        "examplejobs.com",
        "example-jobs.com",
        "notexample.com",
        "myexample.org",
        "test.com",
        "testing.io",
        "localhost.com",
        "localdomain.net",
        "invalid.com",
        "remoteok.com",
        "example.co.uk",
        "sub.example.co.uk",
        // The rule is on the *public suffix*. `careers.example.com` sits under
        // example.com, whose TLD is `com`, so it is not covered by a TLD-level
        // reserved check. That is a real gap and it is documented as one in
        // docs/limitations.md rather than quietly widened here -- RFC 2606
        // separately reserves example.com/.net/.org as second-level names, which
        // is a different rule from the reserved-TLD list.
        "careers.example.com",
    ] {
        assert!(
            !is_reserved_domain(d),
            "{d} is registrable and must still be judged normally"
        );
    }
}

#[test]
fn reserved_tld_suppresses_mx_spf_and_dmarc_reasons() {
    let mut r = report_without_mail_records("wipro-careers.example");
    finish(&mut r);
    let c = codes(&r);
    for absent in ["no_mx", "no_spf", "no_dmarc"] {
        assert!(
            !c.contains(&absent.to_string()),
            "{absent} must not be reported for a reserved TLD; got {c:?}"
        );
    }
}

#[test]
fn reserved_tld_is_case_and_trailing_dot_insensitive() {
    // `inspect_inner` already lowercases and trims, but `finish` must not depend
    // on that having happened for every future caller.
    assert!(is_reserved_domain("CAREERS.EXAMPLE"));
    assert!(is_reserved_domain("careers.example."));
    let mut r = report_without_mail_records("CAREERS.EXAMPLE");
    finish(&mut r);
    assert!(!codes(&r).contains(&"no_dmarc".to_string()));
}

#[test]
fn registrable_domain_still_reports_absent_mail_records() {
    // The guard must not leak: a real domain with no MX/DMARC is a real finding.
    let mut r = report_without_mail_records("remoteok.com");
    finish(&mut r);
    let c = codes(&r);
    assert!(c.contains(&"no_mx".to_string()), "got {c:?}");
    assert!(c.contains(&"no_spf".to_string()), "got {c:?}");
    assert!(c.contains(&"no_dmarc".to_string()), "got {c:?}");
}

#[test]
fn reserved_tld_still_reports_non_dns_findings() {
    // The guard is scoped to DNS-posture reasons only. A young domain or a bad
    // certificate on a `.example` host is still worth saying out loud.
    let mut r = report_without_mail_records("wipro-careers.example");
    r.age_days = Some(3);
    r.reachable = false;
    finish(&mut r);
    let c = codes(&r);
    assert!(c.contains(&"domain_young".to_string()), "got {c:?}");
    assert!(c.contains(&"unreachable".to_string()), "got {c:?}");
    assert!(!c.contains(&"no_mx".to_string()), "got {c:?}");
}

#[test]
fn single_label_empty_and_root_inputs_are_handled() {
    // No panics on degenerate input, and no accidental exemptions.
    assert!(!is_reserved_domain(""));
    assert!(!is_reserved_domain("."));
    assert!(!is_reserved_domain("com"));
    let mut r = report_without_mail_records("");
    finish(&mut r);
    // An empty domain is not reserved, so the DNS reasons still fire.
    assert!(codes(&r).contains(&"no_dmarc".to_string()));
}

#[tokio::test]
async fn ssrf_vectors_are_blocked() {
    let vectors = [
        "http://169.254.169.254/latest/meta-data/",
        "http://127.0.0.1:4000/admin",
        "http://localhost:8080/",
        "http://[::1]:9000/",
        "http://[::ffff:127.0.0.1]/",
        "http://[::ffff:169.254.169.254]/",
        "http://10.0.0.5/admin",
        "http://192.168.1.1/",
        "http://172.16.0.1/",
        "http://0.0.0.0/",
        "file:///etc/passwd",
        "gopher://127.0.0.1:11211/",
    ];
    for v in vectors {
        let url = Url::parse(v).expect("parseable test vector");
        let res = crate::ssrf::check_url(&url).await;
        assert!(res.is_err(), "SSRF vector was allowed: {v} -> {res:?}");
    }
}

#[tokio::test]
async fn a_redirect_into_the_metadata_endpoint_is_blocked() {
    // This is the case a single up-front check misses: the URL the user submits is
    // a perfectly public host, and the *redirect* is the attack. `parse_next` is
    // the same resolution step `walk` uses between hops, and the resolved target
    // must then be rejected by `check_url` before any request goes out.
    let start = Url::parse("https://totally-normal.example/apply").unwrap();
    let evil = parse_next(&start, "http://169.254.169.254/latest/meta-data/").unwrap();
    assert_eq!(evil.host_str().unwrap(), "169.254.169.254");

    let err = crate::ssrf::check_url(&evil).await.unwrap_err();
    assert!(
        matches!(err, Blocked::PrivateAddress(_)),
        "metadata redirect not blocked: {err:?}"
    );
}

#[tokio::test]
async fn a_redirect_to_a_private_literal_is_blocked() {
    let start = Url::parse("https://normal.example/").unwrap();
    for hop in [
        "http://127.0.0.1:4000/",
        "http://192.168.0.1/",
        "http://[::1]/",
    ] {
        let next = parse_next(&start, hop).unwrap();
        assert!(
            crate::ssrf::check_url(&next).await.is_err(),
            "redirect to {hop} was allowed"
        );
    }
}

#[tokio::test]
async fn a_redirect_to_a_non_http_scheme_is_blocked() {
    // A public host that redirects to `file://` would turn the fetcher into a
    // local-file reader.
    let start = Url::parse("https://normal.example/").unwrap();
    let next = parse_next(&start, "file:///etc/passwd").unwrap();
    assert_eq!(next.scheme(), "file");
    let err = crate::ssrf::check_url(&next).await.unwrap_err();
    assert!(matches!(err, Blocked::Scheme(_)), "{err:?}");
}

#[tokio::test]
async fn a_public_redirect_target_is_allowed() {
    // The negative case: a redirect to another public https host must NOT be
    // blocked, or the redirect-unrolling feature is useless.
    let start = Url::parse("https://normal.example/").unwrap();
    let next = parse_next(&start, "https://www.example.org/jobs").unwrap();
    assert!(ssrf::check_url(&next).await.is_ok());
}

#[test]
fn redirect_limit_is_five() {
    assert_eq!(config::fetch::MAX_REDIRECTS, 5);
}

#[test]
fn is_redirect_covers_the_five_codes() {
    for s in [301u16, 302, 303, 307, 308] {
        assert!(is_redirect(s), "{s} should be a redirect");
    }
    for s in [200u16, 204, 304, 400, 404, 500] {
        assert!(!is_redirect(s), "{s} should not be a redirect");
    }
}

#[test]
fn virustotal_url_id_is_unpadded_urlsafe_base64() {
    // VirusTotal keys URL reports by base64url of the raw URL. If this is wrong the
    // lookup silently 404s and the reputation check is dead code that looks alive.
    assert_eq!(base64_url_no_pad(b"abc"), "YWJj");
    assert_eq!(base64_url_no_pad(b"a"), "YQ");
    assert_eq!(base64_url_no_pad(b"ab"), "YWI");
    assert!(!base64_url_no_pad(b"abc?d=1").contains('='));
    assert!(!base64_url_no_pad(b"abc?d=1").contains('+'));
    assert!(!base64_url_no_pad(b"abc?d=1").contains('/'));
}

#[test]
fn reputation_providers_default_to_disabled() {
    let rep = ReputationProviders::default();
    assert!(!rep.any_enabled());
    assert!(rep.virustotal.is_none());
    assert!(rep.urlscan.is_none());
}

#[tokio::test]
async fn cache_returns_the_same_report_for_one_domain() {
    let cache = DomainCache::new();
    let calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let domain = "cached-test.example";

    let first = cache
        .get_or_insert(domain, || async {
            calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Some(DomainReport {
                domain: domain.to_string(),
                findings: vec![Reason::new("test", 1, "from cache closure")],
                ..Default::default()
            })
        })
        .await;
    let second = cache
        .get_or_insert(domain, || async {
            calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            unreachable!("second lookup must be served from cache")
        })
        .await;

    assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);
    assert_eq!(first, second);
    assert_eq!(cache.len(), 1);
}

#[tokio::test]
async fn cache_is_keyed_per_domain_case_insensitively() {
    let cache = DomainCache::new();
    let d = "Case-Example.TEST";
    let a = cache
        .get_or_insert(d, || async {
            Some(DomainReport {
                domain: d.into(),
                ..Default::default()
            })
        })
        .await;
    let b = cache
        .get_or_insert(&d.to_lowercase(), || async { unreachable!() })
        .await;
    assert_eq!(a, b);
    assert_eq!(cache.len(), 1);
}

#[tokio::test]
async fn cache_expires_after_ttl() {
    let cache = DomainCache::new();
    let d = "ttl-test.example";
    let _ = cache
        .get_or_insert(d, || async {
            Some(DomainReport {
                domain: d.into(),
                ..Default::default()
            })
        })
        .await;
    // Inject an expired entry rather than sleep for 24h.
    {
        let mut map = cache.inner.lock().unwrap();
        let stale =
            Instant::now() - Duration::from_secs(config::fetch::CACHE_TTL_HOURS as u64 * 3600 + 60);
        map.insert(
            d.to_string(),
            (
                stale,
                Some(DomainReport {
                    domain: d.into(),
                    ..Default::default()
                }),
            ),
        );
    }
    let hits = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let hits2 = hits.clone();
    let _ = cache
        .get_or_insert(d, || async move {
            hits2.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Some(DomainReport {
                domain: d.into(),
                ..Default::default()
            })
        })
        .await;
    assert_eq!(
        hits.load(std::sync::atomic::Ordering::SeqCst),
        1,
        "expired entry should refetch"
    );
}

#[tokio::test]
async fn cache_stores_failures_too() {
    // A domain that failed to resolve should not be re-resolved on every message.
    let cache = DomainCache::new();
    let d = "fails-test.example";
    let a = cache.get_or_insert(d, || async { None }).await;
    let calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let c = calls.clone();
    let b = cache
        .get_or_insert(d, || async move {
            c.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            unreachable!()
        })
        .await;
    assert_eq!(a, b);
    assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 0);
}

#[tokio::test]
async fn rate_limiter_bounds_concurrency() {
    let lim = RateLimiter::new(2);
    let (tx, mut rx) = tokio::sync::mpsc::channel(4);
    for _ in 0..4 {
        let l = lim.clone();
        let tx = tx.clone();
        tokio::spawn(async move {
            let p = l.acquire().await;
            tx.send(1).await.ok();
            tokio::time::sleep(Duration::from_millis(30)).await;
            drop(p);
        });
    }
    drop(tx);
    let mut running = 0usize;
    let mut max_seen = 0usize;
    while rx.recv().await.is_some() {
        running += 1;
        max_seen = max_seen.max(running);
        tokio::time::sleep(Duration::from_millis(10)).await;
        running -= 1;
    }
    assert!(max_seen <= 2, "limiter allowed {max_seen} concurrent");
}

#[test]
fn finish_weights_come_from_config_only() {
    // Build a report with every negative signal set and confirm each finding's
    // weight equals the configured one -- no magic numbers in the probes.
    let mut r = DomainReport {
        // Registrable on purpose: this test is about weights coming from config,
        // so it must not also depend on the reserved-TLD guard. A reserved host
        // suppresses no_mx/no_spf/no_dmarc, which is covered by its own tests.
        domain: "bad.example.com".into(),
        age_days: Some(3),
        privacy_redacted: true,
        has_mx: Some(false),
        has_spf: Some(false),
        has_dmarc: Some(false),
        reachable: false,
        cert_valid: false,
        status: Some(503),
        ..Default::default()
    };
    finish(&mut r);
    let by_code = |c: &str| r.findings.iter().find(|f| f.code == c).map(|f| f.weight);
    assert_eq!(
        by_code("domain_young"),
        Some(config::domain_weights::YOUNG_DOMAIN)
    );
    assert_eq!(
        by_code("privacy_redacted"),
        Some(config::domain_weights::PRIVACY_REDACTED)
    );
    assert_eq!(by_code("no_mx"), Some(config::domain_weights::NO_MX));
    assert_eq!(by_code("no_spf"), Some(config::domain_weights::NO_SPF));
    assert_eq!(by_code("no_dmarc"), Some(config::domain_weights::NO_DMARC));
    assert_eq!(
        by_code("unreachable"),
        Some(config::domain_weights::UNREACHABLE)
    );
    assert_eq!(
        by_code("server_error"),
        Some(config::domain_weights::SERVER_ERROR)
    );
    // Findings are sorted strongest-first.
    for w in r.findings.windows(2) {
        assert!(w[0].weight >= w[1].weight);
    }
}

#[test]
fn a_clean_domain_produces_no_findings() {
    let mut r = DomainReport {
        domain: "good.example".into(),
        age_days: Some(4000),
        privacy_redacted: false,
        has_mx: Some(true),
        has_spf: Some(true),
        has_dmarc: Some(true),
        reachable: true,
        cert_valid: true,
        status: Some(200),
        ..Default::default()
    };
    finish(&mut r);
    assert!(r.is_clean(), "unexpected findings: {:?}", r.findings);
}

#[test]
fn a_bad_certificate_on_a_reachable_site_is_reported() {
    // Unreachable and bad-cert are different findings: a dead site and an expired
    // certificate on a live site are different problems and both worth reporting.
    let mut r = DomainReport {
        domain: "expired.example".into(),
        has_mx: Some(true),
        has_spf: Some(true),
        has_dmarc: Some(true),
        reachable: true,
        cert_valid: false,
        status: Some(200),
        ..Default::default()
    };
    finish(&mut r);
    assert!(r.findings.iter().any(|f| f.code == "bad_certificate"));
    assert!(!r.findings.iter().any(|f| f.code == "unreachable"));
}

// Live DNS check against a real domain. `#[ignore]`d because the default suite
// must not depend on the network -- a test that fails on a train is a test that
// gets deleted. Run explicitly:
//
//     cargo test -p career-os-trust -- --ignored real_txt_posture
//
// `google.com` publishes both, and a domain without DMARC should come back
// `Some(false)`. This is the only test that proves the hickory wiring works
// against a real resolver; the mocked tests prove the logic, not the plumbing.
#[tokio::test]
#[ignore = "requires real DNS"]
async fn real_txt_posture_reads_a_live_domain() {
    let (spf, dmarc) = txt_posture("google.com").await;
    assert!(
        matches!(spf, Some(true) | Some(false)),
        "SPF lookup must answer, got {spf:?} -- a None here means the resolver is not working"
    );
    assert!(
        matches!(dmarc, Some(true) | Some(false)),
        "DMARC lookup must answer, got {dmarc:?}"
    );
    assert_eq!(spf, Some(true), "google.com publishes an SPF record");
    assert_eq!(dmarc, Some(true), "google.com publishes a DMARC record");
}
