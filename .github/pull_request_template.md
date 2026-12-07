## What changed

<!-- One focused change. Link the issue it addresses, if any. -->

## Verification (what you actually ran)

<!-- Paste real output. Separate measured from assumed. -->

- [ ] `cargo xtask verify` (fmt + clippy -D warnings + tests)
- [ ] `npm run typecheck`
- [ ] `npx eslint app components lib`
- [ ] `npm run build`
- [ ] Browser smoke / manual check (describe):

Platforms exercised: <!-- e.g. Linux only; Windows/macOS not exercised -->

## Checklist

- [ ] No secrets, `.env` files, databases, or build output committed
- [ ] No fake data or fabricated success states
- [ ] User text still escaped; any new fetch still SSRF-blocked + timed out
- [ ] Docs updated where behavior changed
