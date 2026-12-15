# M20: Release

**Status:** about 95 % (2026-12-15, the maintainer's answers). Releases for Linux
(tarball, AppImage), Windows and macOS with the bundled SoundFont, the browser build on
GitHub Pages, `SHA256SUMS` signed with minisign for the updater, the update check and
self-update, and the final app icon (the G bent from a steel fingerpick, `542f184f`) are
done. One check on Windows is left.

## What is missing

- [ ] The browser build updates past an old cached version on Windows with Edge: the
      maintainer's check (round 2026-12-07, B9).

## Settled 2026-12-15 (maintainer)

- [x] The app icon: the fingerpick G is the final icon.
- [x] Operating-system code signing (Authenticode, Apple notarization): not now. minisign
      covers the updater only; the README explains the one-time SmartScreen and Gatekeeper
      warnings. Signing is in `docs/milestones/backlog.md`.
- [x] The name check: not needed, dropped.
- [x] A user guide beyond `README.md` and `docs/usage.md`: not wanted; those are the guide.
- [x] A public test-file set beyond `testdata/basic/`: not wanted.
- [x] Not part of M20 either: installers (MSI, `.dmg`) and Linux stores (Flathub, AUR).
- [x] The macOS file dialogs on a real Mac: no Mac available; in `docs/milestones/backlog.md`.

## Original text

As it stood in `AGENTS.md` section 9 until 2026-12-15:

- **M20 (release):** signing and notarizing (Windows, macOS), the macOS file-dialog fix
  (`docs/gaps.md`), the name check (section 11), a user guide, a public test-file set,
  the real app icon (placeholder for now). *Done 2026-11-13:* SHA256SUMS with every
  release and an update check (asked at the first start, daily after a yes, Help › Check
  for updates). *Changed 2026-12-09* (maintainer): the check now offers "Download and
  replace" for an AppImage, an extracted folder or a macOS bundle the user owns; it
  downloads nothing before the click, verifies SHA-256, stages beside the install, swaps
  through a journal with `.old` files and one probation start, and refuses package-managed,
  read-only and unknown copies. *2026-12-11* (maintainer): the release's SHA256SUMS is
  signed (minisign, Ed25519; the key is the release workflow's `GSCORE_RELEASE_KEY` secret,
  `cargo xtask release-key` / `sign`), and the app installs only checksums signed by a key
  in `gscore-update`'s `RELEASE_KEYS`. Signing/notarization of the apps is still open.
- **Release v0.1.0** (2026-11-06).

## Related

- `docs/milestones/m20-plan-self-update.md` (self-update design, implemented 2026-12-09)
- `docs/devlog.md`: "2026-11-03 — Release workflow and build version (M20 groundwork)", "2026-11-04 — Releases build on pre-releases; a new app icon (M20)"
