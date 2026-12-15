# Implementation plan: native desktop video (GTK 4 + WebKitGTK)

Status: implemented 2026-12-06 (Linux in phases 0-6; Windows/macOS in phase 7). Branch:
`m27-gtk-video`, off `m27-browser-recording` (536abcae). The background, the route and the
owner's decisions are in [`m27-handoff-gtk-video.md`](m27-handoff-gtk-video.md); this file is the
work breakdown. What is left is owner-only live checks on the real machines (feel,
Wayland/X11, the AppImage, Windows/macOS) or deliberately optional (the eframe feature
split).

## 1. Goal and definition of done

**Goal:** on Linux, a song can play along with a linked YouTube video in the app's own window,
with the video laid over egui's Video window as in the browser, while the app keeps today's
eframe window when GTK 4 or WebKitGTK 6.0 is not usable. Windows and macOS use their
system web views (WebView2, WKWebView) over the eframe window (phase 7).

**Done when:**

- The owner opens a band song with its recording, links a video, pins one offset, switches
  between hearing the video, the recording and the song's tracks, and the video stays with the
  recording at 100 % and 75 % speed, including after a seek, a loop and a resize/move of the
  Video window.
- The app feels fluent (comparable to Firefox) and the video offers the qualities YouTube
  offers, including H.264 where GStreamer's `gst-libav` is installed.
- Editing, playback, save/reopen, recovery, file dialogs, clipboard, drops, window buttons and
  keyboard entry still work in the GTK window.
- A missing GTK 4/WebKitGTK falls back to today's eframe window; a song that carries a video
  opens with its recording and sync intact and a notice that the video needs WebKitGTK.
- A share link carries the saved sync points as GP8 `SyncPoint` automations in the GP XML and
  the video's id and offset in the notes block; a recipient without the recording hears the
  video and plays the video from those points.
- `cargo xtask ci` is green, the Linux release contains the GTK library, and the AppImage
  starts with video on the owner's GNOME machine.

## 2. What changes, in one picture

```
                       +-------------------------------------------+
guitarscore (binary)   | gscore-app: GuitarScoreApp, commands,     |
  |                    | settings, session, playback, layout ...   |
  | tries the loader   +-------------------------------------------+
  |  (Linux only)                       ^
  v                                     | same app code
gscore-gtk-loader (unsafe dlopen)       |
  |                                     |
  v                                     |
libgscore_gtk.so (GTK 4 + WebKitGTK) ---+
  - GtkApplicationWindow (no decorations, own title bar)
  - GtkOverlay
      - GtkGLArea: egui_glow painter, GTK input -> egui
      - WebKitGTK WebView: the Video window's picture
  - window commands, clipboard, drops, dialogs parent, scale, close

fallback: eframe/winit window as today (no video on Linux)
```

On Windows/macOS the shell stays eframe/winit, with the system web view as a child of it
(see phase 7 at the end).

## 3. Decisions and open questions

### Taken (handoff, 2026-12-05)

- Sync only to real audio: a recording (local file or GP8 backing track) is the sync source. A
  video is an optional layer beside it: `video_time = recording_time + offset`, one offset set
  by pinning one moment. No sync points against a video alone.
- The video-only sync code goes (browser included); no migration because the feature was never
  released.
- Share links: sync points travel as GP8 sync points in the GP XML; the video id and offset
  travel in the app's state in the notes field.
- `unsafe` is allowed in the GTK crate; the app falls back to eframe when the library does not
  load.
- Windows and macOS get video through their system web views too (added 2026-12-06, phase 7):
  `wry` over WebView2/WKWebView as a child of the eframe window. Linux keeps the GTK 4 +
  WebKitGTK 6.0 host, because wry's Linux backend is WebKitGTK 4.1 on GTK 3 (the version the
  prototype rejected).
- Do not offer the `gtk-egui-area` update upstream for now. Use its code as a template and
  attribute it; the upstream PR can happen once the feature works.

### This plan decides (confirm if you disagree)

1. **Video sound is an option, and it is the point of a share link.** `MediaState` carries the
   audible source (an `AudioSource`: `Auto`, `Recording`, `Both`, `Video`, `VideoSong`,
   `Song`, `Silent` — the owner added the combinations and the mute state on 2026-12-06), and
   the strip/Video window offers the switch. `Auto` means: the video when a video is linked, else
   the recording when one is available, else the song's tracks. Linking a video therefore
   makes its sound audible by default, and a recipient of a share link can play the video's
   audio with the sync points without owning the recording the points were made against.
   Choosing `Recording` mutes the video and plays the local/embedded recording; choosing `Song`
   mutes both and plays the synthesized tracks. If the chosen source is unavailable (the
   recording is missing, the video failed), fall back to the next one with a notice, never to
   silence. The existing `muted` flag still reads as "song" for older songs.
2. **The video's own controls do not drive the score.** Play/Pause/seek always come from the
   app; when the video is playing, it is corrected to the recording's time. YouTube's controls
   stay visible for quality/fullscreen, but using them while the app plays is corrected on the
   next drift check. The Video window's own toolbar, if any, sends playback commands, not
   player commands.
3. **Pin UI.** The video docks at the right of the grid panel with one row below the
   picture (back ten seconds, previous frame, Play/Pause, next frame, forward ten seconds,
   **Sync Video Here**, the offset, **Float the video**); the strip is audio-only. The
   split's vertical border drags the pane's width, and the floating window can dock again.
   `Sync Video Here` sets `offset = video_time - recording_time` at the score's place
   (playback time, or the cursor while stopped), as one undo step, and leaves the video
   exactly on its frame. While the score is not playing the video is free to search; when
   it plays the video follows, and when the song ends the video stops too. The link dialog
   also shows the offset and offers "Use current" and "Reset to 0"; typed times are
   optional convenience.
4. **The GTK library is loaded through a tiny `gscore-gtk-loader` crate.** `libloading` is
   unsafe; the loader is a separate crate so `gscore-app` stays clean. The owner approved the
   unsafe exception for the GTK integration on 2026-12-05 (`gscore-gtk` for the EGL loader and
   raw-handle conversions, plus the loader); the eframe fallback is the safety net. No process
   alternative is needed.
5. **Use the prototype's own GTK area, not a patched `gtk-egui-area` dependency.** Take its
   EGL loader, GLArea render loop and input table as the template, fix its panics and egui
   0.34 assumptions, and keep the code in `gscore-gtk`. Add a `THIRD_PARTY.md` row for any code
   copied from it (MIT, ilya-zlobintsev).
6. **Keep the video link when no player exists.** Do not drop it on open. A song opened where
   GTK/WebKit is missing keeps the link, shows a notice, and plays the recording. This replaces
   `files::without_video` and avoids silent data loss.
7. **Windows/macOS use `wry` over the system web views**, scoped to those platforms only
   (2026-12-06). Linux keeps `gscore-gtk`: wry's Linux backend is WebKitGTK 4.1 on GTK 3,
   which the prototype rejected. The shared page and the one-way sync are the same on all
   three hosts.
8. **Command lines use clap** (owner request, 2026-12-05): the app's `guitarscore [FILE]
   [--control …]` (`startup::CliArgs`), `gscore-cli` (already), and `cargo xtask`. The
   app's `--control song.gp` keeps treating a non-address as the file.

### Answered during the work

- Pin and frame nudging: the video pane has frame-back/forward and the offset stays typable
  in the link dialog. A frame is searched whenever the score is not playing (no separate
  Decouple toggle); **Sync Video Here** pins it and leaves it there. Decided and built
  2026-12-06.
- Wayland: native Wayland stays the default; plugin editors float there (no X11 window id),
  and `GDK_BACKEND=x11` gives the old parity when needed. Documented in
  `docs/development.md`.

## 4. Work phases

Each phase keeps the tree building. Phases 1 and 2 can be done in parallel by two agents with
separate `CARGO_TARGET_DIR`s; phase 3 depends on phase 2, phase 4 on phases 1 and 3.

### Phase 0 — Status: largely done

The route, the prototype, the headless check and the owner's feel check are in the handoff;
GTK 6.0 + `gst-libav` are on the owner's machine, old video-only songs need no migration, the
share-link model is decided, and the unsafe exception for the GTK integration was approved on
2026-12-05. No more prototype or approval work is needed.

The only optional items still open are the pin-nudge and Wayland UX questions in §3; they can be
answered while phase 1/3 are in progress.

Video on Windows/macOS was added later, in phase 7.

### Phase 1 — Media model: recording + optional video

**Status: implemented 2026-12-05.** The media state, strip, share links (GP8 points + video
offset), one-way video driver, audio source switch and missing-player fallbacks are in. The
strip snapshot and the branch's pre-existing snapshots wait for the owner; the GTK player is
phase 4.

This is independent of GTK and can land first, also fixing the browser's video-only path.

#### 1a. Typed state (`crates/gscore-app/src/app/media.rs`)

- [x] Replace the `MediaSource::YouTube` variant with:
      - `MediaSource` = `Local { path, name }` or `Embedded { name }` (the recording);
      - `VideoLink { video: String, offset_micros: i64 }`;
      - `AudioSource` = `Auto` (default), `Recording`, `Video`, `Song` — what is heard while
        the media is linked; `Auto` follows the rule in §3 item 1;
      - `MediaState { source: Option<MediaSource>, video: Option<VideoLink>,
        hear: AudioSource, enabled, volume, steady, points }`. Read the old `muted` bool in a
        serde helper: `true` → `Song`, `false` → `Auto`; write only `hear` from now on.
- [x] Sanitize: video id by the existing `youtube_id`, offset within
      `-MAX_MEDIA_MICROS..=MAX_MEDIA_MICROS`, volume clamped, points as today. Unknown fields
      tolerated; a payload that does not read is no media. No migration for old `kind:"youtube"`
      payloads (they were never released); they read as no media.
- [x] Keep `lead()` and `sync_points()` unchanged: points are recording times.
- [x] Add pure helpers with unit tests:
      - `video_time(recording_micros: i64, offset: i64) -> Option<i64>` (the time in the video;
        None while it is before the video's start, i.e. a negative offset the recording has not
        reached yet);
      - `offset_for_pin(video_micros, recording_micros) -> i64`;
      - `audible_source()` (resolves `Auto` and unavailable sources; returns what to hear and
        whether the video/recording needs volume).
- [x] Update the tests: round trip, bounds, `shareable`, lead, no video-only state, the `Auto`
      resolution (video + recording → video; recording only → recording; video only → video;
      neither → song) and the fallback when the chosen source is unavailable.

#### 1b. Link/unlink and dialog (`crates/gscore-app/src/app/media_video.rs`, `bars.rs`)

- [x] The menu item "With a YouTube Video…" is shown whenever a video player exists; it is
      enabled only with a recording linked. Without a recording, the dialog says a recording is
      linked first (or the item is disabled with that tooltip).
      **Status:** done for the browser and, since phase 4, the desktop (`video.available()`).
- [x] The link dialog asks for the URL and shows the offset (seconds, or 0), with
      "Use current" and "Reset". It no longer asks for the song's start/end in the video;
      `MediaSource::start/end` go away with the video source.
- [x] `link_video` writes one `SetSongMedia` command; it does not create a sync point at the
      video's start.
- [x] Separate "Unlink the Video" (keep recording and points) from "Unlink the Recording"
      (remove all media). The menu chooses the right labels; the strip's name label links to the
      right action.
- [x] Show/keep the Video window (hidden toggle) even when no recording is linked (share-link
      case).

#### 1c. The video follows the recording (`media_video.rs`)

- [x] Delete the old two-way coupling in `follow_video`: `holds`, `start_at`, `spot_running`,
      `plays_in_place`, `settle`, score-vs-video drift seeks, the ad/buffering pause. Keep only
      a one-way driver:
      - each frame compute the recording's time from playback (`sequence.tempo.micros_at(tick)
        - lead`), then `desired = recording + offset`;
      - on start/jump (Play, seek, loop, click), seek the video and play it;
      - on pause/stop, pause the video;
      - while playing, if the video is playing and `|status.micros - desired| > 250 ms` for more
        than ~1 s, seek it; do not fight an ad/buffering;
      - set rate and volume from the resolved `audible_source()`: the video's volume is
        `state.volume` when the video is heard, else 0; the recording's gain is `state.volume`
        when the recording is heard, else 0. The song's tracks are silent only while the video
        or the recording is actually heard;
      - poll status 10 times/s only while a video is linked and the window is shown.
- [x] The Video window shows a small "video needs WebKitGTK" message when the host has no
      player, instead of a black rectangle that does nothing.
- [x] `show_video_at`, `video_length_micros`, `set_video_length_for_test` and the strip's video
      timeline go (the strip is recording-only). The player status still gives the duration for
      the window/YouTube controls, not for a timeline.

#### 1d. The strip loses video-only sync (`media_strip.rs`)

- [x] Remove `StripView::spot`, `Action::Unsynced`, `ToggleVideo` (keep a video show/hide button
      if it is useful), `recording_spot`, `spot_tick`, `exact_play_start`'s spot branch,
      `synced_at`, the video length fallback, the video click/right-click branches, and the
      video-specific tests (`a_video_spot_is_chosen_stepped_played_from_and_pinned`,
      `play_starts_at_a_videos_chosen_spot_not_at_the_cursor`, video parts of `song_span`).
- [x] The strip shows only when `state.source` is a recording. A video-only share link shows the
      Video window and plays, without a strip; its audio control (hear video / mute / volume)
      lives in the Video window's small toolbar or the Play Along menu, so a recipient can still
      choose what they hear.
- [x] Replace the strip's "Recording / Song" pair with the audible-source switch: `Recording`,
      `Video` (shown when a video is linked), `Song`. The switch writes `hear` in one
      `SetSongMedia` command; the effective source is shown when `Auto` is in use.
- [x] Add a "Pin the Video Here" control beside the video show/hide toggle when
      `state.video.is_some()` and a recording is loaded. It uses the video's cached status and
      the current recording time; one `SetSongMedia` command.
      *(Moved 2026-12-06: the video's controls, including the pin, now live in the docked
      grid pane; the strip is audio-only.)*
- [x] Keep the frame-step keys? Only if item 2 in "Open" says yes; otherwise remove them from
      `media_marks` and the help text.
- [x] Update the strip's tooltips and the Sync Automatically disabled text (no more "YouTube
      cannot be synced automatically").

#### 1e. Playback and the audible source (`crates/gscore-app/src/playback/media.rs`,
`media_recording.rs`)

- [x] Keep sync points as the only timing source; no video clock.
- [x] Replace `set_media_video` with `set_audible_source` (or extend it) so playback knows what
      is heard: the recording clip gain, the video's volume and whether the tracks are silent
      all come from the resolved `audible_source()`. The tracks are silent only while the video
      or the recording is actually heard. If the chosen source is missing or fails (the video
      was removed, the recording file is gone), fall back to the next source and report once;
      never leave the song silent while another source is available.
- [x] `sync_recording` no longer treats a YouTube source as "no recording"; `wanted` comes only
      from `Local`/`Embedded`.
- [x] No count-in changes beyond today: a linked recording already disables it.

#### 1f. Files, share links and GP8 (`files.rs`, `media_gp8.rs`, `gscore-model`)

- [x] Delete `files::without_video` and its test; `with_song_state` becomes `as_written` only.
- [x] `media::shareable(json)` returns a state with the recording source removed (never the local
      path or embedded bytes), keeping `video`, `offset`, `hear`, `enabled/volume/steady` and
      `points`; JSON with only a recording still shares the points (and no recording). A share
      link therefore carries the YouTube URL and its sync, so a recipient hears the video's
      audio without owning the recording the points were made against.
- [x] `song_to_share` writes the points into the GP XML as GP8 `SyncPoint` automations even when
      the song has no embedded audio, for compatibility with Guitar Pro 8 and other readers.
      Add a model method (for example `Song::with_share_sync_points`) that sets
      `sync_points` without the embedded-audio guard; keep `with_embedded_sync_points` for the
      normal save. Use `media_gp8::gp8_points(song, state, 0)` for a local recording and the
      file's padding for an embedded one; test both.
- [x] Opening a share link: the notes state wins (video + offset + points). An older share with
      only GP8 points is not migrated: the owner decided the video feature was never released.
      The GP8 imported file path (`media_gp8::imported`) stays as it is for real backing tracks.
- [x] Add tests:
      - share link round trip keeps the video id/offset and the points;
      - the GP XML contains `<Type>SyncPoint</Type>` with the expected bar/frame offsets;
      - no local path or audio bytes appear in the link;
      - a shared song with no recording opens with the video and points, and hears the video by
        default;
      - a song with only a local recording opens with no video and no error.
- [x] Update `docs/play-along.md` (model, audio rule, pin, share link) and `docs/gaps.md`.

#### 1g. Browser player (`web/youtube.js`, `media_video.rs` wasm)

- [x] Keep the IFrame player and its `show/hide/call/status` API; remove the strip's video-only
      interactions from the page's UI.
- [x] The browser driver uses the same one-way rule: playback/recording drives the video with
      the offset; the video's own pause does not pause the score. Its volume follows
      `audible_source()`: the video is heard (volume = `state.volume`) by default for a
      video-only share link, and muted while the recording or the tracks are chosen.
- [x] `media_strip` in the browser no longer edits video-only points.
- [x] Test with `cargo xtask web --smoke` and by hand: a shared video-only song plays; a song
      with a recording and a video keeps the recording's timing.
      **Status:** `cargo xtask web --smoke` is green (2026-12-06); the owner's manual try is
      still worthwhile.

#### 1h. Strip UI and Sync mode (owner, 2026-12-05)

- [x] The sync strip is toggled by a waveform icon in the grid header, left of the grid's
      zoom; the strip's own close button is gone.
- [x] The grid header's icon line is centered in its full height.
- [x] Hand-set markers are red, automatic ones blue; dragging a hand-set marker pushes the
      automatic markers it crosses, and stops at another hand-set point.
- [x] Sync Automatically turns yellow after a hand-set marker changes or is created, until it
      is used.
- [x] The strip starts hidden; the grid header's waveform icon or View › Sync strip shows it,
      and the state is remembered in the settings across restarts.
- [x] The strip's top border is the drag handle (resize cursor, no extra line, like the grid
      panel's border) and its height is kept in the settings.
- [x] The strip's time reads exactly like the playback player's (`MM:SS`, same bold font and
      size).
- [x] The first control is Enable (power icon); the old link icon now switches Sync mode. An
      Unlink icon removes the recording (keeping the sync points and a linked video).
- [x] The media volume uses the grid rows' fader and a mute button; `MediaState::muted` keeps
      the level for unmuting.
- [x] In the View menu the Mixer sits under Practice view.
- [x] Sync mode (the alternative): the audio has its own cursor (arrows, waveform click,
      Play/Pause/Stop) while the score does not play or follow; clicking the grid/score moves
      only the score cursor; Add Sync Point (plus icon) or right-click Add Sync Marker Here
      adds a hand-set point at the audio time for the score cursor; leaving the mode returns
      to play-along.

**Phase 1 acceptance (2026-12-05):** `cargo test -p gscore-app --lib` has 401 passes and only
the branch's two pre-existing snapshot mismatches (`desktop_menu_question`,
`update_available`); `test_media_strip`'s snapshot changed with the new controls and waits for
the owner. Clippy, the wasm check and `cargo xtask layers` are green. `cargo xtask ci` and the
headless browser check are not run until the snapshots are approved. No GTK code involved.

### Phase 2 — Decouple the app from eframe

**Status: implemented 2026-12-05** (branch `m27-phase2`, merged). The app has inherent
`logic`/`frame`/`raw_input_hook`/`shutdown`, a public `DesktopHost`/`EframeHost`, and shared
startup/logging/shutdown. `VideoPlayer` remains for phase 4.

This is a mechanical refactor with no behavior change, and the enabler for a GTK host that
does not depend on eframe's window.

- [x] Split `impl eframe::App for GuitarScoreApp` (in `app/mod.rs`) into inherent methods:
      - `pub fn logic(&mut self, ctx: &egui::Context)` — the current `logic`;
      - `pub fn frame(&mut self, ui: &mut egui::Ui, host: &mut dyn DesktopHost)` — the current
        `ui`, with the two `frame` uses replaced by `host`;
      - `pub fn raw_input_hook(&mut self, ctx, raw_input)`;
      - `pub fn shutdown(&mut self)` (rename/wrap `finish_exit`).
      `impl eframe::App` becomes a thin adapter that builds an `EframeHost` and calls these.
- [x] Define `DesktopHost` (in `gscore-app`, public because `gscore-gtk` implements it):
      - `fn native_window_id(&self) -> Option<u64>`;
      - `fn show_file_dialogs(&mut self, tasks: &mut Tasks)` (make the needed `Tasks` method
        public or add a narrow wrapper);
      - optionally `fn video_player(&mut self) -> Option<&mut dyn VideoPlayer>`.
      `EframeHost` implements it with `eframe::Frame`; the GTK host with its window.
- [x] Move the native window handle detection into the host (the app keeps the `u64`).
- [x] Define a public `VideoPlayer` trait + `VideoStatus` in `gscore-app`; move the wasm player
      behind it. `VideoView` holds `Option<Box<dyn VideoPlayer>>`; `set_video_player` is called
      by the host at startup. The eframe fallback on Linux sets none; the browser sets its
      player; GTK sets the WebKit player.
      **Status:** done with phase 4 (`crates/gscore-app/src/app/video_player.rs`).
- [x] Extract startup from `main.rs` into `gscore-app` so both the eframe binary and the GTK
      library can use it:
      - `startup::parse_command_line` (moved `CommandLine` and its tests);
      - `startup::Startup` (`new`, `settings`, `build(ctx)`): settings, keymap, recovery,
        audio/SoundFont/MIDI, desktop entry, file association, automation attach, notices;
      - `startup::shutdown(automation_connection)` for the plugin hosts/automation
        connection/settings flush, beside `GuitarScoreApp::shutdown`.
      Move `logging` out of `main.rs` into the library (`pub mod logging`).
      *(Implemented 2026-12-05 as `startup.rs`; the public names are `Startup`,
      `parse_command_line`, `install_logging`, `attach_logging`, `load_settings`, `shutdown`.)*
- [ ] Optional, if the library size matters: make `eframe` an optional feature of
      `gscore-app` (default on) so `gscore-gtk` can depend on `gscore-app` without winit/wgpu.
      This needs `about.rs`'s `eframe::icon_data` replaced (a tiny PNG decoder or no icon in the
      GTK build). Do this only after the GTK path works; not required for correctness.
      **Status:** not done; optional.
- [x] Keep `cargo xtask web` working (`web.rs` uses `eframe::WebRunner`, `cc.egui_ctx`).
- [x] Add a fake `DesktopHost` in tests to exercise `frame` without eframe; keep the kittest
      snapshots using the eframe adapter.

**Phase 2 acceptance (2026-12-05, after 1h):** 401 lib tests pass; only the branch's two pre-existing
snapshot mismatches remain. The eframe app behaves as before; clippy, the wasm check and
`cargo xtask layers` are green.

### Cross-cutting: command lines (clap)

- [x] The app (`guitarscore [FILE] [--control …]`) uses clap: `startup::CliArgs`,
      `parse_command_line_or_exit` (commit 9ac7e29f).
- [x] `gscore-cli` already used clap.
- [x] `cargo xtask` uses clap (merged 05409669; fully clap: layers, ci, bench, corpus,
      mac-app, web; `tones` passes through to its own parser).
- [x] `tone_tool` (cargo xtask tones) and `examples/snapshot.rs` use clap (merged
      1c91de1a). The only remaining hand check is the hidden plugin-host flag in
      `main.rs`, which is not a user command line.

### Phase 3 — `gscore-gtk`: window, rendering and input

**Status: implemented 2026-12-05** (merged from branch `m27-gtk-crate`). The Linux app starts
in a GTK 4 window through `libgscore_gtk.so` and keeps eframe as the fallback. In place:
`gscore-gtk` (cdylib, Linux-only dependencies, layer 6) and `gscore-gtk-loader` (layer 1);
the binary tries the loader before eframe and falls back on `GSCORE_NO_GTK=1`, a missing
library, or GTK 4 being unable to open a display (`gscore_gtk_run` returns 78). The GTK host
draws the app with `egui_glow` in a `GtkGLArea` (EGL through `libEGL.so.1`, no epoxy),
translates keys/text/IME/pointer/wheel/pinch/clipboard/drops/cursor and the scale factor,
applies the window commands (Close/CancelClose, Title, Fullscreen, Minimized, Maximized,
Visible, Focus, StartDrag, BeginResize), fills `ViewportInfo`, gives plugin editors the X11
window id and the dialogs the GTK window as parent, and runs the shared startup and
shutdown. Headless check without a desktop window:
`cargo xtask gtk --headless --shot OUT.png:SECONDS` (a private `dbus-run-session` +
`mutter --headless --virtual-monitor 1280x800`, `GDK_BACKEND=wayland`). Every input event
asks the GL area for a frame (`Input::push` → `queue_render`): without that, a key press
waited for egui's next scheduled repaint (or did nothing while idle). Unit tests cover the
key/physical-key tables, that wakeup and the loader; `cargo test -p gscore-app --lib` keeps
only the branch's two known snapshot mismatches. Still open: the owner's live check of
keys, IME, clipboard, drag/resize and file dialogs (also on X11), the no-position policy
(GTK 4 exposes no toplevel position for `ViewportInfo`), and WebKit video (phase 4).

#### 3a. Crate and loading

- [x] Add `crates/gscore-gtk` (layer 6, cdylib) and `crates/gscore-gtk-loader` (layer 0 or 1,
      tiny safe wrapper over `libloading`). Register both in `xtask/src/layers.rs`:
      - `gscore-gtk` may depend on `gscore-app`, `gtk4`, `webkit6`, `gdk4`/`gdk4-x11`, `egui`,
        `egui_glow`, `libloading` (or the loader), `raw-window-handle`;
      - allow `gscore-gtk` in the GUI rules, and extend `unsafe_check` to the approved GTK
        exception crates/files (`gscore-gtk`, `gscore-gtk-loader`).
- [x] `gscore-gtk` Cargo:
      - Linux-only GTK/WebKit dependencies (`[target.'cfg(target_os = "linux")'.dependencies]`)
        so Windows/macOS workspace builds stay GTK-free;
      - `gtk4 = "0.11"`, feature `v4_12` (match Ubuntu 24.04/GNOME);
      - `webkit6 = "0.6"`, `gdk4-x11` matching `gtk4`;
      - `egui = "0.37"`, `egui_glow = "0.37"`, `libloading = "0.8"`;
      - copy the workspace lints with `unsafe_code = "deny"` and
        `undocumented_unsafe_blocks = "deny"`, as `gscore-plugin` does.
- [x] Export a C ABI entry point:
      ```
      #[unsafe(no_mangle)]
      pub extern "C" fn gscore_gtk_run(argc: c_int, argv: *const *const c_char) -> c_int
      ```
      It parses the same command line through `gscore-app`'s startup, initializes GTK, runs the
      app, and returns 0 (done), 78 (configuration: fall back to eframe) or 1 (real failure).
      Guard it with `catch_unwind`; a panic is logged and returns a failure, never unwinds
      across FFI.
- [x] The loader checks `GSCORE_NO_GTK=1`, then `GSCORE_GTK_LIB`, then
      `libgscore_gtk.so` beside `current_exe()` (development target dir, release tarball,
      AppImage). If the library is missing it returns "not available" without calling it; a
      missing GTK/WebKit `DT_NEEDED` makes `dlopen` fail, which is the fallback. Only Linux.
- [x] `main.rs`: before the eframe setup, ask the loader. If available and `run` returns 0, exit
      with that code; if 78, continue with eframe. Keep `GSCORE_NO_GTK=1` for tests. Install the
      panic hook/logging exactly once (move to the library helper).
- [x] Add `cargo xtask gtk [--shot FILE:SECONDS]` (or an env var like the prototype) to build
      both and run the GTK path, for development and headless checks.

#### 3b. The area (drawing)

- [x] Write `crates/gscore-gtk/src/area.rs` based on the prototype (credited; fix its panics):
      - `GtkGLArea` realized: `make_current`, load EGL through `libEGL.so.1` +
        `eglGetProcAddress` (with a `libepoxy.so.0` fallback if needed), build
        `egui_glow::glow::Context`, `egui_glow::Painter::new`, handle errors without panicking.
      - render: build `RawInput` with `screen_rect` in points, `time`, viewport info, events;
        call `app.raw_input_hook`, `app.logic`, then `ctx.run_ui(raw, |ui| app.frame(ui, host))`;
        tessellate, clear with the app's background, paint textures; apply
        `PlatformOutput` commands (clipboard, open URL, cursor, IME cursor) and viewport
        commands.
      - one painter per realized area, destroyed on unrealize; no painter use after failure.
      - request repaint through `ctx.set_request_repaint_callback` and the output's
        `repaint_delay`; do not tick at 60 fps when idle. A GLArea tick is only a fallback.
- [x] Scale: set `RawInput.viewport.native_pixels_per_point = area.scale_factor()`, do not
      override the app's `pixels_per_point`/zoom.
- [x] Resize: `egui::Rect` from the area's logical size; textures updated.

#### 3c. Input

- [x] Port and complete the `gtk-egui-area` input table (template), with unit tests:
      - **keys**: GDK keyval → logical `egui::Key`; hardware keycode → US physical
        `egui::Key`; `physical_key` set; numpad digits → `Num0..Num9`; `KP_Add/Subtract/...`,
        F1–F24, arrows, Home/End/Page/Insert/Delete/Backspace/Tab/Enter/Escape/Space and
        punctuation. Compare against egui-winit's mappings.
      - **text**: `Event::Text` for typed characters (not for Ctrl/Alt combinations; AltGr
        included), in the same order as the `Key` event. Track held keys to set `repeat`.
      - **IME**: `GtkIMContext`: preedit/commit/start/end → `Event::Ime`; focus in/out; cursor
        location from `PlatformOutput::ime`.
      - **pointer**: motion, leave, press/release (primary/secondary/middle), drag, double-click;
        mouse wheel in lines/points; pinch/`zoom_delta` for the strip.
      - **modifiers**: alt/ctrl/shift/command (Linux: command = ctrl); mac_cmd only if a mac
        host ever uses this code.
      - **clipboard**: Ctrl+C/X/V (and Shift variants as egui-winit) → `Event::Copy/Cut/Paste`;
        read asynchronously; write `CopyText` to the GDK clipboard; image copy can stay unused.
      - **drops**: file list → `Event::DroppedFile`/`HoveredFile`/`HoveredFileCancelled`.
      - **cursor**: `PlatformOutput::cursor_icon` → GDK cursor.
- [x] Focus: the GLArea takes focus on click; the app's keyboard-first flow works after
      clicking the score; when the WebView has focus, its own controls get the keys (phase 4).
- [x] Dead keys/IME never run commands; composing text is ignored by the key reader.

#### 3d. The window

- [x] `GtkApplication`/`GtkApplicationWindow`: no decorations, title from the app, default size
      1100×800, min 400×300, maximized/fullscreen from settings, app id/icon matching the
      existing desktop entry (Wayland app id `guitarscore`; `set_icon_name`/default icon for
      X11).
- [x] Apply `egui::ViewportCommand`s after each frame:
      Close (via the close flow), CancelClose, Title, Fullscreen, Minimized, Maximized,
      Visible, Focus, StartDrag, BeginResize (map `ResizeDirection` to `GdkSurfaceEdge`),
      RequestPaintWhileHidden if used.
- [x] Close request: set `close_requested` in the next `ViewportInfo`, run one frame (also when
      hidden/minimized) so the app can ask about unsaved changes; honor CancelClose; otherwise
      destroy and run shutdown (settings flush, recovery close, plugin hosts, automation
      connection).
- [x] Window state: fill `ViewportInfo` (inner/outer rect, monitor size, focused, maximized,
      fullscreen, minimized where known) so the app's `WindowState` and `apply_title` work.
      Position may be unavailable on Wayland (as today); document that.
- [x] File dialogs: wrap the GTK window in the parent type `craft-dialogs` needs (implement
      `HasWindowHandle`/`HasDisplayHandle` with `borrow_raw` in the GTK crate) and pass it to
      `Tasks::show_dialogs`. The dialog-lock sheet still works.
- [x] Plugins: derive the native window id on X11/XWayland (`gdk4-x11` surface XID) and Win32
      (not this crate). Native Wayland has none (current behaviour); plugin editors float.
- [x] `GDK_BACKEND=x11` works for the plugin-editor parity path; document the setting.
- [x] Logging/panic hook: the GTK process uses the same log file and crash hook as the eframe
      app.

#### 3e. Verification without a screen

- [x] Unit tests for key mapping, modifiers, viewport commands, offset math, native id.
- [x] `cargo xtask gtk --shot out.png:SECONDS` under `dbus-run-session` + a headless compositor
      (mutter `--headless --virtual-monitor`, or `weston --headless` with Mesa software GL):
      start the app with a test song, save the window as PNG, print the egui frame rate, exit.
      Do not require a YouTube network in CI; the video overlay is a local check.
- [x] Fallback test: `GSCORE_NO_GTK=1` starts eframe; a missing library starts eframe; the log
      names why.

**Phase 3 acceptance:** the app runs, edits and plays in the GTK window at the owner's desktop;
fallback works; all input/window tests pass; no panic in the GTK path.

### Phase 4 — WebKitGTK video

**Status: implemented 2026-12-05** (branch `m27-gtk-video`). `crates/gscore-gtk/src/video.rs`
holds the `WebKitWebView` in the window's `GtkOverlay`, the page and the `VideoPlayer`
implementation; `crates/gscore-app/src/app/video_player.rs` is the public trait the browser and
GTK install. Unit tests cover the points-to-GTK placement, the report parsing and the page;
clippy and the wasm `gscore-app` build pass. The owner's live YouTube check (Wayland/X11, a
real song, 75 % speed, save/reopen, a share link) is still open; see the devlog.

- [x] Create the WebKit view and the page (from the prototype; keep the official IFrame API,
      `playsinline`, `rel=0`, `base http://localhost/`):
      - `GtkOverlay` child, start at 0×0/hidden; `set_media_playback_requires_user_gesture(false)`,
        hardware acceleration Always;
      - settings allow autoplay (the user clicked Play) and mute;
      - `report()` returns ready/state/time/duration/error/rate as JSON; poll on a GLib timeout
        only while the Video window is shown.
- [x] Implement `VideoPlayer` for WebKit:
      - `show(id, rect, zoom)`: load a new page for a new id, move/resize the widget to the
        egui picture rect (logical points; GTK overlay margins), show it; `hide`/`remove`;
      - `call("play"/"pause"/"rate"/"volume")`, `seek(micros)`; JS calls are fire-and-forget;
      - `status()` returns the cached report; a JS error becomes a `VideoStatus.error` shown
        once in a notice;
      - no player when WebKit is unavailable (the library does not load and the app falls back
        to eframe; `VideoPlayer::available` is false there); the Video window says so.
- [x] Place the view exactly under the Video window's picture rect each frame; hide when the
      window is closed/hidden or the song changes. Keep it above the egui GLArea (GTK overlay);
      menus/dialogs over the video are hidden behind it (browser-like) — documented in
      `video.rs`.
- [x] Drive it from `media_video`'s one-way rule (phase 1). No JS timers drive the score.
- [x] Volume: `state.volume` when the video is the resolved audible source (the default for a
      linked video, and always available for a video-only share link), 0 when the recording or
      the tracks are heard. Switching the source applies at once, without a restart.
- [x] When the video is linked but the recording is missing (share link), the video is heard;
      the score follows the points; no strip.
- [x] Handle the first-load wait: the page shows "Loading the video…"; playback can
      start; on ready, the driver seeks to the desired time. If the video errors (removed,
      embedding refused, no network), the page shows the message and the app reports it once;
      the recording/tracks stay audible.
- [x] Focus: clicking the WebView gives the YouTube controls the keyboard; clicking the score
      returns it (the GLArea takes focus on its click). An Escape/focus shortcut is left open.
- [ ] Test on Wayland and X11 with a real YouTube video; capture a headless screenshot with a
      local page (no network). The unit tests and the headless start are done; the live check is
      the owner's. No local-page smoke was added (it would need a test song carrying a video).

**Phase 4 acceptance:** the owner's manual check: a song with a recording + video plays
fluently, the window moves/resizes, pin sets the offset, 75 % speed and seeking stay aligned,
save/reopen keeps everything, and a share link plays without the recording.

### Phase 5 — CI, release and docs

**Status: implemented 2026-12-06.** The CI and release workflows install the GTK/WebKit
development files, CI builds the host explicitly, the Linux release ships
`libgscore_gtk.so` and keeps the host's GTK/WebKit stack, and the docs/devlog are current.
The owner's AppImage check on GNOME is the only open item.

- [x] Linux CI/release install `libgtk-4-dev libwebkitgtk-6.0-dev` (Ubuntu 24.04+;
      `ubuntu-latest` should have both; verify on the runner). Add `gst-libav` only to the
      runtime documentation, not the build.
- [x] `cargo xtask ci`: build `gscore-gtk` (and the loader) so link/compile errors show; keep
      the headless GTK shot out of the sandboxed tests unless it is stable on the runner.
- [x] `cargo xtask layers`: new crates, GUI allowances, unsafe exceptions, wasm unaffected.
- [x] Release Linux:
      - build and copy `libgscore_gtk.so` beside `guitarscore` in the tarball and AppImage;
      - AppImage: exclude `libgtk-4*`, `libgdk-4*`, `libglib-2.0*`, `libgio-2.0*`,
        `libgobject-2.0*`, `libwebkitgtk-6.0*`, `libjavascriptcoregtk-6.0*`, `libsoup-3.0*` and
        other GTK/WebKit system libraries, so the host's stack is used; fail the build if the
        excluded libs slip in;
      - check the AppImage starts with video on the owner's GNOME and falls back on a system
        without WebKitGTK;
        **Status:** owner's check open; the fallback is covered by the loader's absence path.
      - the bundle's `gscore-gtk` cdylib is built for the release target (not the host's
        debug one).
- [x] Windows/macOS jobs: no GTK dependency; clippy still builds the empty Linux-only crate.
      Video there is the `wry` host of phase 7 (cross-clippy run locally 2026-12-06).
- [x] `README.md`/`docs/development.md`: build and runtime packages, the H.264 `gst-libav`
      note, `GDK_BACKEND=x11`, and `GSCORE_NO_GTK=1`.
- [x] `THIRD_PARTY.md`: `gtk4`/`webkit6`/`gdk4` crates (MIT), the copied `gtk-egui-area`
      template (MIT, ilya-zlobintsev), and system GTK/WebKit (LGPL, dynamically linked, not
      bundled). `wry`, the WebView2 Runtime and WKWebView have rows too (phase 7).
- [x] Devlog entry with numbers (frame rate, sizes, build deps) and open items; update
      `docs/gaps.md`/`docs/parity.md`.
- [x] Coordinate the 68 pending snapshots from `m27-browser-recording`: after the strip/media
      UI changes, run `UPDATE_SNAPSHOTS=1` once with the owner's approval and look at every
      changed image.

**Phase 5 acceptance:** `cargo xtask ci`, `cargo xtask bench` (hot paths unchanged), `cargo
xtask corpus` (if GP media changed), `cargo xtask web --smoke`, and a release build.

### Phase 6 — Cleanup and handoff

**Status: implemented 2026-12-06.** The prototype directory and its env vars are gone; no
dead video-only code remains (`cargo clippy` with `-D warnings` and `panic_hunt` are green);
`AGENTS.md`, `docs/architecture.md` and `docs/development.md` name the two new crates and
the GTK unsafe exception; the handoff lists what is owner-only or postponed.

- [x] Remove the prototype from the repo (or keep it under `docs/experiments` with a README) and
      the temporary env vars; keep `GSCORE_NO_GTK` as a debugging switch.
- [x] Delete dead video-only code, tests and settings; run `cargo fmt`, clippy, `panic_hunt`.
- [x] Update `AGENTS.md` section 2/5 for the approved GTK unsafe crates and the new layer; update
      `docs/development.md` and `docs/architecture.md`.
- [x] Write a short handoff with what remains (Wayland plugin editors, IME edge cases, snapshots,
      and the real-machine checks).

### Phase 7 — Windows and macOS video

**Status: implemented 2026-12-06.** `wry` 0.58 (MIT OR Apache-2.0) hosts the system web view
as a child of the eframe window: WebView2 on Windows, WKWebView on macOS. The player
(`crates/gscore-app/src/app/webview_video.rs`) implements the same `VideoPlayer` trait,
places the view at the Video window's picture in physical pixels, shows/hides it with the
window, and reads the page's pushed report over wry's IPC. A tiny custom protocol serves
the page, so it has a real origin (`http://guitarscore.localhost` on Windows,
`guitarscore://localhost` on macOS) instead of `about:blank`, which YouTube refuses. The
page and its parser are shared with the GTK host (`app/video_page.rs`), so the three hosts
cannot drift apart. Linux deliberately does not use wry (its backend is WebKitGTK 4.1/GTK
3). When the system web view cannot be created (an old Windows without WebView2), no player
is installed; the Video window says what is missing and the recording or the song keeps
playing.

- [x] Use `wry` as a child web view over the existing eframe/winit window
      (`WebViewBuilder::build_as_child`), target-gated to Windows/macOS so Linux never builds
      it. Direct `webview2-com`/`objc2-web-kit` bindings stay the fallback if wry becomes
      unusable.
- [x] Implement the same `VideoPlayer` trait over the child web view; place it at the Video
      window's rect in physical pixels; hide/show with the window; keep the WebView2 runtime
      requirement (present on current Windows) and WKWebView (system) documented.
- [x] The app already runs eframe on these platforms; no GTK shell. The page and the one-way
      sync are shared with Linux/the browser.
- [x] Release: WebView2 Runtime note for Windows; no extra bundle; macOS uses the system
      WebKit. The Windows/macOS CI jobs lint and build it; the real-machine checks are the
      owner's.

## 5. Test plan

### Automated

- `gscore-app`:
  - media state round trip, bounds, `video_time`/offset, lead;
  - share link round trip + GP8 sync points in the XML;
  - `SetSongMedia` command undo/redo (existing helper);
  - no video-only sync points; a video-only state is not produced by the UI;
  - strip tests after the video-spot removal; pin sets one offset;
  - browser player status/time math (pure);
  - the shared YouTube page and report parser (`video_page`), including the IPC post;
  - Windows/macOS physical-pixel placement (`video_placement`, tested on Linux too).
- `gscore-gtk`:
  - gdk keyval/keycode → egui key/physical/modifiers, numpad, repeat;
  - viewport command mapping; close request/CancelClose; native id;
  - video rect conversion (points vs physical pixels);
  - `catch_unwind` on the C entry point.
- `panic_hunt` over `Command::SetSongMedia` with arbitrary JSON (new field shapes).
- Headless GTK smoke (`cargo xtask gtk --shot`) on Linux: starts, renders, saves a PNG, exits 0.
- Fallback test: no library / `GSCORE_NO_GTK=1` → eframe.
- `cargo xtask ci`, `cargo xtask bench` (if hot paths), `cargo xtask corpus` (if GP writer/reader
  changed), `cargo xtask web --smoke`.

### Manual (owner)

- Open a band song with a local recording; link a YouTube video; compare the feel with Firefox;
  move/resize the Video window; Play/Pause/seek; 100 % and 75 %; loop a passage.
- Pin the video at a downbeat; check alignment after 30 s and after a seek; reset the offset.
- Save, close, reopen; the video and offset are there; the recording still plays. Quit with
  unsaved changes, cancel, save, crash-recover.
- Share a song; open the link on another machine/browser without the recording; the video plays
  from the points. Open the shared GP in Guitar Pro 8 (if available) and check the sync points.
- Keyboard on QWERTY/QWERTZ/AZERTY, numpad, IME (e.g. Japanese/German dead keys), clipboard,
  file drop, window drag/resize/fullscreen/minimize, dialogs.
- Pull `libgscore_gtk.so`/rename it and check the eframe fallback; uninstall WebKitGTK in a
  container and check the notice + recording playback.
- Windows: link a video and check the Video window moves/resizes with it, the pin and 75 %
  speed stay aligned, save/reopen keeps it, and a machine without the WebView2 Runtime keeps
  the recording with the notice. macOS: the same with the system WKWebView.

## 6. Risks and mitigations

| Risk | Mitigation |
|---|---|
| GTK key/IME translation differs from winit, breaking the keyboard-first workflow. | Port the complete table, unit-test it, compare with egui-winit, test on the three layouts + IME; keep the eframe path as the reference. |
| WebKitGTK/GTK version on the user's distro differs or is missing. | Runtime dlopen with eframe fallback; build with `gtk4` `v4_12` APIs; test in a container with and without WebKit. |
| H.264 missing (`gst-libav`) so some videos are 360p. | Document the package; the video still plays; no bundled codecs. |
| macOS custom-scheme origin (`guitarscore://localhost`) refused by YouTube (error 153). | The page shows YouTube's own error; if the owner's Mac check hits it, serve the page from a loopback HTTP origin or load the embed directly with a `Referer` header. The Windows origin is already `http://guitarscore.localhost`. |
| Duplicated app code in the main binary and the GTK cdylib (size). | Accept initially; optional eframe feature split in phase 2; measure release size. |
| App startup/logging/settings extracted twice. | One `gscore-app` startup helper used by both; no second settings writer. |
| GTK window close loses unsaved work. | Close-request path runs the app's `handle_close_request`; tests for cancel/save; recovery journal unchanged. |
| Borderless GTK window drag/resize differs. | Use `GdkToplevel::begin_move/begin_resize`; test on Wayland/X11. |
| Plugin editors on Wayland have no window id. | Same as today (float); document `GDK_BACKEND=x11` for parity. |
| Switching the audible source leaves two sources playing or everything silent. | Resolve one `AudioSource` per frame; set video volume and recording gain from it; tests for every fallback (video fails, recording missing, wrong choice). |
| GP8 sync points without audio are rejected by Guitar Pro. | Test the shared GP in GP8; if rejected, keep the points in notes and drop the GP XML write, with the owner's decision. |
| CI runner lacks GTK/WebKit packages. | Install on Ubuntu 24.04; confirm package names; keep the GTK smoke test local if the runner cannot run it. |
| Snapshot churn. | One `UPDATE_SNAPSHOTS=1` after the UI changes, with the owner reviewing; do not mix with unrelated changes. |

## 7. Order of work

| Phase | What | Depends on |
|---|---|---|
| 0 | Confirmations (largely done) | — |
| 1 | Media model, strip, share links, browser | 0 |
| 2 | eframe decoupling, startup extraction | 0 |
| 3 | `gscore-gtk`: window, GLArea, input, window commands | 2 |
| 4 | WebKit video | 1, 3 |
| 5 | CI, release, docs | 3, 4 |
| 6 | Cleanup/handoff | 5 |
| 7 | Windows/macOS system web views (`wry`) | 1, 2 |

Phases 1 and 2 can run in parallel. Phases 0–5 are the Linux implementation; phase 6 closes
it; phase 7 adds Windows/macOS on the same app code and page.

## 8. First concrete step

1. Create `gscore-gtk-loader` and `gscore-gtk` skeletons, register the layers/unsafe rules, and
   prove the fallback: the main binary loads a stub `libgscore_gtk.so` that opens a GTK window
   with "GuitarScore" and closes cleanly; without it, eframe starts as today. The unsafe
   exception is already approved.
2. In parallel, start phase 1a/1b (media state and link dialog) because it is independent and
   unblocks the browser share-link behavior.

This keeps the tree green at every step and produces a runnable GTK shell early, before the
WebKit work.
