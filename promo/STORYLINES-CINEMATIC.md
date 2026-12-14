# STORYLINES — cinematic cut candidates (2026-12-13)

Owner asked for a "million dollar production level" intro, then an extraordinary
plan. Constraint carried over: **no image/vision input** — everything below is
verified from check JSON, signalstats numbers, catalog text, and source files.
Length assumed ~35–45s (the launch-film shape in `types/launch.md`); the two
existing cuts (28s silent, 58s narrated) stay untouched either way.

## A (recommended) — "The scan that saves you" — feature-as-hook, one continuous take

- Device: the feature happening in frame 0.5s — the scam offer is caught by the
  scanner *before* the viewer reads it as real. Form: one continuous take,
  object-to-object chain (offer card → scan sweep → verdict stamp → workspace
  pull-back → one card's journey → end card). Camera never hard-cuts between
  worlds; every seam is caused by something on screen.
- First 2s: full-frame "$55/hr · $150 deposit" offer already on screen at frame 0
  (thumbnail = the hook, never black/logo-alone); a `camera-scan-gate` viewfinder
  sweep + `scan-band` chromatic pass crosses it; the fee rule fires at 1.2s,
  stamp SLAMS at ~1.6s on the sub-bass hit (beat-grid from `hyperframes beats`).
- Beats: `hook (caught offer) → tension (rules tick 45→70) → reveal (pull-back
  to the real workspace, rail anchored) → proof (feed stagger, pipeline drag,
  gap states — each one verb, cursor-caused) → payoff (the saved ML Engineer
  card travels feed→pipeline→calendar in one motion) → claim (kinetic type,
  bottom-up letters) → end card (cursor clicks the mark, fill rises, wordmark
  wipes, curl held)`
- Look: Place Me obsidian `#09090b`, semantic red/emerald/indigo rationed to
  meaning (one accent word per title), film grain + vignette over everything,
  `data-motion-blur="on"` for fast movers, title craft per `motion.md`
  (per-word blur-in, varied entrances — never fade+slide-up everywhere).
- Sound: music beat grid drives cuts; slam/pop/whoosh on visible causes only;
  no voiceover (silent-safe: large titles carry words, per `sound.md`).
- Registry blocks used: `camera-scan-gate`, `scan-band`, `cinematic-zoom`
  (one seam), `zoom-through-transition` (object becomes world), `grain-overlay`,
  `vignette`, `bottom-up-letters`, `agent-cursor` (drag cause), `push-in`
  (end-card claim). Every item installed as editable source, restyled to brand.
- Why this one: it is the only candidate where the *first frame* is the feature
  working — exactly what the launch reference says earns shares — and every
  transition has a cause. All moves are seek-safe GSAP, verifiable without
  vision (geometry + signalstats + beat times).

## B — "Tabs avalanche" — life-before/after, split-screen to one

- Device: the old way failing on screen (forty tabs, forwarded offers stacking
  in churn), then collapse into the one calm workspace. Form: split screen to
  one; before-side churns at 2× while after-side moves calmly.
- First 2s: the scam offer multiplied into a wall of forwarded offers, edges
  flickering; cursor sweeps and the wall collapses into the single Place Me
  workspace.
- Beats: `avalanche → collapse → feed → scan → pipeline → claim → end card`
- Look/sound: same brand palette; glitch-churn audio (risers, stutters from
  existing SFX only) resolving to calm bed.
- Trade-off: strong before/after storytelling, but the churn half risks the
  "dark void with small things" tell and needs many card instances timed by
  hand — more ledger risk, less premium restraint.

## C — "One offer, whole workspace" — endless zoom (the v1 storyline, elevated)

- Device: one real opportunity (micro1 ML Engineer) travels the whole product;
  form: endless zoom — dive into the card, out to the workspace, into the
  verdict, back out to the pipeline. `parallax-zoom` + `ui-focus-zoom`.
- First 2s: the real opportunity detail fills frame, cursor clicks Trust.
- Beats: `detail → zoom out (workspace) → trust verdict → zoom in (pipeline) →
  deadline → resume match → claim → end`
- Trade-off: most credible (one real object end-to-end, echoes `STORYLINES.md`
  A from v1), but zoom-only grammar for a full film fatigues; the scan moment
  (the most shareable beat) becomes one zoom among many instead of the hook.

## Recommendation

**A** — feature-as-hook in a continuous take, because the launch reference is
explicit: effects pieces built on a real result earn the views, the first frame
must be the feature working, and "a film made only of floating close-ups loses
the system" — A's pull-back-to-workspace rhythm answers that directly. B is the
bold alternative if you want the pain shown first; C if you want maximum
credibility over spectacle.

## Beat grid addendum (Task 1, measured 2026-12-13)

Tool: `hyperframes beats assets/audio/music-bed.wav --json` → **BPM 112, 95 beats,
first beat 0.535s**, spacing 0.535–0.54s (2.143s/bar). Beat *k* (1-based) =
detector time below; each rounded independently (no accumulated drift).
Cuts/slams/clicks in C1–C7 MUST cite these indices, never round seconds.

| Beat | Time (s) | Cue |
|---|---|---|
| 1 | 0.535 | avalanche churn accent (frame 0 already shows hero card) |
| 16 | 8.575 | C1→C2 collapse (4 bars of churn) |
| 19 | 10.185 | scan-gate lock-on |
| 21 | 11.255 | rule 1: fee +45 lights |
| 23 | 12.325 | rule 2: stipend +25 lights |
| 24 | 12.865 | total 70/100 |
| 26 | 13.935 | STAMP SLAM + sub-bass SFX |
| 28 | 15.005 | C2→C3 pull-back (zoom-through) starts |
| 32 | 17.145 | workspace established, feed stagger done |
| 36 | 19.285 | C4 cursor click (grab) |
| 38 | 20.365 | drag 1 lands Applied |
| 42 | 22.505 | drag 2 lands Interview |
| 46 | 24.645 | C4→C5 payoff punch-in |
| 48 | 25.715 | calendar expand |
| 52 | 27.855 | pull back to full shell |
| 54 | 28.935 | C5→C6 `cinematic-zoom` seam (the one shader zoom) |
| 56 | 30.005 | claim landed, dead still |
| 60 | 32.145 | C6→C7 end card starts |
| 62 | 33.215 | cursor clicks the mark |
| 66 | 35.365 | curl terminal pops |
| — | 38.87 | film end (curl + 3.5s hold ≥ 3.30s read floor) |

Music bed is 52.0s ≥ film end 38.87s — unlike the long cut, there is NO silent
tail in this cut. Scene windows: C1 0–8.575 (hero visible frame 0), C2
8.525–15.005, C3 15.005–19.285, C4 19.285–24.645, C5 24.645–28.935, C6
28.935–32.145, C7 32.145–38.87. (0.05s overlaps only where a seam tween needs
it; stated per scene.)

## V3 beat map addendum (2026-12-14, owner-approved design)

Reuse cinema grid (112 BPM, first beat 0.535s). Cards fly up b1–b7
(0.535–3.755); scam freeze b9 (4.825); scan lock b11 (5.895); fee b13
(6.965); stipend b14 (7.505); total b15 (8.035); SLAM b16 (8.575);
settle b20 (10.715); V2 established b24 (12.865); V3 grab b30 (16.075);
Applied b33 (17.685); Interview b37 (19.825); punch-in b40 (21.435);
expand b43 (23.035); pull-back b47 (25.185); zoom seam b49 (26.255);
letters landed ~b52 (27.855); end b56 (30.005); mark click b58
(31.075); curl b62 (33.215); film end curl+3.5 = 36.7s. Tokens:
`promo/compositions/v3/TOKENS.md`.
