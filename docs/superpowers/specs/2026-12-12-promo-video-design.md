# Place Me Promo Video Design Spec (Storyline 1)

**Goal:** A 28-second high-energy product launch film for Place Me that hooks viewers in the first 1.5s with a caught scam offer, proves Place Me is a private local-first career workspace with real feeds, pipeline tracking, and resume matching, and closes with a clean 1-line install CTA.

**Format:** 1920×1080 at 30 fps, total duration **28 seconds (840 frames)**.

**Look & Design Language:**
- Ground: `#09090b` (Deep obsidian / zinc-950)
- Surface Cards: `#141417` / `#18181b` with subtle stroke `rgba(255, 255, 255, 0.08)`
- Accent / Ink: `#fafafa` (ink-1), `#a1a1aa` (ink-2), `#71717a` (ink-3)
- Real Semantic Colors:
  - Danger / Quarantine: `#ef4444` (rose-500)
  - Safe / Verified: `#10b981` (emerald-500)
  - Accent / Focus: `#6366f1` (indigo-500)
- Typography: Inter (800 for titles, 600/400 for UI body), JetBrains Mono for scores, code, and ports.
- Composition scale: UI cards rendered at 1.4–1.8x scale so text is crisp and readable at 1080p (≥28px).

**Audio:**
- Music bed: Driving 112 BPM synth bed (`assets/audio/music-bed.wav`), ducked under SFX.
- Sound effects:
  - Quarantine impact slam: sub-bass drop / heavy hit at ~1.6s
  - Pop / ticks: crisp UI pops (`assets/audio/pop.wav`) on badges and score bars
  - Mechanical clicks: tactile clicks (`assets/audio/click.wav`) on cursor actions
  - Transitions: soft whooshes (`assets/audio/whoosh.wav`) on camera moves

---

## Shot Breakdown (28s = 840 frames @ 30fps)

### 1. Scene 1: The Scam Trap & Quarantine (0.0s – 4.5s / frames 0–135)
- **World:** Focused spotlight on a sketchy job card filling 65% width.
- **Copy / Content:**
  - Card: *"Remote Python Intern · $55/hr · Requires $150 equipment deposit"*
  - At 1.2s: Red caution border pulses.
  - At 1.6s: Massive red rubber-stamp impact: **QUARANTINED · SCAM DETECTED**.
  - Rule triggers tick below:
    - `[45 pts]` Fee or upfront payment required
    - `[25 pts]` Implausible stipend for role
    - `Total Scam Score: 70` (verdict: held back from your feed)
- **Action:** Sub-bass slam sound effect. Zoom through the shield to reveal the clean, unpolluted workspace.

### 2. Scene 2: Real Feeds, Verified Signal (4.5s – 9.5s / frames 135–285)
- **World:** Full Place Me app shell with sidebar navigation (`Today`, `Find`, `Grow`, `Academics`, `Make`, `System`).
- **Copy / Content:**
  - Headline (right rail): **“19 live feeds. Zero sponsored noise.”**
  - Opportunities feed showing real verified jobs:
    - *ML Engineer (MSc. or PhD)* — micro1 (Himalayas)
    - *Frontend Developer Intern* — Devfolio
    - *Systems Engineer* — RemoteOK
  - Verified green shield stamp: **SAFE · SCORE 0 · DETERMINISTIC CHECK**.
  - Badge: *"No demo data. No mock mode."*

### 3. Scene 3: The Application Pipeline (9.5s – 15.0s / frames 285–450)
- **World:** Kanban board view with 6 columns: `Wishlist`, `Applied`, `Assessment`, `Interview`, `Offer`, `Closed`.
- **Action:**
  - The verified *“ML Engineer”* card lands in `Wishlist`.
  - Prominent cursor enters, grabs the card, smoothly drags it into `Applied`, then triggers stage advance to `Interview`.
  - Right drawer pops out showing:
    - **Deadline:** Closes in 4 days (synced to local calendar)
    - **Relevance breakdown:** `0.46` (Source trust 0.70, Remote role, Deadline proximity).

### 4. Scene 4: Local Resume Match & Skill Gaps (15.0s – 20.5s / frames 450–615)
- **World:** Document & Resume Match workspace.
- **Action:**
  - Job description skill scanner compares JD with local resume.
  - Emerald highlights: Matched skills (`Python`, `PyTorch`).
  - Violet/amber badges: Untracked skills (`Distributed Training`, `MLOps`) automatically routed into your **Learning Roadmap**.
  - Callout badge: **“100% Local SQLite · Zero data sent to cloud”**.

### 5. Scene 5: Claim & The End Card (20.5s – 28.0s / frames 615–840)
- **World:** Deep obsidian center-stage.
- **Action:**
  - Kinetic typography reveal:
    **“Your whole job search.”**
    **“One private workspace.”**
  - Place Me geometric mark (`assets/place-me-mark.svg`) scales in with an energetic click.
  - Name: **Place Me**
  - Terminal install box pops up at 23.5s and holds till 28.0s:
    ```bash
    curl -fsSL https://raw.githubusercontent.com/Santhosh595/place-me/main/install.sh | bash
    ```
  - Subtitle: *Linux · macOS · Windows · Open Source*
