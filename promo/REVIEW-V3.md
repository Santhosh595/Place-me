# REVIEW-V3 — Place Me developer cut (36.7s, cards-fly-up hook)

Built 2026-12-14 per `docs/superpowers/plans/2026-12-14-promo-v3.md`
(owner-approved design: new separate cut, cards-fly-up hook,
pixel-faithful shell). **Text-only review**: no frame viewed, no
snapshot opened. Every number below is from `check --json` rects,
`signalstats`, `blackdetect`, beat grid, audio analyzer, ffprobe.

## Deliverable

`promo/place-me-promo-v3.mp4` — **5.8 MB · 36.70s · 1101 frames ·
1920×1080@30 h264 + AAC stereo 48kHz**. Root `promo/index-v3.html`
(`main-v3`, motion blur on), scenes `compositions/v3/v1-hook.html` …
`v5-end.html`. All earlier cuts untouched (`index.html` md5
`4b32acca…` verified after every temporary mount).

> **How to open THIS cut:** open `promo/place-me-promo-v3.mp4`
> directly. The Studio preview serves `index.html` (28s cut) by
> default; this root renders via `--composition index-v3.html`.

## Beat grid + tokens (cited)

112 BPM cinema grid reused (first beat 0.535s): launches b1–b7,
freeze b9, lock b11, fee b13, stipend b14, total b15, **slam b16
(8.575)**, settle b20, established b24, grab b30, Applied b33,
Interview b37, punch-in b40, expand b43, pull-back b47, zoom b49,
letters ~b52, end b56, mark click b58, curl b62, end 36.7.
Tokens verbatim from `app/globals.css:18-28` (canvas `#0a0a0b`,
surface `#131316`, ink `#f3f3f5`, ink-2 `#a6a6b0`, ink-3 `#83838e`,
accent `#fafafa`) and proportions from `app-shell.tsx` (Brand
PLACE/ME, 13px nav scaled to 28px, full-bleed accent active,
`.gutter` micros) + `page-header.tsx` (eyebrow/title/lede/hairline).
Full table: `promo/compositions/v3/TOKENS.md`.

## Measured verification (real output)

- ffprobe: 1920×1080, 30/1, **1101 frames**, AAC stereo, **36.700000s**.
- Loudness: mean **−14.5 dB**, max **−1.8 dB** (spec band ✓).
  Audio peak **8.651s** = slam beat 8.575 ±0.08 ✓; tailEnd 36.699s.
- Frame 0 (t=0.03): YAVG **30.2**, YMAX **229** — cards entering from
  below, hero card present (never black/logo-alone ✓).
- Fly-up window YAVG grows 30.1 (0.6s) → 33.5 (4.0s) with YMAX ~230
  stable: cards arriving, bright content throughout. Hero text at
  freeze: layout check 0 occluded errors after corner-lane fixes
  (hero x370–1550 kept clear by sibling lane geometry + z-order).
- Slam region: YAVG 34.3 (8.5s) → 36.2 (8.65s) — stamp brightens the
  frame; stamp `line_unread` warning **absent** in final check
  (hold ≥ floor achieved via beat-20 settle window).
- Seams: V1→V2 window (10.5–11.2s) no black ≥0.3s; spot probe at
  10.8s YAVG 25.7 / YMAX 77 (dim crossfade frame — weakest seam by
  the numbers, still above black). V4→V5 zoom seam: YAVG **33.3** at
  26.3s (floor ≥26 ✓), YMAX 109 mid-punch → 155 (26.6s) → 234 (end);
  no black ≥0.3s. Letters visible from frame 0 (cinema polish bake
  applied: spans start 0.55 opacity via GSAP set, no CSS transform).
- Full-root check: 0 errors besides `multiple_root_compositions`
  (four roots by design). Layout infos = flight overflows +
  punch-in overflows (intentional camera moves). Craft warnings
  carried with reasons: V1 strip sub-line 0.69s (enters 9.645,
  stage fades 10.5 — a caption flash, not a read line); V4 sub-line
  holds; V5 sub-line 1.76s vs 2.17 floor; curl 2.99s vs 3.30 floor
  (checker counts from note-line visibility; curl holds 3.49s of
  wall time from b62 pop to film end).
- Render: **1m57s** wall; motion blur filter tier, 60 movers,
  0 failed frames. Grep audit clean.

## Real-UI fidelity

Rail: PLACE/ME wordmark, mono `api online` micro with dot, group
gutters, full-bleed white accent active item with dark text/icon,
hint lines verbatim from `lib/routes.ts`, footer `26 surfaces ·
pinned open` (ROUTE_COUNT computed = 26, matches). PageHeader:
mono eyebrow, tight title (tracking −0.045em), lede from
page-help `/opportunities` purpose, hairline rule. Feed rows:
mono source micro-labels, bucket tags, deadline labels exactly as
`deadlineLabel()` (`4d left` measured for micro1; `—` elsewhere,
no invented numbers). Verdict chips `safe · 0`. Pipeline: six real
columns from `lib/status.ts`, pitch math in code comment
(colW=(1316−80)/6=206, targets 222/444 land in lanes). Scam total
on screen: **70 = 45+25**; lookalike +40 not summed anywhere.

## What nobody checked

- **No frame viewed** (owner constraint): fly-up readability rests
  on layout rects (0 hero occlusions at freeze samples) + YAVG
  bands. The flight mid-frames (cards at y+520→0) were sampled by
  check but not seen; blur smear quality is numeric only
  (0 failed frames), not aesthetic.
- **Sound measured, not heard**: peak-on-beat + loudness only.
- Scan-gate bracket landing on the fee line is geometry-inferred
  (820×160 box from cinema rects), not visually confirmed.

## Weakest seam / next change with more time

- V1→V2 crossfade (10.8s: YMAX 77) is the weakest by the numbers:
  both scenes are mid-fade and the frame is dim though not black.
  With more time: start V2's shell entrance 0.3s earlier (10.4s) so
  the incoming shell carries brightness through the seam.

## Studio handoff

Preview serves `index.html` (28s): http://localhost:3002/#project/promo
Render this cut: `hyperframes render --composition index-v3.html
--output place-me-promo-v3.mp4`. The **Edit with Framey** button in
the HyperFrames desktop app opens the project for chat editing.
