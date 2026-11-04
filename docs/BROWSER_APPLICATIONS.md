# Browser job applications

**Status:** working vertical slice, local only. Every real submission needs a
human clicking “Check and submit” and confirming the browser dialog. A background
queue can prepare a form while the reader does something else, but it still opens
the same visible browser and never submits. No application has been submitted by
this code on a real site in testing.

The feature exists because most internship applications still end in a form
that has to be filled in a browser. The assistant fills the fields it can prove
from the reader's own profile, opens a visible browser for the rest, and refuses
to submit while a required answer is empty or a challenge is on screen.

## The workflow

1. Open **Browser apply** (`/browser`) or the button on **Applications**.
2. Pick a tracked application. Its link chooses the ATS when it is recognised.
3. Choose the site and, if needed, paste the form URL.
4. **Open the form.** A visible Chrome window opens, the known fields are
   filled, and a screenshot plus a list of filled / still-needed fields appears
   in the page. **Queue in background** does the same work through the job
   runner: it returns a job id immediately and opens Chrome when the job starts.
   The browser still needs a logged-in desktop session, and the draft still
   waits for the reader.
5. Answer the remaining questions in the Chrome window by hand. If the form
   asks for a sign-in, sign in there. The assistant never types a password.
6. **Check and submit.** The worker re-reads the live page, recomputes missing
   required fields, looks for a challenge, and only then clicks submit. A
   second confirmation dialog names the role, company and site.
7. **Discard** closes the browser and deletes the draft. Drafts also expire
   after 30 minutes, and the worker keeps at most two open.

A failed submit is not an error state that loses work: the screenshot and the
list of empty fields are returned, and the browser stays open so the reader can
finish the answer and try again.

## What is filled, and what is not

Only values that exist in the profile document or the tracked application are
sent to the worker: first name, last name, full name, email, phone (only when
the reader opts in), location from the linked opportunity, portfolio/GitHub/
LinkedIn/website, and a generated resume PDF. The resume is built from the same
profile document as the rest of the app.

Never filled automatically: passwords, demographic or veteran/disability
answers, work-authorisation or visa answers, salary expectations, date of birth,
criminal-history questions, checkboxes, radios, file inputs other than the
resume, and any field whose label the classifier does not recognise. Those are
reported as manual work instead of guessed.

Field matching is deterministic, not an LLM. A label is matched by known
patterns and the value comes from the profile. If the label is unknown, the
answer is “not in your profile”, not an invention. This is deliberate: a wrong
answer on a real application is worse than an empty box.

## Security model

- **No credential handling.** Sign-in happens in the visible browser. The
  worker never receives or stores a password.
- **Sessions encrypted at rest.** Playwright `storageState` is sealed with
  AES-256-GCM. The key comes from the OS keyring through Python `keyring`. If
  the keyring is unavailable, a random key is written to `vault.key` with mode
  `0600` beside the vault; `/browser/status` reports this and the UI says the
  fallback is weaker. Session files are mode `0600`.
- **Site allowlist.** Only Greenhouse (`boards.greenhouse.io`,
  `job-boards.greenhouse.io`, `boards.eu.greenhouse.io`), Lever
  (`jobs.lever.co`, `jobs.eu.lever.co`), Ashby (`jobs.ashbyhq.com`) and Workday
  (`*.myworkdayjobs.com`) are accepted. Every navigation and submit re-checks
  the host; a page that redirects off the allowlist is refused.
- **Private network guard.** The browser context blocks requests to loopback,
  RFC1918, link-local, unique-local, documentation, 6to4/Teredo and
  IPv4-mapped hosts. Hostnames are resolved before the request is continued,
  and the request is refused if any returned address is private; the answer is
  cached for 60 seconds. This is a filter between the page and the network, not
  a kernel firewall: a DNS change after the check, or a WebSocket handshake
  (which Playwright routing does not intercept), is outside the guarantee.
- **Top-level navigation is allowlisted.** Only `https` navigations to the
  connected site's hosts are permitted. Subresources can come from public
  CDNs, but they still pass the private-address and DNS checks. Service workers
  are blocked and no permissions are granted.
- **Explicit submit only.** The Rust route rejects `confirm: false`. The worker
  requires a matching draft id and application id, a live page still on the
  connected site, no CAPTCHA/challenge text, a found submit button, and no
  empty required fields. Workday is prepare-only because its multi-step flow is
  not implemented.
- **Local-only transport.** The worker binds `127.0.0.1` on an ephemeral port,
  requires a random token generated for that process, compares it in constant
  time, and applies request/header timeouts. The token is passed in the child
  environment, not on the command line.
- **Screenshots contain personal data.** They are written with mode `0600`
  under the data directory and served only through the authenticated API. They
  are not uploaded anywhere. Treat the data directory as sensitive.
- **Audit trail.** Each worker action appends a JSON line with site, draft ref
  and reasons — never field values — to `browser-audit.jsonl` in the data
  directory.

## Component map

| piece | file |
|---|---|
| HTTP worker, draft lifecycle, submit checks | `browser/worker.mjs` |
| deterministic form classifier and filler | `browser/form.mjs` |
| encrypted session vault | `browser/vault.mjs` |
| allowlist and URL checks | `browser/sites.mjs` |
| Rust bridge (spawn, handshake, token) | `crates/api/src/browser.rs` |
| HTTP routes, profile-field composition, resume PDF | `crates/api/src/routes_browser.rs` |
| UI | `app/browser/page.tsx` |

The Rust side spawns the worker lazily on the first browser request and starts
it with `node browser/worker.mjs`. Node and a Chrome/Chromium executable are
required. `CAREER_OS_CHROME` can point at a specific binary;
`CAREER_OS_BROWSER_HEADLESS=1` runs without a visible window and should not be
used for a flow that asks the reader to finish the form. `playwright-core` is a
declared dependency; no browser download is performed.

## Routes

```
GET    /browser/sites
GET    /browser/status
POST   /browser/login/start
POST   /browser/login/complete
POST   /browser/disconnect
GET    /browser/drafts
POST   /browser/drafts
GET    /browser/queue
POST   /browser/queue
DELETE /browser/drafts/{id}
POST   /browser/drafts/{id}/submit
GET    /browser/screenshots/{name}
```

Mounted at `/browser` and `/api/browser`; the frontend uses the latter.

## What was measured

Run on 2026-10-23 with a debug build and the real network:

```text
node --test browser/form.test.mjs       pass
node --test browser/vault.test.mjs      pass
node --test browser/worker.test.mjs     pass
cargo test -p career-os-api --lib routes_browser::tests   3 passed
cargo test -p career-os-api --test http a_browser_prepare_job_can_be_queued_and_listed
                                        1 passed; 0 failed
cargo test -p career-os-cli prepare_handler_refuses
                                        1 passed; 0 failed
```

- **Greenhouse, live posting** (`job-boards.greenhouse.io/samayaai/jobs/4652765007`):
  a visible browser opened, the page title was read, and First Name, Last Name,
  Email and the resume attachment were filled. Country, Phone, City, School, a
  website, three custom questions and a privacy consent were correctly reported
  as still needed.
- **Background preparation, live, 2026-10-27.** An isolated database on
  `127.0.0.1:4010` queued the same Greenhouse posting with a test profile. The
  job went `queued → running → done` in about 20 seconds and produced a prepared
  draft. Filled: First Name, Last Name, Email, Phone and the resume attachment.
  Still needed: Country, City, School, a personal-page URL, two research
  questions, a source question and the privacy consent. The screenshot was a
  1265×4814 JPEG (496,315 bytes). The tracked application stayed `wishlist`; no
  submit was attempted. `DELETE /browser/drafts/{id}` returned
  `{"discarded":true}` and closed the test Chrome window.
- **Greenhouse submit guard, live page:** `POST …/submit` returned
  `confirmed: false`, listed the nine empty required fields, and left the
  browser open. Nothing was submitted.
- **Ashby, live posting:** the URL rendered no application form, and the API
  returned `422` with “no application form was found at that URL” instead of
  guessing or submitting.
- **Lever, closed posting:** the 404/expired path was exercised and refused.
- `cargo xtask verify` passes (fmt, clippy with `-D warnings`, workspace
  tests). `npm run build` prerenders `/browser`. UI typecheck and ESLint pass.
- Discard was exercised against the running worker: `discarded: true` and the
  draft list became empty.

## What was not measured

- **No successful real submission.** Testing the confirm path by submitting a
  real application would send a real application, so it was not done.
- **A background run that needs a saved ATS login.** The live posting used for
  the background test had no sign-in gate.
- **Several queued jobs against the two-draft cap.** Only one background job was
  run, so the third-draft failure path was not exercised live.
- Ashby and Lever field filling on a live open form. Only Greenhouse was
  exercised. Ashby's application page did not render a form during the test.
- Multi-page Workday applications. Submit is disabled for Workday on purpose.
- Sign-in on a site that requires an account end to end. The login window and
  session persistence code are tested at the worker boundary, but no account
  credentials were used.
- CAPTCHA/challenge handling beyond refusing to continue. The worker does not
  solve or bypass challenges.

## Known limits

- ATS markup changes. The classifier is pattern-based and will report unknown
  fields rather than filling them, which is safe but means more manual work.
- Custom questions and essays are always manual. There is no LLM writing into
  a real application.
- The 30-minute draft window is a fixed policy, not a setting.
- The background queue is not unattended submission. It needs a desktop session
  with Chrome, keeps at most two drafts open, and the reader still answers
  missing fields and confirms submit.
- Screenshots and generated resume PDFs live under the data directory until
  removed. The UI does not yet offer a retention setting.
- The agent tool surface does not expose prepare/submit yet. The flow is
  human-initiated from `/browser`. Adding agent tools without a richer approval
  view would let an agent prepare a form the reader has not seen, so it is
  intentionally deferred.
