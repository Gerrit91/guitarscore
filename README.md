<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="packaging/guitarscore-logo-dark.svg">
    <img src="packaging/guitarscore-logo.svg" width="330" alt="GuitarScore logo: a G bent from a steel fingerpick, beside the name">
  </picture>
</p>

<h1 align="center">GuitarScore</h1>

<p align="center">
  <b>A free, open-source tablature and score editor for guitar, bass and drums.</b><br>
  Reads and writes Guitar Pro files, on the desktop and in the browser.
</p>

<p align="center">
  <a href="https://www.rust-lang.org"><img alt="Built with Rust" src="https://img.shields.io/badge/built%20with-Rust-b7410e?style=flat-square&logo=rust"></a>
  <a href="https://github.com/Gerrit91/guitarscore/releases/latest"><img alt="Linux · Windows · macOS · Web" src="https://img.shields.io/badge/Linux%20%C2%B7%20Windows%20%C2%B7%20macOS%20%C2%B7%20Web-2f7bf5?style=flat-square"></a>
  <a href="LICENSE"><img alt="License: MIT" src="https://img.shields.io/badge/license-MIT-3a3a3a?style=flat-square"></a>
  <br>
  <a href="https://github.com/Gerrit91/guitarscore/releases"><img alt="Latest release" src="https://img.shields.io/github/v/release/Gerrit91/guitarscore?include_prereleases&style=flat-square&color=d69e2e"></a>
  <a href="https://github.com/Gerrit91/guitarscore/actions/workflows/ci.yml"><img alt="CI status" src="https://img.shields.io/github/actions/workflow/status/Gerrit91/guitarscore/ci.yml?branch=main&style=flat-square&label=CI&logo=githubactions&logoColor=white"></a>
</p>

<p align="center">
  <a href="https://gerrit91.github.io/guitarscore/#s=Al9iHAHekTr1oeX1wBK0uTK4yAXTeGjJiVmEaZCgtt0e5MFDRjCtKuL9mGyeU8obLqBgALjFnW5Np8dfbfXTKzqxEcdpGwAxUlQLAOAiBQ"><img alt="Open GuitarScore in your browser with an example song, nothing to install" src="https://img.shields.io/badge/%E2%96%B6%20Open%20in%20your%20browser-2f7bf5?style=for-the-badge" height="40"></a>
  &nbsp;
  <a href="https://github.com/Gerrit91/guitarscore/releases/latest"><img alt="Download for Linux, Windows and macOS" src="https://img.shields.io/badge/Download-3a3a3a?style=for-the-badge" height="40"></a>
</p>

<a href="https://gerrit91.github.io/guitarscore/"><img src="docs/media/editor.png" alt="GuitarScore editing a song: notation and tablature, the edit palette, and the track grid with its mixer and sections"></a>

## Features

- **File formats.** Opens Guitar Pro 3 to 8, TuxGuitar 2.x, MusicXML and MIDI files. Saves
  Guitar Pro 7 files (`.gp`) and exports older Guitar Pro versions, MusicXML, MIDI, PDF,
  images and audio.
- **Editing.** Standard notation and tablature, up to four voices, chord diagrams, fingering
  tools, multiple cursors and a searchable command palette. Every edit can be undone.
- **Sound.** Modelled guitars and basses with amps and effects, recorded drum kits, a
  mixer with volume, pan and tempo automation, and a General MIDI synthesizer for all other
  instruments. The desktop app also hosts CLAP and VST3 plugins, each in a separate process.
- **Practice.** Loops, a speed trainer, a metronome and a tuner. Songs can be synchronized
  with a recording or a video to play along.
- **Layout and printing.** Bars per line by section, views for any combination of tracks,
  signs that can be moved by hand, and printing with a preview.
- **Reliability.** A recovery journal restores unsaved work after a crash. Before a file is
  saved, GuitarScore checks that nothing would be lost.
- **Private by design.** No account and no cloud. Songs stay on your device.

## Practice on phones and tablets

In the browser, GuitarScore offers a practice view made for small touch screens.

<p align="center">
  <img src="docs/media/practice.png" width="260" alt="The practice view on a phone: the score and the player">
  &nbsp;
  <img src="docs/media/practice-drawer.png" width="260" alt="The practice view's drawer: loop, speed, metronome, mixer and more">
</p>

## Getting started

### In the browser

[gerrit91.github.io/guitarscore](https://gerrit91.github.io/guitarscore/) runs the latest
release without installation. To hear something right away,
[open the example song](https://gerrit91.github.io/guitarscore/#s=Al9iHAHekTr1oeX1wBK0uTK4yAXTeGjJiVmEaZCgtt0e5MFDRjCtKuL9mGyeU8obLqBgALjFnW5Np8dfbfXTKzqxEcdpGwAxUlQLAOAiBQ).
The first visit downloads about 16 MB, and recorded drum kits are fetched when a song uses
them. Later visits start from the cache and work offline.

### On the desktop

Download the latest version for Linux, Windows or macOS from
[GitHub Releases](https://github.com/Gerrit91/guitarscore/releases/latest). The packages
include all sounds.

The apps are not code-signed yet, so the system shows a warning on the first start:

- **Windows:** in the SmartScreen dialog, choose **More info**, then **Run anyway**.
- **macOS:** open the app once, then choose **Open Anyway** under System Settings › Privacy &
  Security.

<details>
<summary>Verify a download</summary>

Each release has a `SHA256SUMS` file. Run the command for your system in the download folder:

| System | Command |
|---|---|
| Linux | `sha256sum -c --ignore-missing SHA256SUMS` |
| macOS | `shasum -a 256 -c --ignore-missing SHA256SUMS` |
| Windows (PowerShell) | `Get-FileHash <file>`, then compare the result with the file's line |

</details>

## Documentation

| Document | Contents |
|---|---|
| [Getting started](docs/getting-started.md) | The first steps, with pictures |
| [Manual](docs/manual/README.md) | Writing, sound, practising, printing, files and shortcuts |
| [Command line](docs/cli.md) | `gscore-cli` for scripts, conversion and comparing |
| [Guitar Pro parity](docs/parity.md) | Which Guitar Pro features are supported |
| [Known gaps](docs/gaps.md) | Current limitations |
| [Browser build](docs/web.md) | Building and hosting the web version |
| [Architecture](docs/architecture.md) | Design of the code base |
| [Development guide](docs/development.md) | Building, testing and tools |

## Project status

GuitarScore is in active development. It handles everyday
editing and practice, but does not cover every Guitar Pro feature yet.
[Bug reports](https://github.com/Gerrit91/guitarscore/issues) are welcome, ideally with a
file that shows the problem.

## Building from source

Install Rust with [rustup](https://rustup.rs). Linux also needs the ALSA development files
(`libasound2-dev` or `alsa-lib`). Then run:

```bash
git clone https://github.com/Gerrit91/guitarscore
cd guitarscore
cargo xtask sounds drum-kits soundfonts/FluidR3_GM.sf2   # download the sounds, about 170 MB
cargo gui testdata/basic/ornaments.gp                    # build and start with a sample song
```

Video on Linux additionally requires GTK 4 and WebKitGTK 6.0. The
[development guide](docs/development.md#building) lists the packages.

## Contributing

Contributions are welcome. GuitarScore is a Cargo workspace of small, layered crates, from
the file reader (`gscore-gp`) to the app (`gscore-app`). Please read
[`AGENTS.md`](AGENTS.md) for the project rules and run `cargo xtask ci` before opening a
pull request.

## License

GuitarScore is released under the [MIT License](LICENSE). Third-party code and assets are
listed with their licenses in [`THIRD_PARTY.md`](THIRD_PARTY.md).

Guitar Pro is a trademark of Arobas Music. GuitarScore is an independent project and is not
affiliated with Arobas Music.
