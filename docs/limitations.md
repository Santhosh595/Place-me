# Limitations

What this system does not do, stated plainly. Where something is partial, the
unfinished part is named.

## Trust scoring is heuristic and static

The live analyzer applies deterministic text rules and optional domain
inspection. It has no model of intent, conversation history, or sender
reputation across messages. A match can raise a verdict; a missing match does
not prove an offer is genuine.

- Fee negation is clause-scoped: recognized no-fee and waived-fee phrases
  suppress that local fee match, while a separate payment demand in a later
  clause still counts.
- Optional domain inspection checks a limited set of DNS, TLS and reachability
  signals. It can be incomplete, fail, or miss a convincing impersonation on a
  correctly configured domain.
- The rules have not been calibrated against an independently adjudicated
  corpus. Expect false positives and false negatives.

The live `POST /api/trust/analyze` path does not call a language model.
`crates/trust/src/llm.rs` contains an experimental explanation helper with
clamping tests, but no live route invokes it.

## OCR requires local tools and has limited coverage

Scanned PDFs and images need Tesseract 5 and Poppler `pdftoppm` on `PATH`. They
are not bundled. Without them the API returns an unavailable OCR result rather
than silently returning empty text. Windows users must install both separately.

- Up to 10 pages are rasterised and OCR'd; longer scans are truncated.
- The tested language is English. Skewed pages, handwriting, low-resolution
  scans and non-English text are not covered.
- Blank images return a low-confidence Caution; an unreadable image returns a
  `422`.
- Upload size and extracted text are capped.

## Gmail is read-only

The integration requests a read-only scope and stores the token encrypted under
the data directory. `GET /integrations/gmail/messages` lists recent message
metadata (From, Subject, Date, snippet). It does not parse confirmations, change
an application, or send mail.

A live OAuth exchange and refresh against Google have not been run here because
no client credentials are configured. The refresh and parsing paths are covered
by fixture tests.

## Content publishing is partially verified

The composer, queue, media upload, scheduled publisher, failure recording and
manual retry work locally. The real platform calls are not verified: no Dev.to,
Hashnode, LinkedIn or X credentials are configured. LinkedIn and X publish text
plus one image or one video; their live media flows are untested. Reddit,
Hacker News, Devpost, Product Hunt and Medium are manual handoffs.

## Domain intelligence is shallow

The analyzer can read DNS TXT records for DMARC/SPF, registration age and
redirect chains. It does not monitor certificate transparency, inspect WHOIS
registrants, keep passive DNS history, or query reputation feeds by default. A
newly registered impersonating domain with correct DMARC can look clean.

## Exchange rates are static

Rupee/dollar/pound/euro conversions use fixed rates. A verdict must be
reproducible, and an amount that flips with a live exchange rate is not a
verdict. The cost is that a badly wrong rate misclassifies offers near a
threshold.

## Connectors cover a narrow set of sources

Several connectors fetch live public data. Their limits are real:

- Rate limits and uptime belong to the sites. A failing source backs off and is
  marked failing with the upstream error; it is not retried forever.
- HTML scraping is brittle. Internshala and some student-programme sources
  depend on page structure and can break when a site changes.
- Public feeds can change shape. A schema change shows up as a failed source,
  not as invented rows.
- The curated perk catalogue is static. Links were checked when written, but a
  provider can change eligibility, pricing or its URL without notice.
- robots.txt paths are respected, but a final legal review of every site's
  terms is incomplete.

## Browser apply needs a desktop and is not a guaranteed submission

The ATS form filler uses a visible Chrome window. It needs a desktop session and
a logged-in profile. It prepares fields and stops at the submit step; a real
submission was not tested because that would send a real application.

- Only Greenhouse was exercised on a live open form. Ashby and Lever field
  filling is partial, and Workday submit is intentionally disabled.
- CAPTCHAs and site challenges are not solved. The worker refuses to continue.
- Background preparation still needs the desktop session and a saved login.
- A site redesign can break selectors until they are updated.

## Notifications are locally verified

The scheduler, quiet hours, dedupe window and digest assembly were tested
against a local ntfy listener. Real Telegram, SMTP, Discord and external ntfy
delivery were not tested because no credentials or hosts are configured.
End-to-end reminder delivery before a deadline is not proven.

## Single-user authentication and local data

- There are no accounts, roles or per-user isolation. The optional app lock is
  one password for the whole install, with no email reset, MFA or recovery code.
- The lock's session cookie is HttpOnly and SameSite=Strict but not `Secure`,
  because the default deployment is plain HTTP on loopback. Use TLS before
  exposing the app.
- Setting `API_KEY` protects the HTTP surface, but keys in the settings database
  are stored in plaintext and returned only as a last-four hint. There is no
  OS keyring integration or automatic secret rotation.
- Uploaded documents are analysed in memory and not persisted. Trust reports
  store the submitted text and URL, so those retain whatever the source
  contained.
- The app makes no telemetry or analytics calls. Outbound requests are limited
  to connectors, configured model providers, notification channels and the
  private browser.
- Personal-detail redaction is pattern-based. It covers the stored profile name
  and college, emails, phone-like digit runs and LinkedIn/GitHub links. It does
  not guarantee every name, postal address, ID number, or detail inside an
  image is caught.

## Live model calls require configuration

No provider is configured by default, so live model calls are not exercised.
The agent surfaces are tested against stubs. A real provider's latency, cost,
rate limits and output quality depend on the provider you choose.

## Platform and operations

- The Windows backend builds and links as a native executable, and CI is set up
  to build and test it. The PowerShell launcher and updater have not been run
  end-to-end on Windows. Linux is the exercised desktop path.
- SQLite is single-writer. There is no clustering, high availability or
  multi-host deployment.
- A full Rust and Next.js build needs roughly 1–2 GB of free disk.
- Only two dashboard templates are implemented: `terminal` and `compact`.
