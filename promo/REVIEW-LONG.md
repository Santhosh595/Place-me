# REVIEW-LONG — Place Me explainer promo (~58s, narrated)

Built 2026-12-13 per `docs/superpowers/specs/2026-12-13-promo-explainer-design.md`
and `docs/superpowers/plans/2026-12-13-promo-explainer.md`. **Text-only review**:
no snapshot/image viewing at any point in this build (owner constraint). All
findings below come from `hyperframes check --json` rects, ffprobe/ffmpeg/signalstats
numbers, and CSS geometry — never from looking at frames.

## Deliverable

`promo/place-me-promo-long.mp4` — **8.0 MB · 58.10s · 1743 frames @ 30fps ·
1920×1080 h264 + AAC stereo 48kHz**. Root: `promo/index-long.html`
(`main-long`), scenes `compositions/long/l1-hook.html` … `l7-end.html`.
The 28s cut (`index.html`, `s1–s5`, `place-me-promo-28s.mp4`) is untouched —
`index.html` md5-verified unchanged after every temporary mount.

## Voiceover (measured, local Kokoro)

- Voice: Kokoro ONNX `af_heart`, generated locally in `/tmp/hf-tts-venv`
  (model files in `/tmp/hf-tts/`, downloaded from the exact URLs the
  `kokoro-onnx` package itself prints). No paid APIs.
- Script: 12 sentences in `promo/voice/script.txt`, generator
  `promo/voice/generate_voice.py` (pytest-covered timing math, 3 tests, RED first).
- Measured total: **54.59s** (ffprobe on `voice.wav`: 54.587s). Film total
  **58.09s** = voice + 3.5s end-card hold so the curl line clears its 3.30s
  read floor (check measured 0.59s before the extension).
- `create_timed` returned zero phoneme timings on kokoro-onnx 0.6.1, so
  `words.json` word times are **character-proportional interpolation** inside
  each sentence — honest approximation for pulse placement, not acoustic
  alignment. Sentence boundaries from `sentences.json` are measured file
  durations (exact).
- Alignment table (sentence → scene, mix seconds):

  | Sentences | Scene | Window (root) | VO content |
  |---|---|---|---|
  | 1–2 | L1 hook | 0.00–10.52 | forty tabs / scams → one private workspace |
  | 3–4 | L2 feed | 10.37–19.80 | live feeds, sorted by deadline → deterministic rules |
  | 5–7 | L3 shield | 19.65–30.95 | fee +45 / stipend +25 / lookalike +40 → quarantined |
  | 7–8 | L4 pipeline | 30.95–38.33 | wishlist → offer · calendar |
  | 9–10 | L5 gap | 38.33–46.85 | prove / claim / missing → learning plan |
  | 11 | L6 privacy | 46.85–50.60 | No cloud. No telemetry. |
  | 12 | L7 end | 50.60–58.09 | Place Me. whole job search. (curl shown, not spoken) |

## What was measured (real output)

- Per-scene mounted-root checks during the build: layout **0 findings** in every
  scene window; craft warnings fixed by measurement (L4 facts shown from scene
  start; L5 footer hold + `<small>` contrast/size; L7 hold extension).
- Full long-root check: 0 errors except the known
  `multiple_root_compositions` lint (two roots exist by design; the render uses
  `--composition index-long.html`, which succeeded). 23 layout infos remain at
  seams (crossfade overlaps at 19.796s; stamp occlusion at 29.045s) — by design,
  recorded here rather than chased.
- Render: 8.0 MB, 58.1s, 1m58s (screenshot capture; BeginFrame unavailable on
  system Chrome). ffprobe: 1920×1080, 30/1, 1743 frames, AAC stereo.
- Loudness (volumedetect): whole film mean **−19.7 dB**, max **−1.3 dB**;
  per-scene means −19.0…−19.4 dB (VO+ducked music), L7 window −25.7 dB.
  VO band (50.6–54.6s): mean −23.0 dB, max −6.1 dB. Tail 54.6–58.09s:
  **−91.0 dB (digital silence)** — the 52s music bed ends at 52s and the VO ends
  at 54.59s, so the final 3.5s curl hold is silent. Disclosed, not hidden.
  Audio analyzer: peak moment 28.404s (the quarantine slam at "quarantined"
  28.355s), tailEnd 54.015s, no warnings. No clipping anywhere.
- Seam forensics (signalstats, numbers only): first render had YMAX=36 at
  50.65s (L7 mark/name still invisible for ~0.3s; blackdetect ≥1s at 50.6s).
  Fixed by entering mark/name at L7 frame 0 and re-rendered: YMAX=161 at
  50.65s, 234 at 50.8s; no black segment ≥1s anywhere. A sub-0.6s dark window
  at 50.6–51.17s remains (claim fade-in) — a fade, not a void.
- Nondeterminism grep over `index-long.html` + `compositions/long/`: clean
  (no `Date.now`/`Math.random`/`repeat: -1`/`fetch(`).

## Real-UI fidelity (all copy from source, read as text)

- Sidebar: all 26 routes + 6 group titles verbatim from `lib/routes.ts`,
  active item + real hint per scene; rail scroll-clips with an intentional-
  overflow marker (26 routes cannot fit one 960px rail at 28px).
- L2: filter pills All/Closing soon/India/Remote/International and bucket
  labels from `app/opportunities/page.tsx`; headline/subline from
  `lib/page-help.ts` `/opportunities`. Days-left "9"/"12" rows are illustrative
  example rows under a plain "days left" column; only micro1's "4" is measured.
- L3: rule codes/details from `crates/trust` (`fee_or_payment` +45,
  `implausible_stipend` +25, threshold 70 = `config::verdict::SCAM`);
  lookalike +40 shown only as a "checked" chip, never summed into the 70.
- L4: six columns verbatim from `lib/status.ts` APPLICATION_COLUMNS; "Follow
  up with recruiter" is the real placeholder from `app/applications/page.tsx`.
- L5: "Analyse a role", "evidence / demonstrated ÷ required", the three real
  states, `gap-plan` tag and footer copy from `app/gap/page.tsx` +
  `lib/page-help.ts` `/gap`.
- L6: widget labels/details from `app/page.tsx`, honest-zero line from
  `lib/page-help.ts` `/`, "Local first · nothing uploaded" from `/download`.

## What nobody checked

- **No frame was looked at** (owner constraint): layout correctness rests on
  check geometry (0 layout findings per scene), signalstats/blackdetect, and
  CSS arithmetic. Do a human pass in Studio — preview was started with the long
  root mounted: http://localhost:3002/#project/promo (it serves `index.html`;
  the long root needs `--composition index-long.html` for render, and Studio
  shows whichever root is `index.html` — swap at your leisure, both roots are
  committed).
- **Voice was measured, not heard**: loudness/onsets from analyzers. Kokoro
  `af_heart` pronunciation of "Place Me"/"forty-five" was not auditioned.
- Word-pulse alignment is character-proportional (~±0.3s), verified only
  against sentence-exact boundaries.

## Weakest scene / next change with more time

- L6 is the weakest by construction: 3.75s to establish four widgets and the
  privacy banner; the banner lands at 0.28s local and the scene hands off at
  3.35s. With more time: give L6 the full sentence-11 window plus overlap
  (it currently ends at 50.60s sharp) and let the banner pulse word-by-word
  on "cloud / telemetry / machine" instead of one scale-in.
- The silent 3.5s tail (music ended, VO ended) would be better under music;
  fixing it needs a ≥58s bed — regenerate/loop the bed rather than faking it.

## Warnings kept on purpose

- 23 seam layout infos (crossfade/stamp overlaps) — intentional animation
  paths, documented above.
- `multiple_root_compositions` lint — two roots by design (28s + long);
  render targets explicitly.
