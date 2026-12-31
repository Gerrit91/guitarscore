# Development Guide

This document provides guidelines for contributing to the GuitarScore project.

## Building

`rust-toolchain.toml` pins the Rust version and installs `rustfmt`, `clippy` and the
`wasm32-unknown-unknown` target. The pin follows the latest stable Rust (maintainer,
2026-11-29): when a new stable is out, raise it in `rust-toolchain.toml` and in every
`toolchain:` line of `.github/workflows/` together. CI uses exactly that version, so a
local build on another one may pass where CI fails (lints change between versions). With a distribution's Rust instead, install the wasm
target yourself (Arch: `pacman -S rust-wasm`). Building the Guitar Pro reader for wasm also
needs `clang`.

The sounds are not in this repository but in
[guitarscore-sounds](https://github.com/Gerrit91/guitarscore-sounds). `cargo xtask sounds`
downloads them into `assets/` from its OCI artifact `ghcr.io/gerrit91/guitarscore-sounds`: the
recorded drum kits (`.gsdk`, 18 MB) and, with `cargo xtask sounds soundfonts/FluidR3_GM.sf2`, the
SoundFont of the release packages (148 MB). A build from source plays that one unless a General
MIDI SoundFont is installed (Arch: `pacman -S soundfont-fluid`, Debian/Ubuntu:
`apt install fluid-soundfont-gm`). The tests need neither.
`assets/sounds.txt` names each file with its size and checksum; `--from DIR` takes local ones.
The recorded guitar and bass plucks are the crate `guitarscore-plucks` of that repository, which
cargo fetches at the commit named in `crates/gscore-guitar/Cargo.toml`.
The app looks for the drum kits in `GSCORE_DRUM_KITS`, in `drum-kits` beside the
program, in the checkout's `assets/drum-kits` and in `~/.local/share/guitarscore/drum-kits`; without
them the SoundFont plays the drums. `gscore-audio/src/drum_kit.rs` describes the file.

```bash
cargo build
cargo xtask ci   # everything a change must pass: fmt, clippy, tests, layer and wasm checks
cargo gui testdata/basic/note_lengths.gp      # build the GTK host + app and start it (a cargo alias)
cargo xtask gtk --release -- FILE              # the same, with the GTK task's own options
cargo xtask gtk --headless --shot /tmp/out.png:2  # headless render, no window on the desktop
cargo xtask gtk --headless --keys -- FILE      # synthetic Space; fails if the app never sees it
gscore-cli gui testdata/basic/note_lengths.gp # start the built app from the command line
cargo xtask web                                # the browser build in dist/web (docs/web.md)
cargo xtask web --smoke                        # also check it in headless Chromium
cargo xtask web --soundfont PATH               # ship another .sf2; --no-soundfont for silence
cargo xtask pictures                           # take the pictures of the README and manual again
cargo xtask pictures palette sync-strip        # only these; --check only says which are outdated
cargo xtask tones list                         # the saved modelled-guitar tones and their programs
cargo xtask tones import --preset NAME --program N  # fill program N's built-in tone (its name is fixed)
cargo xtask tones programs                     # the programs, their built-in tones and where those came from
cargo xtask tones update                       # copy changed saved tones into the built-in library again
cargo xtask tones rse ~/tabs                   # the RSE sounds Guitar Pro files use, and the tone each starts on
cargo xtask tones rse --map "Distortion Guitar/Lead" --tone "80s Lead"     # start that RSE sound on a built-in tone
cargo xtask tones normalize                    # level the built-in tones with each other
cargo xtask tones mix SONG.gp...               # each track's loudness on a fresh machine, every track at 0 dB
cargo xtask tones render --kind bass --out DIR   # built-in tones playing the reference phrase, as WAV files
```

The app renders with wgpu (Vulkan, Metal or DirectX 12). Its snapshot tests render
offscreen, so a headless machine needs a Vulkan adapter; without a GPU, Mesa's lavapipe
does it (`mesa-vulkan-drivers` on Debian/Ubuntu, `vulkan-swrast` on Arch, plus
`libvulkan1`/`vulkan-icd-loader`).

Desktop video on Linux is `gscore-gtk` (GTK 4 + WebKitGTK 6.0), loaded at start:

```bash
# Ubuntu/Debian build packages; the runtime libraries come with GNOME
sudo apt install libgtk-4-dev libwebkitgtk-6.0-dev
# H.264 in YouTube videos (runtime)
sudo apt install gstreamer1.0-libav
```

Build the host with the app: `cargo gui` (or `cargo build -p gscore-app -p gscore-gtk`).
A plain `cargo run -p gscore-app` rebuilds only the binary, so the loader now refuses a
`libgscore_gtk.so` built for another commit and falls back to eframe with a log line.
`GSCORE_GTK_KEYTEST=1 cargo gui` emits a Space key after startup for a live key-path check;
`cargo xtask gtk --headless --keys -- FILE` runs that check headlessly.
`GSCORE_DEBUG_DRAG=1 cargo gui` logs each sync-strip drag start and stop (the marker it
found and the drag bounds) to the app log. `GSCORE_DEBUG_POINTER=1` also logs every pointer
move/press/release the GTK area receives.

When the library or GTK/WebKitGTK is missing, the app runs in its eframe window without
video; `GSCORE_NO_GTK=1` forces that fallback for testing. The release tarball and AppImage
ship `libgscore_gtk.so` and use the host's GTK/WebKitGTK, not their own copies.

Windows and macOS host the video in the system web view as a child of eframe's window:
`wry` (MIT OR Apache-2.0) over WebView2 on Windows and WKWebView on macOS
(`crates/gscore-app/src/app/webview_video.rs`). It is a target-only dependency, so Linux
never builds it (wry's Linux backend would be WebKitGTK 4.1 on GTK 3). The page and the
report parser are shared with the GTK host in `app/video_page.rs`; a small
`guitarscore://localhost/` protocol (mapped by wry to `http://guitarscore.localhost` on
Windows) gives it a real origin, because YouTube refuses `about:blank`. Windows 10/11 ship
the WebView2 Runtime; if it is missing, no player is installed and the Video window says
so. Nothing extra is bundled on either platform.

## Workspace Structure

The workspace is layered; a crate may only depend on crates in lower layers
(`cargo xtask layers` enforces this, using the table in `xtask/src/layers.rs`). What each
crate does is in `docs/architecture.md`:

0. `gscore-version`, `gscore-gp`: build version; Guitar Pro song data and reading/writing
1. `gscore-model`: document model wrapping the Guitar Pro song
2. `gscore-io`, `gscore-layout`, `gscore-play`, `gscore-automation`: file entry point,
   layout, sequencer, the automation channel (native only)
3. `gscore-edit`, `gscore-audio`, `gscore-update`: editing commands, audio output, self-update
4. `gscore-session`, `gscore-worklet`: files, recovery and settings; the browser's synth
5. `gscore-cli`, `gscore-app`: command-line tool, desktop and browser application

## Coding Standards

- Follow Rust idioms and best practices
- Prefer small, focused crates with well-defined APIs
- Avoid "big ball of mud" architecture
- The core crates (`gscore-gp` up to `gscore-edit`), `gscore-audio` and `gscore-worklet` must compile for `wasm32-unknown-unknown`
- Never panic in non-test code

## Testing Requirements

All changes must pass `cargo xtask ci`, which runs:

- `cargo fmt --all -- --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- every test of `cargo test --workspace`, several suites side by side (`cargo xtask test`
  runs only these)
- `cargo xtask layers`

Additionally, specific tests apply based on what's modified.

### Tests as CI runs them

The CI runner has no sound card, no SoundFont and no settings. `cargo xtask ci` runs the
tests that way on Linux when bubblewrap (`bwrap`) is installed: it hides `/dev/snd` and the
system SoundFont folders and gives each suite an empty home (`target/ci-env/`). A test that
needs a device skips itself when none opens. `cargo xtask ci --no-sandbox` runs them on the
machine as it is.

Six suites run at a time on 16 cores (`--jobs N` for another number). A suite that measures
time or waits for a watchdog must run alone: add it to `ALONE` in `xtask/src/suites.rs`.

### Versions

A release's version is its git tag (`v0.4.1`): the release workflow hands the tag to
`crates/gscore-version` (`GSCORE_VERSION`), and a local build shows `git describe`. The
crates' own Cargo versions are not bumped for a release; they are only the fallback for a
build outside a git checkout.

### Windows and macOS

The readers' hostile-input sweeps (`craft-testkit`'s `hammer`) run every truncation and every
mutation by default, about a minute over their files. `cargo xtask ci`'s sandbox sets
`CRAFT_HOSTILE_DIVISOR=10` (a tenth, 6 s); GitHub's `cargo test --workspace` runs them all, and
`CRAFT_HOSTILE_DIVISOR=1 cargo test -p gscore-io --test test_testdata` does so locally.

The release also builds for Windows and macOS (`.github/workflows/release.yml`), where code
behind `cfg(windows)` or `cfg(target_os = "macos")` compiles that Linux never sees. CI's
`windows` and `macos` jobs run clippy (`-D warnings`, every target) and the release's own
build commands on those systems for every push: **publish a release only from a commit
where all three CI jobs are green.**

A change to platform code is linted locally for those targets before it is handed over:
`rustup target add x86_64-pc-windows-msvc aarch64-apple-darwin x86_64-apple-darwin`, then
`cargo clippy --target <target> --workspace --all-targets -- -D warnings`. It needs no
linker, but the C code of two dependencies (`ring`, `zstd-sys`) wants the target's C
headers: point `ZSTD_SYS_USE_PKG_CONFIG=1 PKG_CONFIG_ALLOW_CROSS=1` at the system zstd,
and give clang (`CC=clang CFLAGS="--target=<target> -ffreestanding -I<stubs>"`, with
`AR=llvm-lib` for Windows, `llvm-ar` for macOS) a folder of empty stand-ins for the few
headers `ring` includes (`assert.h`, `string.h`, `stdlib.h`, `TargetConditionals.h`). Only
the Rust is checked that way; the CI jobs are the real build.

Changes to the model, editing, layout or the app's frame loop also run `cargo xtask bench`
(release build) on large files, before and after; it fails when a budget is missed: from a
key press to the new layout within 16 ms, opening within 2 s. Point it at the maintainer's files
with `GSCORE_BENCH_FILES=a.gp:b.gp` (they are not in the repository) and note the numbers
in the devlog.

### Clipboard audits

Set `GSCORE_COPY_AUDIT_DIR` to a local score folder, then run
`cargo test --release -p gscore-edit --test test_selection audit:: -- --ignored --nocapture`.
The tests read up to `GSCORE_COPY_AUDIT_LIMIT` files (default 200). One checks
whole bars and individual first-voice beats pasted over themselves. The other
samples one reproducible range per ordered pair of single-staff, non-percussion
tracks with the same string count. It compares the result to directly copying
the original voices, then checks journal replay, GP7 save and reload, and undo.
All writes are in memory.

## Developer tools

- `gscore-cli control METHOD --params JSON` calls a running app's automation channel
  (`docs/automation.md`): open a song, move the cursor, play/stop, read the state and the
  meters, take a screenshot, render bars to WAV. The app must be a development build
  started with `--control`. `gscore-cli mcp` is the same channel as an MCP server on
  stdio, for agents.
- `gscore-cli gui [FILE]` starts the desktop application (from the directory of the
  `gscore-cli` executable, so `target/<profile>/guitarscore` after a workspace build, or
  from `PATH`) and waits for it to exit. Build both with
  `cargo build -p gscore-cli -p gscore-app`; `cargo gui <FILE>` builds and starts a
  release build.
- `gscore-cli roundtrip-check <file> [--to gp|gpx|gp5|gp4|gp3]` (hidden from `--help`):
  writes the song, reads it back and lists what changed. Use it whenever reading or
  writing code changes.
- `GSCORE_UPDATE_GOLDEN=1 cargo test -p gscore-cli --test test_golden` regenerates the
  expected `info`/`dump` outputs in `crates/gscore-cli/tests/golden/` (review the diff).
- `gscore-cli commands` lists the editing commands; `gscore-cli edit ... --script <file>`
  applies a script of them. `crates/gscore-cli/tests/scripts/` holds scripts that are also
  regression tests (one edits a test file, one undoes everything back to the input).
- `gscore-cli render <file> -o out.svg [--track N] [--all-tracks] [--theme light|dark]`
  draws the score as SVG, or as PDF pages when the output ends in `.pdf`. `GSCORE_UPDATE_GOLDEN=1 cargo test -p gscore-layout --test test_golden`
  regenerates the SVG references in `crates/gscore-layout/tests/golden/` (the maintainer reviews
  visual changes before they are committed).

### Looking at the app without a window

`cargo run -p gscore-app --example snapshot -- <file> <out.png> [--dark] [--track N]
[--zoom Z] [--size WxH]` renders the whole app offscreen (wgpu, no window, no focus
stealing) and saves a PNG. `crates/gscore-app/tests/test_app.rs` drives the app through its
accessibility tree (clicking menus and buttons as a user would) and compares two
snapshots with `crates/gscore-app/tests/snapshots/`; regenerate them with
`UPDATE_SNAPSHOTS=1 cargo test -p gscore-app --test test_app` and have the maintainer review the
images.

### Trying an update

Start a copy with `GSCORE_UPDATE_TEST_VERSION` set to an older
version (`GSCORE_UPDATE_TEST_VERSION=v0.5.1 ./guitarscore`): the update check takes that
version as its own, says "(update test)" beside it, and offers GitHub's latest release,
which then replaces the copy. Use a copy in a scratch folder, not your real install, and
`GUITARSCORE_CONFIG_DIR` for a separate settings folder. The new copy started after the
update does not get the variable.

### Hearing and checking playback

`gscore-cli play <file> --port "Midi Through"` plays silently through ALSA's through port;
`aseqdump -p 14:0` in another terminal shows the messages. `crates/gscore-audio/tests/`
does this automatically (and skips where there is no such port). `gscore-play`'s tests
compare the sequenced notes with Guitar Pro's own MIDI export in `testdata/basic/*.mid`.

### Looking at rendered SVG

The SVG names its fonts (Bravura, Noto Sans) instead of embedding them. To view it without
installing the fonts system-wide, point fontconfig at `assets/fonts/` and rasterize with
`rsvg-convert` (librsvg):

```bash
cat > /tmp/gscore-fonts.conf <<CONF
<?xml version="1.0"?><!DOCTYPE fontconfig SYSTEM "fonts.dtd">
<fontconfig><dir>$PWD/assets/fonts</dir><include>/etc/fonts/fonts.conf</include></fontconfig>
CONF
cargo run -p gscore-cli -- render testdata/basic/note_lengths.gp -o /tmp/note_lengths.svg
FONTCONFIG_FILE=/tmp/gscore-fonts.conf rsvg-convert -w 1414 /tmp/note_lengths.svg -o /tmp/note_lengths.png
```

Compare the PNG with Guitar Pro's export next to the test file (`testdata/basic/*.png`).
