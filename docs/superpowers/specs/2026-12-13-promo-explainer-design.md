# Place Me Explainer Promo — Design (2026-12-13)

**Goal:** A ~50-second narrated explainer cut of the Place Me promo film that shows
the *real* app UI (rebuilt large from source text) and explains, scene by scene,
why Place Me is good and what it does. Owner chose: text-rebuilt UI (not
screenshots), ~50s, with voiceover. The existing 28s silent cut
(`promo/place-me-promo-28s.mp4`) stays untouched as the short version.

**Hard constraint (owner):** no image/vision input in this session. All UI copy and
layout below comes from source files read as text (`lib/routes.ts`, `lib/status.ts`,
`lib/page-help.ts`, `crates/trust/src/config.rs`, page components). Verification is
`hyperframes check --json` geometry + ffprobe/ffmpeg + word-timing alignment —
never frame viewing.

## Format

- 1920×1080, 30fps, **target 50.0s** (final length = measured voiceover length,
  rounded up to whole clip boundaries; reported honestly, not forced to 50.00).
- New files only, so the 28s cut is never broken:
  - `promo/index-long.html` — root composition for the long cut
  - `promo/compositions/long/l1-hook.html` … `l7-end.html` (7 scenes)
  - `promo/voice/script.txt` — narration script (the words, verbatim)
  - `promo/voice/voice.wav` — generated narration (git-ignored, local)
  - `promo/voice/words.json` — per-word timings from TTS (git-ignored, local)
  - `promo/place-me-promo-long.mp4` — delivery render (git-ignored)
  - `promo/REVIEW-LONG.md` — text-only review note
- Existing `promo/index.html`, `s1–s5`, audio SFX, and `place-me-mark.svg` reused
  unchanged where possible.

## Voiceover (the "someone explaining" part)

- Local TTS only, no paid APIs: **Kokoro** via `kokoro-onnx` + `soundfile`
  (doctor hint: `pip install kokoro-onnx soundfile`). Currently not installed;
  Python here is 3.12.3. Install into a venv under `/tmp` (never system-wide,
  never inside the repo) so nothing pollutes the project.
- One narrator voice (Kokoro `af_heart` default female US English unless the model
  files say otherwise — settled at generation time from the actual voice list,
  not assumed here).
- Script (~135 words ≈ 50s at ~160wpm with pauses). Draft, final wording locked
  in `voice/script.txt` before generation:

  > "Job hunting today means forty tabs, forwarded offers, and scams hiding in
  > plain sight. Place Me puts your whole search in one private workspace on your
  > own machine. Real opportunities stream in from live feeds — sorted by deadline,
  > never sponsored. Every offer is checked by deterministic rules that show their
  > work: a fee demand adds forty-five, a lookalike domain adds forty. Seventy or
  > more is quarantined before it reaches your feed. Save a role, and it moves
  > through one pipeline — wishlist to offer — with every deadline on your
  > calendar. Your resume is matched against the job description locally: what you
  > can prove, what you only claim, and what is missing becomes your learning
  > plan. No cloud. No telemetry. Your data stays on your machine. Place Me.
  > Your whole job search. One private workspace."
- The curl install command is **shown, not spoken** (TTS mangles URLs), held on
  the end card.
- Timing: generate per-sentence segments, measure each with ffprobe, place scene
  boundaries at sentence boundaries (with 0.15s overlaps for whooshes). Word-level
  `words.json` is used to pulse the matching on-screen phrase; if Kokoro gives no
  word timings, sentence-level timing is the fallback (stated in REVIEW-LONG).

## Scenes (real UI, rebuilt large, ≥28px text, 70–90% frame width)

Nav/footer shell in every scene: left rail with the real 26-route sidebar grouped
exactly as `lib/routes.ts` (Today: Overview/Copilot/Launcher · Find:
Opportunities/Applications/Schedule · Grow: Growth/Roadmap/Learning/Evidence/
Gap map/Resources/Review/Insights · Academics: College record · Make:
Hackathons/Resume/Workspace/Perks · System: Targets/Scam Shield/Sources/
Updates/Diagnostics/Account settings/Profile hub), active item highlighted per
scene. All labels verbatim from `lib/routes.ts`.

1. **Hook (0–~6s)** — "The problem." Full-frame forwarded scam offer card
   ("Remote Python Intern · $55/hr · $150 equipment deposit"), red pulse,
   VO explains forty tabs/scam problem. No stamp yet.
2. **Real feed (~6–14s)** — Opportunities page rebuilt: header "Opportunities",
   filter pills (All / Closing soon / India / Remote / International from
   `app/opportunities/page.tsx`), deadline-sorted rows with days-left mono
   numbers, bucket tags (India/Remote/International), real example rows
   (micro1 ML Engineer · Himalayas · Remote · "Closes in 4 days"; Devfolio;
   RemoteOK). Headline: "Every internship, role, and competition your connectors
   collected — sorted by time to deadline." (from page-help purpose, trimmed).
   VO: live feeds, never sponsored.
3. **Scam Shield detail (~14–23s)** — Trust page rebuilt: amber/red stamp
   "QUARANTINED · SCAM DETECTED" slams; score bar "0 safe · 100 scam" fills to
   70/100; reason rows exactly as the engine emits (`crates/trust`):
   `fee_or_payment` +45 "Message demands an instruction to pay",
   `implausible_stipend` +25, plus `lookalike_domain` +40 shown as the domain
   signal that would push it over (labelled honestly: the on-screen scam card
   in scene 1 scores 70 from fee+stipend; the +40 row is presented as the rule,
   not faked arithmetic — see builder call below). VO names the weights.
4. **Pipeline (~23–32s)** — Applications board with the **real six columns**
   from `lib/status.ts` APPLICATION_COLUMNS (Wishlist, Applied, Assessment,
   Interview, Offer, Closed). Cursor drags the micro1 card Wishlist → Applied
   → Interview; card shows next-step affordance ("Next step: Follow up with
   recruiter" — real placeholder from `app/applications/page.tsx`). Side card:
   "Closes in 4 days · synced to your calendar", relevance 0.46.
5. **Gap Map + Roadmap (~32–41s)** — Gap page rebuilt: "Analyse a role" panel,
   coverage stat ("evidence — demonstrated ÷ required", real label/hint from
   `app/gap/page.tsx`), three real states (Demonstrated / Claimed without
   evidence / Missing). Missing rows route into Learning Roadmap tasks
   ("Chosen from the gap analysis" — real copy). VO: prove/claim/missing.
6. **Privacy / why (~41–47s)** — Overview widgets rebuilt (Today's mission,
   Closing soon, Follow-ups — real widget labels from `app/page.tsx`) under one
   banner: "100% local SQLite · 0 bytes sent to the cloud" + real limits copy
   ("Nothing here is sampled or estimated — a zero is shown as zero.").
   VO: no cloud, no telemetry.
7. **End card (~47–55s/final)** — Place Me mark + "Your whole job search. One
   private workspace." + feature tags + terminal with the exact curl line,
   held ≥4s. VO closes on the claim (curl shown, not spoken).

## Audio mix

- Voice `<audio>` element (id `vo`), volume 1.0, full duration.
- Music bed ducked to ~0.35 under voice (was 0.75), SFX (slam/pop/click/whoosh)
  kept on visible actions, volumes as in the 28s cut. Loudness target: mean
  ≈ −14 to −16 dB, max ≤ −1.5 dB, verified with volumedetect.
- Silent fallback: film still reads muted (on-screen explainer lines retained).

## Verification (text-only, no vision)

1. Per-sentence durations via ffprobe; alignment table (sentence → scene window)
   in REVIEW-LONG with measured numbers.
2. `hyperframes check --json` on the long root until 0 errors; warnings fixed or
   explained in REVIEW-LONG.
3. Render delivery MP4; ffprobe must show 1920×1080@30, duration = VO length
   (+tail hold), AAC stereo; volumedetect per scene; blackdetect ≥1s none.
4. Grep the long compositions for banned nondeterminism (`Date.now`,
   `Math.random`, network fetches) — must be empty.

## Non-goals

- No screenshots, no image generation, no paid media/TTS APIs.
- No changes to the app itself, the 28s cut, or existing compositions.
- No commit of rendered MP4s, voice wavs, caches, or the 52s music bed (already
  git-ignored / untracked).

## Builder calls (settled here, owner can veto)

- **Scam arithmetic honesty:** scene 3 shows fee +45 and stipend +25 totalling
  **70/100 = scam threshold** (config `verdict::SCAM = 70`). The lookalike-domain
  +40 rule is named in VO copy ("a lookalike domain adds forty") but not added
  into the 70 total on screen — no faked sums.
- **Scene boundaries follow measured TTS sentence lengths**, not the ~times above;
  total may land 48–55s. Reported as measured.
- **Fallback if Kokoro install fails:** stop and report (per repo rules: blocked by
  something only the human/environment can supply → say so, move on). No silent
  substitution of a robotic fallback voice without owner say-so.

## Approaches considered

1. **Chosen: separate long composition set + Kokoro VO.** Reuses proven 28s
   patterns (timelines, SFX, mark), zero risk to the short cut, fully local.
2. Edit the 28s compositions in place into a 50s version — rejected: destroys a
   verified deliverable, mixes two lengths in one timeline.
3. Screenshots of the real app — rejected by owner constraint (vision input) and
   small-text readability at 1080p.
