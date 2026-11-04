# HTTP API

Every endpoint is served by one process, `career-os start`. The frontend in this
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
CAREER_OS_RATE_LIMIT_REQUESTS_PER_SECOND=50
CAREER_OS_RATE_LIMIT_BURST=100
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
| `POST` | `/auth/login` | Body `{ password }`. Sets `career_os_session`, HttpOnly and SameSite=Strict, for 12 hours. |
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

### Browser applications

All of these need the normal API authentication. The worker is local and is
started on first use.

| Method | Path | Notes |
| --- | --- | --- |
| `GET` | `/browser/sites` | Supported ATS sites and whether submit is implemented. |
| `GET` | `/browser/status` | Worker state, key source, draft list. Starts the worker if needed. |
| `POST` | `/browser/login/start` | Opens a visible browser on an allowlisted HTTPS URL. |
| `POST` | `/browser/login/complete` | Encrypts and saves the Playwright `storageState`. |
| `POST` | `/browser/disconnect` | Deletes the saved session and closes its login window. |
| `GET` | `/browser/drafts` | Open drafts, joined to their tracked applications. |
| `POST` | `/browser/drafts` | Prepares a form; body `applicationId`, `site`, optional `url`, `includePhone`. |
| `GET` | `/browser/queue` | Recent background-preparation jobs, newest first. |
| `POST` | `/browser/queue` | Queues the same body as `/browser/drafts`; returns `202` with `jobId`. The job fills a draft but never submits. |
| `DELETE` | `/browser/drafts/{id}` | Closes the browser and drops the draft. |
| `POST` | `/browser/drafts/{id}/submit` | Body `applicationId`, `confirm: true`. Rechecks the live page before clicking. |
| `GET` | `/browser/screenshots/{name}` | JPEG screenshot of a prepared or attempted page. |

A submit response with `confirmed: false` is a normal refusal: `missing` lists
the empty required fields, `reason` explains it, and the browser stays open.
Only `confirmed: true` changes the application status to `applied`. Workday is
returned as prepare-only and cannot be submitted. See
`docs/BROWSER_APPLICATIONS.md` for the security model.

### Private browser

A separate visible-browser session for LinkedIn and X. It uses its own encrypted
vault keys (`private-linkedin`, `private-x`), never the ATS sessions. All routes
need the normal API authentication and start the worker on first use.

| Method | Path | Notes |
| --- | --- | --- |
| `GET` | `/private-browser/sites` | The two supported sites, their host allowlists, and whether a session is saved. |
| `GET` | `/private-browser/status` | Worker state, saved sessions, open runs and the recent audit tail. |
| `POST` | `/private-browser/login/start` | Body `site`. Opens a visible browser at the site's sign-in page. |
| `POST` | `/private-browser/login/complete` | Body `site`. Saves the encrypted Playwright `storageState` after the reader signs in. |
| `POST` | `/private-browser/disconnect` | Body `site`. Deletes the saved session and closes its login window. |
| `GET` | `/private-browser/runs` | Open runs, newest first. |
| `POST` | `/private-browser/runs` | Body `site`, `url`, optional `agentAccess`. Opens a run from a saved session. |
| `GET` | `/private-browser/runs/{id}` | Refreshes the live title, URL and screenshot for one run. |
| `POST` | `/private-browser/runs/{id}/act` | Body `action`. `read` returns page text; mutating actions queue a pending action. |
| `POST` | `/private-browser/runs/{id}/agent-access` | Body `agentAccess`. Turning it off also clears any pending action. |
| `POST` | `/private-browser/runs/{id}/actions/{actionId}/approve` | Body `approve`. Executes exactly once, or rejects and clears. |
| `POST` | `/private-browser/runs/{id}/close` | Closes the run. |
| `GET` | `/private-browser/audit` | Recent audit lines; optional `limit`. |

Allowed actions are `read`, `navigate`, `click`, `type`, `press`, `scroll` and
`close`. Mutating actions need a reason and a target. Typing is refused into
passwords, one-time codes, payment fields and other credential-shaped inputs.
Only `https` URLs on the selected site's hosts are accepted. See
`docs/PRIVATE_BROWSER.md` for the approval and data-handling model.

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

### Content Studio

| Method | Path | Notes |
| --- | --- | --- |
| `GET` | `/content/channels` | Nine seeded channels with `mode`, `ready`, `enabled`, and the env names each one needs. |
| `PATCH` | `/content/channels/{platform}` | Body `enabled`, optional `handle`, `notes`. |
| `GET` | `/content/batches` | Recent batches with their posts. Takes `limit`. Manual posts live in a batch with `manual: true` and are hidden from the weekly list. |
| `POST` | `/content/batches/generate` | Body `brief`, optional `days`, `platforms`. One provider call; returns `201`. |
| `GET` | `/content/batches/{id}` | One batch and its posts. |
| `POST` | `/content/batches/{id}/approve` | Approves the draft batch and its draft posts. |
| `GET` | `/content/batches/{id}/export` | The batch as `text/markdown` for manual handoff. |
| `GET` | `/content/queue` | Recent posts in `draft`, `approved`, `published`, `skipped` or `failed` state, with media and error fields. |
| `POST` | `/content/posts` | Creates one manual post, approved by default. Body `platform`, `kind`, `title`, `body`, optional `link`, `mediaNote`, `scheduledFor`, `mediaUrl`, `mediaPath`, `mediaKind`, `mediaName`. |
| `PATCH` | `/content/posts/{id}` | Body `title`, `body`, `mediaNote`, `link`, `scheduledFor`, `status`, media fields, and `clearMedia`. `published` is rejected here. |
| `POST` | `/content/posts/{id}/retry` | Re-approves a `failed` post and clears its error. The scheduler retries on the next tick if it is due. |
| `POST` | `/content/posts/{id}/publish` | Publishes an approved post through Dev.to, Hashnode, LinkedIn or X. |
| `POST` | `/content/posts/{id}/mark-published` | Records a manual publish, optional `externalUrl`. |
| `POST` | `/content/media` | Multipart `file` upload, optional `kind`. Returns `url`, `path`, `kind`, `name`. Images and videos up to 64 MB. |
| `GET` | `/content/media/{name}` | Serves an uploaded media file. The UI receives `/api/content/media/{name}`. |
| `GET` | `/content/schedules` | Saved generation schedules. |
| `POST` | `/content/schedules` | Body `name`, `brief`, `cron`, optional `enabled`. |
| `PATCH` | `/content/schedules/{id}` | Any create field; disabling clears the next run. |
| `DELETE` | `/content/schedules/{id}` | `204`. |
| `POST` | `/content/schedules/{id}/run` | Generates now through the normal path. |

Generation reads the profile, skills, applications, hackathons, workspace
document excerpts, and recent approved or published post titles. It has no
tools and returns one JSON document. A batch is a draft until
`/approve`; every post starts as `draft` and only an `approved` post can be
published or marked published.

Dev.to needs `DEVTO_API_KEY`. Hashnode needs `HASHNODE_TOKEN` and
`HASHNODE_PUBLICATION_ID`. LinkedIn needs `LINKEDIN_ACCESS_TOKEN` and
`LINKEDIN_AUTHOR_URN` (`urn:li:person:...` or `urn:li:organization:...`).
X needs `X_ACCESS_TOKEN` with `tweet.write` and `media.write`. When a key is
absent the publish call returns `409` with code `content_not_configured`.
LinkedIn and X publish text plus one image or one video. LinkedIn accepts MP4
through the versioned Videos API (`/rest/videos`) and Posts API (`/rest/posts`);
set `LINKEDIN_API_VERSION` to override the default `202610`. X accepts MP4 or
MOV through the v2 chunked media flow (`initialize` → `append` → `finalize` →
status) before creating the post. Video processing waits up to five minutes;
a timeout or processing failure is recorded on the post. Reddit, Hacker News,
Devpost, Product Hunt and Medium return `409` with code
`manual_publish_required` and the compose URL. Comments and replies are not
generated or published.

The content scheduler is separate from the Copilot scheduler. It claims one due
schedule at a time, creates a draft batch, and records a refusal in `lastError`
when no provider is configured. It never approves or publishes anything. A
separate in-process ticker publishes `approved` posts whose `scheduled_for` has
passed, at most two per tick; failures are stored on the post and do not retry
automatically.

### Updates

| Method | Path | Notes |
| --- | --- | --- |
| `GET` | `/updates/status` | Current commit, branch, dirty flag, upstream, behind/ahead, recent commits. Does not fetch. |
| `POST` | `/updates/check` | Fetches the upstream first, then returns the same shape. |
| `POST` | `/updates/apply` | Starts `update.sh --yes` detached. `409 self_update_disabled` unless the process has `CAREER_OS_SELF_UPDATE=1`. |

`GET /updates/status` reads the checkout with fixed `git` arguments; it never
takes a path or command from the request. A non-git install returns
`available: false` with an explanation rather than a 500. Automatic updates are
off by default and are not applied by the API; the opt-in timer is
`scripts/auto-update.sh`.

### Integrations

| Method | Path | Notes |
| --- | --- | --- |
| `GET` | `/integrations/gmail` | Status: `configured`, `connected`, `credentialSource` (`stored`, `environment` or `none`), `clientId`, `redirectUri`, scopes, env names, token expiry. Never returns a secret or token. |
| `PUT` | `/integrations/gmail/credentials` | Body `clientId`, `clientSecret`, optional `redirectUri`. Saves an encrypted pair that overrides the environment. A blank secret keeps the saved secret. |
| `DELETE` | `/integrations/gmail/credentials` | Removes the stored OAuth client pair. Does not remove the token. |
| `POST` | `/integrations/gmail/connect` | Returns `authUrl` and a one-time `state`; `409 gmail_not_configured` without credentials. |
| `GET` | `/integrations/gmail/callback` | Google's redirect target. Validates `state`, exchanges the code with PKCE, stores the token, redirects to `/integrations?gmail=connected`. |
| `GET` | `/integrations/gmail/messages` | Recent message metadata as `{ messages, count }`. Optional `limit` (1–50, default 20) and `q` (Gmail search syntax). Refreshes an expiring access token first. `409 gmail_not_connected` or `401 gmail_reconnect_required` when it cannot. |
| `DELETE` | `/integrations/gmail` | Removes the stored token, and the key when no credentials remain. Idempotent. |

Gmail works with either a stored pair from `PUT /integrations/gmail/credentials`
or `GOOGLE_CLIENT_ID` and `GOOGLE_CLIENT_SECRET`; the stored pair wins and needs
no restart. The optional `GOOGLE_REDIRECT_URI` defaults to
`http://127.0.0.1:$CAREER_OS_PORT/integrations/gmail/callback`;
`CAREER_OS_FRONTEND_URL` defaults to `http://127.0.0.1:$PORT`. A custom redirect
must be an `http` loopback URL ending in `/integrations/gmail/callback`. The flow
uses the read-only scope, `access_type=offline`, and PKCE S256. The client pair
is sealed with AES-256-GCM in `gmail-credentials.bin`; tokens are sealed in
`gmail-token.bin`; both use a `0600` `gmail-token.key` in the data directory.
The callback is reachable without the API key because Google cannot send one;
the unguessable state minted by the authenticated connect endpoint is required.
`GET /integrations/gmail/messages` reads message headers and snippets; an access
token within 60 seconds of expiry is refreshed with the stored refresh token and
persisted. Parsing confirmations and changing applications are not implemented.
The exchange and refresh are not measured against Google without OAuth
credentials.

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
| `GET` | `/verify` | Consistency report. Shares its implementation with `career-os verify`. |

## Checking it works

```bash
career-os start --bind 127.0.0.1:4000 &
curl -s localhost:4000/health
curl -s 'localhost:4000/opportunities?limit=5'
curl -s localhost:4000/verify
```

With `API_KEY` set, add `-H "Authorization: Bearer $API_KEY"`.

From this repository, `npm run check:live` renders all five pages in Chromium
against a running backend and fails on any console error.