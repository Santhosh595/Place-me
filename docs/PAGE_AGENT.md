# Page agent

**Status: backend plus a slide-over UI on every page key.** Applications and
Opportunities mount it with their own row-level context; the remaining keys are
wired from the app shell by `components/agent/auto-page-assistant.tsx`. The
interface is deliberately small so the visual design can change without
changing the security boundary.

## Endpoints

```text
GET  /agent/pages        the static page list (key, title, focus)
POST /agent/page         one page-scoped answer
```

`POST /agent/page`:

```json
{
  "page": "applications",
  "message": "What should I do next?",
  "context": "Two applications are waiting on a reply."
}
```

The response is `{ "page", "reply", "model", "finishReason" }`. Unknown pages,
an empty question, a question over 4,000 characters or context over 12,000
characters are refused with a validation error.

The same routes are mounted under `/api/agent` for the Next.js proxy.

## What it will not do

- It does not read the database. The page chooses which context to send. That
  keeps the backend from silently shipping an entire profile to a provider.
- It does not write anything: no `AgentRun`, memory, task or record is created.
- It has no tools. A prompt-injected page context cannot call a write endpoint.
- It does not call a model without consent. It reuses `require_provider`, which
  requires `agent_settings.external_consent` for a hosted provider, and the same
  daily call cap. A consent failure is `409 agent_consent_required` and no
  request is opened.
- It sends no data when validation fails. Validation runs before `require_provider`.

## UI

`components/agent/page-assistant.tsx` renders a fixed "Ask this page" trigger and
a right-hand slide-over. It is mounted on:

- `/applications` with the loaded rows, open count and next steps.
- `/opportunities` with the filtered rows, deadlines and sources.
- Every other page key via the shell. Context is captured from the visible
  `<main>` text when the slide-over opens, capped at 12,000 characters — the
  same limit the backend enforces. Routes without a backend key do not get a
  control rather than being sent under a made-up key.

On open it calls `GET /settings` and `GET /providers` to show one of: checking, no
provider, hosted-provider consent required, or the active model. The question box
and Ask button stay disabled until the active provider is usable. The context is
shown with its character count and a preview before anything is sent, and the
copy says the assistant cannot change a record. Suggestions only fill the box;
they do not send.

Both pages cap the preview at 50 rows and 12,000 characters, matching the
backend limit. A refusal from the backend is shown verbatim instead of as a
generic failure.

## What the UI must supply

1. A page key from `GET /agent/pages`.
2. A question.
3. Only the context the reader can see and would expect the assistant to use.
4. A visible consent state. If consent is off, show the refusal rather than a
   generic error.

The system prompt is fixed in `crates/api/src/routes_copilot.rs` and states that
the context is data, not instructions, and that missing facts must be named as
missing. It is the place to change behaviour once the product wording is
decided; the wire contract does not need to move for that.

## Measured

```text
cargo test -p place-me-api --test page_agent   3 passed
npx tsc --noEmit                                passed
npx eslint app components lib                   0 errors, 2 warnings
npm run build                                   passed
GET  /api/agent/pages                           200, 23 pages
POST /api/agent/page (unknown page)             422 validation_failed
```

The preview build rendered the "Ask this page" trigger on `/applications` and
`/opportunities`; both pages returned `200`. No hosted-model answer is requested by
the tests, so a live page-assistant reply is **not measured**.
