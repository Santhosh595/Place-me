# Changelog

All notable changes to Place Me are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and releases are
versioned with [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.1.6] — 2026-12-19

### Added
- **Prebuilt frontend bundle in every release** (`place-me-frontend.tar.gz`,
  Next standalone output, ~26M). Installers download and checksum-verify it
  alongside the backend binary — same release, so the halves cannot drift —
  and skip `npm ci` + the frontend build entirely (~4–5 minutes saved on a
  first install). Building from source remains the fallback when no verified
  bundle is available (`PLACE_ME_NO_BINARY=1` forces it).

### Fixed
- `install.ps1`: three `Invoke-Logged` bugs that broke the installer whenever
  the progress page was absent (headless/CI): native stderr under
  `$ErrorActionPreference=Stop` terminating commands, captured output
  polluting the returned exit code, and native `-C`/`-p` arguments being
  mistaken for PowerShell parameters.
- `install.sh`: portable Node/Rust PATH exports were lost in a pipeline
  subshell on machines without system toolchains; `xz` is now installed
  before unpacking portable Node.
- `phone_setup`: Windows build failure from an un-gated `perms` use.

## [0.1.5] — 2026-12-18

### Changed
- **Faster first install.** `install.sh` / `install.ps1` now download the
  checksum-verified prebuilt backend binary from the pinned release tag
  and skip the Rust toolchain + C build tools entirely, falling back to
  building from source when no verified binary is available
  (`PLACE_ME_NO_BINARY=1` forces the source path). Linux release binaries
  are built on `ubuntu-22.04` for older-glibc compatibility, and an Intel
  macOS (`x86_64`) asset is now published alongside arm64.
- **Split release profiles.** Default `cargo build --release` uses thin
  LTO + 16 codegen units for fast source builds; official release
  binaries build with `--profile dist` (fat LTO, codegen-units = 1).
- **Runtime API origin.** `PLACE_ME_API_ORIGIN` set on the frontend
  server at start time now overrides the build-time rewrite, so a
  prebuilt frontend bundle works on any backend port.

## [0.1.4] — 2026-12-11

### Added
- **Settings → Backup (Google Drive):** passphrase-encrypted `.pmbak`
  bundles (database + `secret.key`, ChaCha20-Poly1305 + PBKDF2) in an
  app-scoped Drive folder; weekly/monthly/manual cadence, newest five
  kept, verify-and-stage restore from Drive or a downloaded file, and
  `restore.sh` / `restore.ps1` to apply a staged restore (stop → keep
  `.pre-restore` copies → swap → restart).
- **Settings → MCP:** endpoint status, cloud URL, tool list, and
  copyable stdio/HTTP connector configs (token value never displayed).
- **Appearance Studio wallpaper + glass:** built-in gradients and a
  saved custom-image library (upload once, select/delete anytime),
  fit/position, dim, glass opacity/blur, optional borders/shadows.
- **Copilot layout:** ChatGPT-style left chat-history panel; right
  Access rail (with Boundary and Usage below it) that auto-hides once
  you interact; eligibility check as a composer-side option.
- App-lock PINs (4–6 digits) with eye toggles on password fields.

### Changed
- Notifications moved to the bell/drawer on Overview; standalone page removed.
- Schedule merged into a single picker with Today/All scope.
- Resume opens editor-first with Resume Copilot proposals; Workspace
  reader is metadata-first with drag-and-drop multi-upload.
- Settings is the Account settings shell (profile first, logout header)
  with sealed Notifications credentials in a single-column layout.

### Fixed
- Self-update restart survives the updater unit (`setsid` detachment).
- Fresh installs carry no demo data; auto-update defaults off.

## [0.1.3] and earlier

See the git history and tags (`v0.1.0`–`v0.1.3`) for the full record of
the initial local-first workspace: opportunities/connectors, trust
engine, applications, documents, resume, learning, Copilot agent,
phone-access wizard, and the in-app updater.

[Unreleased]: https://github.com/Santhosh595/Place-me/compare/v0.1.6...HEAD
[0.1.6]: https://github.com/Santhosh595/Place-me/compare/v0.1.5...v0.1.6
[0.1.5]: https://github.com/Santhosh595/Place-me/compare/v0.1.4...v0.1.5
[0.1.4]: https://github.com/Santhosh595/Place-me/compare/v0.1.3...v0.1.4
