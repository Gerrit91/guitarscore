# Third-Party Dependencies

This file documents all third-party assets used in the GuitarScore project.

## Fonts

| Path | Title | Author | Source | License |
|------|-------|--------|--------|---------|
| `assets/fonts/bravura/` (`Bravura.otf`, `bravura_metadata.json`) | Bravura 1.482, SMuFL music font and its metadata | Steinberg Media Technologies | https://github.com/steinbergmedia/bravura, commit `37b194378b710cc40e406ab6c4b07608bb9548ae` (`redist/`) | SIL OFL 1.1 (`assets/fonts/bravura/OFL.txt`) |
| `assets/fonts/petaluma/` (`Petaluma.otf`, `petaluma_metadata.json`) | Petaluma, handwritten SMuFL music font and its metadata (desktop builds) | Steinberg Media Technologies | https://github.com/steinbergmedia/petaluma | SIL OFL 1.1 (`assets/fonts/petaluma/OFL.txt`) |
| `assets/fonts/leland/` (`Leland.otf`, `leland_metadata.json`) | Leland 1.0, MuseScore's engraved SMuFL music font and its metadata (desktop builds) | MuseScore Limited | https://github.com/MuseScore/lelandFont | SIL OFL 1.1 (`assets/fonts/leland/LICENSE.txt`) |
| `assets/fonts/noto-sans/` (`NotoSans-Regular.ttf`, `NotoSans-Bold.ttf`) | Noto Sans, text font for fret numbers and titles | The Noto Project Authors | https://github.com/notofonts/notofonts.github.io, commit `e2ec4a11da38a23b1ecebfcb233833a153ecb841` (`fonts/NotoSans/googlefonts/ttf/`) | SIL OFL 1.1 (`assets/fonts/noto-sans/OFL.txt`) |

## Sound Libraries

| Path | Title | Author | Source | License |
|------|-------|--------|--------|---------|
| `assets/soundfonts/FluidR3-LICENSE.txt` (the `.sf2` itself is bundled into release archives, not the repo) | FluidR3 GM SoundFont (`FluidR3_GM.sf2`) | Frank Wen, Toby Smithe | Debian/Ubuntu `fluid-soundfont-gm` 3.1 (originally MuseScore's fluid-soundfont), kept in [guitarscore-sounds](https://github.com/Gerrit91/guitarscore-sounds) | MIT (`assets/soundfonts/FluidR3-LICENSE.txt`) |

| `assets/soundfonts/GeneralUser-GS-LICENSE.txt` (the `.sf2` is downloaded, checked, its samples compressed to Ogg Vorbis and the result copied into the browser build, not the repo) | GeneralUser GS 2.0.3 SoundFont (`GeneralUser-GS-2.0.3.sf2`) | S. Christian Collins | [mrbumpy409/GeneralUser-GS](https://github.com/mrbumpy409/GeneralUser-GS) at `9704918` | GeneralUser GS License v2.0 (`assets/soundfonts/GeneralUser-GS-LICENSE.txt`; not SPDX; allows use and redistribution) |
| `assets/drum-kits/MuldjordKit*` | MuldjordKit (recorded drum kit). "Drum samples provided by DrumGizmo.org". Changed: a part of its hits, mixed to stereo, trimmed, evened in level and compressed to Ogg Vorbis | Lars Muldjord, DrumGizmo; mapped by kinwie | [DrumGizmo](https://drumgizmo.org/wiki/doku.php?id=kits:muldjordkit), from [sfzinstruments/DrumGizmo.MuldjordKit](https://github.com/sfzinstruments/DrumGizmo.MuldjordKit) | CC BY 4.0 (`assets/drum-kits/MuldjordKit-LICENSE.txt`) |
| `assets/drum-kits/VirtuosityDrums*` | Virtuosity Drums (recorded drum kit). Changed in the same way | Versilian Studios, Karoryfer Samples | [Virtuosity Drums](https://www.kvraudio.com/product/virtuosity-drums-by-versilian-studios/details) | CC0 1.0 (`assets/drum-kits/VirtuosityDrums-LICENSE.txt`) |

## Derived Code

| Path | Title | Author | Source | License |
|------|-------|--------|--------|---------|
| `vendor/rustysynth/` | RustySynth 1.3.8 (SoundFont synthesizer), forked: each MIDI channel rendered apart, no `unsafe`; see `vendor/rustysynth/FORK.md` | Nobuaki Tanaka | https://github.com/sinshu/rustysynth, crates.io release 1.3.8 | MIT (`vendor/rustysynth/LICENSE.txt`) |
| `crates/gscore-gp/` | Code derived from guitarpro 0.4.4 (Guitar Pro reader/writer), see `docs/guitarpro.md` | slundi | https://github.com/slundi/guitarpro, commit `b62be7c5e4bedb0c6eb283ac40aa8371adab5c2a` | MIT (`crates/gscore-gp/LICENSE-guitarpro`) |
| `crates/gscore-gtk/src/` | The GLArea drawing loop, the GTK→egui input tables and the EGL loader are adapted from gtk-egui-area 0.3.0 (egui 0.37, EGL instead of epoxy, this app's input and window commands) | ilya-zlobintsev | https://github.com/ilya-zlobintsev/gtk-egui-area, crates.io 0.3.0 | MIT |

## Tools and Libraries

| Name | Version | License | Description |
|------|---------|---------|-------------|
| clap (with `derive`) | 4.6.7 | MIT OR Apache-2.0 | Argument parsing and help for `gscore-cli` (only that crate) |
| serde_json | 1.0 | MIT OR Apache-2.0 | Reading the SMuFL font metadata in `gscore-layout` |
| eframe, egui (wgpu renderer; `wayland`, `x11`, `accesskit`) | 0.37.0 | MIT OR Apache-2.0 | Desktop app window, widgets and rendering (only `gscore-app`) |
| gtk4, gdk4, gdk4-x11 | 0.11.5 | MIT | GTK 4 window, GLArea and the X11 surface id (Linux only; only `gscore-gtk`) |
| webkit6 (with javascriptcore6, soup3) | 0.6.1 | MIT | WebKitGTK 6.0 bindings: the YouTube view laid over the egui Video window (Linux only; only `gscore-gtk`) |
| WebKitGTK 6.0 (system, dynamically linked) | 2.40 or newer | LGPL-2.1-or-later (WebKit's own source licences; not bundled) | The system web view the video plays in on Linux. The app uses the distribution's copy and does not ship it; H.264 needs GStreamer's `gst-libav`. |
| wry (with `dpi`, `http`, `raw-window-handle`) | 0.58.2 | MIT OR Apache-2.0 | The Windows/macOS system web view as a child of the eframe window: WebView2 and WKWebView wrappers for the video (only `gscore-app`, only those platforms). Linux does not use it (its backend is WebKitGTK 4.1/GTK 3). |
| WebView2 Runtime (system, Windows) | Evergreen | Microsoft's redistributable terms (not bundled) | The system web view the video plays in on Windows. Current Windows 10/11 ship it; without it the app keeps running without video and says so. |
| WKWebView (system, macOS) | system | Apple system framework (not bundled) | The system web view the video plays in on macOS. |
| egui_glow | 0.37.0 | MIT OR Apache-2.0 | Drawing egui with OpenGL into the GLArea (only `gscore-gtk`) |
| libloading | 0.8 | ISC | Loading `libgscore_gtk.so` and `libEGL.so.1` (the approved unsafe exceptions; `gscore-gtk`, `gscore-gtk-loader`, `gscore-plugin`) |
| raw-window-handle | 0.6.2 | MIT OR Apache-2.0 | The file dialogs' parent window (already in the lock file through winit) |
| midir | 0.11.1 | MIT | MIDI output (ALSA sequencer via the system's libasound on Linux; only `gscore-audio`) |
| rfd | 0.17.2 | MIT | Native file dialogs; XDG desktop portal on Linux (only `gscore-app`) |
| egui_kittest (dev) | 0.37.0 | MIT OR Apache-2.0 | Headless UI tests and offscreen snapshots of the app |
| png (browser) | 0.18.1 | MIT OR Apache-2.0 | Reading the app icon for Help › About in the browser (already in the lock file) |
| image (dev, `png`) | 0.25.10 | MIT OR Apache-2.0 | Saving the snapshot example's PNG (already used by egui_kittest) |
| pdf-writer | 0.15.0 | MIT OR Apache-2.0 | Writing PDF files for the PDF export (Typst project; only `gscore-layout`) |
| subsetter (without default features) | 0.2.6 | MIT OR Apache-2.0 | Embedding only the used glyphs of the fonts in PDFs (Typst project; only `gscore-layout`) |
| miniz_oxide (deflate) | 0.8.9 | MIT OR Apache-2.0 OR Zlib | Compressing GuitarScore's state block in a song's notes (pure Rust, works in the browser; only `gscore-app`) |
| crc32fast | 1.5.3 | MIT OR Apache-2.0 | CRC-32 of that block, so a damaged or edited line is noticed and never half-applied (only `gscore-app`) |
| cpal's `pulseaudio` feature: pulseaudio (with futures, mio, enum-primitive-derive) | 0.3.2 | MIT | Linux only: lists the real audio outputs (PulseAudio, or PipeWire's PulseAudio server) for Settings › Audio I/O and plays through the chosen one; a pure-Rust protocol client, no C library (only `gscore-audio`; maintainer approval 2026-11-26) |
| lewton (with ogg, byteorder, tinyvec) | 0.10.2 | MIT OR Apache-2.0 | Decoding the Ogg Vorbis samples of SF3 SoundFonts, the browser build's compressed font (pure Rust; only `gscore-audio`) |
| craft-audio (with craft-media, craft-xml; feature `decode`) | 0.1.0, git commit `092a2c6b` of github.com/storytold/craft-libs | MIT OR Apache-2.0 | Decoding a recording to play along with (M27): WAV, AIFF, MP3, AAC/M4A, ALAC, Opus natively; the audio export's FLAC, MP3, Ogg Vorbis and M4A (AAC) encoders (pure Rust, no `unsafe`; native only, only `gscore-audio`; maintainer approval 2026-12-02) |
| craft-markdown (with craft-flow, craft-html, craft-wordmodel, craft-math) | 0.1.0, git commit `092a2c6b` of github.com/storytold/craft-libs | MIT OR Apache-2.0 | Reading a release's Markdown notes for the update window (headings, lists, emphasis, code, links); suggested by the maintainer 2026-12-10 |
| minisign-verify | 0.3.2 | MIT | Checking the release signature (`SHA256SUMS.minisig`) before the app installs an update (`gscore-update`; no dependencies of its own) |
| minisign | 0.11.0 | MIT | Making the release key and signing a release's `SHA256SUMS` (`cargo xtask release-key`, `cargo xtask sign`; xtask and gscore-update's tests only, not in the app) |
| symphonia (core, common, metadata, FLAC, MP3, AAC, ALAC, ADPCM, PCM, Vorbis, CAF/MP4/MKV/Ogg/RIFF formats; through craft-audio) | 0.6.1 | **MPL-2.0** (file-level copyleft; used unmodified) | craft-audio's decoder for Ogg Vorbis and FLAC until it has native ones (maintainer approval 2026-12-02) |
| clack-host, clack-extensions (with clack-common, clap-sys, libloading) | 0.2.0 (libloading 0.8) | MIT OR Apache-2.0 (libloading: ISC) | Hosting CLAP plugins: safe wrappers around the CLAP C API, loading `.clap` libraries (desktop builds; only `gscore-plugin`, the one crate allowed `unsafe`; maintainer approval 2026-11-26, `docs/milestones/m24-design-plugin-hosting.md`) |
| vst3 (with com-scrape-types) | 0.3.0 | MIT OR Apache-2.0 | The VST3 interface bindings; the hosting code is GuitarScore's (only `gscore-plugin`) |
| x11rb | 0.13.2 | MIT OR Apache-2.0 | Linux only: the X11 windows VST3 editors are embedded in, and keeping plugin editors above the app (only `gscore-plugin`; already used through winit) |
| windows-sys | 0.61.2 | MIT OR Apache-2.0 | Windows only: the Win32 windows VST3 editors are embedded in, and the plugin host process's message loop (only `gscore-plugin`; already used through winit) |
| objc2, objc2-foundation, objc2-app-kit | 0.6.5, 0.3.2 | MIT (objc2); Zlib OR Apache-2.0 OR MIT (the frameworks) | macOS only: the Cocoa windows VST3 editors are embedded in, and the plugin host process's event loop (only `gscore-plugin`; already used through winit) |
| clack-plugin (dev) | 0.2.0 | MIT OR Apache-2.0 | Building GuitarScore's test plugin for the plugin tests (never shipped) |

> Add new entries when adding third-party assets or dependencies to the project.