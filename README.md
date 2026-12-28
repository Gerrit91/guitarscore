<p align="center">
  <a href="https://gerrit91.github.io/guitarscore/#s=Al9iHAHekTr1oeX1wBK0uTK4yAXTeGjJiVmEaZCgtt0e5MFDRjCtKuL9mGyeU8obLqBgALjFnW5Np8dfbfXTKzqxEcdpGwAxUlQLAOAiBQ"><img src="https://img.shields.io/badge/%E2%96%B6%20Open%20in%20your%20browser-nothing%20to%20install-2f81f7?style=for-the-badge" alt="Open GuitarScore in your browser with an example song, nothing to install"></a>
  <a href="https://github.com/Gerrit91/guitarscore/releases/latest"><img src="https://img.shields.io/badge/Download-Linux%20%C2%B7%20Windows%20%C2%B7%20macOS-555?style=for-the-badge" alt="Download for Linux, Windows and macOS"></a>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="packaging/guitarscore-logo-dark.svg">
    <img src="packaging/guitarscore-logo.svg" width="330" alt="gscore logo: a G bent from a steel fingerpick, beside the name">
  </picture>
</p>

# GuitarScore

[![CI](https://github.com/Gerrit91/guitarscore/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/Gerrit91/guitarscore/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/Gerrit91/guitarscore?include_prereleases)](https://github.com/Gerrit91/guitarscore/releases)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue)](LICENSE)

**A fast, free guitar tablature editor.** Platform-independent, native, written in Rust.

<a href="https://gerrit91.github.io/guitarscore/"><img src="docs/media/editor.png" alt="GuitarScore editing a song: notation and tab, the edit palette, and the song grid with its tracks and sections"></a>

- **Native and light.** One binary, no account, no cloud; on the desktop and in the browser. MIT licensed.
- **Reads and writes Guitar Pro files.** Opens Guitar Pro 3 to 7+, TuxGuitar 2.x, MusicXML and Standard MIDI files, saves `.gp`
- **Never lose work.** A recovery journal brings your document back after unexpected closing.
- **Playback.** Modelled guitars and basses with amp and effects, a mixer, a synthesizer for the rest.
- **Your Plugins.** CLAP and VST3 effects and instruments, each safely in its own process (desktop).

## Practice anywhere

GuitarScore has a practice view for phones and tablets.

<p align="center">
  <img src="docs/media/practice.png" width="260" alt="The practice view on a phone: the score and the player">
  &nbsp;
  <img src="docs/media/practice-drawer.png" width="260" alt="The practice view's drawer: loop, speed, metronome, mixer and more">
</p>

## Installation

**Try it in your browser:** [gerrit91.github.io/guitarscore](https://gerrit91.github.io/guitarscore/)
runs the latest release, nothing to install. [Open it with an example song](https://gerrit91.github.io/guitarscore/#s=Al9iHAHekTr1oeX1wBK0uTK4yAXTeGjJiVmEaZCgtt0e5MFDRjCtKuL9mGyeU8obLqBgALjFnW5Np8dfbfXTKzqxEcdpGwAxUlQLAOAiBQ) to hear
something right away. Your songs stay on your disk; the first visit
downloads about 10 MB (the editor and its sounds), later visits start from the cache and
work offline.

Builds for Linux, Windows and macOS are attached to
[GitHub Releases](https://github.com/Gerrit91/guitarscore/releases). Each release
also has a `SHA256SUMS` file to check a download with: `sha256sum -c --ignore-missing
SHA256SUMS` on Linux, `shasum -a 256 -c --ignore-missing SHA256SUMS` on macOS, or
`Get-FileHash <file>` in PowerShell on Windows (compare it with the file's line).

The apps are not code-signed, so the system warns once on the first start. On Windows,
SmartScreen says "Windows protected your PC": choose **More info**, then **Run anyway**. On
macOS, open the app once, then allow it under System Settings › Privacy & Security
(**Open Anyway**).

## Status

Early and in active development: it edits real songs today, but it is not yet a complete
Guitar Pro replacement. [`docs/parity.md`](docs/parity.md) tracks every Guitar Pro
feature, [`docs/gaps.md`](docs/gaps.md) the known shortfalls. Bug reports with a file
that misbehaves are especially welcome.

## Development

To build from source, install Rust with [rustup](https://rustup.rs) (on Linux also the ALSA development
files: `alsa-lib` or `libasound2-dev`), then:

```bash
git clone https://github.com/Gerrit91/guitarscore
cd guitarscore
cargo gui testdata/basic/ornaments.gp   # build and start the app with a sample song
```

Desktop video on Linux uses GTK 4 and WebKitGTK 6.0. To build it, install
`libgtk-4-dev` and `libwebkitgtk-6.0-dev` (Ubuntu/Debian; GNOME already has the runtime
libraries). Without them the app builds and runs in its eframe window, without video. For
H.264 videos, install GStreamer's `gst-libav` at runtime; without it YouTube may offer only
low qualities. On Windows and macOS the video uses the system web view (WebView2, which
current Windows 10/11 ship, and the system WKWebView); nothing extra is bundled, and a
machine without WebView2 keeps the recording with a notice.

For sound, the app needs a General MIDI SoundFont (release builds include one):
`cargo xtask sounds soundfonts/FluidR3_GM.sf2` downloads one, or install your system's. Keys, sound and the `gscore-cli` command-line tool
are described in [`docs/usage.md`](docs/usage.md); the browser build in
[`docs/web.md`](docs/web.md).

## Contributing

GuitarScore is a Cargo workspace of small, layered crates, from the Guitar Pro reader
(`gscore-gp`) up to the app (`gscore-app`). `cargo xtask ci` is the definition of done.
[`docs/architecture.md`](docs/architecture.md) describes the design,
[`docs/development.md`](docs/development.md) the tooling, and [`AGENTS.md`](AGENTS.md)
the rules for contributors, human or AI.

## License

MIT, see [`LICENSE`](LICENSE). Third-party code and assets, with their licenses, are listed
in [`THIRD_PARTY.md`](THIRD_PARTY.md).
