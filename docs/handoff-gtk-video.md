# Handoff: desktop video through GTK 4 + WebKitGTK (closed 2026-12-06)

Branch `m27-gtk-video`, off `m27-browser-recording` (536abcae: the bundled Chromium was
removed, YouTube is browser-only, the desktop drops video links on open).

## Status (2026-12-06)

The Linux desktop route is built and on branch `m27-gtk-video`:

- [x] `gscore-gtk` cdylib (GTK 4 + WebKitGTK 6.0), loaded at start; a missing host falls
  back to eframe with a log line. The loader refuses a host built for another commit.
- [x] Input GTK → egui: keys, IME (a capture-phase legacy controller feeds the IM without
  swallowing keys), pointer/motion/drag, scroll, pinch (per-frame scale), modifiers,
  numpad, logical keys on QWERTY/QWERTZ/AZERTY, clipboard, file drops, focus, scale factor
  and redraw timing. Window commands: Close, CancelClose, Title, Fullscreen, Minimized,
  Maximized, Visible, Focus, StartDrag.
- [x] The Video window's player is the WebKit view on Linux; the eframe fallback has none
  and says so. The view hides behind Settings and the other app windows/dialogs.
- [x] Sync only to real audio; a YouTube video is one offset over the recording. The video
  docks at the right of the grid with one control row under the picture. While the score is
  not playing (stopped or paused) the video is free to search; frame-step, then **Sync Video
  Here** at the score's bar. Pinning sets the offset and leaves the frame exactly there;
  playing the score drives the video. Fake-player tests cover the search, the pin, and the
  dock.
- [x] CI/release: the GTK host is built beside the app (`cargo gui` /
  `cargo xtask gtk`); packaging needs `libgtk-4-dev` and `libwebkitgtk-6.0-dev` (Ubuntu
  24.04 has them). H.264 comes from GStreamer's `gst-libav`.
- [x] The 68 pending snapshots were regenerated (menu bar padding, strip hide button,
  disabled-toggle look, the new grouped-source sync strip) and `cargo xtask ci` is green.
  The strip snapshot now closes the audio-error notification and uses a fixed recording
  path, so it no longer drifts between runs.
- [x] `cargo xtask web --smoke` is green (browser build and worklet).
- [x] Windows and macOS video (2026-12-06): `wry` over the system WebView2/WKWebView as a
  child of eframe's window, the shared page and `VideoPlayer` trait, physical-pixel
  placement; cross-clippy green for both platforms.
- [ ] Real Windows/macOS runs (owner): feel, a missing WebView2, pin/75 %, save/reopen.
- [ ] Owner's ear/eye: the Video window's feel against Firefox, frame precision while
  pinning, plugin editors under XWayland. Owner-only.
- [ ] Windows cross clippy: not run on this machine (no rustup/Windows target installed;
  cmake is present). Rerun before the Windows handover; Windows/macOS system-web-view
  players (WebView2/WKWebView) are still to be built.
- [ ] Idea, not decided: automatic sync of a video from a recording (one offset from an
  automatic audio sync) in the browser build too.

## Why this route

- Bundled Chromium (CEF) failed: no H.264 in distributable builds (many videos only 360p)
  and off-screen drawing without the GPU (20–27 frames a second). Removed.
- wry/WebKitGTK 4.1 failed: needs a WebKit version many systems lack (the owner's has 6.0).
- WebKitGTK 6.0 is required by `gnome-shell`, so every current GNOME desktop has it; H.264
  comes from GStreamer's `gst-libav` (present on the owner's system, not everywhere).
- A GTK 4 widget cannot sit in a foreign window and Wayland cannot place windows, so the
  idea is: the whole app window is GTK 4, egui draws into a `GtkGLArea`, and the WebKit
  view sits in a `GtkOverlay` above it, moved every frame to egui's Video window.

## Prototype (removed 2026-12-06; was `prototypes/gtk-video`)

- `cargo run --release -- [VIDEO_ID]` (Big Buck Bunny without one). Owner: run it and
  compare the feel with Firefox; move/resize the Video window, Play/Pause/Back 5 s.
- OpenGL through `eglGetProcAddress` (the `epoxy` crate does not build: yanked dep).
- Checked headless (mutter `--headless --virtual-monitor`, in `dbus-run-session`;
  `GSCORE_PROTO_SHOT=OUT.png:SECONDS` saves the window, muted): egui at 60 frames a
  second, YouTube playing, every quality up to 2160p offered; Auto picks 480p at 640x360
  as any browser. The video sits exactly in the egui window.
- Owner tried it 2026-12-05: "very fluent and quality is good". Keys/IME are minimal.

## Owner's decisions (2026-12-05)

- **Go ahead:** native desktop video through GTK 4 + WebKitGTK (Linux first).
- **Sync only to real audio.** A song is synced to a recording (local file or GP8 backing
  track, synced automatically or by hand on its waveform). A YouTube video is an *optional
  layer over that sync*: linked beside the recording, it plays at the recording's sync
  points shifted by one offset (the video's time = the recording's time + offset), set by
  pinning one moment. No sync points made against a video alone any more: the video-only
  link with hand-made points (strip spot, frame steps on the video timeline) goes, in the
  browser version too. Plan it with the owner before removing that code (what happens to
  songs that already carry video-only points, the share link without a recording file).
- Answered the same day:
  - **No old songs:** the video feature was never released, so the video-only sync code
    can simply go (no migration).
  - **Share links:** the sync points travel as Guitar Pro 8 sync points in the GP XML (as
    a GP8 backing track's do, `media_gp8.rs`); the video's id and offset ride along in the
    app's state in the notes field, like our settings (`song_state`), and are read again.
  - **Unsafe code in the GTK crate: allowed** (a second exception beside `gscore-plugin`;
    when the library does not load, the app falls back to today's eframe window).
  - **Windows and macOS get video too,** through their system web views (WebView2,
    WKWebView), placed over the Video window like WebKitGTK on Linux.

## Existing crate: gtk-egui-area

`gtk-egui-area` 0.3.0 (MIT, github.com/ilya-zlobintsev/gtk-egui-area, updated 2026-04-01)
is an egui widget for GTK 4: the GLArea drawing and GTK→egui input the prototype does by
hand. Not usable as is: egui 0.34 (we use 0.37) and the `epoxy` crate, which no longer
builds (a yanked dependency). Proposed first step of the real build: update it to egui
0.37 with an EGL loader (as the prototype) and offer that upstream (the owner opens the
pull request; we do no GitHub interaction); meanwhile a credited copy, or its input
translation as the reference for our own layer.

## If the owner wants it (about a week, measured against eframe's use in the app)

1. Crate `gscore-gtk` (cdylib, `gtk4` 0.11 + `webkit6` 0.6), loaded at start; when GTK 4 or
   WebKitGTK is missing the app runs in eframe's window as today, without video. Needs an
   unsafe-code exception (EGL loader, dlopen): ask the owner.
2. Input GTK → egui: keys (table), text/IME (`GtkIMContext`), pointer, scroll, modifiers;
   window commands the app sends (Close, CancelClose, Fullscreen, Minimized, Maximized,
   Visible, Focus, Title, StartDrag for our title bar); clipboard; file drops; scale factor;
   redraw timing (`request_repaint_after`).
3. The Video window's player on the desktop becomes the WebKit view (`media_video.rs`
   desktop `player` stand-in today); `files::without_video` goes away on Linux.
4. CI/release: `libgtk-4-dev`, `libwebkitgtk-6.0-dev` (Ubuntu 24.04 on; check runners).
5. Open question: plugin editors are kept on top via the X11 window id (x11rb). A GTK 4
   window on Wayland has none; under XWayland (`GDK_BACKEND=x11`) it has one.

## Plugins and GTK (owner's question)

GTK does not make plugin editors easier: Linux VST3/CLAP editors want an X11 parent window
(CLAP's Wayland GUI is rarely implemented). Embedding them in our window works only on X11
or XWayland, with winit as with GTK (reparent the editor's window into ours at a rect);
GTK 4 has no X11 embedding widget (GtkSocket is gone). Windows/macOS embed native child
windows either way.

## Remaining after this branch (2026-12-06)

The Linux implementation is closed; what is left is owner-only or postponed work, not a
code task on this branch:

- **Owner's live checks.** Feel against Firefox, frame precision while pinning, the
  Wayland/X11 paths, a real song at 75 % speed, save/reopen, a share link without the
  recording, and plugin editors under XWayland.
- **Windows/macOS real-machine checks.** The video is implemented there (2026-12-06):
  `wry` over WebView2/WKWebView in `crates/gscore-app/src/app/webview_video.rs`, with the
  page shared with the GTK host. Cross-clippy for `x86_64-pc-windows-msvc`,
  `aarch64-apple-darwin` and `x86_64-apple-darwin` is green locally; a real Windows and
  macOS run (feel, WebView2 missing, pin/75 %, save/reopen) is still the owner's. Watch the
  macOS custom-scheme origin: if YouTube refuses it (error 153), the page says so; the
  fallback is a loopback HTTP origin or the direct embed with a `Referer` header.
- **Wayland plugin editors** still float (no X11 window id); `GDK_BACKEND=x11` gives the
  old parity. Native Wayland stays the default.
- **IME edge cases** (dead keys, composition around focus changes) are covered by the
  input table and the capture-phase controller, but only a live test on the owner's
  layouts confirms them.
- **A local-page headless video screenshot** was not added (it would need a test song with
  a local video); the headless start and the unit tests stand in for it.

Packaging and CI are done: the workflows install `libgtk-4-dev`/`libwebkitgtk-6.0-dev`,
build `gscore-gtk`, ship `libgscore_gtk.so` in the tarball and AppImage, and fail the
AppImage build if a GTK/WebKit library is bundled instead of coming from the host.

## Still open on the old branch

Everything from that list is either done above, covered by tests, or owner-only. The
browser's Share Link window and its video sync are tested headlessly (`cargo xtask web
--smoke`); the owner's manual try is still worthwhile. Nothing here needs code on this
branch.
