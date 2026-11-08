# HTTP API

Every endpoint is served by one process, `place-me start`. The frontend in this
repository talks to it through the `/api/*` rewrite in `next.config.ts`, so the
paths below are what the browser sees too.

- Base URL in development: `http://127.0.0.1:4000`
- All request and response bodies are JSON unless noted
- Dates are ISO-8601 in UTC with a `Z` suffix
- Field names are camelCase in both directions

## Authentication

Set `API_KEY` and send it as a bearer token:

```
Authorization: Bearer <key>
```

The comparison is constant-time. When `API_KEY` is unset, only loopback requests
are accepted — an unset key means authentication is not configured yet, and the safe
reading of that is "reachable from this machine" rather than "open to the network".

`GET /health` and `GET /ready` are exempt so a probe or load balancer can reach
them. Everything else, including `GET /metrics`, requires the token.

A missing or wrong token returns `401` in the standard error shape below.

## Rate limiting

A token bucket per peer address: `burst` requests may arrive at once, and the
bucket refills at `requests_per_second`. Exceeding it returns `429` with a
`Retry-After` header.

Clients are keyed by peer address, never by `x-forwarded-for`, because that header
is client-controlled and keying on it would let a caller reset their own limit by
varying it.

```
PLACE_ME_RATE_LIMIT_REQUESTS_PER_SECOND=50
PLACE_ME_RATE_LIMIT_BURST=100
```

Setting the rate to `0` disables limiting.

## Errors

Every error, including a 404 from the router, uses one envelope:

```json
{
  "error": {
    "code": "validation_failed",
    "message": "validation failed for request.request: search needs a non-empty query",
    "field": "q",
    "detail": "search needs a non-empty query",
    "requestId": "unknown"
  }
}
```

`code` is stable and safe to branch on. `detail` is present only outside production,
because it can leak internals. `field` names the offending input where known.

| Status | `code` | Meaning |
| --- | --- | --- |
| 400 | `bad_request` | The body could not be parsed |
| 401 | `unauthorized` | Missing or invalid bearer token |
| 404 | `not_found` | No such route, or no such row |
| 409 | `conflict` | Conflicts with existing data |
| 422 | `validation_failed` | Well-formed but the values cannot be accepted |
| 429 | `rate_limited` | Too many requests; see `Retry-After` |
| 500 | `internal` | Unexpected failure |
| 502 | `upstream_failed` | A connector or notification channel was unreachable |
| 503 | `unavailable` | The database is not reachable |

A 422 is used wherever returning an empty success would hide a mistake: an empty
search query, an unknown CSV table, an unconfigured notification channel.

## Compression

gzip, brotli and zstd, negotiated via `Accept-Encoding`. Applied to the whole
stack including the error envelope.

## Endpoints

### Health

| Method | Path | Notes |
| --- | --- | --- |
| `GET` | `/health` | Liveness. Unauthenticated. |
| `GET` | `/ready` | Readiness, including the database. Unauthenticated. |
| `GET` | `/metrics` | Prometheus text format. Requires the token. |

### App lock

The lock is optional and off for a fresh install. When `<data dir>/app-lock.json`
exists, every route except the four below needs either the session cookie or a
valid `Authorization: Bearer` API key. `GET /auth/status` and `POST /auth/login`
are public so the UI can render an unlock screen; the other two still need a
session (or the normal loopback/API-key rule when the lock is off).

| Method | Path | Notes |
| --- | --- | --- |
| `GET` | `/auth/status` | `{ enabled, authenticated }`. Safe while locked. |
| `POST` | `/auth/login` | Body `{ password }`. Sets `place_me_session`, HttpOnly and SameSite=Strict, for 12 hours. |
| `POST` | `/auth/logout` | Drops this browser's session; `204`. |
| `PUT` | `/auth/password` | Body `{ currentPassword?, newPassword }`. Enables the lock or changes the password. Requires the current password once enabled. |
| `POST` | `/auth/disable` | Body `{ password }`. Deletes the lock file and clears sessions. |

The password is hashed with PBKDF2-HMAC-SHA256 (210,000 iterations, 16-byte salt)
and the file is written with mode `600`. There is no account, email, reset flow
or recovery code: a forgotten password means deleting `app-lock.json` on the
machine that owns the data directory. There is no brute-force throttle beyond
the normal per-address rate limit; keep the app on loopback or behind TLS.

### Opportunities

| Method | Path | Notes |
| --- | --- | --- |
| `GET` | `/opportunities` | Paginated. Filter by `status`, `sourceId`, `type`, `limit`, `cursor`. |
| `GET` | `/opportunities/{id}` | Includes `links`. |
| `PATCH` | `/opportunities/{id}` | Sets `status` and/or `relevanceScore`. |
| `GET` | `/opportunities/{id}/score-breakdown` | Why it scored what it did. |
| `GET` | `/needs-date` | Items a connector could not date. |
| `GET` | `/needs-date/count` | Count only, for a badge. Agrees with the list. |

`PATCH` preserves terminal user state: marking an item `applied` or `dismissed`
survives a later sync of the same source.

### Eligibility

| Method | Path | Notes |
| --- | --- | --- |
| `POST` | `/eligibility/check` | Read one posting's eligibility text against the facts supplied. |

Body: `{ "text": "...", "facts": { "graduationYear": 2027, "degree": "B.Tech",
"branch": "CSE", "needsSponsorship": false, "availableMonths": 6 } }`. Every fact
is optional. When `graduationYear` is omitted the stored profile value is used.

The response has `verdict` (`eligible`, `not-eligible`, `needs-review`, or
`no-requirements`) and one row per rule found: `code`, `label`, `status`
(`eligible`, `not-eligible`, `unknown`, `note`), the `requirement` quoted from the
posting, the `profile` fact compared, and a plain `detail`. A missing fact is
`unknown`, never a pass; an unpaid role is a `note`, not a rejection. Nothing is
saved. Work authorization is a reading of the text, not a legal determination.

### Trust

| Method | Path | Notes |
| --- | --- | --- |
| `POST` | `/trust/analyze` | Score a message and optional URL. Body matches `AnalyzeRequest`. |

`AnalyzeRequest` fields: `message`, optional `url`, `senderEmail`, `company`,
`knownCompanies`, `postedAt`, `firstSeenAt`, `duplicateCount` and `source`.

Every response includes a `rulePack` (`version`, `updated`, `rules`) so a stored
verdict can be tied to the rules that produced it. Each `reason` may include an
`evidence` array; each item is a concrete observation such as a quoted payment
request, sender domain, DNS answer or posting age. Empty evidence means the rule
fired from an absence, not from a quotable detail.

`postedAt` accepts an ISO-8601 date or instant. A listing older than 45 days adds
a low-weight `stale_posting` reason. `duplicateCount >= 2` adds
`reposted_posting`. Neither is scored as fraud on its own; they are prompts to
confirm the role on the employer's own page.

### Outcome analytics

| Method | Path | Notes |
| --- | --- | --- |
| `GET` | `/analytics/outcomes` | Application funnel, rates and per-source segments. |

Computed from the current application rows, not a stored projection. `totals`
includes `tracked`, `open`, `applied`, `responded`, `interviewed`, `offered`,
`rejected`, `withdrawn`, the three rates, `staleWishlist` (wishlist rows older
than 14 days), `overdueNextSteps` and `withoutNextStep`. Rates are percentages
over `applied`; when `applied` is zero the rate is `0` and the UI shows a dash
rather than a meaningful-looking percentage. `bySource` and `byResume` group
case-insensitively and include a `(not recorded)` / `(not linked)` bucket.

### Progress

| Method | Path | Notes |
| --- | --- | --- |
| `GET` | `/progress/summary` | Counts, streaks, closing-soon items. |
| `GET` | `/progress/heatmap` | Activity per day per source. `perSource` is `[name, count]` tuples. |
| `GET` | `/progress/streaks` | Current and best streak. |
| `GET` | `/progress/goals` | List goals. |
| `POST` | `/progress/goals` | Create. |
| `DELETE` | `/progress/goals/{id}` | Delete. |

### Mission

| Method | Path | Notes |
| --- | --- | --- |
| `GET` | `/mission` | Tasks for the available minutes. Each task has `key`, `isEvent`, and `done`. |
| `POST` | `/mission/tasks/{kind}/done` | Body `{ "target": ... }` from the task. Writes one event and one `manual` activity unit in one transaction. A repeated call records nothing and returns `recorded: false`. |

### Skills and resources

| Method | Path | Notes |
| --- | --- | --- |
| `GET` | `/skills` | All skills. |
| `POST` | `/skills` | Create. A blank name is `422`. |
| `PATCH` | `/skills/{id}` | Partial update. |
| `DELETE` | `/skills/{id}` | Delete. |
| `GET` | `/skills/gap` | Missing skills ranked by demand. Takes `role`. |
| `GET` | `/skills/next` | What to work on next. |
| `GET` | `/skills/suggestions` | Taxonomy suggestions. |
| `GET` | `/resources` | Learning resources. |
| `POST` | `/resources` | Create. |
| `PATCH` | `/resources/{id}` | Partial update. |
| `DELETE` | `/resources/{id}` | Delete. |

### Evidence

| Method | Path | Notes |
| --- | --- | --- |
| `GET` | `/evidence/ledger` | Proof items, per-skill coverage and totals. |

The ledger is a projection over existing rows, not a second store. It reads
growth proof records (`brag`, `skill_evidence`, `case_study`, `github_audit`,
`public_profile`, `offer`), learning resources with `skillTags`, and tracked
skills. A done skill with no linked proof is returned as `unsupported`; evidence
for a skill with no tracked row is returned as `untracked`, not counted as
demonstrated.

Items carry `strength`: `strong`, `medium`, `light`, or `learning`. It is a label,
not a score. Resources count as learning evidence, not as demonstrated proof.

### Applications, companies, profile, reminders

| Method | Path | Notes |
| --- | --- | --- |
| `GET` | `/applications` | Includes `company`, `role`, `links`. |
| `POST` | `/applications` | Create. Defaults to `wishlist`. |
| `PATCH` | `/applications/{id}` | Status change, recorded in history. |
| `DELETE` | `/applications/{id}` | Delete. |
| `GET` | `/applications/{id}/history` | Status moves and reader touchpoints, newest first. |
| `POST` | `/applications/{id}/history` | Log a touchpoint (`note`, 1–500 chars); `204`. |
| `GET` | `/companies` | Target companies. |
| `POST` | `/companies` | Upsert by normalised name. |
| `PATCH` | `/companies/{id}` | Partial update; omitted fields keep their value. |
| `GET` | `/profile` | Target roles, locations, weights. |
| `PATCH` | `/profile` | Update. An invalid timezone is `422`, not `502`. |
| `GET` | `/reminders` | List. |
| `POST` | `/reminders` | Create; idempotent on `dedupeKey`. |
| `PATCH` | `/reminders/{id}` | Snooze or complete. |
| `DELETE` | `/reminders/{id}` | Delete. |

Re-adding a company with a different case or spacing updates the same row: "Acme
Corp", "acme corp" and "Acme   Corp" are one company.

### Copilot sessions and memory

| Method | Path | Notes |
| --- | --- | --- |
| `GET` | `/agent/sessions` | Saved Copilot sessions, newest first, with `runCount` and the last run's status. |
| `GET` | `/agent/sessions/{id}` | One session plus its runs, oldest first. |
| `PATCH` | `/agent/sessions/{id}` | Body `title` (1–80 chars). |
| `DELETE` | `/agent/sessions/{id}` | Deletes the session and its runs; `409` while a run is running or waiting. |
| `GET` | `/agent/memories` | Reader-visible durable notes. |
| `POST` | `/agent/memories` | Body `kind` (`preference`, `fact`, `decision`, `focus`, `follow_up`) and `content` (max 500). |
| `DELETE` | `/agent/memories/{id}` | Forget one note; `204`. |

`POST /agent/copilot/run` accepts an optional `sessionId`. Omitting it creates a
session titled from the first message. A follow-up stays in the same session.
The Copilot may save a short memory note without an approval step; notes are
local, visible in Settings, and reject credential-shaped text. Other writes
still pause for approval.

`GET|PUT /agent/settings` carry `sharePersonalDetails` (default `false`). While
false, the Copilot context blanks the profile name and college, redacts those
literals plus emails, phone-like numbers and profile links from resume text,
and applies the same redactor to `get_profile`, `recall_memory` and page-assist
context. Skills, goals, roadmap items and counts are unaffected. A missing field
on `PUT` is treated as `false`, so an older client cannot silently widen access.

### Scheduled Copilot runs

| Method | Path | Notes |
| --- | --- | --- |
| `GET` | `/agent/schedules` | Saved schedules with the last run's status joined in. |
| `POST` | `/agent/schedules` | Body `name`, `prompt`, `cron`, optional `exclude`, `enabled`. |
| `PATCH` | `/agent/schedules/{id}` | Any of the create fields; disabling clears the next run. |
| `DELETE` | `/agent/schedules/{id}` | `204`. |
| `POST` | `/agent/schedules/{id}/run` | Starts now through the normal Copilot run path. |

Cron is five fields and is evaluated in the server's configured timezone. The
API computes the next run; the browser does not. A scheduled message is wrapped
with a prepare-only instruction and runs with `autoApprove: false`, so every
other write still pauses for approval; a memory note may save itself. A run needs a configured provider; without one
the schedule records the refusal in `lastError` rather than pretending it ran.
The scheduler tick runs inside the API process while the background worker is
active.

### Updates

| Method | Path | Notes |
| --- | --- | --- |
| `GET` | `/updates/status` | Current commit, branch, dirty flag, upstream, behind/ahead, recent commits. Does not fetch. |
| `POST` | `/updates/check` | Fetches the upstream first, then returns the same shape. |
| `POST` | `/updates/apply` | Starts `update.sh --yes` detached. `409 self_update_disabled` unless the process has `PLACE_ME_SELF_UPDATE=1`. |

`GET /updates/status` reads the checkout with fixed `git` arguments; it never
takes a path or command from the request. A non-git install returns
`available: false` with an explanation rather than a 500. Automatic updates are
off by default and are not applied by the API; the opt-in timer is
`scripts/auto-update.sh`.

### Sources and jobs

| Method | Path | Notes |
| --- | --- | --- |
| `GET` | `/sources` | With per-source health. |
| `GET` | `/sources/kinds` | Connector choices and the config fields each needs. |
| `POST` | `/sources` | Body `kind`, optional `name`, `schedule`, `config`, `enabled`. |
| `POST` | `/sources/quick-start` | Creates or re-enables the 23 public sources and queues one sync each. |
| `PATCH` | `/sources/{id}` | Enable, disable, reschedule. |
| `POST` | `/sources/{id}/sync` | Queues a job and returns `202` with the job id. |
| `GET` | `/jobs` | The queue, plus `depth`. |

Quick-start includes 15 connector-backed sources plus eight public RSS presets
(We Work Remotely, EU Remote Jobs, NoDesk, Jobspresso, Python Job Board,
LaraJobs, VueJobs, WordPress Jobs). The curated student-perk catalogue is a
local list of official programme pages, not a scrape.

A sync is queued, not run inline. Re-requesting a sync for a source that already
has one pending returns the same job rather than stacking duplicates. The background
worker claims the job, applies the retry policy on failure, and records the
outcome.

### Notifications, delivery, search, export

| Method | Path | Notes |
| --- | --- | --- |
| `GET` | `/digest` | Daily or weekly preview. Takes `kind`. The background scheduler assembles the same body and sends it at the configured local hour through configured channels. |
| `POST` | `/notify/test` | `{"channel":"telegram"}`. `422` when unconfigured, `502` when the upstream rejects it. |
| `GET` | `/deliveries` | Delivery log. |
| `GET` | `/rejects` | What the pipeline discarded and why. |
| `GET` | `/audit` | Recent mutations. |
| `GET` | `/search` | FTS5 across opportunities, resources and skills. Takes `q`. |
| `GET` | `/export` | Full JSON export, with `formatVersion`. |
| `GET` | `/export.csv` | One table as CSV. Takes `table`. |
| `GET` | `/calendar.ics` | Deadlines as RFC 5545. |

`/export` returns every row regardless of status, including archived and dismissed
ones — a backup that quietly drops rows is worse than no backup, because the user
finds out only when they need the data.

`/calendar.ics` emits only dated items. An event with no date is a malformed event,
not an incomplete one.

### Verification

| Method | Path | Notes |
| --- | --- | --- |
| `GET` | `/verify` | Consistency report. Shares its implementation with `place-me verify`. |

## Checking it works

```bash
place-me start --bind 127.0.0.1:4000 &
curl -s localhost:4000/health
curl -s 'localhost:4000/opportunities?limit=5'
curl -s localhost:4000/verify
```

With `API_KEY` set, add `-H "Authorization: Bearer $API_KEY"`.

From this repository, `npm run check:live` renders all five pages in Chromium
against a running backend and fails on any console error.