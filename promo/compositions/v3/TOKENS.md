# V3 design tokens — cited from the real app (2026-12-14)

Source of truth read as text (no screenshots): `app/globals.css` (dark block,
lines 18–28), `components/shell/app-shell.tsx`, `components/page-header.tsx`.

| Token | Value | Source |
|---|---|---|
| canvas | `#0a0a0b` | globals.css:18 |
| canvas-2 | `#0e0e11` | globals.css:19 |
| surface | `#131316` | globals.css:20 |
| line | `rgba(255,255,255,0.09)` | globals.css:22 |
| line-strong | `rgba(255,255,255,0.18)` | globals.css:23 |
| ink | `#f3f3f5` | globals.css:24 |
| ink-2 | `#a6a6b0` | globals.css:25 |
| ink-3 | `#83838e` | globals.css:26 |
| accent | `#fafafa` (white fill) | globals.css:27 |
| accent-ink | `#0a0a0b` | globals.css:28 |

Semantic film colours (existing cuts, unchanged): danger `#ef4444`,
safe `#10b981`, indigo focus `#6366f1` / text `#a5b4fc`.

App proportions (scaled ×2.15 for 1080p, ≥28px floor):
- Brand: `PLACE` 17px semibold tracking −0.04em + `ME` mono 11px tracking 0.2em
  (app-shell.tsx Brand())
- Status micro: mono 10px uppercase tracking 0.16em, ping dot (StatusDot)
- Nav: 13px, `gap-2.5 px-2 py-2`, active = full-bleed `bg-accent` span +
  `text-accent-ink`, icon fill weight; group label = `.gutter` (mono micro)
- Sidebar footer: `border-t` + UpdateBadge + StatusDot + mono micro
  `{ROUTE_COUNT} surfaces · pinned open`
- PageHeader: eyebrow `.gutter`, title clamp semibold leading 0.98
  tracking −0.045em, lede 14px ink-2 max-w 62ch, `border-b border-line pb-8`

Deadline labels: `4d left` / `closes today` / `no deadline` / `closed`
(`app/opportunities/page.tsx` deadlineLabel). Buckets: India/Remote/
International (mono micro-tags).
