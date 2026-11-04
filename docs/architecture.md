# Architecture

How a job posting becomes something the user can trust, store, query and act on.
Everything below is server-side; the Next.js frontend in this repository consumes
the same HTTP API, and the Telegram bot consumes it through the same crates.

## The whole path

```mermaid
flowchart TD
    subgraph Ingest["Ingestion — crates/connectors"]
        direction TB
        GH["GitHub<br/>public events"]
        IS["Internshala<br/>robots-permitted paths"]
        DP["Devpost<br/>/api/hackathons?status[]=open"]
        UN["Unstop<br/>oppstatus=open"]
        RB["robots.txt<br/>fetcher + cache + evaluator"]
        IMP["Manual import<br/>POST /import/opportunities"]
    end

    subgraph Normalize["Normalize"]
        NORM["Canonical opportunity<br/>title, org, url, deadline"]
        STALE["Stale-guard<br/>drop rows past 1 year"]
        DEDUPE["Dedupe on<br/>canonical URL"]
    end

    subgraph Trust["Trust engine — crates/trust"]
        RULES["7 deterministic rules<br/>fee 45 · lookalike 40 · mismatch 25<br/>stipend 25 · selected 15 · free-mail 12 · urgency 10"]
        DOM["Domain intelligence<br/>DNS · DMARC/SPF · age · redirects"]
        SSRF["SSRF guard<br/>private IPs refused"]
    end

    subgraph Store["Persistence — crates/db (SQLite)"]
        OPP[("opportunities")]
        TR[("trust_reports")]
        QAR[("trust_quarantine")]
        AUD[("audit_log")]
    end

    subgraph Serve["Serve — crates/api (Axum)"]
        READ["Read: opportunities,<br/>closing-soon, progress, skills, digest"]
        WRITE["Write: profile, applications,<br/>preferences, goals"]
        TAPI["POST /api/trust/analyze"]
        ANZ["POST /api/analyze/offer"]
        EXP["export · CSV · calendar.ics"]
        SRC["GET /pipeline/sources"]
    end

    subgraph Clients["Clients"]
        UI["Next.js frontend<br/>localhost:3000"]
        BOT["Telegram bot<br/>career-os bot"]
        CLI["career-os CLI<br/>sync · verify · backup"]
    end

    GH --> RB
    IS --> RB
    DP --> RB
    UN --> RB
    RB --> NORM
    IMP --> NORM
    NORM --> STALE --> DEDUPE

    DEDUPE --> RULES
    DEDUPE --> DOM
    DOM --> SSRF
    SSRF --> RULES

    RULES --> OPP
    RULES --> TR
    RULES -->|suspicious or scam| QAR

    OPP --> READ
    TR --> READ
    QAR --> READ
    AUD --> READ
    READ --> EXP
    READ --> UI
    WRITE --> UI
    TAPI --> UI
    ANZ --> UI
    SRC --> UI
    UI --> BOT
    READ --> CLI
    SRC --> CLI
```

## Trust scoring

The score is a sum of rule weights, clamped to `0..=100`, mapped to a verdict by
thresholds `scam >= 70`, `suspicious >= 40`, `cautious >= 20`.

One property is enforced in code rather than left to the rules: **`safe` means
no rule fired.** `verdict_for` takes a `has_reasons` flag; once anything fires,
the floor is `cautious` even if the score is 10. Without it a message could
report `safe` while listing a reason telling the user to look again.

The live API does not call a model. `crates/trust/src/llm.rs` contains an
experimental explanation layer with clamping tests, but no live route invokes it.

### Behaviour

The rules are deliberately conservative: a match can raise a verdict, but a
missing match does not prove an offer is genuine. Known false positives and false
negatives, including currency parsing and clause-scoped negation, are documented
in `docs/limitations.md`. The rules are not tuned against the examples used to
report them.

## Quarantine

A suspicious or scam verdict does not delete anything. The row is written with
its verdict and reasons, and flagged for review; a human releases or confirms it
through the quarantine routes. Every transition is recorded in `audit_log`.

## Uploaded documents

`POST /api/analyze/offer` takes PDF/PNG/JPEG/WebP, decided by **magic bytes** in
the first 1024 bytes — never the extension or the client's `Content-Type`.
Bytes go to a fixed argument array (`pdftotext`, then Tesseract as fallback) on
**stdin**; there is no shell and no path derived from the upload, so nothing is
executed and nothing is written to disk. The response carries the verdict and
`stored: false`. Nothing persists unless the user explicitly saves it.

Three rejection shapes are deliberate: `413` oversize, `415` unsupported content,
`422` admitted but unreadable.

## Storage model

One SQLite file, migrations applied at startup, `CAREER_OS_DATA_DIR` +
`CAREER_OS_DB_FILE_NAME` for isolation. `CAREER_OS_DATABASE_URL` is silently
ignored — a documented trap, since setting it changes nothing.

Server owns every date and count computation. `daysLeft`, closing-soon windows
and streak maths are computed once in the repository layer and served identically
to the web UI, the CLI and the Telegram bot, so the three can never disagree.