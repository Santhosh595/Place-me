# Connectors

A connector fetches raw items from one upstream. It does no scoring, no
deduplication and no writing — it returns items and lets the pipeline handle them.
That boundary is what makes a connector testable offline and what keeps a new
source from touching the database.

## Implemented

| Connector | Source type | Default schedule | Credentials |
| --- | --- | --- | --- |
| GitHub | `github` | every 6 hours | none; `GITHUB_TOKEN` raises the rate limit |
| LeetCode | `leetcode` | every 12 hours | session cookie in the source config |
| CTFtime | `ctftime` | every 12 hours | none |
| RSS/Atom | `rss` | every 6 hours | none |
| ATS boards | `ats` | every 6 hours | none |
| SimplifyJobs | `scrape` (config names the repo) | daily | none |
| Unstop, Devfolio, Devpost, MLH, Internshala | matching `sourceType` | every 6 hours | none |
| Remotive, Arbeitnow, RemoteOK, Jobicy, Himalayas, Working Nomads | matching `sourceType` | every 6 hours | none |
| StudentPerks | `studentperks` | weekly | none |
| Resourify | `resourify` | every 12 hours | none |

ATS covers Greenhouse, Lever and Ashby. Which one is set by `ats` in the source
config; the board is `board` (or `boardToken`). `scrape` rows are resolved by
config: a row naming a SimplifyJobs repo uses that connector, any other row uses
the generic RSS connector. `place-me doctor` lists the 19 connector ids from
`CONNECTOR_IDS`.

## Not implemented

Only `picoctf` has no connector. Personal solve history has no supported public
API, and a scraper would break the moment the page changed while still looking
like it worked. The PRD marks it blocked, and `doctor` says so.

`import` is intentionally not a scheduled connector: the reader supplies the
data through `POST /import/opportunities`, which runs the same pipeline as a
scraped feed. `is_implemented(Import)` is therefore false for scheduling, even
though the HTTP import surface exists.

## Adding one

A connector implements `Connector` from `place_me_core::traits`:

```rust
#[async_trait]
pub trait Connector: Send + Sync {
    fn id(&self) -> &'static str;
    async fn fetch(&self, ctx: &Ctx) -> Result<Vec<RawItem>, Error>;
    async fn healthcheck(&self, ctx: &Ctx) -> HealthResult;
}
```

`fetch` returns raw items and nothing else. Normalization, date parsing, skill
extraction, scoring and deduplication all happen downstream, so a connector never
needs to know about the database schema.

Register it in `crates/connectors/src/lib.rs`:

- add the arm to `build`
- add the id to `CONNECTOR_IDS`
- add the schedule to `default_schedule`
- flip it in `is_implemented`, or leave it out if it needs credentials
- add a `needs_auth_message` if it cannot work without them

Add a fixture under `crates/connectors/tests/fixtures/` and a test in
`crates/connectors/tests/connectors.rs`. Tests are fixture-backed and offline;
nothing in the suite reaches the network, so a connector whose upstream changes
does not turn into a flaky test.

## Error classification

`is_permanent` decides whether a failure is worth retrying. A 404 or a schema
change is permanent and fails the job immediately; a timeout or a 503 is
transient and goes through the backoff policy.

Getting this wrong in the permissive direction burns all five attempts on an error
that will never succeed. Getting it wrong the other way loses work that a retry
would have completed.

## Scheduling

The runner enqueues a source when its cron schedule comes due, then claims and runs
what is due. Dedupe on `(kind, dedupe_key)` while a job is still queued is what
stops one job per tick accumulating for a source scheduled every minute.

Retry is exponential with jitter subtracted, capped, so a fleet of sources that
fail together does not retry in lockstep.

Jitter is deterministic when set to zero, which is what makes the policy testable.

## Outbound requests

All fetches go through the shared client, with a bounded connect phase and an
overall timeout, so a dead upstream fails in seconds rather than holding a request
open until the OS gives up.

`is_obviously_unsafe_url` rejects non-HTTP schemes and hosts that resolve to
private address space before a request is made. `canonicalize` normalises URLs so
the same posting from two sources produces one canonical URL and deduplicates
against it.

## Checking a connector works

```bash
place-me doctor              # per-source health line, one row per connector
place-me sync <source-name>  # run one source now
```

`doctor` prints `ok` or `FAIL` with item count and duration per source, and names
the missing credential rather than letting every sync fail with an opaque error.