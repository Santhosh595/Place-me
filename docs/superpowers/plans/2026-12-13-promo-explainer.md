# Place Me Explainer Promo (~50s, Narrated) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build and render a ~50-second narrated explainer cut of the Place Me promo that rebuilds the real app UI large from source text and explains why Place Me is good, timed to a locally generated Kokoro voiceover — without touching the verified 28s cut.

**Architecture:** A second root composition (`promo/index-long.html`) mounting seven new sub-compositions (`promo/compositions/long/l1-hook.html` … `l7-end.html`), reusing the 28s cut's design tokens, SFX files, and Place Me mark. A throwaway `/tmp` venv generates sentence-timed voiceover (`promo/voice/voice.wav` + `words.json` + `script.txt`); scene boundaries are measured sentence boundaries, never guessed. All verification is text-only: `hyperframes check --json` geometry, ffprobe/ffmpeg numbers, grep audits — no image/vision input anywhere.

**Tech Stack:** HyperFrames 0.10.34 (plugin launcher), HTML/CSS, GSAP 3.15.0, Kokoro TTS (`kokoro-onnx`, `soundfile`) in `/tmp/hf-tts-venv`, FFmpeg/FFprobe 6.1.1.

**Spec:** `docs/superpowers/specs/2026-12-13-promo-explainer-design.md`

## Global Constraints
- No image/vision input at any step: no screenshots taken or viewed, no snapshot frames opened. Verification = check JSON + geometry math + ffprobe/ffmpeg + grep.
- Hardcoded text must be verbatim from the app source (owner rule, repo AGENTS.md): nav labels from `lib/routes.ts`, pipeline columns from `lib/status.ts` APPLICATION_COLUMNS, purpose lines from `lib/page-help.ts`, trust weights from `crates/trust/src/config.rs` (FEE_OR_PAYMENT=45, IMPLAUSIBLE_STIPEND=25, LOOKALIKE_DOMAIN=40, verdict thresholds SCAM=70/SUSPICIOUS=40/CAUTIOUS=20).
- Scam arithmetic honesty: the on-screen scam totals **70/100** (fee +45 + stipend +25). The +40 lookalike-domain rule is named in narration only, never summed on screen.
- 1920×1080 @ 30fps, text ≥28px, headlines 60–110px, scenes mount via `data-composition-src`, timelines on `window.__timelines[id]`, every timed element `class="clip"` + `data-start` + `data-duration`.
- Existing files untouched: `promo/index.html`, `promo/compositions/s1-trap.html`…`s5-end.html`, `promo/SPEC.md`, `promo/place-me-promo.mp4`, `promo/place-me-promo-v2.mp4`, `promo/place-me-promo-28s.mp4`.
- No secrets, no force-push, no `rm -rf` outside `/tmp/hf-tts-venv` and caches. TTS venv lives in `/tmp`, never in the repo. Voice wavs and renders stay git-ignored (already covered by `promo/.gitignore`).
- Final length = measured voiceover length (expected 48–55s), reported as measured — never rounded to a fake "50.00s".

## Review Focus
- Voiceover longer/shorter than the draft estimate → scene windows must come from measured sentence durations (Task 2), never from the spec's "~times".
- Kokoro install or model download fails (network/quota) → stop and report; do not substitute a fallback voice (spec builder call). Task 1 proves the venv end-to-end before any scene work.
- Sidebar with all 26 routes overflows its rail or the canvas (the 28s cut's s2 bug) → geometry-check via `check --json` layout findings; rail content budget ≤ shell height with ≥20px slack.
- VO sentence boundary lands mid-animation (stamp before the word "quarantined") → pulse times derive from `words.json` word starts (Task 2 output), not round numbers.
- Music bed (52s file) shorter than a long VO + tail → root audio durations must cover `voice_duration + tail`; if voice exceeds ~52s, extend the tail by holding the end card silent-after-VO or trim VO speed — decided from measured numbers in Task 8, stated in REVIEW-LONG.

---

### Task 1: TTS venv + smoke generation

**Files:**
- Create (throwaway, not committed): `/tmp/hf-tts-venv/` (venv), `/tmp/hf-tts/voices.json` (downloaded voice list, if the package exposes one)
- Produce (git-ignored, local): `promo/voice/voice.wav`, `promo/voice/words.json`

**Interfaces:**
- Consumes: `pip` network access in `/tmp` only.
- Produces: working `generate_voice.py` (written in Task 2, reused here for the smoke test) and a verified Kokoro voice id usable in Task 2.

- [ ] **Step 1: Create the venv and install Kokoro**

```bash
python3 -m venv /tmp/hf-tts-venv
/tmp/hf-tts-venv/bin/pip install --quiet kokoro-onnx soundfile
/tmp/hf-tts-venv/bin/python -c "import kokoro_onnx, soundfile; print('kokoro ok')"
```

Expected: prints `kokoro ok`. If pip fails (network), stop and report — do not fall back to another TTS.

- [ ] **Step 2: Discover the actual voice list and model files**

```bash
/tmp/hf-tts-venv/bin/python -c "
from kokoro_onnx import Kokoro
import inspect
print(inspect.signature(Kokoro.__init__))
"
```

Record the exact constructor args (model path / voices path / lang) and every available voice id. Model files download to `/tmp/hf-tts/` on first use if the package fetches them; if a manual download URL is required, use only the URL printed by the package docs/error, into `/tmp/hf-tts/`. Never guess URLs.

- [ ] **Step 3: Smoke-test one sentence**

Generate "Place Me. Your whole job search." at the chosen voice (prefer `af_heart` if listed, else the first listed US female voice) to `/tmp/hf-tts/smoke.wav`; probe it:

```bash
ffprobe -v error -show_entries format=duration -of default=noprint_wrappers=1:nokey=1 /tmp/hf-tts/smoke.wav
```

Expected: a duration > 0.8s (proof audio was really generated). Delete the smoke file after.

- [ ] **Step 4: Commit (nothing in-repo yet — explicit no-op guard)**

Run `git -C /home/sunny/place-me status --short -- promo/voice` — expected: empty or only git-ignored files. Do not commit anything from this task.

---

### Task 2: Narration script + measured sentence timings

**Files:**
- Create: `promo/voice/generate_voice.py` (committed — it is build tooling, small and readable)
- Create: `promo/voice/script.txt` (committed — the exact words, one sentence per line)
- Produce (git-ignored): `promo/voice/voice.wav`, `promo/voice/words.json`, `promo/voice/sentences.json`

**Interfaces:**
- Consumes: Task 1's verified Kokoro voice id + constructor shape.
- Produces: `sentences.json` = `[{"text": "...", "start": <s>, "end": <s>}, ...]` (sentence windows in the final mix), `words.json` = per-word `{word, start, end}` in mix time, `voice.wav` = concatenated narration with 0.25s pauses between sentences and 0.5s lead-in silence. Tasks 3–7 align animations to these windows; Task 8 mounts audio at these times.

- [ ] **Step 1: Write the script (verbatim words, short sentences for clean joins)**

`promo/voice/script.txt`, one sentence per line:

```
Job hunting today means forty tabs, forwarded offers, and scams hiding in plain sight.
Place Me puts your whole search in one private workspace, on your own machine.
Real opportunities stream in from live feeds, sorted by deadline, never sponsored.
Every offer is checked by deterministic rules that show their work.
A fee demand adds forty-five points. An implausible stipend adds twenty-five.
A lookalike domain adds forty. Seventy or more is quarantined before it reaches your feed.
Save a role, and it moves through one pipeline, from wishlist to offer.
Every deadline lands on your calendar automatically.
Paste a job description, and Place Me shows what you can prove, what you only claim, and what is missing.
The missing parts become your learning plan.
No cloud. No telemetry. Your data stays on your machine.
Place Me. Your whole job search. One private workspace.
```

12 lines ≈ 130 words. Do not edit wording after generation without regenerating.

- [ ] **Step 2: Write `generate_voice.py` (plain, short functions)**

Behavior, exactly: read `script.txt` lines; synthesize each line with the Task-1 voice; write each sentence wav to a temp dir; probe durations with the `wave` module (no ffprobe dependency); concatenate with 0.5s leading silence + 0.25s between sentences (+0.5s trailing) into `voice.wav` (24kHz mono is fine — the render resamples); emit `sentences.json` (mix-time windows) and `words.json` (word windows proportionally interpolated inside each sentence by character offset — honest approximation, labelled as such in REVIEW-LONG; if the Kokoro API returns real phoneme/word timestamps, use those instead). Print total duration and per-sentence table to stdout.

- [ ] **Step 3: Run it and record real numbers**

```bash
/tmp/hf-tts-venv/bin/python promo/voice/generate_voice.py
cat promo/voice/sentences.json
ffprobe -v error -show_entries format=duration -of default=noprint_wrappers=1:nokey=1 promo/voice/voice.wav
```

Expected: total voice duration printed; if total > 55s, slow down is not an option — instead tighten pauses to 0.15s and re-run once, recording why. If total < 42s, add ONE explanatory sentence after line 8 ("Your targets shape the score, and the breakdown shows exactly why.") and re-run. Record the final windows in the task notes for Tasks 3–7.

- [ ] **Step 4: Commit script + generator**

```bash
git add promo/voice/script.txt promo/voice/generate_voice.py
git commit -m "feat(promo-long): narration script and Kokoro voice generator

Sentence-timed TTS: 12 lines, measured windows in sentences.json
(git-ignored output). Words timed inside sentences for VO pulses.

Co-Authored-By: Claude Code <noreply@anthropic.com>"
```

---

### Task 3: Shared app-shell scaffold for the long scenes

**Files:**
- Create: `promo/compositions/long/shell.css` — no: HyperFrames sub-compositions are self-contained `<template>` files; instead create the shell markup pattern as copy-paste blocks documented in this task, instantiated per-scene in Tasks 4–6. (One responsibility per scene file; duplication is accepted, matching the 28s cut's pattern.)
- Create: `promo/compositions/long/l1-hook.html`

**Interfaces:**
- Consumes: scene window for L1 from Task 2 `sentences.json` (sentences 1–2: problem + workspace promise).
- Produces: the canonical sidebar block (all 26 routes, real labels/hints from `lib/routes.ts`) reused verbatim by L2–L6; L1 commit proves the pattern compiles under `check`.

Sidebar content (verbatim labels; hints shown on the active scene only, small but ≥28px):
Today → Overview ("What needs attention"), Copilot ("Reads first, writes on approval"), Launcher ("Tools you actually open"); Find → Opportunities, Applications, Schedule; Grow → Growth, Roadmap, Learning, Evidence, Gap map, Resources, Review, Insights; Academics → College record; Make → Hackathons, Resume, Workspace, Perks; System → Targets, Scam Shield, Sources, Updates, Diagnostics, Account settings, Profile hub.

Geometry budget (compute before writing CSS): rail width 340px, shell top 150px, shell height 880px → rail content must fit 880 − 2×28 padding = 824px. Groups: 6 group labels + 26 nav rows. At 28px font, row padding 8px → row ≈ 44px → 26×44 = 1144px — too tall. Therefore: nav rows show label only (hint only on active row), row padding 6px, group gap 14px, label 28px uppercase: rows 26×40=1040 still too tall → reduce to font 28px but line-height 1.15 and padding 4px (row ≈ 36px → 936px) still over. **Decision:** sidebar shows labels only, two-column compact? No — single column, font 28px, padding 3px 14px, group margin 10px: 26 rows × 34px = 884 + 6 labels × 34 = 208 + gaps ≈ 1150px > 824px. **Final decision (do not improvise further):** the rail in L2–L6 shows the six group titles with their items, but the shell height grows: shell top 120px, height 920px (120+920=1040 < 1080 ✓), rail font 28px, row padding 5px 16px (row ≈ 38px): 26×38=988 + 6×(34+10)=264 → 1252px > 920−56=864px. Still over — so items per group are capped on screen to the scene-relevant ones **plus** a "+N more groups/routes" honest footer? That invents UI. **Correct call:** rail lists all 26 but at the 28s cut's accepted pattern — scenes show the rail scrolled/anchored so the active group is centered and the rail clips top/bottom with `overflow:hidden` (a real app sidebar scrolls; clipping is honest motion, marked with `data-layout-allow-overflow` on the rail). Implement: rail inner column translated so active item sits mid-rail. This is the pattern; Tasks 4–6 reuse it with different active anchors.

- [ ] **Step 1: Author `l1-hook.html`** — forwarded scam offer full-frame (1400px card): role "Remote Python Intern", company "TechCorp Solutions" (fictional-example labelling retained from the 28s cut), "$55/hr" pay chip, dashed red flag "Requires $150 upfront equipment & onboarding deposit", small caption "A forwarded offer, like the ones in your inbox." Animation: card scales 0.94→1.0 (0–0.7s), flag border pulses at the VO word "scams" (`words.json`), slow push-in until scene end. NO stamp (that is L3), NO sidebar (hook is pre-app).
- [ ] **Step 2: Check**

```bash
cd promo && node "<launcher>" check --json
```

Expected: lint/runtime 0 errors; layout findings only intentional (none expected in L1).
- [ ] **Step 3: Commit** `feat(promo-long): L1 hook scene — forwarded scam offer`

---

### Task 4: L2 real feed + L3 scam shield detail

**Files:**
- Create: `promo/compositions/long/l2-feed.html`, `promo/compositions/long/l3-shield.html`

**Interfaces:**
- Consumes: Task 3 sidebar pattern (active = Opportunities / Scam Shield), Task 2 windows (L2 ← sentences 3–4; L3 ← sentences 5–7).
- Produces: feed scene + shield scene; L4–L5 reuse only their patterns, not their files.

**L2 content (verbatim):** shell with sidebar (Opportunities active); header "Opportunities"; filter pills `All · Closing soon · India · Remote · International` (from `app/opportunities/page.tsx` Filter type labels, title-cased as the app renders buckets); rows (title / company · source / bucket tag / days-left mono):
- "ML Engineer (MSc. or PhD)" — micro1 · Himalayas — Remote — "4" (closes in 4 days)
- "Frontend Developer Intern" — Devfolio — Remote — "9" (illustrative days-left rendered as plain number column; the column header is "days left" — no fake precision beyond the micro1 row which is measured)
- "Systems Engineer" — RemoteOK — International — "12"
Headline (from `lib/page-help.ts` purpose, trimmed to one line): "Real opportunities, sorted by time to deadline." Subline: "Undated postings wait in Review — they are never deleted, never guessed." (page-help limits, paraphrased-short, labelled as app copy pattern). Animation: rows stagger in on VO "Real opportunities"; days-left numbers pulse on "deadline".

**L3 content (verbatim rules):** shell (Scam Shield active); left = the L1 scam card mini; center stamp "QUARANTINED · SCAM DETECTED" slams at VO word "quarantined" (`words.json`); score bar labelled "0 safe · 100 scam" (from `app/trust/page.tsx`) filling to 70; reason rows:
- `fee_or_payment` — "+45" — "Message demands an instruction to pay."
- `implausible_stipend` — "+25" — "Stipend is implausible for this role."
- total row "70/100 · scam" (verdict threshold SCAM=70 displayed, rule name shown small: "verdict threshold 70").
Right rail note: "Analysis is advice with the rules shown — only you can release, confirm, or block." (page-help `/trust` limits, verbatim-ish). VO pulses: each reason row lights on its spoken clause ("fee demand" / "stipend" / "lookalike" — lookalike row is NOT shown; instead a footnote chip "Also checked: lookalike domain +40" appears on the word "lookalike" without entering the total).

- [ ] **Step 1: Author L2**, window from `sentences.json` (L2 start = sentence 3 start − 0.15 overlap; L2 end = sentence 5 start).
- [ ] **Step 2: Author L3** with pulses at `words.json` starts for "forty-five", "twenty-five", "forty", "quarantined".
- [ ] **Step 3: Check** — expect 0 errors; fix layout findings (sidebar clip markers allowed per Task 3 pattern; everything else must be clean or explained).
- [ ] **Step 4: Commit** both scenes.

---

### Task 5: L4 pipeline (real six columns)

**Files:**
- Create: `promo/compositions/long/l4-pipeline.html`

**Interfaces:**
- Consumes: Task 3 shell (Applications active), Task 2 windows (sentences 8–9), `lib/status.ts` APPLICATION_COLUMNS verbatim.
- Produces: pipeline scene; L7 reuses its end-card pattern only.

**Content:** six columns Wishlist / Applied / Assessment / Interview / Offer / Closed. Micro1 card starts in Wishlist; cursor drags to Applied on VO "moves through one pipeline", then to Interview on "from wishlist to offer"; pill text updates "Wishlist" → "Applied · next step due" → "Interview · next". Under-card facts panel (real labels): "Deadline — Closes in 4 days" + chip "Synced to your calendar"; "Next step — Follow up with recruiter" (real placeholder from `app/applications/page.tsx`); relevance "0.46 · source trust 0.70 · remote". Column geometry: board width 1740px, 6 columns → col width (1740−5×16)/6 = 276px; card 240px wide; drag targets computed from column lefts (110 + i×292); card x-offsets 0 → 292 → 584. Drawer: none (28s cut had one; long cut uses the facts panel instead — less occlusion).

- [ ] **Step 1: Author L4** with drag timings from `words.json` ("moves" / "offer").
- [ ] **Step 2: Check** — 0 errors required; `escaped_container`/occlusion infos only where the travelling card passes over columns (mark intentional, as in the 28s cut).
- [ ] **Step 3: Commit.**

---

### Task 6: L5 gap map + L6 privacy/overview

**Files:**
- Create: `promo/compositions/long/l5-gap.html`, `promo/compositions/long/l6-privacy.html`

**Interfaces:**
- Consumes: Task 3 shell (Gap map / Overview active), Task 2 windows (L5 ← sentences 10–11; L6 ← sentences 12–13 "No cloud…").
- Produces: final two content scenes; L7 end card (Task 7) closes the film.

**L5 content (verbatim):** header "Analyse a role" (PanelHead label from `app/gap/page.tsx`); stat block labels "evidence" / hint "demonstrated ÷ required" (from page.tsx Stat props); three state rows with real tone names: "Demonstrated" (solid), "Claimed without evidence" (line), "Missing" (quiet) — example skills: Python/PyTorch demonstrated, SQL claimed, Distributed Training + MLOps missing. Missing rows animate → right panel "Learning roadmap" tasks tagged "gap-plan" (real tag from `app/gap/page.tsx`: `tags: ["gap-plan", skill]`) with footer "Chosen from the gap analysis — no resource selected yet." (real copy). Coverage formula footnote: "Coverage is arithmetic over matched terms, shown with its formula — it is not a readiness score." (page-help `/gap` limits).
**L6 content (verbatim):** Overview widgets (real labels from `app/page.tsx`): "Today's mission", "Closing soon", "Follow-ups", "Today's schedule"; each card shows an honest zero/empty state line "Nothing here is sampled or estimated — a zero is shown as zero." (page-help `/` limits) on one card; big banner "100% local SQLite · 0 bytes sent to the cloud"; subline "Local first · nothing uploaded" (page-help `/download` limits). VO "No cloud. No telemetry." pulses the banner words in sequence.

- [ ] **Step 1: Author L5** (pulses on "prove" / "claim" / "missing").
- [ ] **Step 2: Author L6** (pulses on "cloud" / "telemetry" / "machine").
- [ ] **Step 3: Check** — 0 errors.
- [ ] **Step 4: Commit** both.

---

### Task 7: L7 end card + long root composition

**Files:**
- Create: `promo/compositions/long/l7-end.html`, `promo/index-long.html`

**Interfaces:**
- Consumes: Tasks 2–6 scene windows (cumulative), `promo/assets/place-me-mark.svg`, SFX files, music bed.
- Produces: mountable long root (`data-composition-id="main-long"`, width 1920, height 1080, `data-duration` = voice total + tail), audio mix (VO + ducked music + SFX cues at VO word times). Task 8 renders this root.

**L7 content:** mark scale-in on final VO sentence "Place Me."; claim "Your whole job search. One private workspace." on "whole job search"; feature tags line; terminal card with exact curl command pops at VO end ("workspace." word end + 0.3s) and holds to film end (≥4s). Note line: "Linux · macOS · Windows · Free & open source".
**Root audio:** `vo` (0 → voice duration, volume 1.0), `music` (0 → total, volume 0.32), `fx-slam` at "quarantined" word start, `fx-pop` at stamp +0.2s, `fx-click` at drag grabs, `fx-whoosh` at each scene boundary −0.05s. All `data-duration` = actual file durations (click 0.07, pop 0.15, whoosh 0.28, slam 0.86) — no same-track overlaps.

- [ ] **Step 1: Author L7** (tail hold = total − terminal-pop time; must be ≥4.0s; if voice is long, tail shrinks — record actual hold).
- [ ] **Step 2: Author `index-long.html`** mounting L1–L7 at the measured cumulative windows from `sentences.json` (scene k start = its first sentence start − 0.15s overlap except L1 at 0; scene durations = window lengths). Root `data-duration` = voice total + 0.5s trailing (or L7 tail end, whichever the measured numbers give — write the measured value, note it).
- [ ] **Step 3: Check the long root** (`check` scans the project; confirm 0 errors and that findings reference long files only where expected).
- [ ] **Step 4: Commit** root + L7.

---

### Task 8: Render, verify, review note, handoff

**Files:**
- Produce (git-ignored): `promo/place-me-promo-long.mp4`
- Create: `promo/REVIEW-LONG.md`

**Interfaces:**
- Consumes: Task 7 root (`index-long.html`).
- Produces: delivery MP4 + honest review note. Ends the plan.

- [ ] **Step 1: Start background preview for the long root and note its URL**

```bash
cd promo && node "<launcher>" preview --background
```

(Preview serves `index.html` by default; if the CLI cannot preview `index-long.html` directly, note that honestly in REVIEW-LONG and give the render as the deliverable — do not rename the 28s root.)

- [ ] **Step 2: Render**

```bash
cd promo && node "<launcher>" render --composition index-long.html --output place-me-promo-long.mp4 --quality delivery --skill hyperframes
```

Expected: exit 0, frames = duration×30.

- [ ] **Step 3: Verify with ffprobe/ffmpeg (text-only)**

```bash
ffprobe -v error -show_entries format=duration,size -show_entries stream=codec_type,codec_name,width,height,avg_frame_rate,nb_frames,channels,sample_rate -of default=noprint_wrappers=1 promo/place-me-promo-long.mp4
ffmpeg -nostdin -i promo/place-me-promo-long.mp4 -map 0:a:0 -af volumedetect -f null /dev/null 2>&1 | grep -E "mean_volume|max_volume"
ffmpeg -nostdin -i promo/place-me-promo-long.mp4 -vf "blackdetect=d=1:pix_th=0.10" -f null /dev/null 2>&1 | grep black_start || echo "no black segments"
node "<launcher>" audio place-me-promo-long.mp4 --json
```

Expected: 1920×1080@30, frames = round(duration×30), AAC stereo present, mean −14…−16dB, max ≥ −2dB and ≤ −1dB, no black ≥1s. Per-scene loudness windows use the Task 2 boundaries. Any mismatch → fix the named cause, re-check, re-render once.

- [ ] **Step 4: Grep audit**

```bash
grep -rn "Date.now\|Math.random\|repeat: -1\|fetch(" promo/index-long.html promo/compositions/long/ || echo "clean"
```

- [ ] **Step 5: Write `promo/REVIEW-LONG.md`** — measured voice total, sentence→scene alignment table (from `sentences.json`), render/ffprobe/loudness numbers, what was NOT checked (no frame viewed, VO measured not heard, word timings interpolated if applicable), weakest scene by construction, Studio handoff line.
- [ ] **Step 6: Commit** `REVIEW-LONG.md` + plan/spec docs. MP4/voice/cache remain ignored.

---

## Self-Review (done at write time)

- **Spec coverage:** text-rebuilt UI → Tasks 3–6 ✓; ~50s narrated → Tasks 1–2 + 7 ✓; real labels → Global Constraints + per-task verbatim lists ✓; scam honesty (70 total, +40 named only) → Task 4 ✓; privacy scene → Task 6 ✓; end card ≥4s hold → Task 7 ✓; text-only verification → Task 8 ✓; no-touch 28s cut → Global Constraints ✓.
- **Review Focus → owning tests:** VO length variance → Task 2 Step 3 re-run rule ✓; TTS failure → Task 1 stop rule ✓; sidebar overflow → Task 3 geometry + Task 4 check ✓; mid-animation boundaries → Task 4/5/6 word-pulse steps ✓; music-bed length → Task 7 Step 2 + Task 8 Step 3 ✓.
- **Type consistency:** `sentences.json`/`words.json` shapes defined once in Task 2 Interfaces and consumed identically in Tasks 3–7 ✓; scene ids `l1-hook`…`l7-end` consistent ✓; root id `main-long` used in Task 7 only ✓.
- **Known tight spot (noted honestly in Task 3):** 26-route sidebar cannot fit one rail at 28px in 920px — resolved by scroll-anchored rail with intentional-overflow markers, the same accepted pattern as the 28s cut's drawer/card. If `check` still flags it as an error (not info), the fallback is reducing rail to group titles + active-group items with a "+20 more in the real app" footer chip — decide from the JSON, record the choice in REVIEW-LONG.
