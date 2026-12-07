# Contributing to Place Me

Thanks for your interest. Place Me is a **single-user, local-first** app, so
the bar for changes is: keep it local-first, private, and honest. No fake data,
no fabricated success states, and no parallel app or second server for a
feature that belongs in the existing one.

## Getting started

```bash
git clone https://github.com/Santhosh595/place-me.git
cd place-me
cargo build --release -p place-me-cli     # Rust backend (:4000)
npm ci                                    # frontend deps
```

See the [README](README.md#manual-setup) for the full manual-setup walkthrough,
including the build-time `PLACE_ME_API_ORIGIN` warning.

## Making a change

1. **One focused change per PR.** Keep it small and explainable.
2. **Run the checks for the area you touched:**

   ```bash
   cargo xtask verify     # fmt + clippy -D warnings + Rust tests (CI gate)
   npm run typecheck      # frontend changes
   npx eslint app components lib
   npm run build          # frontend changes (includes the no-mock gate)
   ```
3. **Describe what you actually ran** in the PR. If you could not exercise a
   platform (for example Windows or macOS), say so plainly instead of claiming
   it works. Measured results beat confident guesses — see
   [`docs/TESTING.md`](docs/TESTING.md) for the standard.
4. **Never commit** secrets, `.env` files, databases, backups, screenshots of
   private data, or generated build output. Check `git status` before pushing.

## Ground rules worth knowing

- **Stack is fixed** (Rust/Axum/SQLite + Next.js, vanilla JS where already
  used). Propose stack changes in an issue first.
- **Every feature lives in the one app** — one folder, one interface, one
  database. No separate servers.
- **Security:** every URL fetch blocks private/loopback/link-local addresses
  (SSRF) with timeouts; uploads are allowlisted by magic bytes, size-capped,
  and never executed; user text is escaped in templates.
- **Evaluation honesty:** tune only on tuning data; report validation numbers
  once, never tune against them.
- **Simplicity:** short functions, comments that explain *why*, no clever
  abstractions. If you touched a module, its section in docs should still be
  accurate.

## Reporting bugs

Include your OS, the exact steps to reproduce, what you expected, and what
happened. Redact tokens and personal details from any logs you paste.
For security issues, follow [`SECURITY.md`](SECURITY.md) — please do not open
a public issue.

## Code of conduct

This project follows the [Contributor Covenant](CODE_OF_CONDUCT.md).
Please be respectful to other contributors. Large features are best discussed
in an issue first, so they land in the existing app rather than beside it.
