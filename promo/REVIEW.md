# REVIEW — Place Me 28s promo (Storyline 1: The Scam Trap → Total Clarity)

Continuation session, 2026-12-13. **Text-only review**: no snapshot/image viewing was
used anywhere in this session (per owner instruction to avoid vision input). Every
issue below was found from `hyperframes check --json` rects/messages, CSS geometry
computed by hand, and ffprobe/ffmpeg numbers — not by looking at frames.

## Creative calls

- Built (previous session, verified here): Storyline 1 from `SPEC.md` — scam offer
  quarantined at 1.6s → verified feed → Kanban drag → local resume match → install
  end card. 28.0s, 1920×1080, 30fps, 840 frames.
- Not built: Storyline B (Spot the scam, rule-by-rule interrogation) and C (Empty to
  organised) — see `STORYLINES.md`. The archived ~52s v1 (`archive/v1/`) remains as
  the previous cut; it was not re-rendered.
- This session made no new design decisions; it audited, corrected geometry/copy
  from check-JSON rects, re-checked to zero findings, started the Studio preview,
  and rendered the delivery file.

## What was measured (real output, this session)

- `hyperframes check --json` (final): ok=true, 0 errors / 0 warnings / 0 infos
  across lint, runtime, layout, motion, contrast, craft, audio (6 files scanned).
- Fixes it required, each traced to a JSON rect:
  - s2 sidebar nav overflowed the 850px shell (61px at 7.778s) → group gap 44→22px,
    nav padding 12→10px. Gone in re-check.
  - s3 card drag ended at x=696, landing in the Assessment column (rect left 807)
    while the pill read "Interview · next" → Interview slot computed from the CSS
    grid (90 + 3×360 + 2×20 + 20 = 1230 abs, card base left 111 → x=1056 abs 1167);
    cursor follows to x=1266; drawer now starts 0.2s earlier (3.85s) so its lines
    hold longer.
  - s3 drawer copy shortened to single lines ("Closes in 4 days" + separate
    "Synced to your calendar" pill; "0.46 · source trust 0.70 · remote") — craft
    `line_unread` warnings cleared.
  - s1 stamp now reads "Quarantined · Scam detected" (was "Quarantined"); s4 scan
    bar marked intentional overflow; s4 banner moved earlier (3.3s→2.55s) to clear
    its `line_unread`.
  - Audio clip durations now match file lengths (slam 0.86s); pop1 nudged
    2.4s→2.5s to remove a 0.06s same-track overlap. Final check: 0 lint warnings.
- Render: `place-me-promo-28s.mp4` — **4.5 MB · 28.0s · 52.6s render** (delivery
  quality, screenshot capture; BeginFrame unavailable on system Chrome, so capture
  fell back to screenshot mode — frames are still deterministic, just slower).
- ffprobe: h264 video 1920×1080, 30/1 fps, 840 frames; AAC stereo 48kHz audio;
  format duration **28.000000s**. No black segment ≥1s (blackdetect, pix_th 0.10).
- Loudness (ffmpeg volumedetect): whole file mean −14.5 dB, max −1.7 dB; per-scene
  means −14.3…−14.7 dB, max −1.7 dB in scene 1 (the slam) and ≤−5.7 dB elsewhere.
  No clipping, no silent scene. `hyperframes audio --json`: classified music
  (confidence 0.9), peak moment at 1.714s (≈ the 1.6s slam).
- Doctor note: render initially refused because `~/.cache` was group-writable (777).
  Fixed with `chmod 755 ~/.cache` (top directory only, reversible), after which
  doctor reports Chrome ok and the render downloaded chrome-headless-shell 158.

## What nobody checked

- **No frame was looked at.** Layout correctness rests on check geometry (0 layout
  findings), CSS arithmetic, and blackdetect — not eyes. A human pass in Studio
  (`npx hyperframes preview --background`, already running) is still required
  before publishing: check s3 drag landing, s2 sidebar fit, stamp legibility.
- **Sound was measured, not heard.** Levels/onsets come from volumedetect and the
  audio analyzer; music-bed.wav is 52s long but clipped to the 28s composition
  window (0–28s), so the bed simply cuts at the end under the final frame.
- Old 52s files (`place-me-promo.mp4`, `place-me-promo-v2.mp4`) are untouched and
  identical in size — they are the v1 cut, superseded by the 28s file.

## Weakest shot / next change with more time

- Scene 3 is the weakest by construction: the card travels along track columns
  rather than following the cursor's exact grip point, and the drawer covers the
  Offer column at the end (marked intentional). With more time: re-time the drag
  so the cursor leads the card edge-to-edge, and give the drawer a narrower width
  or a slight board shrink so Offer stays visible.
- Scene 5 terminal first appears at 23.4s (root), leaving ~4.4s of hold — by specs.

## Warnings kept on purpose

- None in the final check (clean). The intentional-overflow/occlusion markers in
  s3 (card travelling over columns, drawer covering Offer, cursor over text) and
  s4 (scan bar sweeping past the panel edge) are deliberate animation paths, not
  defects; they are marked so Studio stays usable, and the layout pass reports
  zero findings with them in place.

## Studio handoff

- Preview: http://localhost:3002/#project/promo (background preview, running).
  The **Edit with Framey** button in the HyperFrames desktop app opens the same
  project for chat editing: https://hyperframes.studio/studio/download?os=deb&src=cli
- Delivery file: `promo/place-me-promo-28s.mp4`.
