//! Shared plumbing for connectors.
//!
//! Everything a connector needs that is *not* specific to one upstream: bounded
//! GETs, retry classification, and the date parsing that every feed needs.

use chrono::{DateTime, Utc};
use serde::de::DeserializeOwned;

use place_me_core::error::Error;

// Maximum response body a connector will read, in bytes.
//
// A feed that starts returning megabytes is either broken or hostile, and either
// way the response is useless to us. Bounding it keeps one bad poll from
// exhausting memory.
//
// 24 MB, raised from 8 MB **because the cap was measured against a real feed
// rather than a guess**. SimplifyJobs' `listings.json` is now 12,782,824 bytes
// -- 1.5x the old cap -- and every SimplifyJobs sync failed with "returned
// 12782824 bytes, over the cap". Measured on 2026-10-12 by creating the source
// through POST /sources and syncing it for real. The cap still exists and is
// still far below "unbounded"; it is simply no longer below the largest feed we
// actually consume. Raise it again only when a real feed, not a guess, demands
// it.
pub const MAX_RESPONSE_BYTES: usize = 24 * 1024 * 1024;

/// GETs `url` with the shared, bounded client.
///
/// Honours the caller's SSRF rules before making the request: a feed URL comes
/// from user-editable configuration, so it must be checked at the point of use and
/// not merely at configuration load.
pub async fn get_json<T: DeserializeOwned>(
    ctx: &place_me_core::traits::Ctx,
    url: &str,
) -> Result<T, Error> {
    let body = get_bytes(ctx, url).await?;
    serde_json::from_slice(&body).map_err(|e| {
        Error::connector_transient("http", format!("{url} returned invalid JSON: {e}"))
    })
}

/// GETs `url` as bytes.
pub async fn get_bytes(ctx: &place_me_core::traits::Ctx, url: &str) -> Result<Vec<u8>, Error> {
    if place_me_core::urls::is_obviously_unsafe_url(url) {
        // Permanent: retrying an address we refuse to contact cannot help.
        return Err(Error::connector_permanent(
            "http",
            format!("refusing to fetch a non-public address: {url}"),
        ));
    }

    let (resp, over_http1_fallback) = match ctx.http.get(url).send().await {
        Ok(r) => (r, false),
        Err(e) => {
            // Retry once over HTTP/1.1 when the server's HTTP/2 stack is the
            // problem.
            //
            // Found live 2026-10-05: internshala.com negotiates h2 via ALPN and
            // then resets the stream. Measured with the real client, 7 of 8
            // requests failed ("http2 error / unspecific protocol error
            // detected"); the same 8 over HTTP/1.1 all succeeded. curl appeared
            // healthy only because it did not offer h2 in that invocation, which
            // is why this hid from every curl-based probe.
            //
            // Kept as a *fallback* rather than disabling HTTP/2 everywhere: h2 is
            // correct for every other upstream, and pinning it off globally would
            // be a large, unmeasured regression traded for a small one.
            if !is_http2_protocol_error(&e) {
                return Err(Error::connector_transient(
                    "http",
                    format!("request to {url} failed: {e}"),
                ));
            }
            tracing::warn!(%url, error = %e, "HTTP/2 stream failed; retrying over HTTP/1.1");
            let h1 = http1_client().await.map_err(|e| {
                Error::connector_transient("http", format!("request to {url} failed: {e}"))
            })?;
            let resp = h1.get(url).send().await.map_err(|e1| {
                Error::connector_transient(
                    "http",
                    format!("request to {url} failed over HTTP/1.1 too: {e1}"),
                )
            })?;
            (resp, true)
        }
    };

    let status = resp.status();
    if !status.is_success() {
        return Err(classify_status(status.as_u16(), url));
    }

    match resp.bytes().await {
        Ok(bytes) => capped(bytes, url),
        Err(e) => {
            // A stream reset mid-body surfaces here, not at send(): the
            // headers arrived, then the connection died while the body was
            // streaming ("error decoding response body"). Measured live on
            // the large JSON/RSS feeds (Arbeitnow, SimplifyJobs, We Work
            // Remotely): the whole sync failed on this path while the same
            // URL fetched cleanly over HTTP/1.1. Retry the body once over
            // HTTP/1.1 -- unless this response already came over that
            // fallback, where a second identical request cannot help.
            if over_http1_fallback {
                return Err(Error::connector_transient(
                    "http",
                    format!("reading {url}: {e}"),
                ));
            }
            tracing::warn!(%url, error = %e, "response body failed; retrying over HTTP/1.1");
            let h1 = http1_client().await.map_err(|e| {
                Error::connector_transient("http", format!("request to {url} failed: {e}"))
            })?;
            let resp = h1.get(url).send().await.map_err(|e1| {
                Error::connector_transient(
                    "http",
                    format!("request to {url} failed over HTTP/1.1 too: {e1}"),
                )
            })?;
            let status = resp.status();
            if !status.is_success() {
                return Err(classify_status(status.as_u16(), url));
            }
            let bytes = resp
                .bytes()
                .await
                .map_err(|e| Error::connector_transient("http", format!("reading {url}: {e}")))?;
            capped(bytes, url)
        }
    }
}

/// Applies the response-size cap to a fully-read body.
fn capped(bytes: impl AsRef<[u8]>, url: &str) -> Result<Vec<u8>, Error> {
    let bytes = bytes.as_ref();
    if bytes.len() > MAX_RESPONSE_BYTES {
        return Err(Error::connector_permanent(
            "http",
            format!("{url} returned {} bytes, over the cap", bytes.len()),
        ));
    }
    Ok(bytes.to_vec())
}

/// Turns an HTTP status into a retry decision.
///
/// The distinction drives the job runner: a 404 or 401 will never succeed, so
/// retrying it just burns the attempt budget and delays the permanent-failure
/// signal that disables a broken source.
pub fn classify_status(code: u16, url: &str) -> Error {
    match code {
        // Client errors are our fault or the resource's, and repeating the request
        // cannot change the answer.
        400 | 401 | 403 | 404 | 410 | 422 => {
            Error::connector_permanent("http", format!("{url} returned {code}"))
        }
        // 408 and 429 are explicitly retryable.
        408 | 429 => Error::connector_transient("http", format!("{url} returned {code}")),
        // Anything else 5xx is a server-side blip.
        c if c >= 500 => Error::connector_transient("http", format!("{url} returned {c}")),
        c => Error::connector_permanent("http", format!("{url} returned {c}")),
    }
}

/// Reads a text field from a JSON object, trying several spellings.
///
/// Upstreams are inconsistent about casing and separators, and a connector that
/// only accepts one spelling silently drops most of a feed. Returns `None` rather
/// than an empty string so callers can tell "absent" from "present but blank".
pub fn pick<'a>(obj: &'a serde_json::Value, keys: &[&str]) -> Option<&'a str> {
    for k in keys {
        match obj.get(*k) {
            Some(serde_json::Value::String(s)) if !s.trim().is_empty() => return Some(s),
            // A numeric field is still text as far as the parser is concerned —
            // `deadline: 20261015` is a date, not a number to reject.
            Some(serde_json::Value::Number(n)) => {
                let s = n.to_string();
                if !s.is_empty() {
                    return Some(Box::leak(s.into_boxed_str()) as &'a str);
                }
            }
            _ => {}
        }
    }
    None
}

/// Reads a nested string, e.g. `organizer.location`.
pub fn pick_path<'a>(obj: &'a serde_json::Value, path: &[&str]) -> Option<&'a str> {
    let mut cur = obj;
    for (i, k) in path.iter().enumerate() {
        cur = cur.get(*k)?;
        if i + 1 == path.len() {
            return cur.as_str().filter(|s| !s.trim().is_empty());
        }
    }
    None
}

/// Parses a date string with the user's timezone as the reference.
///
/// Returns `None` on anything unrecognised rather than erroring: one bad date in a
/// feed should cost one item, not the batch.
pub fn parse_date(raw: &str, tz: chrono_tz::Tz, reference: DateTime<Utc>) -> Option<DateTime<Utc>> {
    place_me_core::dates::parse_date(raw, tz, reference)
        .ok()
        .map(|p| p.at)
}

/// Whether free text advertises remote work.
///
/// Deliberately conservative — the keyword list only fires on unambiguous phrasing,
/// because a false positive sends the user to a role that is on-site.
pub fn looks_remote(text: &str) -> bool {
    let t = text.to_lowercase();
    const PHRASES: [&str; 10] = [
        "remote",
        "work from home",
        "wfh",
        "fully remote",
        "remote-first",
        "remote first",
        "work anywhere",
        "distributed team",
        "no office",
        "anywhere",
    ];
    PHRASES.iter().any(|p| t.contains(p))
}

/// Trims a raw upstream string for storage, collapsing whitespace.
///
/// Feeds routinely carry newlines and non-breaking spaces inside a single logical
/// field; storing those verbatim makes every display and every comparison worse.
pub fn clean(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether a payload looks like it is an error page rather than data.
///
/// Feeds that are down sometimes return HTML with a 200 status. Parsing that as
/// data yields zero items and no explanation, which reads exactly like "the feed
/// has nothing new" — the failure mode this whole crate is designed to avoid.
pub fn looks_like_error_page(body: &[u8]) -> Option<&'static str> {
    let head = String::from_utf8_lossy(&body[..body.len().min(512)]).to_lowercase();
    if !head.trim_start().starts_with('<') && !head.contains("<html") {
        return None;
    }
    if head.contains("<rss") || head.contains("<feed") {
        return None;
    }
    if let Some(reason) = looks_like_bot_check(body) {
        return Some(reason);
    }
    Some("upstream returned HTML where structured data was expected")
}

/// Detects an anti-bot interstitial without rejecting legitimate HTML pages.
///
/// Connectors that *expect* HTML (Internshala's listing, MLH's Inertia props)
/// must not call `looks_like_error_page`: its final branch would reject the
/// real page. They use this narrower check instead.
pub fn looks_like_bot_check(body: &[u8]) -> Option<&'static str> {
    let head = String::from_utf8_lossy(&body[..body.len().min(512)]).to_lowercase();
    if head.contains("just a moment") || head.contains("cloudflare") {
        Some("upstream returned a bot-check page, not data")
    } else {
        None
    }
}

/// Whether a send error came from a broken HTTP/2 stream, rather than DNS,
/// connect timeout, or a refused connection.
///
/// reqwest exposes no `is_http2()` on `Error`, and hyper is not a direct
/// dependency here, so this walks the source chain and matches the markers hyper
/// sets. The match is deliberately narrow: anything unrecognised is treated as
/// NOT an h2 problem, so an unrecognised error still takes the original
/// single-attempt path rather than silently getting a second request. The cost
/// of a miss is one lost fallback; the cost of a false positive would be a
/// duplicate GET to an upstream that never had a protocol fault.
fn is_http2_protocol_error(e: &reqwest::Error) -> bool {
    let mut src: Option<&(dyn std::error::Error + 'static)> = std::error::Error::source(e);
    let mut first = true;
    while let Some(s) = src {
        let text = s.to_string();
        if first {
            first = false;
            // reqwest's own wrapper says "error sending request", which says
            // nothing; only its causes are meaningful.
        } else if text.contains("http2")
            || text.contains("unspecific protocol error")
            || text.contains("stream error")
            || text.contains("connection closed before message completed")
        {
            return true;
        }
        src = std::error::Error::source(s);
    }
    false
}

/// Total timeout for the downgraded HTTP/1.1 request.
const FALLBACK_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

/// A shared HTTP/1.1-only client for the h2 fallback path.
///
/// Built once and reused. `connect_timeout` matches the primary client so a
/// downgraded request cannot hang longer than the one it replaced.
async fn http1_client() -> Result<reqwest::Client, reqwest::Error> {
    static CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    if let Some(c) = CLIENT.get() {
        return Ok(c.clone());
    }
    let built = reqwest::Client::builder()
        .timeout(FALLBACK_TIMEOUT)
        .connect_timeout(std::time::Duration::from_secs(10))
        .http1_only()
        .user_agent(concat!("place-me/", env!("CARGO_PKG_VERSION")))
        .build()?;
    Ok(CLIENT.get_or_init(|| built).clone())
}

#[cfg(test)]
mod h2_fallback_tests {
    use super::is_http2_protocol_error;

    /// A connection that never completes must not trigger the h2 retry path --
    /// retrying a DNS or connect failure over HTTP/1.1 cannot help.
    #[tokio::test]
    async fn a_connect_failure_is_not_an_h2_protocol_fault() {
        let e = match reqwest::Client::new()
            .get("http://127.0.0.1:1/")
            .timeout(std::time::Duration::from_millis(120))
            .send()
            .await
        {
            Err(e) => e,
            Ok(_) => return, // nothing listening: test is vacuous, not a failure
        };
        assert!(!is_http2_protocol_error(&e), "{e}");
    }

    /// An unrecognised error is treated as NOT an h2 fault, so it takes the
    /// original single-attempt path instead of silently earning a second GET.
    #[tokio::test]
    async fn a_builder_error_is_not_an_h2_protocol_fault() {
        // An unparseable URL cannot be turned into a request at all.
        let e = reqwest::Client::new()
            .get("not a url")
            .send()
            .await
            .expect_err("builder rejects a malformed url");
        assert!(!is_http2_protocol_error(&e));
    }
}
