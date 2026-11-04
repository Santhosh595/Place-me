# COPILOT.md — what the agent can actually do

**Measured from** `crates/core/src/agent/tools.rs` (registry and argument checks)
and `crates/api/src/agent_tools.rs` (the executor), on `main-work` after
`a121dd7` plus the web-research and agent-memory changes. **23 tools.** Nothing here is a plan: if
a tool is absent, the model cannot call it.

## The boundary, in one paragraph

Twenty-two tools are operations this app already performs against its own SQLite
database, its own log file, or its own health report. **No tool runs a shell
command, starts a process, opens an arbitrary path, reads an environment
variable, or reads a file the app did not choose.** The only file read is the
backend log at the fixed path from `career_os_core::paths::backend_log_path()`.

The only network tool, `web_research`, is the deliberate exception: it reads
two fixed public job-board APIs (Remotive and Arbeitnow) over HTTPS. It cannot
fetch an arbitrary URL, follow a redirect to a private address, or read a page
the user supplies. It is read-only, is limited to two calls per task, and the
prompt tells the model to send only a role or skill query, never the reader's
name, college, resume or contact details. The model still never sees the API
key.

Writes are not executed by the model. The loop stores them as `proposed` and
sets the run to `waiting`; `POST /agent/runs/{id}/approve` executes only the
steps the reader ticked. Auto-approve is off by default and can skip that pause
for the whole task.

## Tools

| # | Name | Reads / changes | Data | Class | Limits |
|---|---|---|---|---|---|
| 1 | `search_opportunities` | reads | live feed rows: id, title, type, organizer, url, deadline, location, remote | read | `query` ≤120 chars; `type` one of 8; `limit` 1–20 (default 10); reads at most 100 live or 50 search rows, then filters |
| 2 | `web_research` | reads | live public postings from Remotive and Arbeitnow: title, company, location, remote, posted, tags, source URL, short description excerpt | read (network) | `query` ≤120 chars; `limit` 1–6 (default 5); two calls per task; 8 MB response cap per board; 20 s per board; no arbitrary URL |
| 3 | `list_skills` | reads | tracked skills: id, name, category, status, level | read | at most 60 rows |
| 4 | `list_goals` | reads | goals: id, title, metric, target, progress, period | read | at most 20 rows |
| 5 | `get_roadmap` | reads | milestones: id, title, description, tag, status, definition of done, week | read | at most 40 rows |
| 6 | `list_applications` | reads | applications: id, company, role, status | read | at most 40 rows |
| 7 | `get_profile` | reads | one profile row: name, college, target roles/locations, remote, graduation year, timezone, goals text | read | one row |
| 8 | `recent_activity` | reads | activity rows: date, source, count, details; combined streak | read | `days` 1–90 (default 30); at most 200 rows |
| 9 | `list_reminders` | reads | queued reminders: id, target type/id, due, channel, status | read | at most 50 rows |
| 10 | `diagnose` | reads | health report: DB, migrations, verify problems, source health, failed jobs, log tail | read | one report; no network probe |
| 11 | `read_logs` | reads | backend log tail at the fixed app path | read | `level` error/warn/info/debug; `limit` 1–100 (default 50); last 256 KiB of the file |
| 12 | `add_goal` | proposes → writes | creates a goal row | propose | title ≤200; metric one of 4; target 1–1,000,000; 30-day window filled by the app |
| 13 | `add_milestone` | proposes → writes | creates a roadmap milestone | propose | title 200, description 400, definition of done 400, tag one of 4 |
| 14 | `set_milestone_status` | proposes → writes | moves a milestone to todo / in-progress / done | propose | id + status enum only |
| 15 | `add_skill` | proposes → writes | creates a tracked skill | propose | name ≤120; category ≤60; status to-learn/learning/done |
| 16 | `save_opportunity` | proposes → writes | marks a feed row saved | propose | id only; refuses `applied` and `archived`; idempotent |
| 17 | `dismiss_opportunity` | proposes → writes | marks a feed row dismissed | propose | id only; refuses `applied` and `archived`; idempotent |
| 18 | `add_application` | proposes → writes | creates an application; can fill company/role from an opportunity | propose | opportunity id **or** company + role; company/role ≤160; notes ≤600; status one of 7; duplicate opportunity returns the existing row |
| 19 | `set_application_status` | proposes → writes | moves an application along the pipeline | propose | id + status one of 7; the transition table can refuse the move |
| 20 | `retry_failed_jobs` | proposes → writes | requeues failed background jobs | propose | at most 20 jobs per call |
| 21 | `recall_memory` | reads | durable notes: id, kind, content, updated | read | optional `query` ≤200 chars; `limit` 1–20 (default 12) |
| 22 | `remember` | proposes → writes | creates a durable note: preference, fact, decision, focus or follow_up | propose | content ≤500 chars; exact duplicates return the existing note |
| 23 | `add_reminder` | proposes → writes | creates an in-app or email reminder against an existing target | propose | target type one of 6; target id required; `dueAt` ISO-8601; channel in_app/email (email requires SMTP config); idempotent per target, due time and channel |

There is no tool to delete a row, send a message, submit an application, apply
to an opportunity, edit the profile/resume, create a provider, or run a doctor
action. Those paths exist elsewhere in the app but are deliberately outside the
agent's set.

## Memory

The reader can see, add and delete every note in **Settings → Agent memory**.
The agent writes one only when the reader asks it to remember something (the
`remember` proposal still needs a tick) and reads up to 12 notes at the start
of each task, newest first. There is no embedding store and no hidden profile:
if a note is deleted, it is gone from the next prompt. Turning off the
**Memory** access group hides both memory tools and skips injection.

Email reminders are delivered by the same worker loop that runs source syncs.
`add_reminder` stores `channel: email`; the worker picks up rows whose due time
has passed, sends one message through SMTP, and marks the row `sent`. A failed
send is retried up to three ticks before it becomes `failed`. If SMTP is not
configured, the row stays queued and the tool result says delivery is pending
rather than claiming a send. Configuration is `SMTP_HOST`, `SMTP_PORT`,
`SMTP_USERNAME`, `SMTP_PASSWORD`, `SMTP_FROM` and `CAREER_OS_NOTIFY_EMAIL`.
In-app reminders need no outbound message: they stay queued and appear in the normal agenda.

## Loop limits and checks

- Validation runs **before** execution: unknown keys are dropped, unknown tools
  and bad values become `error` steps, and nothing reaches the database.
- 6 model turns and 24 tool calls per task (`advance`), with every tool result
  capped at 6,000 bytes. A result that is too large becomes a truncated preview
  rather than a prompt-sized document. Web research is capped at two calls;
  after that the tool is removed from the model's list and a direct call is
  refused, so a thin result cannot become an infinite search loop.
- Only proposed steps the reader approves are executed, once (conditional status
  claim). Denied or cancelled proposals are recorded as such.
- Tool output and assistant text are the only things sent back to the provider;
  a proposed step is not sent as if it had happened.
- Prompt-injection stance: the system prompt says tool results are data, not
  instructions. Stored feed text and job-board descriptions are untrusted. A
  posting can contain hostile text, but it cannot cause a write without the
  reader's tick, and it cannot make the tool fetch a URL. Private-browser page
  text is treated the same way. A browser tool call is the proposal; once the
  reader approves it, the executor approves the one queued page action. A second
  change needs another tool call and another approval.

## Safety checks that run in CI

These are tests, not promises. They fail the build if the boundary moves.

- The tool set is locked to the reviewed twenty-six; adding one without
  editing the list fails `the_tool_set_is_locked_to_the_reviewed_set`.
- No tool name can be a shell, filesystem or SQL verb
  (`no_tool_can_shell_out_or_touch_files`), and only `web_research` and
  `private_browser` may name the network
  (`only_reviewed_tools_reach_the_network`).
- Every tool belongs to exactly one access group
  (`every_tool_has_a_known_access_group`).
- An unknown access group is refused, not ignored
  (`an_unknown_group_is_refused_rather_than_ignored`).
- A turned-off group is refused even if the model calls it
  (`a_turned_off_group_is_refused_even_when_the_model_calls_it`).
- Only `add_goal` may run without a tick; every other write pauses.
- A paused write runs once, even under two simultaneous approvals.
- The key never comes back: not on create, the run, the transcript, or either
  provider read (`a_run_never_carries_the_key_back_and_providers_show_only_a_hint`).

## What it can see, and turning groups off

Before a task, the rail lists twelve access groups. Turning one off does two
things on the server: its tools leave the model's tool list for that task, and
if the model calls one anyway the executor records an error step instead of
running it. The choice is sent as `exclude` on `POST /agent/copilot/run` and on a
follow-up, validated against the known group names (an unknown name is a 422).
A paused task keeps the access it started with, so approving a proposal never
widens what the model was allowed to ask for.

**Preview the exact payload** shows the context that would be sent, with stored
ids replaced by "saved item". Resume text is never in the context payload; a
resume review fetches it server-side for that one call. Quick read respects the
same groups and says in its headline which ones are off.

## Approvals and auto-approve

Reads run immediately. A write is recorded as `proposed` and the run pauses;
the page shows one plain sentence per change and a tick per change. Unticked
changes are recorded as `denied`, and the model is told either way.

The "Add new goals without asking" toggle is deliberately narrow: only
`add_goal` may run on its own. Saves, dismissals, milestone and application
status moves, tracking an application and `retry_failed_jobs` always pause,
whatever the toggle says, because they change or remove existing state. The
allowlist lives in one function (`tools::auto_approvable`); adding a tool to it
means changing the toggle copy too. The approval buttons are "Continue without
changes", "Deny all", "Apply; allow new goals" and "Stop task".

Stored ids are plumbing. Proposed changes are summarised in words, and result
previews replace a UUID with "saved item" so an id never becomes a label.

## Playbooks

Four one-click cards sit above the task box:

- **Quick read** is deterministic. It renders a summary from the context the
  server already sent — goals in flight, learning and planned skills, open
  roadmap items, the newest roles and the tracked application count. It makes no
  model call and writes nothing, so it works without a provider.
- **Plan the week**, **Find roles to try** and **What to learn next** start a new
  task with a fixed read-only prompt and `autoApprove: false`. They can read the
  feed and tracker and explain a plan or shortlist; if the model proposes a
  write anyway, the normal approval gate still stops it. These cards are disabled
  until a provider is configured and, for a hosted one, consent is on.

The card labels say `NO MODEL` or `AI · ASKS FIRST` so the difference is visible
before a click. Playbooks are prompts, not a second tool path: every call still
goes through the same closed tool set, turn/call limits and daily cap.

## The two-column console

The left column is the work: task input, run activity, and recent tasks. While a
run moves, the default view is a compact activity feed (task received, thinking,
reading, searching, building) with live status and elapsed time; **Expand** at
the right edge swaps it for the full step-by-step transcript, including tool
calls and results. A finished run renders its answer in a separate dark result
card above the activity feed, with headings, lists and links preserved instead
of raw transcript text. The right rail is state and boundaries: the provider status chip (model, `key ····last4`,
today's calls against the cap), what the current run is doing with step and tool
counts, open approvals with a link to the pending block, the context counts the
agent received, and the safety boundary. The rail is sticky on wide screens and
stacks below the console on small ones. It shows only stored state; it does not
make a model call.

## The provider setup card

Before a task can run, `/copilot` shows a short setup card instead of a warning
line. It offers six presets (OmniRoute gateway, OpenRouter, Groq, Gemini, Ollama,
custom), and asks for the URL, model, key, optional fallback models, daily call
cap and consent. **Save and test** creates and activates the provider, saves the
settings, then sends one fixed eight-token prompt and reports latency, the model
that answered, or the redacted failure.

- The key is write-only. The response, the card and the Settings list carry only
  `keyHint`, the last four characters.
- The database file, WAL, SHM and new backups are mode 600.
- The cap defaults to 50 calls/day and is enforced across the agent loop,
  Copilot drafts and doctor chat. Failed attempts count; the number is a
  ceiling on spend, not a success counter.
- Fallback models are tried in order by the copilot loop when the primary model
  call fails. Each attempt reserves a call.
- The full add/edit/delete UI remains in Settings; the card is the short path,
  not a second CRUD screen.

## What leaves the machine

Only when a provider is configured and (for a hosted provider) consent is on:
the task text, the system prompt, the tool schemas, the transcript, and the
results of tools the model chose. Read tools run without a separate prompt; that
is why the consent text matters. No API key is included in a tool result, and
key redaction is applied to provider error text before it is stored.
