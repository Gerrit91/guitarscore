# Plugin hosting (M24): design note

Status: M24 in progress (CLAP since 2026-11-26, VST3 since 2026-11-29). Maintainer decisions
are dated.

## What and why

Plugins as a track's sound source (an instrument fed the track's notes) and as blocks of
a sound chain (track, drum part, bus, master), beside SoundFont, modelled strings and MIDI
out. Desktop builds only: the browser has no plugins.

Format: **CLAP** first (C ABI, MIT, simpler threading, good for running in another
process). VST3 later. Its SDK has been MIT-licensed since VST 3.8 (2025, check it again
before the VST3 step). Not VST2: its SDK cannot be licensed.

## The unsafe exception (maintainer's approval, 2026-11-26)

AGENTS.md section 2, rule 3 asks for a design note, an isolated crate and the maintainer's
approval. This section is the note.

- **Why it is needed:** a plugin is native code in a dynamic library. Opening the library
  runs its initializers and gives us function pointers that we have to trust to follow the
  CLAP or VST3 ABI. Rust cannot check either, so opening a library is `unsafe` and cannot be
  written in safe Rust. VST3 goes further: every plugin call is a COM vtable call, and the
  host itself implements COM objects (component handler, plug frame, run loop, messages).
- **How small it is:** the host uses clack (`clack-host`, `clack-extensions`, MIT/Apache-2.0,
  crates.io), safe wrappers around the CLAP API with the `unsafe` and its proofs inside
  clack. GuitarScore's own `unsafe` is a single block, `PluginEntry::load` in
  `crates/gscore-plugin/src/clap/library.rs`, with its `SAFETY` comment. The test plugin
  (`crates/gscore-plugin/examples/test_plugin.rs`, built by `cargo test`, never shipped)
  allows it too, because a CLAP library must export its unmangled `clap_entry` symbol;
  clack's macro writes it.
- **Editor above the app (2026-11-29, maintainer approved "editors stay on top"):** a small
  block in `crates/gscore-plugin/src/clap/editor.rs`, `set_transient`, hands the plugin
  the app window's native id (an X11 window id or a Win32 `HWND`) through clack's unsafe
  `gui.set_transient`: unsafe only because clack cannot check the window stays valid. Both
  are numbers the window system checks on every use, never memory of ours. The app is a
  native Wayland window on most Linux desktops, which has no such id: the editor then
  floats on its own as before. VST3 editors are windows owned by the host process: X11 on
  Linux (`src/vst3/x11.rs`, kept above through EWMH), Win32 on Windows (`src/vst3/win32.rs`,
  owned by the app's `HWND`), Cocoa on macOS (`src/vst3/cocoa.rs`, a floating window
  level); `src/vst3/native.rs` is the editor the last two share. `src/pump.rs` hands the
  window system's events on in the host process on Windows and macOS (Win32 messages, the
  `NSApplication` event queue), which every editor there needs, CLAP's floating ones too
  (2026-11-30).
- **Isolated crate:** `gscore-plugin` (layer 2, no workspace dependencies). It is the only
  crate that may use `clack-*` and `libloading`, and the only one that does not take
  `[workspace.lints]` as they are: a `forbid` cannot be allowed locally, so it copies the
  table with `unsafe_code = "deny"`, plus `clippy::undocumented_unsafe_blocks = "deny"`.
- **Enforced:** `cargo xtask layers` (`xtask/src/unsafe_check.rs`) fails if the copied
  lints differ from the workspace's in any other entry, or if any file other than those
  named here (the list is `UNSAFE_FILES`) allows `unsafe_code`. Every other crate keeps `forbid`.
- **What it does not protect against:** a plugin that crashes (a segfault) or hangs.
  Rust cannot catch that inside the process. The separate host process (step 3) is what
  keeps such a plugin away from the app and the user's work.

## Structure

- `gscore-plugin`: finding libraries (`default_dirs`, `bundles_in`: CLAP and VST3 standard
  folders, `CLAP_PATH` first), opening them (`Library`, `PluginInfo` with its format), an
  effect's main-thread side
  (`Effect`: parameters, value texts, settings as an opaque blob, latency, requests) and
  its audio side (`Processor`: stereo in place, split into blocks, parameter changes as
  events, all buffers made at activation, nothing allocated while processing). Settings ›
  Audio I/O adds the user's own plugin folders to the search, before the standard ones; a
  change looks again.
- `src/clap/` and `src/vst3/` are the two formats; `library.rs`, `effect.rs` and
  `editor.rs` choose between them so the host process, the wire and the app speak only of
  plugins.
- Threads: an `Effect` stays on the thread that made it (that thread is the plugin's "main
  thread"); the `Processor` goes to the audio thread and comes back to
  `Effect::deactivate`. VST3's component and controller live on the main thread, its
  `IAudioProcessor::process` on the audio thread. In the app, one plugin thread owns every `Effect`, and later the host
  process's main thread does.
- `gscore-guitar` stays pure and wasm-clean. The chain gets a small trait for a block whose
  processing happens elsewhere. `gscore-audio` implements it on native builds with a
  `Processor` (step 2), and later with the host process's client.
- Saving: the plugin's settings blob (and its id and library) go with the tone or the
  song's GuitarScore state, never into the GP file. A song opened where the plugin is
  missing plays without that block (bypassed) and says which plugin is missing.

## Plugin editors (maintainer, 2026-11-26: they must work; replaces "no editor windows")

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

## VST3 (maintainer 2026-11-27; built 2026-11-29)

- **License checked again 2026-11-29:** the VST 3 SDK is MIT since version 3.8 (Steinberg,
  2025-10-20). The precondition for this step holds; nothing from the SDK is copied into the
  repository.
- The `vst3` crate (coupler-rs 0.3.0, MIT OR Apache-2.0: the interface definitions only)
  with our own hosting code in `src/vst3/`, run in the same host processes as CLAP.
  Dependencies approved for this step: `vst3` (bindings), `libloading` (opening the
  bundle's library; CLAP's clack already pulls it), `x11rb` 0.13.2 (MIT/Apache-2.0, pure
  Rust, already in the lock file through winit) for the editor's X11 window, and `libc`
  (MIT/Apache-2.0) only to poll the plugin's file descriptors in `IRunLoop`.
- **Scan:** `.vst3` bundles in the user's folders and the standard ones (`~/.vst3`,
  `/usr/lib/vst3`, `/usr/local/lib/vst3`; `%COMMONPROGRAMFILES%\VST3`; the macOS
  `/Library/...` pair). The bundle's binary is `Contents/<arch>-linux/<name>.so`,
  `Contents/x86_64-win/<name>.vst3` or `Contents/MacOS/<name>` (a single `.vst3` file on
  Windows is taken as it is). Linux runs `ModuleEntry`/`ModuleExit`, Windows
  `InitDll`/`ExitDll`; macOS's `bundleEntry`/`bundleExit` (which want a `CFBundleRef`) are
  skipped, and `GetPluginFactory` is used, as when a bundle is loaded by `dlopen`. Classes
  of category "Audio Module Class" are listed; their sub-categories ("Fx|Reverb",
  "Instrument|Synth") become the feature words the Found plugins table groups by.
  `PluginInfo::id` is the class id in hex, and `PluginInfo::format` says which format it is.
- **Effect:** IComponent + IAudioProcessor + IEditController (a separate controller is
  connected through `IConnectionPoint` and given the component state first). Bus counts
  come from the component; the main bus is activated, side chains are deactivated but still
  given silent buffers (LSP reads every bus it reported, activated or not). `setupProcessing`
  uses 32-bit float and the host's 64-frame blocks; `setActive`/`setProcessing` frame the
  run. Sound goes in place through the main stereo (or mono) bus. `kOffline` is passed in
  `ProcessData.processMode` for an export. Latency comes from `getLatencySamples`, read
  after activation.
- **Parameters:** the controller's list, normalized 0 to 1 both ways (`Param` carries that
  range), steps from `stepCount`, hidden/read-only flags, and the plugin's own value text
  (`getParamStringByValue`) for the parameter view. Changes are delivered as
  `IParameterChanges` with one point per parameter per block; the plugin's own changes go
  into a second `IParameterChanges` object (some plugins require it, DPF among them).
- **State:** the component state, then the controller state, in one blob tagged
  `GV3\0` (length-prefixed component part). A CLAP blob is refused by a VST3 plugin; old
  CLAP blobs are unchanged.
- **Host objects:** the host application (name/version, and `IMessage`/`IAttributeList`
  objects a plugin's editor uses to talk to its controller — DPF needs them for its
  editor), the component handler (`IComponentHandler` + `IComponentHandler2`: parameter
  edits mark the settings dirty; `restartComponent` flags latency, parameters or a
  restart), the plug frame and `IRunLoop` (Linux) for the editor.
- **Editor (Linux):** the host process creates a top-level X11 window with `x11rb`, sets
  `WM_TRANSIENT_FOR` to the app's window when it has an X11 id, asks the window manager to
  keep it `_NET_WM_STATE_ABOVE`, and embeds the plugin's `IPlugView` with
  `X11EmbedWindowID`. `IPlugFrame::resizeView` resizes the window and tells the view;
  `IRunLoop` registers the plugin's fds and timers, run from the host's 10 ms tick
  (`libc::poll` with no wait). Closing the window (`WM_DELETE_WINDOW`) removes the view and
  reports "editor closed" to the app, as CLAP's floating editor does. Windows `HWND` and
  macOS `NSView` editors are not built yet: `has_editor` says no there, and the egui
  parameter view is the way to set the plugin.
- **Instruments** (VST3 or CLAP) are still not a track's sound source (M24 step 5 / P4):
  a plugin without an audio input is refused as a chain block.
- **Restart requests:** they are read into `Requests` but the host does not yet remake the
  plugin around the audio thread; a latency change is picked up when the chain is made
  again (the same is true of CLAP today).

## Never crash: the host process (step 3, built 2026-11-27)

- Every plugin runs in a host process of its own: the app started with `--plugin-host` (so
  a release ships nothing extra), `gscore-cli` with the same flag (for the CLI's renders),
  or `guitarscore-plugin-host` (a binary of `gscore-plugin`, used by its tests) when it
  lies next to the program. **The app and the CLI always serve their own requests**; a
  `guitarscore-plugin-host` from another build is never used by them, because an old host
  cannot read a new wire message (it looked like "the plugin did not answer in time").
  `GSCORE_PLUGIN_HOST` is the deliberate override for tests. Describing a plugin and
  listing a library's plugins run in short-lived hosts of their own too, so opening the
  plugin list or the parameter view cannot crash the app either.
- Pipes, not shared memory: the messages (`wire.rs`) go over the host's stdin and stdout,
  framed, every length capped, what the host sends read as hostile (a plugin with a memory
  fault can write anything). No `unsafe` beyond the one load.
- The audio thread never waits: it hands 64-frame blocks to a writer thread and takes
  answers from a reader thread through bounded channels, with packets that circulate (no
  allocation on the audio thread), and plays each block 8 blocks (512 frames) after it
  sent it. When the device asks for more than 512 frames at once, the delay grows with it
  (2026-12-25, up to 4096 frames), as nothing can come back within the turn it was sent
  in. The delay is added to the plugin's latency and made up by the mixer. A
  block not back in time is silence and is dropped when it comes. An export renders
  offline: there each block is waited for.
- A watchdog thread stops a host that leaves blocks unanswered for 2 s. A crash (the pipe
  ends), a hang or nonsense bypasses the plugin: its place passes the sound, the block
  says why and offers Restart (the chain is made again).
- **Scan blocklist (2026-11-29):** a library that crashes or stops answering while it is
  scanned is not opened again. `remote::scan` says so (`PluginError::Crashed`, apart from a
  plain open error), and the app keeps the path in `Settings::blocked_plugin_libraries`
  (one list for CLAP and VST3). The Found plugins window lists the blocked libraries and
  `Allow` takes one off the list for the next scan. A library that merely fails to open
  stays a normal problem and is tried again.
- Open: the parameter view of a plugin that stopped.

## The host log (2026-12-02)

For a plugin that misbehaves on a machine we cannot test on, the host writes what it does
when `GSCORE_PLUGIN_LOG` is set (`crates/gscore-plugin/src/log.rs`): `1` writes
`guitarscore-plugin-host.log` in the system's temporary folder (`%TEMP%` on Windows),
any other value is the file. Set it before starting the app (PowerShell:
`$env:GSCORE_PLUGIN_LOG="1"`); every host process inherits it and appends its lines with
its process id. VST3: every bus (audio and event, type, channels, flags) as made and
after its arrangement, each set-up call's result, the first ten blocks, the first fifty
with notes and every thousandth (result, event counts, each output bus's level), and
each step of opening the editor and each size it asks for. What the plugin says of
itself: its maker, version and features, which optional VST3 interfaces its component and
controller offer, 32/64-bit processing, latency, tail, the process context it needs, its
parameter, unit and program list counts. What it asks of the host: the objects it wants
made, `restartComponent` (with its flags; the host's restart follows in the log),
`setDirty`, its first knob edits, `requestOpenEditor`. The host: start, editor, settings
asked for, its end, any block that failed; the app's side: each start, why one could not
start and why a host failed, each track's engine as the sequence is made (and whether it
is a drum track), each instrument handed to the synthesizer and whether it was made, and
for an instrument the notes it is given and the level of the blocks it gives back after
each. One run should tell what a plugin needs. Off, nothing is
formatted.

## Steps

1. A CLAP effect, headless: open, list, start, process, parameters, settings, latency;
   `gscore-cli plugins [--check]`; tests with the test plugin. *Done 2026-11-26.*
2. The plugin block in a sound chain (in process, "experimental" in Settings): the chain
   trait, the plugin thread, choosing a plugin, the egui parameter view, saving the blob
   with the tone, latency made up, WAV export and `gscore-cli wav` rendering offline.
   *2a-2c done 2026-11-26* (see below); the master, buses and drum parts *2026-11-29*. Settings' plugin section also has "Found
  plugins…": a window with every plugin found (maker, version, kind, where), a folder
  rescan and an eye that hides one from the chooser (kept in the settings). Saved tones
  are managed in the Sound chain window's Tone menu (rename, delete) and by the trash can
  on their rows in the track panel's tone table, not in Settings.

## Step 5 as built: instruments (2026-11-29)

- The engine choice `TrackEngine::Plugin`; the plugin is the app's (`TrackSound::instrument`,
  a `PluginBlock`). `Owner::Instrument { track }` keys its control and editor.
- Notes come from the `Performance` (as the modelled strings take them), not from the MIDI
  events: start and end at their tick (block-exact, 64 frames), each with an id, its pitch
  shape sent as tuning moves of at least half a cent. CLAP: note on/off with key and note
  id, `NoteExpressionType::Tuning`; VST3: `NoteOnEvent`/`NoteOffEvent` with `noteId`, and
  `NoteExpressionValueEvent` `kTuningTypeID` (normalized: 0.5 + semitones / 240).
  Without note expressions: a CLAP instrument taking only MIDI gets MIDI notes and pitch
  bend; a VST3 one gets its bends on its MIDI-mapped pitch wheel (both ±2 semitones, the
  wheel moves the channel).
- The instrument runs in a host process like an effect (watchdog, Restart, editor); its
  sound is late by the pipeline (512 frames or more) plus its own latency, made up by the mixer like
  a chain's.
- An instrument that fails is silent (not the dry input, there is none); the SoundFont does
  not take over while the song plays, Restart starts it again.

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
- The master chain, each drum part's chain and the three mixer buses offer a Plugin block
  too (2026-11-29). Their plugin controls are keyed apart from a track's (`Owner`: track,
  drum part, bus, master); the master and bus windows show the same plugin panel, their
  state is saved with the song's chain (one undo step), Restart rebuilds that chain, and an
  export renders their plugins offline. The parameter view shows the plugin's own text for
  the value it was described at ("250 Hz", "-6.0 dB") and the number while a slider is
  moved.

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
   leave "experimental" only after this step. *Built 2026-11-27, blocklist 2026-11-29.*
4. Plugin editors in the host process (X11 through XWayland on Linux).
5. A CLAP instrument as a track's sound (notes, bends and slides as CLAP note events and
   expressions; tempo and transport).
6. VST3. *Built 2026-11-29:* scanning, effects, parameters and value texts, component and
   controller state, latency, offline mode, the component handler and host messages, and
   the X11 editor. Open: Windows/macOS editors, instruments, a live restart on a latency
   change. (A blocklist for bundles that crash while scanned is built.)
   P4, a plugin as a track's instrument, is built since (see "Step 5 as built").

## Test plugins

- `examples/test_plugin.rs`: our gain effect, used by every automated test.
- `examples/test_synth.rs`: our sine instrument (no audio input, note on/off, tuning
  expression), for the instrument tests; like the other test plugins its only unsafe is
  the exported `clap_entry`.
- `examples/test_vst3.rs`: our VST3 gain (single component, one parameter, settings,
  64 frames of latency, no editor), bundled into a temporary `.vst3` by the tests. It
  covers scanning, the host process, parameters, state and offline rendering without any
  plugin installed.
- By hand: Dragonfly Reverb 3.2.10 (four reverbs, GPL-3) and LSP Plugins 1.2.37 (198
  plugins in one library, LGPL-3/GPL-3), installed by hand. They are
  only loaded, never bundled or committed. `GSCORE_TEST_CLAP=<file>[#id]` or
  `GSCORE_TEST_VST3=<bundle>[#id]` `cargo test -p gscore-plugin` runs the real-plugin tests
  against one of them (`--test test_vst3` also has `a_real_vst3_editor_opens_and_closes`
  and `every_effect_in_the_bundle_checks`). On 2026-11-29, `gscore-cli plugins --check`
  ran all 4 Dragonfly VST3 reverbs and all 198 LSP VST3 effects without a failure.
