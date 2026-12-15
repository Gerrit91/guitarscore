# Updates that replace themselves: design note (workstream C)

Status: implemented 2026-12-09 (branch `self-update`) after the maintainer approved
changing the 2026-11-13 decision for all four layouts: Linux AppImage, Linux extracted
folder, Windows zip folder and macOS bundle. Decisions taken then: a Linux folder is
updated from the release's `.tar.gz`, read through `craft-tar` plus `flate2` (a `.zip`
beside it was shipped for a day and dropped 2026-12-10: one archive per release, the one
people unpack by hand); the staged `gscore-cli --version`
preflight runs; Windows reuses `gscore-cli update --apply` as the helper, signalled by
closing the helper's stdin (not a pid); macOS refuses a bundle it cannot write. Manual
checks on real Windows and macOS machines, and signing/notarization (M20), are still open.

Workstream C of `docs/milestones/round-2026-12-07.md`: downloading, unpacking and moving things by hand
every release is cumbersome. This note is the platform-by-platform design; it is not an
implementation plan for one milestone yet.

## What exists today

- **The check.** `gscore-app/src/update.rs` asks GitHub for
  `releases/latest` (draft and pre-release releases are ignored), parses the tag, title,
  notes and page URL as untrusted input, and compares the tag with this build's version. The
  desktop asks on a thread of its own; the browser asks through the page's `fetch`. On the
  desktop an automatic check runs once a day if the user allowed it at the first start;
  Help › Check for updates always works. The release window shows the notes and a
  **Download** button that opens the release page in the browser (a test asserts this).
  Nothing is downloaded by the app, and only the request itself (with a user agent naming
  the app and version) is sent.
- **What is remembered.** `Settings::check_for_updates` is a tri-state (`None` until asked,
  then yes/no), `update_checked_at` stores the last automatic check, and
  `Settings::skipped_update` stores a tag the user chose not to be offered again.
- **What a release carries** (`.github/workflows/release.yml`'s header and build steps): archives
  named `guitarscore-<tag>-<target>` for Linux x86_64 (a `.tar.gz` and a single-file
  `.AppImage`), Windows x86_64 (a `.zip`), and macOS universal (a `.zip` holding
  `GuitarScore.app`). Each archive holds the `guitarscore` app, the `gscore-cli` tool, the
  bundled FluidR3 GM SoundFont, the license texts, and on Linux `libgscore_gtk.so` beside
  the binary. One `SHA256SUMS` lists every asset. Nothing is signed or notarized yet
  (M20); macOS shows a Gatekeeper warning and Windows may show SmartScreen.
- **No package artifacts.** This repository builds no `.deb`, Flatpak or Snap as of this
  note; a distribution may package one. Those layouts are therefore detection targets, not
  things we produce.
- **The desktop entry already expects an update.** `desktop_entry.rs` names the program by
  its absolute path (the `.AppImage` file, not its temporary mount) and `refresh` rewrites
  an entry the app wrote when the program moved or was "replaced by an update". The entry
  therefore keeps working if the install tree is replaced in place; a new directory name
  would need a refresh.
- **Release builds only.** `gscore_version::RELEASE` is true only when the release workflow
  set the version. A source build must never update itself.

## What "replace" means

A replace is: fetch the release archive for this platform and architecture, verify it,
stage it, swap every file the archive carries into the install tree, keep the previous
files until the new build has started once, and relaunch. It is not "run the new build
from a cache": the install tree itself must hold the new files, because the desktop entry,
file associations and a macOS Dock pin all name a path.

- **Replaced:** the app binary, `gscore-cli`, `libgscore_gtk.so` (Linux), the bundled
  SoundFont, and the license files, exactly as the archive names them. For the Linux and
  Windows archives the install tree is the extracted `guitarscore-<tag>-<target>/` folder
  (the one holding the binaries); in the macOS zip it is `GuitarScore.app`, which carries
  `gscore-cli` inside `Contents/MacOS`.
- **Not replaced:** `config.toml`, the keymap, saved tones and string presets, recent
  files, the recovery journal, window state, and every song. These live in the XDG config
  folder, `%APPDATA%`, or `Application Support`, never in the install tree. A song opened
  from the install folder is a file like any other.
- **The path stays.** In-place replacement keeps the desktop entry, the Linux menu entry,
  the Windows shortcut and the macOS Dock pin valid. Moving to a new versioned folder
  would break all of them unless each is refreshed; that is why v1 replaces in place.
- **A marker for future archives.** Today's archives carry no machine-readable description
  of themselves. A future archive may carry `guitarscore-install.json` (layout, tag,
  target, archive root). Older archives are detected heuristically (below); the marker is a
  proposal, not an assumption.

## Consent and safety

1. **Check** as today: on request, or once a day when allowed. No more often.
2. **Offer** with the facts: version, release notes, the archive's name, its size, its
   SHA-256 from `SHA256SUMS`, and a plain sentence naming what will be replaced. **Open the
   release page** is always one of the answers, and **Skip this version** keeps the
   existing `skipped_update` behaviour.
3. **Download only on a click.** Nothing is fetched in the background in v1. The button
   says what it does ("Download and replace", not "Update").
4. **Verify before anything is unpacked.** Fetch the archive and `SHA256SUMS` over HTTPS,
   compute SHA-256 and compare with the line for that exact asset name. This catches a
   truncated or corrupted download and a CDN that served the wrong file; it does **not**
   prove the release is authentic, because the checksum comes from the same server. Signing
   the assets is M20. Say this in the window rather than implying more than it does.
5. **Bound the archive.** Cap the download size, the entry count and the unpacked size.
   Reject absolute paths, `..` components, symlinks and hard links that leave the staging
   folder, duplicate names, and anything that is not a regular file. The existing
   `craft-zip` reader (used by `gscore-gp` for GP7 files) already has bounded preflight
   limits; a tar reader needs the same rules.
6. **Stage on the same filesystem.** Download and unpack into a temporary directory beside
   the install tree, so the final moves are renames, not copies. If the disk is full, the
   old tree is untouched.
7. **Preflight the new build.** Run the staged `gscore-cli --version` (a few seconds,
   bounded, with a temporary config folder so it writes nothing), and check that the app
   binary and the expected files are there. A broken archive is refused before the swap.
   This runs code from the download, but only after the user asked for the install and the
   checksum matched; it is the same trust as the final swap, one step earlier.
8. **Swap with a journal.** Write `update-journal.json` (from-tag, to-tag, the files and
   their checksums, the phase reached) and flush it. Rename the old files to `.old`, move
   the new files in, main binary last so a half-finished tree still has a runnable app. If
   any step fails, undo from `.old` and report. If the process dies mid-swap, the next
   start reads the journal and finishes or undoes it before doing anything else.
9. **First start is a probation.** The new build marks the journal `healthy` after its
   window has drawn (and it has stayed up for a short, fixed time, or was quit normally
   before that), then deletes the
   `.old` files and the journal. A start that finds an unconfirmed journal restores the old
   build and says so; the user may try again. A crash loop therefore ends in the old
   version, not in a dead install. (A build that crashes before it can restore leaves the
   `.old` files; the window tells the user where they are. Linux and macOS can move the
   running program aside; on Windows the helper does it.)
10. **Nothing is silent.** No automatic install, no update without a click, no restart
    without the user choosing it. Turning installs off in Settings › Editor keeps the old behaviour exactly.
11. **Failure keeps a working app.** Network error, checksum mismatch, bad archive,
    permission denied, full disk, spawn failure, a new build that does not start: each
    leaves the old version in place or restores it, shows one actionable message, and
    offers the release page. Nothing is deleted before it is known to be replaceable.

## Per platform

### Linux

- **AppImage.** `$APPIMAGE` names the running file; `desktop_entry.rs` already treats it as
  the program and ignores the temporary mount. Download the `.AppImage` asset for the
  architecture (today only x86_64 is built), `chmod +x`, verify, then replace with a
  temporary file in the same directory and a rename. The running process keeps the old
  inode and its mount, so the swap does not disturb it; the next launch starts the new
  file. Keep the old file as `.AppImage.old` until the new build is healthy. A file in
  `/opt` or another unwritable folder is refused. A tree started as an extracted `AppDir`
  (`./AppRun` with no AppImage runtime around it) has no `$APPIMAGE` and is treated as a
  tarball or a source tree, never replaced as an AppImage.
- **Tarball.** Detect a folder holding both `guitarscore` and `gscore-cli` beside the
  running executable, and require the folder to be writable. Replace every file the
  archive carries (`libgscore_gtk.so`, the SoundFont, the licenses too), with the main
  binary last and the journal as above. The running binary can be renamed over on Linux;
  `gscore-cli` is not running. Keeping the same directory leaves the desktop entry
  pointing at the right file. A root-owned `/usr/local` or `/opt` tree is refused: no
  privilege escalation and no `sudo`.
- **Distribution package (deb, Flatpak, Snap).** Detect and refuse: "GuitarScore was
  installed by your package manager; update it there." `$SNAP` set and the executable under
  `$SNAP` is a Snap; `/.flatpak-info` existing is a Flatpak; a Debian package is an
  executable under `/usr` listed in `/var/lib/dpkg/info/*.list`. Never write into `/usr`.
  When detection is uncertain, the cautious answer is the release page, not a write into a
  system folder.
- **Read-only install.** Shown before the download starts, from a write test when the
  update is offered (an empty folder created and removed in the folder beside the install,
  and in the install folder of an extracted copy; re-checked by the swap itself). The window explains how to update by hand
  and links the release page.

### Windows

A running `.exe` cannot be overwritten, renamed or deleted: Windows keeps the image locked.
Two designs; the helper is the recommendation.

- **Helper (recommended).** The app stages and verifies the new tree, then starts
  `gscore-cli.exe update --apply --wait-pid <pid> <staging>` detached and exits. The helper
  waits for the app's process to end, renames `guitarscore.exe` to `.old`, moves the new
  files in (main binary last), and starts the new `guitarscore.exe`. Use the **old**
  `gscore-cli.exe` for the move, so the helper does not depend on the new build; the new
  `gscore-cli` is moved in with the rest. If the app does not exit within a timeout, the
  helper does nothing and says so. The health/probation rule still applies: if the new app
  never confirms, the next start restores the old files from the journal (on Windows through
   the same helper, since a running image cannot be replaced).
- **Swap at next start, without a helper.** Mark the staged tree and let the next start
  perform the moves before the window opens. This cannot replace the image of the process
  that is starting, so it needs a second process anyway; the helper above is that process,
  with a name we already ship.
- **Where it may write.** A zip extracted to `%LOCALAPPDATA%\Programs\GuitarScore`, a
  portable folder, or a USB stick is writable. An install in `Program Files` is
  typically not writable without elevation: refuse, and point at the release page (an
  MSI/Inno installer is out of scope here and belongs with M20 signing).
- **SmartScreen and antivirus.** A downloaded unsigned executable may still be flagged, and
  an updater cannot remove that; signing/notarization is M20. A path with spaces and
  non-ASCII characters, and an antivirus that holds a file open, are manual checks.

### macOS

- `current_exe` is `GuitarScore.app/Contents/MacOS/guitarscore`; walk up to the first
  `*.app`. The archive's asset is universal (`universal-apple-darwin`), so there is no
  architecture choice.
- Replace the whole bundle, not files inside it: a future code signature covers the bundle,
  and editing inside an `.app` invalidates it. Rename the running bundle aside and move the
  staged bundle into place, then relaunch. Replacing a bundle that is in use must be
  checked on the real machines; deleting the running bundle is not an option, moving it
  aside usually is.
- `/Applications` is usually writable only with admin rights; `~/Applications` is the
  normal user-writable place. Refuse a bundle the user cannot write and point at the
  release page.
- Gatekeeper: an app that updates itself is not given the browser's quarantine attribute,
  but an unsigned, unnotarized build is still not trusted the way a notarized one is.
  Whether the OS warns on the next launch depends on quarantine and the macOS version, and
  must be checked on the real machines. Until M20, the update must not claim to have removed
  the warning.
- Replacing the bundle in place keeps the Dock pin and Finder alias working (they name the
  path, not an inode).

### Browser

The service worker already is the updater (`docs/web.md`, "Updates"): a new build installs,
waits, and a bar offers Reload or Later; a page in use is never reloaded under the user. A
desktop self-updater must not be ported to the web, and the browser needs no part of this
work beyond keeping that behaviour and its per-build cache stamp working (B9).

## Install-layout detection

A pure function over the executable path, the environment and a few file checks, so it can
be unit-tested without a real install:

| Layout | Signal | Action |
|---|---|---|
| AppImage | `$APPIMAGE` is an absolute path to an existing executable | replace that file |
| Linux tarball | the executable's folder has `gscore-cli`, and the folder is writable | replace the files |
| Source checkout | `gscore_version::RELEASE` is false, or `Cargo.toml`/`target/` above the executable | never update |
| Snap | `$SNAP` set and the executable under it | package manager |
| Flatpak | `/.flatpak-info` exists (and `$FLATPAK_ID` where set) | package manager |
| Debian/other package | executable under `/usr`, or named in a dpkg file list, or not writable and not identified | package manager / release page |
| macOS bundle | executable inside `*.app/Contents/MacOS` | replace the bundle if writable |
| Windows zip | a writable folder with `gscore-cli` beside the app, no other signal | helper |
| Unknown | none of the above | release page |

Rules: resolve symlinks before deciding (`/usr/bin/guitarscore` may point into `/opt`); do
not write anything at startup: the write test (decided 2026-12-09: permission bits
ignore the owner, Windows ACLs and read-only mounts, and std cannot ask `access`) runs
only when an update is offered, and leaves nothing behind; do not spawn `dpkg`, `flatpak` or
`snap` on startup (a file check is enough); detection must not block the UI thread.

## Opt-out and settings

- The existing tri-state stays "may I check". A second setting decides what a found version
  offers: **Ask** (the default for v1: the window offers "Download and replace", "Open the
  release page" and "Skip this version") or **Never install** (the window only opens the
  release page). There is no "install silently" state. (2026-12-10: the window's own "Never
  install" button was removed after the owner's first look: beside "Skip this version" it
  read as skipping a version or as silencing the check. The switch is in Settings › Editor.)
- `skipped_update` keeps a version out of future offers, as today.
- The environment override for tests (`GSCORE_UPDATE_URL` or equivalent) is honoured only
  in development builds (`!gscore_version::RELEASE`), like the automation channel's
  refusal in release builds; otherwise an environment variable could redirect a release
  install to a hostile server.
- No telemetry, no song or user data; the request names the app version as it already does.

## Tests

- **A fake release server.** A local HTTP server (in a test, or a `cargo xtask` task)
  serving a GitHub-shaped latest-release answer, `SHA256SUMS`, and tiny fake archives with
  stub files, including stub binaries. The updater's endpoint is overridden for the test.
  No test reaches GitHub; the real check stays the manual one.
- **A temporary install tree** per layout: a fake AppImage, a tarball folder, a Windows zip
  folder, a fake `.app`. Detection, staging and swapping run against the tree and are
  asserted file by file. Pure file tests run on every OS; the locked-running-exe cases are
  manual.
- **Checksum mismatch:** a corrupted archive is refused, no file is changed, the old stub
  still runs, and the message names the mismatch.
- **Interrupted download:** the server closes mid-body; the download is refused, the
  partial file is removed, the old tree is unchanged.
- **Read-only folder:** the offer is refused with the right message and no write is
  attempted (Unix permissions; a Windows ACL in the manual check).
- **Archive attacks:** `../evil`, an absolute path, a symlink out, a hard link, a duplicate
  name, an enormous entry, a truncated zip, an encrypted zip. Each is refused with no
  write outside the staging folder.
- **Journal and rollback:** inject a failing rename halfway; the old tree is restored.
  Simulate a new build that exits before confirming; the next start restores the old build
  and reports it. Kill the process between the journal write and the last move; the next
  start completes or undoes the swap.
- **The old version still runs:** after every failure case, execute the old stub (or
  `guitarscore --version`) and check the old version string.
- **Preflight:** a stub `gscore-cli` that hangs is killed at the timeout and the update is
  refused; one that exits non-zero is refused.
- **Detection:** table-driven tests for every row, including a source checkout, an
  AppImage, a tarball, Snap, Flatpak, a Debian package and an unknown folder.

## Manual checks (owner only)

No new release is needed: `GSCORE_UPDATE_TEST_VERSION=v0.5.1` (any version older than
GitHub's latest) makes the update check take that version as the copy's own, so a copy in
a scratch folder installs the latest release over itself (docs/usage.md, "Trying an
update"). Allowed in release builds because it can only make the copy believe it is
older: the download is still this project's latest release, checked against its
`SHA256SUMS`; the startup recovery and the journal keep the real version, and the copy an
update starts does not inherit the variable. Updating to a release without the updater
(v0.5.2 and older) cannot show the probation start; the release after the first with it
can.

- **Windows:** a zip install under `%LOCALAPPDATA%`, update while the app runs, the helper,
  the restart, SmartScreen's answer, a Program Files install that refuses, a path with
  spaces and non-ASCII characters, an antivirus that keeps a file open.
- **macOS:** `~/Applications` and `/Applications` (admin), Gatekeeper's warning after the
  replacement, the quarantine attribute, the universal binary, the Dock pin, relaunch from
  Finder. Record what the running-bundle rename does on the maintainer's macOS version.
- **Linux:** AppImage in `~/Applications`, tarball in `~/.local`, an AppImage update while
  running and after a restart, a Debian package that refuses, the desktop entry still
  starting the new version, an install in `/opt` that refuses.

## Open dependency question

No new dependency without the maintainer's approval (AGENTS.md section 10).

- `craft-update` is only a name from M26's list of craft-libs crates. It has not been
  evaluated for this: its API, maintenance, MSRV, wasm story, layer fit and archive/signature
  support are all unknown. Do not plan on it.
- What is already in the tree: `ureq` (rustls) in `gscore-app` for the update check;
  `craft-zip` (bounded reading) in `gscore-gp` (a crate only `gscore-io` and
  `gscore-model` may use); and SHA-256 plus tar/flate2 only inside `xtask`, through
  `craft-xtask`'s `fetch` feature, which is a build tool and does not ship. A shipped
  updater needs a SHA-256 implementation and an archive reader: the ZIP reader can be reused
  for a zip asset (as a direct dependency of the updater's crate, which needs registering),
  but a Linux tarball needs a tar reader. Shipping `craft-xtask`'s fetch stack would need
  its own approval and a layer decision.
- Where the code lives: `gscore-session` (native, file work) with the app driving it, or
  `gscore-cli` (L5, the same code as the Windows helper and as a testable command). The
  browser build is untouched either way.

## Questions for the maintainer

1. Approve changing the 2026-11-13 "never downloads or replaces itself" decision, and for
   which layouts (the four above, or fewer)?
2. Is v1 "download and replace" for those layouts, or "download and verify, replace
   later"? Default: ask, with "open the release page" always available.
3. Linux: ship a `.zip` for the updater (reusing `craft-zip`) or approve a tar reader?
4. Is running the staged `gscore-cli --version` before the swap acceptable?
5. Windows: reuse `gscore-cli` as the helper, or a small dedicated helper binary?
6. macOS: refuse `/Applications` when it needs admin rights, or offer an authenticated
   helper? (Recommend refuse.)
7. When do signing/notarization (M20) land? The updater must not promise more than that.

## Recommendation for v1

**Do:** detection, and no download without a click; one-click "Download and replace" only
for a positively identified, writable AppImage, Linux tarball, Windows zip and macOS bundle
in a user-writable place; SHA-256 and archive-safety checks; a bounded `--version`
preflight; a same-filesystem stage; a journal, `.old` files and one probation start; every
failure leaves the old version; package-managed, read-only and unknown layouts point at the
package manager or the release page; no silent install, no background download, no update in
a source build; the browser stays on its service worker.

**Stays open:** distro packaging (deb/Flatpak/Snap) and any integration with those package
managers; delta or zsync updates; signing and notarization (M20) — without them the update
cannot remove Gatekeeper or SmartScreen warnings; a background "download now, install
later" policy; an MSI/Inno installer; a second rollback UI beyond the automatic restore;
`craft-update`'s evaluation; and whether Linux ships a `.zip` beside the `.tar.gz` so the
existing ZIP reader covers it, or a tar reader is approved.
