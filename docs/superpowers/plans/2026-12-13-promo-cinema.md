# Place Me Cinematic Intro — Production Plan (Storyline A⊕B)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build a cinematic ~40s launch intro for Place Me whose first frame is the scam caught on camera: a tabs-avalanche opening (B) collapses into one continuous scan-and-reveal take (A) that proves the real workspace, ending on a performed mark-landing + install command.

**Architecture:** New root `promo/index-cinema.html` mounting `compositions/cinema/c1-avalanche.html` … `c7-end.html`, reusing the two existing cuts' design tokens, SFX, and `place-me-mark.svg` unchanged. Registry blocks (`camera-scan-gate`, `scan-band`, `cinematic-zoom`, `zoom-through-transition`, `grain-overlay`, `vignette`, `bottom-up-letters`, `agent-cursor`, `push-in`) are installed as editable source, restyled to brand variables, and mounted once each. Cut times come from `hyperframes beats` on the real music bed; every seam is caused by a visible object. Verification stays text-only: `check --json` geometry, signalstats/blackdetect, beat JSON, ffprobe — no image/vision input anywhere.

**Tech Stack:** HyperFrames 0.10.34 (plugin launcher at `$SKILLS/hyperframes/scripts/plugin-cli.mjs`), HTML/CSS, GSAP 3.15.0, FFmpeg/FFprobe 6.1.1, `hyperframes beats` for the music beat grid.

**Spec:** `promo/STORYLINES-CINEMATIC.md` (storyline A with B's opening, approved by owner 2026-12-13). Parent specs: `docs/superpowers/specs/2026-12-13-promo-explainer-design.md` (long cut, untouched).

## Global Constraints
- No image/vision input at any step: no screenshots taken or viewed, no snapshot frames opened, no `--review` sheets read. Verification = `check --json` rects, `signalstats` YAVG/YMIN/YMAX probes, `blackdetect`, beat JSON, ffprobe, grep audits.
- Frame 0 is never black and never the logo alone: the scam offer is on screen at t=0 at opacity 1.
- Real UI only (launch reference: "One invented button loses everyone"): every label/value verbatim from app source — `lib/routes.ts`, `lib/status.ts`, `lib/page-help.ts`, `crates/trust/src/config.rs` (FEE_OR_PAYMENT=45, IMPLAUSIBLE_STIPEND=25, LOOKALIKE_DOMAIN=40, SCAM threshold=70). Scam arithmetic honesty: on-screen total is **70/100 = 45+25**; the +40 lookalike rule is named/chipped only, never summed.
- Existing deliverables untouched: `promo/index.html`, `promo/index-long.html`, `promo/compositions/s1-trap.html`…`s5-end.html`, `promo/compositions/long/*`, `promo/place-me-promo.mp4`, `promo/place-me-promo-v2.mp4`, `promo/place-me-promo-28s.mp4`, `promo/place-me-promo-long.mp4` (md5-checked after every temporary mount).
- Registry items are installed with `hyperframes add <name> --json` from `promo/`, restyled via their own variables to brand tokens (`--ground #09090b`, ink `#fafafa/#a1a1aa/#71717a`, danger `#ef4444`, safe `#10b981`, accent `#6366f1`); item ids stay prefixed as installed. No item's preview/poster URL is ever opened or viewed.
- Motion craft (`motion.md`): one tween per move; fast moves 0.3–0.6s; arrivals `expo.out`/`power4.out`, camera moves `power2.inOut`, exits `power3.in`; exits 40–50% shorter than entrances; title entrances varied (per-word blur-in, grey→ink, letter-stagger) — never fade+slide-up everywhere; `data-motion-blur="on"` on the cinema root only if Task 2's check accepts it without errors (cost noted in REVIEW-CINEMA).
- Every timed element: `class="clip"` + `data-start` + `data-duration`; timelines registered `window.__timelines[id] = tl`; no `Date.now`, `Math.random`, `repeat:-1`, `fetch (` — grep-clean at the end.
- Length follows measured beat grid + read floors (target 38–45s); reported as measured, never rounded to a fake "40.00s". Text ≥28px; headlines 60–140px; one accent word per title.
- No secrets, no force-push, no `rm -rf` outside `/tmp` caches. Renders, beats JSON, and caches stay git-ignored (`promo/.gitignore` already covers `*.mp4`, `.hyperframes/`; add `beats/` in Task 1).

## Review Focus
- Avalanche churn reads as clutter/"dark void with small things" (Storyline B's known risk) → cards are ≥240px wide, churn resolves by 8s into ONE card; `check` layout must show 0 overflow errors and `signalstats` YAVG must stay in the hero scenes' band after the collapse (measured per scene in Task 9).
- Scan-gate/zoom-through seams jump (states differ at the seam) → each seam's outgoing/incoming rects are compared numerically in Task 9 (signalstats at seam−0.1s vs seam+0.1s must differ by <25 YAVG unless the seam is an intentional slam/cut-on-beat).
- Installed block timelines fight the host (double registration, paused children) → each install is checked in its own task with a mounted-root `check` before the next scene starts; a block that errors twice is dropped and hand-built from its own source pattern, recorded as a Ruling.
- Beat-grid drift (rounded beats accumulate) → beats computed from index from the single `beats/*.json` BPM/offset, never by adding rounded intervals (motion.md).
- Motion blur cost/artefacts on this 4-core box → Task 2 decides from the check result + render time; if render exceeds ~4min, blur is disabled and the decision recorded (visual difference is accepted, not hidden).

---

### Task 1: Beat grid from the real music bed

**Files:**
- Produce (git-ignored): `promo/beats/music-bed.wav.json` (or the CLI's actual output path — record the real one)
- Modify: `promo/.gitignore` (add `beats/`)

**Interfaces:**
- Consumes: `promo/assets/audio/music-bed.wav` (52.0s, verified by ffprobe in the 28s session).
- Produces: BPM + beat/offset times used by Tasks 3–9 for every cut, slam, and whoosh placement. No other task may hardcode a cut time that isn't a beat time or a VO-free title entrance derived from one.

- [ ] **Step 1: Detect beats**

```bash
cd promo && node "<launcher>" beats assets/audio/music-bed.wav --json > /tmp/hf-beats.json 2>/tmp/hf-beats.err
```

Expected: JSON with a BPM and beat times covering ≥52s. Record: BPM, first-beat offset, beat count. If detection fails (no beats found), stop and rule: fall back to the music's nominal 112 BPM from `promo/SPEC.md` with offset 0 — decision recorded in the ledger before proceeding.

- [ ] **Step 2: Compute the cut grid (paper math, shown in the commit/PR description)**

From BPM: frames-per-beat = 30×60/BPM; beat *k* time = offset + k×60/BPM, each rounded independently. Pick: avalanche collapse beat, scan-lock beat, slam beat (1.6s region), pull-back beat, payoff beat (~65% of film), claim beat, end-card beat. Write the chosen beat indices + times into `promo/STORYLINES-CINEMATIC.md` as an addendum (committed) so every later task cites the same numbers.

- [ ] **Step 3: Commit** addendum + `.gitignore` (`beats/` ignored).

---

### Task 2: Install + restyle the registry palette (no mounting yet)

**Files:**
- Install (committed as editable source): `promo/compositions/camera-scan-gate.html`, `scan-band.html`, `cinematic-zoom.html`, `zoom-through-transition.html`, `grain-overlay.html`, `vignette.html`, `bottom-up-letters.html`, `agent-cursor.html`, `push-in.html` (exact paths from each `add --json` output — record them; do not assume)

**Interfaces:**
- Consumes: Task 1 restyle tokens (Global Constraints).
- Produces: nine installed items, each compiling under `check --include-unmounted` with 0 errors BEFORE any scene mounts it. Tasks 3–8 mount from these exact ids/snippets.

- [ ] **Step 1: Install in dependency order, one at a time**

```bash
cd promo && node "<launcher>" add camera-scan-gate --json
```

Repeat for: `scan-band`, `cinematic-zoom`, `zoom-through-transition`, `agent-cursor`, `bottom-up-letters`, `push-in`, `grain-overlay`, `vignette`. After EACH install: read the printed mount snippet + the installed file's variable block (text only), set colour/font variables to brand tokens, and run `check --include-unmounted --json` expecting lint/runtime 0 errors for that file. A block whose snippet requires a host id/timeline pattern incompatible with ours gets adapted in its own file (recorded), never forced.

- [ ] **Step 2: Motion-blur decision probe**

Temporarily add `data-motion-blur="on"` to a copy of the 28s root in `/tmp`… no — add it to `promo/index.html` AFTER backing up to `/tmp`, run `check`, restore, md5-verify. Expected recorded: accept (0 errors) or reject (errors/cost). The decision binds Task 8's root attribute.

- [ ] **Step 3: Commit** all installed items + variable restyles, one commit per item is too granular — one commit `feat(promo-cinema): install registry palette, restyled to brand` listing each item.

---

### Task 3: C1 avalanche opening (B's opening)

**Files:**
- Create: `promo/compositions/cinema/c1-avalanche.html`

**Interfaces:**
- Consumes: Task 1 collapse beat; Task 2 palette (the avalanche cards are hand-built from the L1 card pattern; no registry item needed here).
- Produces: C1 window (0 → collapse beat). Claims the first frame: hero scam card at opacity 1, scale 1.0, frame 0.

- [ ] **Step 1: RED — mounted check without C1 fails the frame-0 assertion**

Mount a temp root (L1→C1 slot) into `index.html` (backup/restore, md5-verified) WITHOUT c1-avalanche.html present → `check` must error (missing sub-composition). Record the error code. Restore.

- [ ] **Step 2: Author C1**

Wide shot: 9–12 forwarded-offer cards (the hero `$55/hr · $150 deposit` card center-frame at 1180px; siblings at 480–720px wide, rotated ±4°, staggered depths) churning: cards slide/jitter on 0.13–0.3s whip intervals (deterministic literal keyframes, no loops), edges flicker via opacity steps. Hero card stays readable throughout (≥28px text, never occluded >40% — geometry-checked). At the collapse beat: siblings whip OUT (0.13–0.2s, `power3.in`, blur-out), hero card settles center large; caption line enters per-word blur-in: "Forwarded offers hide scams." (7 words, hold ≥2.6s). Background churn layer carries `data-motion-blur` subtree opt-out if Task 2 enabled blur.

- [ ] **Step 3: GREEN — mounted check**

Temp-mount C1 at 0 with placeholder duration = collapse-beat time; `check --json` expecting: 0 errors; layout findings only intentional (mark churn overlaps with `data-layout-allow-overflow` on sibling cards). Signalstats at t=0.1s: YMAX ≥150 (hero card present — frame-0 guard). Restore `index.html`, md5-verify.

- [ ] **Step 4: Commit.**

---

### Task 4: C2 scan + verdict (the feature-as-hook hero shot)

**Files:**
- Create: `promo/compositions/cinema/c2-scan.html`
- Mount: `camera-scan-gate` + `scan-band` (Task 2 installs) inside C2.

**Interfaces:**
- Consumes: C1's settled hero card (same copy/layout — the card is rebuilt identically so the seam is a camera move, not a cut); Task 1 lock/slam beats.
- Produces: C2 window (collapse beat → pull-back beat): scan sweep → lock → rules tick → stamp slam → verdict 70/100. Seam hand-off object for Task 5 is the verdict panel.

- [ ] **Step 1: Author C2**

`scan-band` sweep crosses the hero card (chromatic offset only inside the band); `camera-scan-gate` viewfinder brackets lock onto the fee line at the lock beat; rule rows light in sequence on beats: `fee_or_payment +45` → `implausible_stipend +25` → total `70/100 · scam` (threshold labelled "verdict threshold 70"); stamp "QUARANTINED · SCAM DETECTED" slams on the slam beat (`back.out(2.2)`, scale 2.4→1, one overshoot). Verdict panel mirrors L3's real rows (code + detail + points). Camera: slow push-in 1.0→1.06 across the beat (continuous motion is the UI working). No sidebar yet — Task 5's pull-back reveals it.

- [ ] **Step 2: Mounted check + seam numbers**

Temp-mount C1+C2; `check` 0 errors; signalstats at slam−0.05s vs slam+0.15s recorded (slam must move YAVG by ≥8 — proof the impact reads without eyes); scan window YMAX ≥180 (band visible). Restore, md5-verify.

- [ ] **Step 3: Commit.**

---

### Task 5: C3 pull-back reveal (object becomes the world)

**Files:**
- Create: `promo/compositions/cinema/c3-reveal.html`
- Mount: `zoom-through-transition` (Task 2) as the seam mechanism; `grain-overlay` + `vignette` mounted as persistent overlays from here to the end (root-level in Task 8; C3 proves them in-scene first).

**Interfaces:**
- Consumes: C2 verdict panel (the carrier object); L2's shell/rail pattern (copied, `Opportunities` active, hint "Internships, roles, hackathons") with the scroll-anchor fix from the long cut (`gsap.set` rail y so active row is mid-rail — geometry-tested, see Task 9).
- Produces: C3 window (pull-back beat → proof beat): verdict panel shrinks into the workspace as the feed builds around it (`carry across`: 1→0.6 scale, blur peak 6px mid-move, lands as the Scam Shield card inside the shell). Workspace establishes wide; ONE verified row (micro1) is already moving (stagger entrance) — no frozen screenshot.

- [ ] **Step 1: Author C3** per above; feed rows are L2's three real rows (micro1 measured "Closes in 4 days"; other days-left values rendered as "—" per final-review lesson: no invented numbers in data columns).
- [ ] **Step 2: Mounted check** (C1–C3): 0 errors; seam signalstats at pull-back ±0.1s recorded (ΔYAVG <25 required); rail-anchor geometry test (reuse `/tmp/hf-test-sidebar.py` pattern inline) passes for the Opportunities-active rail.
- [ ] **Step 3: Commit.**

---

### Task 6: C4 proof verbs (fast) — feed pulse + pipeline drag

**Files:**
- Create: `promo/compositions/cinema/c4-proof.html`
- Mount: `agent-cursor` (Task 2) for the drag cause; `cursor-zoom-follow` is NOT used (one camera grammar per film — push/pull only).

**Interfaces:**
- Consumes: C3 workspace (same shell; hero micro1 card is the carrier); L4's six-column board (verbatim `lib/status.ts`) and pitch-fixed drag math (pitch = (mainW − 5×16)/6 + 16 computed from the actual CSS in this file — the comment must show the arithmetic that equals the targets used).
- Produces: C4 window (proof beat → payoff beat): cursor enters from off-screen (≥44px), clicks the micro1 row (click = zoom-through button seam into the board: board scales 8%→100% feel via wrapper scale 0.92→1.0 with blur), drags Wishlist→Applied→Interview on beats, pill text updates per landing, facts strip (Deadline / Next step / Relevance) already visible from board entry.

- [ ] **Step 1: Author C4.** Drag starts ON beats (grab beat, land beat); click SFX at grab frames (Task 8 mix).
- [ ] **Step 2: Mounted check** (C1–C4): 0 errors; card-at-rest rects inside each column rect (from check JSON bbox vs column selectors) — numeric proof the card lands IN columns, not between them.
- [ ] **Step 3: Commit.**

---

### Task 7: C5 payoff (one card's whole journey, normal speed)

**Files:**
- Create: `promo/compositions/cinema/c5-payoff.html`

**Interfaces:**
- Consumes: C4's Interview-state card (identical markup — the seam is a camera punch-in, `power2.inOut` 0.5s).
- Produces: C5 window (payoff beat ~65% → claim beat): punch-in on the card; its deadline chip "Closes in 4 days · synced to calendar" expands (`object becomes the world`: chip grows past frame edge, calendar list fades in around it: Closing soon rows incl. this role); Gap mini-panel flashes the two missing skills routing to roadmap tasks (≤1.2s, supporting element only); camera pulls back to the full shell once. This is the biggest visual moment, played once, at normal speed.

- [ ] **Step 1: Author C5** per above. Calendar rows: real labels (Today/All filtering copy from page-help `/calendar`, trimmed); other rows' days shown as "—" unless measured (micro1 = 4 only).
- [ ] **Step 2: Mounted check** (C1–C5): 0 errors; punch-in seam ΔYAVG recorded.
- [ ] **Step 3: Commit.**

---

### Task 8: C6 claim + C7 end card + cinema root + mix

**Files:**
- Create: `promo/compositions/cinema/c6-claim.html`, `promo/compositions/cinema/c7-end.html`, `promo/index-cinema.html`
- Mount: `bottom-up-letters` (C6), `push-in` (C7 claim hold), `cinematic-zoom` (exactly ONE seam: C5→C6), `grain-overlay` + `vignette` (root overlays, full film), `agent-cursor` already used in C4 (not re-mounted).

**Interfaces:**
- Consumes: Tasks 1–7 windows (cumulative beat times); `place-me-mark.svg`; SFX files with real durations (click 0.07, pop 0.15, whoosh 0.28, slam 0.86).
- Produces: C6 (claim beat → end beat): kinetic claim "Your whole job search. One private workspace." — per-word blur-in (word 3 in accent `#a5b4fc`), dead still after landing, exit blur-out 0.2s. C7 (end beat → film end): cursor clicks the mark (ring + press on the click frame), accent fill rises through the mark (clip-path inset tween, seek-safe), wordmark wipes in (`bottom-up-letters` on "Place Me" is NOT used here — letters belong to C6; C7 wordmark = clip wipe), curl terminal pops and holds ≥3.3s (read floor for 13 words), note line last. Root `data-duration` = measured end (last beat + hold), `data-motion-blur` per Task 2 ruling. Audio: music 0→52s at 0.75 (no VO in this cut — louder bed is correct here), slam on slam beat, clicks on cursor clicks, whooshes on whip/zoom seams (each ≤1 per seam, no same-track overlaps).

- [ ] **Step 1: Author C6 + C7.**
- [ ] **Step 2: Author `index-cinema.html`** mounting C1–C7 at Task 1 beat windows + grain/vignette overlays + audio mix. Sibling-root lint note recorded (same as long cut: render via `--composition index-cinema.html`).
- [ ] **Step 3: Full mounted check** (temp-copy root over `index.html`, check, restore, md5-verify): 0 errors besides `multiple_root_compositions`; every craft warning either fixed or carried into REVIEW-CINEMA with a reason.
- [ ] **Step 4: Commit.**

---

### Task 9: Render, numeric verification, REVIEW-CINEMA, handoff

**Files:**
- Produce (git-ignored): `promo/place-me-promo-cinema.mp4`
- Create: `promo/REVIEW-CINEMA.md`

**Interfaces:**
- Consumes: Task 8 root.
- Produces: delivery MP4 + honest review note. Ends the plan.

- [ ] **Step 1: Render**

```bash
cd promo && node "<launcher>" render --composition index-cinema.html --output place-me-promo-cinema.mp4 --quality delivery --skill hyperframes
```

Expected: exit 0; frames = round(duration×30); record render wall time (motion-blur cost evidence).

- [ ] **Step 2: Numeric verification battery (all text, thresholds from Global Constraints)**

```bash
ffprobe -v error -show_entries format=duration,size -show_entries stream=codec_type,codec_name,width,height,avg_frame_rate,nb_frames,channels,sample_rate -of default=noprint_wrappers=1 promo/place-me-promo-cinema.mp4
ffmpeg -nostdin -i promo/place-me-promo-cinema.mp4 -map 0:a:0 -af volumedetect -f null /dev/null 2>&1 | grep -E "mean_volume|max_volume"
ffmpeg -nostdin -i promo/place-me-promo-cinema.mp4 -vf "blackdetect=d=1:pix_th=0.10" -f null /dev/null 2>&1 | grep black_start || echo "no black >=1s"
# per-scene YAVG/YMAX at beats, seam deltas, frame-0 brightness, slam delta:
for t in 0.1 <slam-0.05> <slam+0.15> <seams ±0.1s…> <end-1>; do ffmpeg -nostdin -ss $t -i promo/place-me-promo-cinema.mp4 -vf "signalstats,metadata=mode=print:key=lavfi.signalstats.YAVG" -frames:v 1 -f null /dev/null 2>&1 | grep YAVG; done
node "<launcher>" audio promo/place-me-promo-cinema.mp4 --json
grep -rn "Date.now\|Math.random\|repeat: -1\|fetch(" promo/index-cinema.html promo/compositions/cinema/ || echo clean
```

Expected: 1920×1080@30, frames=round(dur×30), AAC stereo; mean −14…−16 dB target (report actual; if quieter, state why — music-only mix at 0.75 was −14.5 dB in the 28s cut); frame-0 YMAX ≥150; slam ΔYAVG ≥8; no black ≥1s; audio peak ≈ slam beat (±0.3s).

- [ ] **Step 3: Write `promo/REVIEW-CINEMA.md`** — beat grid used (BPM/offset/indices), per-scene windows, every measured number above, seam table, what was NOT checked (no frame viewed — layout rests on check rects; sound measured not heard; registry items' internal motion verified only via check + signalstats), weakest seam by the numbers, motion-blur ruling outcome, Studio handoff (preview serves `index.html`; cinema root renders via `--composition index-cinema.html` — say so plainly so the owner opens the right file this time).
- [ ] **Step 4: Commit** REVIEW-CINEMA + this plan. MP4/beats/caches remain ignored.

---

## Self-Review (done at write time)

- **Spec coverage:** A⊕B storyline → Tasks 3 (avalanche) + 4–5 (scan/pull-back) ✓; frame-0 hook → Task 3 Step 3 YMAX guard ✓; beat-grid cuts → Task 1 ✓; registry palette → Task 2 installs, Tasks 4–8 mounts ✓; real UI/shell/rail anchor → Tasks 5–6 ✓; payoff normal-speed → Task 7 ✓; performed end card (click→fill→wipe→hold) → Task 8 ✓; text-only verification → Task 9 battery ✓; untouched existing cuts → Global Constraints + md5 guards ✓.
- **Review Focus → owning tests:** clutter risk → Task 3 guards + Task 9 YAVG bands ✓; seam jumps → Task 9 ΔYAVG<25 rule ✓; block hostility → Task 2 per-item check + drop-and-hand-build ruling ✓; beat drift → Task 1 index math ✓; blur cost → Task 2 probe + Task 9 wall-time ✓.
- **Type consistency:** beat indices defined once in Task 1 addendum, cited identically in Tasks 3–8 comments ✓; scene ids `c1-avalanche`…`c7-end` consistent ✓; root id `main-cinema` only in `index-cinema.html` ✓.
- **Deferred minors from the long-cut review** that this plan closes by construction: rail scroll-anchor (Task 5), L4 pitch arithmetic (Task 6), invented days-left numbers (Tasks 5/7 render "—").
- **Proportion:** 9 tasks for a 7-scene film + palette + verification — the plan is longer than the code it adds scene files for, but every block here decides something an implementer cannot (beat indices, seam thresholds, item list). Bodies are deliberately not transcribed; signatures/thresholds are pinned.
