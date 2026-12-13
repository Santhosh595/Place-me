# Place Me 28-Second Promo Video Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build and render a production-level 28-second promo video for Place Me with HyperFrames, opening with a scam offer being quarantined, proving the real feed, pipeline, and local resume match, and closing with a crisp install end card.

**Architecture:** A root composition (`promo/index.html`) managing audio and sub-compositions for 5 scenes (`s1-trap.html`, `s2-feed.html`, `s3-pipeline.html`, `s4-match.html`, `s5-end.html`). Sub-compositions register their GSAP timelines on `window.__timelines`. All visual components are sized for cinematic impact (70-90% frame width, large high-contrast typography, no tiny wireframes).

**Tech Stack:** HyperFrames (0.10.34), HTML5, CSS3, GSAP 3.15.0, FFmpeg/FFprobe for validation.

**Spec:** `docs/superpowers/specs/2026-12-12-promo-video-design.md`

## Global Constraints
- Target resolution: 1920×1080 at 30 fps
- Exact duration: 28.0 seconds (840 frames)
- Root timeline and sub-timelines registered deterministically: `window.__timelines[id] = tl`
- Every timed visual element has `class="clip"`, `data-start`, and `data-duration`
- Zero external network requests or unseeded randomness at runtime
- Sound effects ducked appropriately and synchronized to visual impact frames
- Text size must be ≥28px at 1080p, key headlines 70–120px

## Review Focus
- Frame 0 (thumbnail) must not be empty or black — starts with the large scam offer hook card
- Scene 1 scam quarantine stamp must have high visual impact (scale bounce + red alert glow)
- Scene 2 must show real navigation (`Today/Find/Grow/Academics/Make/System`) and real feeds
- Scene 3 pipeline must display cards large enough to read easily with fluid cursor drag action
- Scene 5 end card must feature the official SVG mark and exact curl command with high contrast

---

### Task 1: Composition Root & Audio Architecture (`promo/index.html`)

**Files:**
- Modify: `promo/index.html`
- Modify: `promo/SPEC.md`
- Inspect: `promo/assets/audio/`

**Interfaces:**
- Consumes: `assets/audio/music-bed.wav`, `click.wav`, `pop.wav`, `whoosh.wav`
- Produces: 28-second master composition mounting 5 scenes with synchronized SFX cues

- [ ] **Step 1: Update SPEC.md with the 28s Storyline 1 specification**
- [ ] **Step 2: Update `promo/index.html`**
  - Set root composition duration to 28 seconds
  - Define scene hosts:
    - `#s1` (`compositions/s1-trap.html`, start: 0s, dur: 4.5s)
    - `#s2` (`compositions/s2-feed.html`, start: 4.5s, dur: 4.5s)
    - `#s3` (`compositions/s3-pipeline.html`, start: 9.0s, dur: 5.5s)
    - `#s4` (`compositions/s4-match.html`, start: 14.5s, dur: 5.5s)
    - `#s5` (`compositions/s5-end.html`, start: 20.0s, dur: 8.0s)
  - Configure audio elements with precise `data-start` cues:
    - Music bed (0s to 28s)
    - Quarantine impact sound (1.5s)
    - Scene transitions (4.4s, 8.9s, 14.4s, 19.9s)
    - Click and interaction SFX
- [ ] **Step 3: Run `npx hyperframes check` in `promo/` to verify root composition passes**
- [ ] **Step 4: Commit root composition changes**

---

### Task 2: Scene 1 — The Trap & Quarantine (`promo/compositions/s1-trap.html`)

**Files:**
- Create: `promo/compositions/s1-trap.html`

**Interfaces:**
- Produces: Visual hook (0.0s – 4.5s) featuring full-frame scam card, alert flash, and aggressive red quarantine stamp

- [ ] **Step 1: Author `s1-trap.html` template and GSAP timeline**
  - Huge card: "Remote Python Intern · $55/hr · Flexible Hours"
  - Highlighted red flag: "⚠ Requires $150 onboarding & equipment deposit"
  - Animation sequence:
    - 0.0s – 1.0s: Suspicious card smoothly scales up to command attention
    - 1.2s: Red pulse vignette activates across the viewport
    - 1.5s: "QUARANTINED · SCAM DETECTED" badge stamps down with `back.out(2)` overshoot
    - 2.2s – 3.8s: Deterministic scanner breakdown tags appear: `Fee demand (+45)`, `Domain mismatch (+40)`, `Total score: 85/100`
    - 4.0s – 4.5s: Zoom-in transition preparing for the clean workspace
- [ ] **Step 2: Verify with `npx hyperframes check` and capture snapshot at 1.8s**
- [ ] **Step 3: Commit Scene 1**

---

### Task 3: Scene 2 — Real Feeds & Verified Signal (`promo/compositions/s2-feed.html`)

**Files:**
- Create: `promo/compositions/s2-feed.html`

**Interfaces:**
- Produces: Opportunities overview (4.5s – 9.0s) establishing the real workspace and trusted opportunities

- [ ] **Step 1: Author `s2-feed.html` template and GSAP timeline**
  - Left rail: Place Me navigation groups (`Today`, `Find` [Opportunities highlighted], `Grow`, `Academics`, `Make`, `System`)
  - Center workspace: Feed header with active source pills: `19 Sources Active · Himalayas, Devfolio, RemoteOK, YC`
  - High-impact verified card:
    - "ML Engineer (MSc. or PhD) — micro1"
    - "Closes in 4 days · Remote · Himalayas"
    - Emerald badge: "VERIFIED · Safe (Score 0)"
  - Kinetic typography on right / top: "19 live feeds. Zero sponsored noise."
  - Animation: Fast staggered entrance, emerald trust shield pulsing on verified card
- [ ] **Step 2: Verify with `npx hyperframes check` and capture snapshot at 6.5s**
- [ ] **Step 3: Commit Scene 2**

---

### Task 4: Scene 3 — The Kanban Pipeline (`promo/compositions/s3-pipeline.html`)

**Files:**
- Create: `promo/compositions/s3-pipeline.html`

**Interfaces:**
- Produces: Application tracking workflow (9.0s – 14.5s) with fluid card motion across Kanban columns

- [ ] **Step 1: Author `s3-pipeline.html` template and GSAP timeline**
  - Layout: 5 distinct Kanban columns (`Wishlist`, `Applied`, `Assessment`, `Interview`, `Offer`) with clean glass headers and counter badges
  - Action sequence:
    - Card begins in `Wishlist`
    - Custom animated mouse cursor glides into frame, clicks card (scale down to 0.96)
    - Card lifts with elevation drop shadow and glides smoothly into `Applied` column
    - Status pill updates to `Applied · Dec 12`
    - Headline appears: "Saved. Tracked. Every deadline on your calendar."
- [ ] **Step 2: Verify with `npx hyperframes check` and capture snapshot at 11.5s**
- [ ] **Step 3: Commit Scene 3**

---

### Task 5: Scene 4 — Local Resume Match & Skill Gaps (`promo/compositions/s4-match.html`)

**Files:**
- Create: `promo/compositions/s4-match.html`

**Interfaces:**
- Produces: Resume match and learning roadmap reveal (14.5s – 20.0s) emphasizing privacy and deterministic analysis

- [ ] **Step 1: Author `s4-match.html` template and GSAP timeline**
  - Split layout:
    - Left: Resume & Skills Match panel (Matched skills: Python, PyTorch, SQL in green; Untracked: Distributed Systems, CUDA)
    - Right: Dynamic Learning Roadmap generator inserting gap tasks directly into local plan
  - Key differentiator banner: "100% Local SQLite · Zero cloud telemetry · Your data stays on your machine"
  - Animation: Skills scan bar sweeps down, checkmarks light up sequentially, gap cards route to roadmap
- [ ] **Step 2: Verify with `npx hyperframes check` and capture snapshot at 17.0s**
- [ ] **Step 3: Commit Scene 4**

---

### Task 6: Scene 5 — Final Claim & End Card (`promo/compositions/s5-end.html`)

**Files:**
- Create: `promo/compositions/s5-end.html`

**Interfaces:**
- Produces: High-converting climax and CTA (20.0s – 28.0s)

- [ ] **Step 1: Author `s5-end.html` template and GSAP timeline**
  - Center lockup:
    - Place Me mark (`assets/place-me-mark.svg`) with animated SVG stroke/glow
    - Brand name: "Place Me" (Inter 800, tracking -0.03em)
    - Headline: "Your whole job search. One private workspace."
    - Feature tags: "Real opportunities · Scam detector · Kanban pipeline · Local resume"
  - High-visibility terminal card:
    - Dark code surface with command: `curl -fsSL https://raw.githubusercontent.com/Santhosh595/place-me/main/install.sh | bash`
    - Copied badge / keyboard cursor pulse
    - Subtext: "Linux · macOS · Windows · Free & Open Source"
- [ ] **Step 2: Verify with `npx hyperframes check` and capture snapshot at 24.5s**
- [ ] **Step 3: Commit Scene 5**

---

### Task 7: Full Video Quality Audit, Review, and Production Render

**Files:**
- Output: `promo/place-me-promo-28s.mp4`
- Audit: `promo/REVIEW.md`

- [ ] **Step 1: Run `npx hyperframes check --json` across the entire project**
- [ ] **Step 2: Generate contact sheet with snapshots across all 5 scenes (seconds 2, 7, 12, 17, 24)**
- [ ] **Step 3: Inspect contact sheet frames using vision model check**
- [ ] **Step 4: Execute production render via `npm run render` or `npx hyperframes render`**
- [ ] **Step 5: Verify MP4 with `ffprobe` (dimensions 1920x1080, exactly 28.00s duration, audio track present)**
- [ ] **Step 6: Write `promo/REVIEW.md` documenting verified attributes and timing**
