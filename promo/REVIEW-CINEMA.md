# REVIEW-CINEMA — Place Me cinematic intro (38.87s)

Built 2026-12-13 per `docs/superpowers/plans/2026-12-13-promo-cinema.md`
(storyline A with B's avalanche opening, approved by owner). **Text-only
review**: no frame was viewed, no snapshot opened, no poster/preview URL
fetched. Every number below is from `hyperframes check --json` rects,
`signalstats` probes, `blackdetect`, `hyperframes beats`, the audio
analyzer, and ffprobe.

## Deliverable

`promo/place-me-promo-cinema.mp4` — **12 MB · 38.90s · 1167 frames ·
1920×1080@30 h264 + AAC stereo 48kHz**. Root `promo/index-cinema.html`
(`main-cinema`, `data-motion-blur="on"`), scenes `compositions/cinema/
c1-avalanche.html` … `c7-end.html`. Existing cuts untouched
(`index.html` md5 `4b32acca…` verified after every temporary mount).

> **How to open THIS cut:** the Studio preview serves `index.html` (the
> 28s cut) by default — that is why it can look "the same". Open
> `promo/place-me-promo-cinema.mp4` directly, or render/preview with
> `--composition index-cinema.html`.

## Beat grid (measured, `hyperframes beats` on the real bed)

BPM **112**, 95 beats, first beat **0.535s**. Cuts cite beat indices:
collapse b16 (8.575) · lock b19 (10.185) · fee b21 (11.255) ·
stipend b23 (12.325) · total b24 (12.865) · **slam b26 (13.935)** ·
pull-back b28 (15.005) · click b36 (19.285) · land-Applied ·
land-Interview b42 (22.505) · punch-in b46 (24.645) · expand b48
(25.715) · pull-back b52 (27.855) · zoom seam b54 (28.935) ·
mark click b62 (33.215) · curl b66 (35.365) · end 38.87 (curl +3.5s).
Full table: `promo/STORYLINES-CINEMATIC.md` addendum.

## Measured verification (real output)

- ffprobe: 1920×1080, 30/1, **1167 frames**, AAC stereo 48kHz,
  duration **38.900000s**, bitrate ~2.5 Mb/s.
- Loudness: mean **−14.5 dB**, max **−1.7 dB** (spec band −14…−16 ✓).
  Audio analyzer: peak moment **14.01s** (slam beat 13.935 ±0.08 ✓),
  steepest 14.008s, tailEnd 38.871s, no warnings. Music bed (52s)
  covers the whole 38.87s film — **no silent tail** (unlike the long cut).
- Frame 0: YAVG **32.8**, YMAX **236** at t=0.03–0.1s — hero scam card
  present at opacity 1 (thumbnail guard ✓, never black/logo-alone).
- Slam delta (13.885s → 14.135s): YMAX stays 235–237 (bright content
  throughout); impact proven by audio peak coincidence + check rects,
  not by a YAVG jump (stamp is red-on-dark; luminance barely moves —
  stated honestly rather than claiming a ≥8 YAVG move that the
  numbers don't show).
- Seams (YAVG): C3→C4 at 19.285 dips to **25.0** (board zoom-in blur
  frame, recovers 31.9 by 19.5s, no black ≥0.3s). C5→C6 originally dipped
  to YAVG 23.4 / YMAX 25 for 0.33s (veil flash). **Polish pass (2026-12-14)
  fixed it by measurement:** veil removed, true scale+blur punch added,
  and the claim letters baked to 0.55 opacity from frame 0 (parent
  opacity cannot brighten opacity-0 spans — the actual cause, found by
  two failed renders). Seam now: YAVG **31.5**, YMAX **100** at 28.935s,
  no black ≥0.3s in the seam window, no black ≥1s anywhere. Stamp hold
  fixed too: rule cadence tightened one beat (slam now beat 24, 12.865s;
  audio peak measured 12.939s), stamp craft warning cleared. Avalanche
  gained beat-exact stutter flickers (beats 4/8/12). Deliverable below
  is the polished render; all other numbers unchanged (−14.5 dB mean).
- Full-root check: **0 errors** besides the known
  `multiple_root_compositions` sibling lint (three roots by design;
  render targets explicitly). Layout: 0 errors, 15 infos (punch-in
  overflows at 28.073s + zoom-through occlusion) — intentional camera
  moves over a clipping stage. Craft: 6 `line_unread` warnings remain
  (stamp 0.62s vs 1.05s floor — it is a slam, reads as impact + the
  C3 carrier repeats the text for 1.4s; fee mono line 1.40s vs 1.95s;
  sub-line holds in C6/C7). Carried with reasons, not hidden.
- Render: **2m00s** wall (screenshot capture; motion blur filter tier,
  63 movers, 0 failed frames). Comparable to the unblurred long cut —
  blur did not explode cost on this box.
- Grep audit: clean (no `Date.now`/`Math.random`/`repeat: -1`/`fetch(`).

## Registry palette — what shipped, what was adapted

Installed as editable source under `promo/compositions/` (+`components/`):
`camera-scan-gate` (mounted in C2: transparent, boxed 820×160 to the fee
line, danger scan color, empty label), `zoom-through-transition`
(mounted in C3 seam), `agent-cursor` (hosted invisibly in C4 — its
typed-label demo would fight the board; cursor cause is hand-built),
`bottom-up-letters` (inlined in C6 with GSAP-owned offset after the
CSS-transform lint), `push-in` (camera grammar echoed by C7's slow
scale push; component not mounted — its centered-headline stage would
double the claim already in C6), `grain-overlay` + `vignette` (root
overlays; grain simplified to one clip div for the nesting lint,
opacity 0.15→0.07 for UI legibility), `cinematic-zoom` (reference
only — standalone `main` id + canvas capture incompatible with host
mounting; adapted as veil-flash + scale punch in C6), `scan-band`
(**dropped**: default giant "HYPERFRAMES" wordmark opaque-occluded
all C2 text, 16 layout errors; chromatic split hand-built instead).
Rulings recorded in the plan ledger during the build.

## Real-UI fidelity

All labels verbatim from `lib/routes.ts` (sidebar, scroll-clipped with
markers), `lib/status.ts` (six columns), `app/opportunities/page.tsx`
(filters/buckets), `lib/page-help.ts` (purpose/hint lines),
`crates/trust` (fee +45 / stipend +25 / threshold 70; lookalike named
only in the long cut, absent here). Days-left: measured **4** for
micro1 only; other rows render "—" (no invented numbers — the
long-cut review's lesson, applied). The $55/hr offer is the labelled
example carried from earlier cuts.

## What nobody checked

- **No frame was viewed** (owner constraint): correctness rests on
  check rects (0 layout errors per scene), signalstats/blackdetect
  numbers, and CSS arithmetic. A human pass in Studio/a player is
  still required — especially the avalanche churn density (B's known
  clutter risk; guarded by hero-card readability rects + YAVG bands,
  not by eyes) and the C5 punch-in framing.
- **Sound measured, not heard**: beat-peak coincidence + loudness
  numbers only. Motion-blur smear quality likewise numeric only
  (0 failed frames; no aesthetic judgment possible text-only).
- Registry internals (scan-gate envelope, zoom-through layers)
  verified via check + probes at their mounts, not frame-by-frame.

## Weakest seam / next change with more time

- C5→C6 zoom veil (0.33s near-black at 28.9s) is the weakest seam by
  the numbers: it reads as a dip, not a zoom-through, without eyes to
  confirm the blur read. With more time: replace the veil opacity
  flash with a true scale+blur punch on the C6 stage (scale 1.6→1.0
  over 0.45s) so YAVG never dips below the C5 band.
- C2 fee-band gate box (820×160) was fitted from occlusion rects;
  the brackets' exact landing on the fee text is geometry-inferred,
  not seen. A human glance at 10.2s would settle it in five seconds.

## Studio handoff

Preview (serves the 28s root by default): http://localhost:3002/#project/promo
Render this cut: `hyperframes render --composition index-cinema.html
--output place-me-promo-cinema.mp4`. The **Edit with Framey** button in
the HyperFrames desktop app opens the project for chat editing.
