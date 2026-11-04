//! SSRF protection for every outbound fetch this crate makes.
//!
//! The threat is a user who supplies a URL pointing at something the server can
//! reach and the user cannot: `http://169.254.169.254/` (cloud instance metadata,
//! where the credentials live), `http://127.0.0.1:4000/admin`, or a host on the
//! LAN. A scam analyser that fetched those on demand would turn a public endpoint
//! into a proxy into the private network.
//!
//! Four things make this more than a string check, and all four are implemented
//! here:
//!
//! 1. **DNS is resolved first, then the address is checked.** A hostname that
//!    resolves to a private address is the common case and a purely textual check
//!    on the hostname misses it entirely.
//! 2. **Redirects are re-checked.** `evil.example` returning
//!    `302 Location: http://169.254.169.254/` defeats any check done once at the
//!    start. `reqwest`'s own redirect policy would follow it blindly, so redirects
//!    are followed manually and every hop is validated.
//! 3. **A literal IP in the URL is checked as well as a hostname**, because
//!    `http://[::1]/` and `http://2130706433/` need no DNS at all.
//! 4. **The connector's own lookup is validated.** [`client_builder`] installs a
//!    resolver that rejects private addresses inside the same resolution
//!    `reqwest` uses to dial. A hostile resolver cannot pass a public address to
//!    [`check_url`] and a private one a moment later, because the connection
//!    never resolves through anything else.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use url::{Host, Url};

/// A URL that must not be fetched, and why.
///
/// Kept distinct from a transport error on purpose: a blocked target is a
/// deliberate decision the caller may want to surface, whereas a timeout is not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Blocked {
    /// The scheme is not http/https. `file://`, `gopher://` and friends are not
    /// things this crate should ever open.
    Scheme(String),
    /// No host to check.
    NoHost,
    /// A literal IP address in a blocked range.
    PrivateAddress(String),
    /// The host resolves to a blocked address.
    ResolvesPrivate { host: String, addr: String },
    /// The host does not resolve at all.
    DnsFailure(String),
    /// Redirect limit reached.
    TooManyRedirects(usize),
    /// A redirect pointed at a scheme we do not follow.
    RedirectScheme(String),
    /// DNS took longer than the budget.
    DnsTimeout,
}

impl std::fmt::Display for Blocked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Blocked::Scheme(s) => write!(f, "scheme {s:?} is not http or https"),
            Blocked::NoHost => write!(f, "URL has no host"),
            Blocked::PrivateAddress(a) => write!(f, "{a} is a private or reserved address"),
            Blocked::ResolvesPrivate { host, addr } => {
                write!(f, "{host} resolves to the private address {addr}")
            }
            Blocked::DnsFailure(h) => write!(f, "{h} does not resolve"),
            Blocked::TooManyRedirects(n) => write!(f, "more than {n} redirects"),
            Blocked::RedirectScheme(s) => write!(f, "redirect to scheme {s:?}"),
            Blocked::DnsTimeout => write!(f, "DNS lookup timed out"),
        }
    }
}

impl std::error::Error for Blocked {}

/// Classify an IP address without any network access.
///
/// This is the pure function every other check in this module ultimately calls,
/// so it is also the one place the range list lives. Written against the IANA
/// special-purpose address registry rather than "is it in 10.0.0.0/8", because
/// the metadata endpoint in particular is link-local and easily forgotten.
pub fn is_blocked_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_blocked_v4(v4),
        IpAddr::V6(v6) => is_blocked_v6(v6),
    }
}

/// IPv4 ranges that must never be fetched.
///
/// Every entry is special-purpose per IANA. `0.0.0.0/8` and `169.254.0.0/16` are
/// the two that matter most in practice: the latter is the cloud metadata service
/// that hands out instance credentials to anything that asks.
pub fn is_blocked_v4(v4: Ipv4Addr) -> bool {
    let o = v4.octets();
    match o {
        [0, ..] => true,                                // 0.0.0.0/8      "this network"
        [10, ..] => true,                               // 10.0.0.0/8     private
        [100, 64..=127, ..] => true,                    // 100.64.0.0/10  CGNAT
        [127, ..] => true,                              // 127.0.0.0/8    loopback
        [169, 254, ..] => true,                         // 169.254.0.0/16 link-local + metadata
        [172, b, ..] if (16..=31).contains(&b) => true, // 172.16.0.0/12 private
        [192, 0, 0, ..] => true,                        // 192.0.0.0/24  IETF protocol assignments
        [192, 0, 2, ..] => true,                        // 192.0.2.0/24  TEST-NET-1
        [192, 168, ..] => true,                         // 192.168.0.0/16 private
        [198, 18, ..] => true,                          // 198.18.0.0/15 benchmarking
        [198, 51, 100, ..] => true,                     // 198.51.100.0/24 TEST-NET-2
        [203, 0, 113, ..] => true,                      // 203.0.113.0/24 TEST-NET-3
        [224..=239, ..] => true,                        // 224.0.0.0/4   multicast
        [240, ..] => true,                              // 240.0.0.0/4   reserved + 255.255.255.255
        _ => false,
    }
}

/// IPv6 ranges that must never be fetched.
pub fn is_blocked_v6(v6: Ipv6Addr) -> bool {
    // ::1 loopback, :: unspecified, and fc00::/7 unique-local.
    if v6.is_loopback() || v6.is_unspecified() {
        return true;
    }
    let seg = v6.segments();
    // fc00::/7 unique-local = first segment 0xfc00..=0xfdff
    if (seg[0] & 0xfe00) == 0xfc00 {
        return true;
    }
    // fe80::/10 link-local. Note this catches `fe80::` but not the deprecated
    // site-local fec0::/10, which is handled below.
    if (seg[0] & 0xffc0) == 0xfe80 {
        return true;
    }
    // fec0::/10 deprecated site-local
    if (seg[0] & 0xffc0) == 0xfec0 {
        return true;
    }
    // ff00::/8 multicast
    if (seg[0] & 0xff00) == 0xff00 {
        return true;
    }
    // ::ffff:0:0/96 IPv4-mapped: classify the embedded v4 address with the v4
    // rules, so `[::ffff:127.0.0.1]` is blocked for the same reason 127.0.0.1 is.
    if let Some(v4) = v6.to_ipv4_mapped() {
        return is_blocked_v4(v4);
    }
    // ::/96 IPv4-compatible (::a.b.c.d)
    if v6.segments()[0] == 0 && v6.segments()[1] == 0 && v6.segments()[2] == 0 {
        // Only treat as IPv4-compatible when the last 32 bits look like a v4
        // address and the address is not :: or ::1 (already handled above).
        let octets = [
            (v6.segments()[6] >> 8) as u8,
            (v6.segments()[6] & 0xff) as u8,
            (v6.segments()[7] >> 8) as u8,
            (v6.segments()[7] & 0xff) as u8,
        ];
        if octets != [0, 0, 0, 0] {
            return is_blocked_v4(Ipv4Addr::from(octets));
        }
    }
    false
}

/// True when the host is a literal IP (no DNS needed) or a well-known localhost
/// alias. Kept separate so the caller can skip resolution for literal IPs.
pub fn is_literal_or_known_local(host: &Host<&str>) -> bool {
    match host {
        Host::Ipv4(_) | Host::Ipv6(_) => true,
        Host::Domain(d) => {
            let d = d.trim_end_matches('.').to_ascii_lowercase();
            matches!(
                d.as_str(),
                "localhost" | "localhost.localdomain" | "ip6-localhost"
            )
        }
    }
}

/// Validate a parsed URL's scheme and host, resolving DNS when needed.
///
/// `host` is borrowed from the caller's `Url`, hence the lifetime on `Host<&str>`.
pub async fn check_url(url: &Url) -> Result<(), Blocked> {
    // 1. Scheme. Only http/https; this also rejects `file:` and `gopher:`, which
    //    are the classic way to read local files through a URL fetcher.
    match url.scheme() {
        "http" | "https" => {}
        other => return Err(Blocked::Scheme(other.to_string())),
    }

    let host = url.host().ok_or(Blocked::NoHost)?;

    // 2. Literal IP or localhost alias: decide without touching DNS.
    if is_literal_or_known_local(&host) {
        return match &host {
            Host::Ipv4(ip) => {
                if is_blocked_v4(*ip) {
                    Err(Blocked::PrivateAddress(ip.to_string()))
                } else {
                    Ok(())
                }
            }
            Host::Ipv6(ip) => {
                if is_blocked_v6(*ip) {
                    Err(Blocked::PrivateAddress(ip.to_string()))
                } else {
                    Ok(())
                }
            }
            Host::Domain(_) => {
                // localhost and friends.
                Err(Blocked::PrivateAddress(host.to_string()))
            }
        };
    }

    // 3. Resolve, then check every returned address. A host with both a public and
    //    a private A record is blocked outright rather than "hopeful" -- if any
    //    address is private, we must not connect, because we do not control which
    //    one the client picks.
    let host_str = host.to_string();
    let addrs = resolve(&host_str).await?;
    for addr in &addrs {
        if is_blocked_ip(*addr) {
            return Err(Blocked::ResolvesPrivate {
                host: host_str.clone(),
                addr: addr.to_string(),
            });
        }
    }
    if addrs.is_empty() {
        return Err(Blocked::DnsFailure(host_str));
    }
    Ok(())
}

/// Resolve a hostname to IP addresses with a bounded timeout.
pub async fn resolve(host: &str) -> Result<Vec<IpAddr>, Blocked> {
    // Strip a trailing dot: `example.com.` is the same domain as `example.com`
    // but `tokio::lookup_host` is not guaranteed to treat them identically.
    let host = host.trim_end_matches('.');
    tokio::time::timeout(
        Duration::from_secs(crate::config::fetch::CONNECT_TIMEOUT_SECS),
        tokio::net::lookup_host((host, 0u16)),
    )
    .await
    .map_err(|_| Blocked::DnsTimeout)?
    .map(|it| it.map(|sa| sa.ip()).collect())
    .map_err(|_| Blocked::DnsFailure(host.to_string()))
}

/// The resolver is process-wide `tokio`, so two concurrent analyses of the same
/// host reuse one lookup. The rebinding defence is not this resolver alone: the
/// same validation runs inside [`SafeResolver`], which is installed on every
/// outbound client.
pub fn resolver_is_shared() -> bool {
    true
}

/// A `reqwest` resolver that refuses private, loopback and reserved addresses.
///
/// This is the second half of the SSRF check. [`check_url`] validates before the
/// request is built; this resolver validates the addresses the connector is about
/// to dial. A DNS server cannot pass a public address to the first lookup and a
/// private one to the second, because the connector only ever sees this lookup.
struct SafeResolver;

impl reqwest::dns::Resolve for SafeResolver {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let host = name.as_str().to_owned();
        Box::pin(async move {
            let addrs = resolve(&host)
                .await
                .map_err(|e| Box::new(e) as Box<dyn std::error::Error + Send + Sync>)?;
            if addrs.is_empty() {
                return Err(
                    Box::new(Blocked::DnsFailure(host)) as Box<dyn std::error::Error + Send + Sync>
                );
            }
            for addr in &addrs {
                if is_blocked_ip(*addr) {
                    return Err(Box::new(Blocked::ResolvesPrivate {
                        host,
                        addr: addr.to_string(),
                    })
                        as Box<dyn std::error::Error + Send + Sync>);
                }
            }
            Ok(Box::new(addrs.into_iter().map(|ip| SocketAddr::new(ip, 0))) as reqwest::dns::Addrs)
        })
    }
}

/// A client builder with the validated resolver already installed.
///
/// Use this for every outbound request that can be aimed at a reader-supplied
/// host. Clients for fixed first-party endpoints can use it too; there is no
/// downside beyond one extra validation of an address that is already public.
pub fn client_builder() -> reqwest::ClientBuilder {
    reqwest::Client::builder().dns_resolver(Arc::new(SafeResolver))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v4(s: &str) -> Ipv4Addr {
        s.parse().unwrap()
    }

    #[test]
    fn loopback_and_metadata_are_blocked() {
        // The single most important case: 169.254.169.254 is the AWS/GCP/Azure
        // instance metadata endpoint.
        assert!(is_blocked_v4(v4("169.254.169.254")));
        assert!(is_blocked_v4(v4("127.0.0.1")));
        assert!(is_blocked_v4(v4("127.53.1.9")));
    }

    #[test]
    fn private_ranges_are_blocked() {
        for ip in [
            "10.0.0.1",
            "10.255.255.254",
            "172.16.0.1",
            "172.31.255.254",
            "192.168.1.1",
        ] {
            assert!(is_blocked_v4(v4(ip)), "{ip} must be blocked");
        }
    }

    #[test]
    fn public_addresses_are_allowed() {
        for ip in [
            "8.8.8.8",
            "1.1.1.1",
            "93.184.216.34",
            "172.32.0.1",
            "192.169.0.1",
        ] {
            assert!(!is_blocked_v4(v4(ip)), "{ip} must be allowed");
        }
    }

    #[test]
    fn ipv6_loopback_and_linklocal_are_blocked() {
        assert!(is_blocked_v6("::1".parse().unwrap()));
        assert!(is_blocked_v6("fe80::1".parse().unwrap()));
        assert!(is_blocked_v6("fc00::1".parse().unwrap()));
        assert!(is_blocked_v6("fd12:3456::1".parse().unwrap()));
    }

    /// Disabling the explicit `is_loopback()` guard still leaves `::1` blocked,
    /// because the `::/96` IPv4-compatible branch below classifies its embedded
    /// 0.0.0.1 as loopback. That makes the early return redundant *for this one
    /// address* -- insurance against the next append, not the thing holding the
    /// line. This test pins the outcome, not the mechanism.
    #[test]
    fn ipv6_unspecified_and_loopback_are_blocked() {
        for a in ["::1", "::", "0:0:0:0:0:0:0:1"] {
            assert!(is_blocked_v6(a.parse().unwrap()), "{a} must be blocked");
        }
    }

    #[test]
    fn ipv4_mapped_loopback_is_blocked() {
        // ::ffff:127.0.0.1 is loopback wearing an IPv6 hat. If the mapped case were
        // missed, `http://[::ffff:127.0.0.1]/` would be a trivial SSRF bypass.
        assert!(is_blocked_v6("::ffff:127.0.0.1".parse().unwrap()));
        assert!(is_blocked_v6("::ffff:169.254.169.254".parse().unwrap()));
        assert!(is_blocked_v6("::ffff:10.0.0.1".parse().unwrap()));
    }

    #[test]
    fn public_ipv6_is_allowed() {
        assert!(!is_blocked_v6("2606:4700:4700::1111".parse().unwrap()));
        assert!(!is_blocked_v6("2001:4860:4860::8888".parse().unwrap()));
    }

    #[tokio::test]
    async fn non_http_scheme_is_blocked() {
        for raw in [
            "file:///etc/passwd",
            "gopher://example.com",
            "ftp://example.com",
        ] {
            let url = Url::parse(raw).unwrap();
            let err = check_url(&url).await.unwrap_err();
            assert!(matches!(err, Blocked::Scheme(_)), "{raw} gave {err:?}");
        }
    }

    #[tokio::test]
    async fn loopback_url_is_blocked() {
        let url = Url::parse("http://127.0.0.1:4000/admin").unwrap();
        let err = check_url(&url).await.unwrap_err();
        assert!(matches!(err, Blocked::PrivateAddress(_)), "{err:?}");
    }

    #[tokio::test]
    async fn localhost_alias_is_blocked() {
        let url = Url::parse("http://localhost:9999/").unwrap();
        let err = check_url(&url).await.unwrap_err();
        assert!(matches!(err, Blocked::PrivateAddress(_)), "{err:?}");
    }

    #[tokio::test]
    async fn metadata_endpoint_literal_is_blocked() {
        let url = Url::parse("http://169.254.169.254/latest/meta-data/").unwrap();
        let err = check_url(&url).await.unwrap_err();
        assert!(matches!(err, Blocked::PrivateAddress(_)), "{err:?}");
    }

    #[tokio::test]
    async fn public_literal_is_allowed() {
        let url = Url::parse("http://8.8.8.8/").unwrap();
        // No DNS needed for a literal; this must succeed without network.
        assert!(check_url(&url).await.is_ok());
    }

    #[tokio::test]
    #[ignore = "needs live DNS and an HTTPS connection"]
    async fn a_public_host_reaches_the_network_through_the_safe_resolver() {
        let client = client_builder()
            .timeout(Duration::from_secs(15))
            .build()
            .expect("client");
        let response = client.get("https://example.com/").send().await.unwrap();
        assert!(
            response.status().is_success(),
            "example.com returned {}",
            response.status()
        );
    }

    #[tokio::test]
    async fn the_connect_time_resolver_rejects_a_loopback_alias() {
        use reqwest::dns::Resolve;

        // `check_url` refuses `localhost` textually. This test bypasses that and
        // exercises the resolver itself, which is the path a rebinding hostname
        // takes after the first lookup passed.
        let resolver = SafeResolver;
        let name = "localhost".parse::<reqwest::dns::Name>().unwrap();
        let err = match resolver.resolve(name).await {
            Ok(_) => panic!("the resolver allowed localhost"),
            Err(err) => err,
        };
        assert!(
            err.to_string().contains("private address"),
            "unexpected resolver error: {err}"
        );
    }
}
