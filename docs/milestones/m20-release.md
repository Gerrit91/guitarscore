# M20: Release

**Status:** about 70 %. Releases, checksums signed with minisign, the update check and self-update are done; app signing and several items are open.

## What is missing

Estimate 2026-12-15, rough, from `AGENTS.md`, `docs/gaps.md`, `docs/devlog.md` and the git history; the maintainer corrects it.

- [ ] Signing and notarizing the apps (Windows, macOS); releases still raise Gatekeeper and SmartScreen warnings (`docs/gaps.md` item 13).
- [ ] The macOS file dialogs (moved to `craft-dialogs` in M26) tried on a real Mac.
- [ ] The name check: is "GuitarScore" free on GitHub, crates.io and as a domain, before wider
      publicity (moved from `AGENTS.md` section 11, 2026-12-15).
- [ ] A user guide beyond `README.md` and `docs/usage.md` (or decide that those are the guide).
- [ ] A public test-file set.
- [ ] The real app icon: confirm whether the icon of 2026-11-04 is final or still a placeholder.
- [ ] The browser build updates past an old cached version on Windows with Edge: manual
      check (round 2026-12-07, B9).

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
