# Plugin hosting (M24): design note

Status: step 1 started 2026-11-26 (branch `m24-plugins`). Owner decisions are dated.

## What and why

Plugins as a track's sound source (an instrument fed the track's notes) and as blocks of
a sound chain (track, drum part, bus, master), beside SoundFont, modelled strings and MIDI
out. Desktop builds only: the browser has no plugins.

Format: **CLAP** first (C ABI, MIT, simpler threading, good for running in another
process). VST3 later. Its SDK has been MIT-licensed since VST 3.8 (2025, check it again
before the VST3 step). Not VST2: its SDK cannot be licensed.

## The unsafe exception (owner's approval, 2026-11-26)

AGENTS.md section 2, rule 3 asks for a design note, an isolated crate and the owner's
approval. This section is the note.

- **Why it is needed:** a plugin is native code in a dynamic library. Opening the library
  runs its initializers and gives us function pointers that we have to trust to follow the
  CLAP ABI. Rust cannot check either, so opening a library is `unsafe` and cannot be
  written in safe Rust.
- **How small it is:** the host uses clack (`clack-host`, `clack-extensions`, MIT/Apache-2.0,
  crates.io), safe wrappers around the CLAP API with the `unsafe` and its proofs inside
  clack. GuitarScore's own `unsafe` is a single block, `PluginEntry::load` in
  `crates/gscore-plugin/src/library.rs`, with its `SAFETY` comment. The test plugin
  (`crates/gscore-plugin/examples/test_plugin.rs`, built by `cargo test`, never shipped)
  allows it too, because a CLAP library must export its unmangled `clap_entry` symbol;
  clack's macro writes it.
- **Editor above the app (2026-11-29, owner approved "editors stay on top"):** a second,
  small block in `crates/gscore-plugin/src/editor.rs`, `set_transient`, hands the plugin
  the app window's native id (an X11 window id or a Win32 `HWND`) through clack's unsafe
  `gui.set_transient`: unsafe only because clack cannot check the window stays valid. Both
  are numbers the window system checks on every use, never memory of ours. The app is a
  native Wayland window on most Linux desktops, which has no such id: the editor then
  floats on its own as before.
- **Isolated crate:** `gscore-plugin` (layer 2, no workspace dependencies). It is the only
  crate that may use `clack-*` and `libloading`, and the only one that does not take
  `[workspace.lints]` as they are: a `forbid` cannot be allowed locally, so it copies the
  table with `unsafe_code = "deny"`, plus `clippy::undocumented_unsafe_blocks = "deny"`.
- **Enforced:** `cargo xtask layers` (`xtask/src/unsafe_check.rs`) fails if the copied
  lints differ from the workspace's in any other entry, or if any file other than the two
  above allows `unsafe_code`. Every other crate keeps `forbid`.
- **What it does not protect against:** a plugin that crashes (a segfault) or hangs.
  Rust cannot catch that inside the process. The separate host process (step 3) is what
  keeps such a plugin away from the app and the user's work.

## Structure

- `gscore-plugin`: finding libraries (`default_dirs`, `bundles_in`: CLAP's standard folders,
  `CLAP_PATH` first), opening them (`Library`, `PluginInfo`), an effect's main-thread side
  (`Effect`: parameters, value texts, settings as an opaque blob, latency, requests) and
  its audio side (`Processor`: stereo in place, split into blocks, parameter changes as
  events, all buffers made at activation, nothing allocated while processing). Settings ›
  Audio I/O adds the user's own plugin folders to the search, before the standard ones; a
  change looks again.
- CLAP's threads: an `Effect` stays on the thread that made it (that thread is the
  plugin's "main thread"); the `Processor` goes to the audio thread and comes back to
  `Effect::deactivate`. In the app, one plugin thread owns every `Effect`, and later the host
  process's main thread does.
- `gscore-guitar` stays pure and wasm-clean. The chain gets a small trait for a block whose
  processing happens elsewhere. `gscore-audio` implements it on native builds with a
  `Processor` (step 2), and later with the host process's client.
- Saving: the plugin's settings blob (and its id and library) go with the tone or the
  song's GuitarScore state, never into the GP file. A song opened where the plugin is
  missing plays without that block (bypassed) and says which plugin is missing.

## Plugin editors (owner, 2026-11-26: they must work; replaces "no editor windows")

Users expect a plugin's own window, and some plugins can only be set up there (loading an
amp model, an impulse response, a sample library).

- The editor is a **floating window owned by the plugin host process**, not embedded in
  the app's window. On Linux that window is X11 through XWayland (CLAP's `x11` window API;
  VST3 has only X11 on Linux). The app itself stays a native Wayland window. On Windows and
  macOS it is the same model with a native window.
- An editor that crashes takes only the host process down, which is the case the watchdog
  already handles.
- **The egui parameter view stays** and is always there: styled like the built-in blocks,
  with search and favourites for plugins with many parameters. It is also the fallback when
  a plugin has no editor or there is no X server (XWayland turned off).
- Known limits: across Wayland and X11 the editor cannot be a child of our window (it does
  not stay above it or move with it; "bring to front" from the block helps). HiDPI goes
  through `gui.set_scale`, which some plugins ignore. Keyboard focus between the two
  windows needs testing on GNOME and KDE.
- Changes made in the editor come back as parameter events and the "settings changed"
  request: the egui view and the saved blob follow, and one gesture is one undo step.

## Editors (step 4, built 2026-11-27)

- Dragonfly and LSP (checked 2026-11-27) offer their editor as a floating X11 window of
  their own, so the host creates no window and needs no window-system code or crate: it
  asks the plugin for a floating editor (`clap.gui`, X11 on Linux, Win32 and Cocoa
  elsewhere), passes the display's scale and a title, and keeps it alive by running the
  timers (`clap.timer-support`) and file descriptors (`clap.posix-fd-support`) the plugin
  registers. std has no poll: each descriptor is offered every 10 ms tick, which plugins
  read without waiting.
- The host process got three threads: a reader for the app's messages, the main thread
  (the plugin and its editor), and an audio thread for the sound. The reader hands sound
  blocks straight to the audio thread (2026-11-29): opening an editor, which can keep the
  plugin's main thread busy, never starves the sound. The app recycles blocks its audio
  side is not taking and jumps to the newest block when the ones expected were lost, so a
  stall, a burst or a few stops no longer leave the plugin silent for good.
- While the editor is open the host saves the plugin's settings every second and sends
  them when they changed (some plugins do not report changes), and again when the window
  closes. The app writes them into the track's tone as one undo step and tells playback
  that the running plugin already has them, so the chain is not made again (that would
  restart the plugin and close its editor).
- The Plugin block has "Open editor" / "Close editor"; a plugin without a floating editor
  says why. The board's block menu and the track panel's block row open it in one click
  ("Bring editor to front" once it is open: the host shows the window again). Not checked
  by hand yet: no X server here to show one headlessly.

## VST3 (owner, 2026-11-27)

The `vst3` crate (coupler-rs, MIT/Apache-2.0: the interface definitions only) with our own
hosting code in a VST3 module of `gscore-plugin`, run in the same host processes as CLAP.
The unsafe exception grows from one block to that module: every call into a VST3 plugin is
through a COM-style interface and unsafe; each block keeps its SAFETY comment, and xtask
still names the files allowed.

## Never crash: the host process (step 3, built 2026-11-27)

- Every plugin runs in a host process of its own: the app itself started with
  `--plugin-host` (so a release ships nothing extra), or `guitarscore-plugin-host` (a binary
  of `gscore-plugin`, used by its tests) when it lies next to the program. Describing a
  plugin and listing a library's plugins run in short-lived hosts of their own too, so
  opening the plugin list or the parameter view cannot crash the app either.
- Pipes, not shared memory: the messages (`wire.rs`) go over the host's stdin and stdout,
  framed, every length capped, what the host sends read as hostile (a plugin with a memory
  fault can write anything). No `unsafe` beyond the one load.
- The audio thread never waits: it hands 64-frame blocks to a writer thread and takes
  answers from a reader thread through bounded channels, with packets that circulate (no
  allocation on the audio thread), and plays each block 8 blocks (512 frames) after it
  sent it. That fixed delay is added to the plugin's latency and made up by the mixer. A
  block not back in time is silence and is dropped when it comes. An export renders
  offline: there each block is waited for.
- A watchdog thread stops a host that leaves blocks unanswered for 2 s. A crash (the pipe
  ends), a hang or nonsense bypasses the plugin: its place passes the sound, the block
  says why and offers Restart (the chain is made again).
- Open: a blocklist of libraries that crash while scanned (today they are listed with
  their error at every scan); the parameter view of a plugin that stopped.

## Steps

1. A CLAP effect, headless: open, list, start, process, parameters, settings, latency;
   `gscore-cli plugins [--check]`; tests with the test plugin. *Done 2026-11-26.*
2. The plugin block in a sound chain (in process, "experimental" in Settings): the chain
   trait, the plugin thread, choosing a plugin, the egui parameter view, saving the blob
   with the tone, latency made up, WAV export and `gscore-cli wav` rendering offline.
   *2a-2c done 2026-11-26* (see below); open: latency, export, the master and buses,
   drum parts, the plugin's own value texts. Settings' plugin section also has "Found
  plugins…": a window with every plugin found (maker, version, kind, where), a folder
  rescan and an eye that hides one from the chooser (kept in the settings). Saved tones
  are managed in the Sound chain window's Tone menu (rename, delete) and by the trash can
  on their rows in the track panel's tone table, not in Settings.

## Step 2 as built

- `gscore-guitar`: `ExternalSource` (makes one instance per chain, off the audio thread)
  and `ExternalBlock` (runs whole stereo buffers on the audio thread), `BlockKind::External`.
  The chain runs in stretches: the built-in blocks sample by sample as before, an external
  block on the whole buffer between them, never fed NaN, stereo after it. Bit-identical
  output for chains without one; the engine bench is unchanged.
- `gscore-plugin`: `PluginThread` owns every plugin (CLAP's main thread for them) and answers
  start, stop, describe and scan on channels.
- `gscore-audio` (native): `PluginSource` is the chain's source; `PluginControl` carries the
  parameter values set while it plays (taken on the audio thread without waiting), its
  latency and why it does not play.
- The app: Settings › Audio I/O "Plugins (CLAP, VST3)" (VST3 joins with step 6), off by
  default, with the list of plugin folders the user added (searched first). A track's
  board offers "Plugin" in an empty place's menu, also while it is greyed (plugins off,
  or nothing found in the folders, with the reason and the folders named); the track
  panel's "+ Add a block" list does the same. The block lists the installed effects
  (scanned in the background on the plugin thread), then shows the chosen plugin's
  parameters as sliders with a filter, "Reset" and "Change…". The tone keeps the plugin
  (library, id, name, maker), its saved settings (base64, empty for its defaults) and the
  parameters set in GuitarScore (`PluginBlock` in `chain_settings.rs`). Moving a slider does
  not make the chain again: the value goes to the playing plugin. Another plugin or other
  saved settings make it again. Plugins off, or a plugin that cannot start: the place
  passes the sound, and the block says why.
- Not yet: a drum part's chain, the master and the buses offer no plugin; the plugin's own
  texts for values ("-6.0 dB") are not shown.

## Latency (2026-11-27)

A plugin hands its sound back late. The mix is held back instead of reading that track
ahead: every strip gets a delay line after its chain (`gscore-audio/src/compensation.rs`),
set to the largest latency of the tracks playing minus its own, so the tracks, their
sends and the buses stay together; the metronome's click is held back as much. A strip
that falls silent runs on until its line is empty. `Meters::compensation` says how much,
and `SynthPlayer::latency` adds it, so MIDI-out tracks wait as long. A bypassed plugin, or
one that failed, counts nothing (its sound does not pass it). Up to 8192 frames (170 ms at
48 kHz) are made up; the lines are made with the mixer (4 MB), nothing allocates while
playing. WAV export drops the held-back frames at the front and renders as many more at the
end, so the file starts with the song (plus a master chain's latency). Reading a late track
ahead would add no delay, but it reaches into the scheduler, loops and seeks: left for later
if the delay bothers.
Open: the cursor runs ahead of what is heard by the compensation (as by the device's own
latency today); a plugin on a bus or a drum part is not part of the export offset (its own
return is late, the dry tracks are not).
3. The host process, the watchdog and background scanning with the blocklist. Plugins
   leave "experimental" only after this step. *Built 2026-11-27, blocklist open.*
4. Plugin editors in the host process (X11 through XWayland on Linux).
5. A CLAP instrument as a track's sound (notes, bends and slides as CLAP note events and
   expressions; tempo and transport).
6. VST3.

## Test plugins

- `examples/test_plugin.rs`: our gain effect, used by every automated test.
- By hand: Dragonfly Reverb 3.2.10 (four reverbs, GPL-3) and LSP Plugins 1.2.37 (198
  plugins in one library, LGPL-3/GPL-3), both in the owner's Downloads folder. They are
  only loaded, never bundled or committed. `GSCORE_TEST_CLAP=<file>[#id] cargo test -p
  gscore-plugin` runs the real-plugin test against one of them. On 2026-11-26,
  `gscore-cli plugins --check` ran all 4 Dragonfly reverbs and 179 LSP effects without a
  failure.
