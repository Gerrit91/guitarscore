# Handover: VST3 hosting (M24 step 6)

> **Status 2026-11-29: built** on branch `vst3-hosting` (from `main` after the handover).
> Built: scanning, effects, parameters and value texts, state, latency, offline, host
> messages, the X11 editor and a test VST3. Windows/macOS editors built 2026-11-30. Open: instruments, a
> live restart on a latency change. The work continued on `plugins-next`; **the next task
> is in `docs/handoff-plugins-instruments.md`**. See `docs/plugin-hosting.md` and the
> devlog entry.

For the next model. Owner's order (2026-11-29): VST3 after the loudness and plugin-table
work of session 5. Read first: `AGENTS.md` (section 2 rules, the M24 entry),
`docs/plugin-hosting.md` (design, the unsafe exception, the host process, editors,
latency), `docs/handoff-plugins-next.md` (sessions 2-5: what the plugin UI does now).
Branch: `plugins-settings` (or a new branch from it if the owner merged it; ask). Never
push, never commit on `main`, no worktrees; commits end with the attribution line from the
conversation's system reminder.

## Decisions already taken (owner)

- VST3 through the `vst3` crate (coupler-rs, bindings only; crates.io 0.3.0, MIT OR
  Apache-2.0, checked 2026-11-29) with our own hosting code in a VST3 module of
  `gscore-plugin`. **Recheck the VST 3 SDK's license first** (MIT since VST 3.8, 2025):
  record the check in `docs/plugin-hosting.md`. Not VST2 (cannot be licensed).
- VST3 plugins run in the same host processes as CLAP (`serve.rs`, `remote.rs`, `wire.rs`
  stay format-neutral), with the same watchdog, Restart and bypass on failure.
- The unsafe exception may grow to the VST3 module (owner OK'd growth on 2026-11-29 for
  the editor's transient window too): every unsafe block keeps a `SAFETY` comment; add each
  file to the allowed list in `xtask/src/unsafe_check.rs`; `cargo xtask layers` must pass.
- One "Plugins (CLAP, VST3)" setting and one folder list for every format exist already
  (session 2, `Settings::plugin_folders`).

## What to build

1. **Scan**: `.vst3` bundles in the user's folders and the standard ones (Linux
   `~/.vst3`, `/usr/lib/vst3`, `/usr/local/lib/vst3`; Windows
   `%COMMONPROGRAMFILES%\VST3`; macOS `/Library/Audio/Plug-Ins/VST3`,
   `~/Library/Audio/Plug-Ins/VST3`). A bundle is a folder
   (`Contents/<arch>-linux/<name>.so`, `Contents/x86_64-win/<name>.vst3`,
   `Contents/MacOS/<name>`); a Windows `.vst3` may also be a single file. Load
   `GetPluginFactory` (and on Linux `ModuleEntry`/`ModuleExit`, Windows `InitDll`/`ExitDll`,
   macOS `bundleEntry`/`bundleExit`), list the factory's classes of category
   "Audio Module Class" with their sub-categories ("Fx|Reverb", "Instrument|Synth"): they
   give the Found plugins table its categories, as CLAP's feature words do.
   `PluginInfo` gets a `format` field; `Listed`/`plugin_key` must keep CLAP keys unchanged.
2. **Effect**: IComponent + IAudioProcessor (+ IEditController, separate or the same
   object; connect them with IConnectionPoint when separate). Stereo in/out buses
   (activate the main buses, refuse what has none), `setupProcessing` (sample rate, max
   block 64 as the host sends today, 32-bit float, realtime or offline for export),
   `setActive`, `setProcessing`, `process` with parameter changes (IParameterChanges with
   one point per changed parameter per block). Latency from `getLatencySamples` (and the
   restart flag `kLatencyChanged` via IComponentHandler::restartComponent).
3. **Parameters**: the controller's parameter list (ids, titles, units, steps, normalized
   default), values normalized 0-1 both ways, the plugin's own value text
   (`getParamStringByValue`) — the CLAP side still lacks value texts too (old open item).
4. **State**: component state then controller state (IBStream; implement a memory
   stream), saved as one blob in `PluginBlock` (format-tagged; old CLAP blobs unchanged).
5. **Editor**: IPlugView, `isPlatformTypeSupported("X11EmbedWindowID")` on Linux
   (`HWND` on Windows, `NSView` on macOS). VST3 editors are embedded, not floating: the host
   process must create a top-level window (X11 via XWayland on Linux, Win32/Cocoa
   elsewhere) and call `attached`; provide IPlugFrame (`resizeView`) and on Linux
   `Linux::IRunLoop` (register the plugin's fds and timers on the host's main loop; the
   CLAP editor already runs timers and fds every 10 ms, reuse it). A small window crate
   (e.g. x11rb, MIT/Apache, pure Rust) beats raw unsafe; ask the owner before adding it.
   Keep it on top like the CLAP editor (session 5's work).
6. **Instruments**: P4 (a plugin as a track's sound source) is still open for CLAP too;
   do VST3 effects first, instruments together with P4 later (note events, pitch bend).
7. **Export**: `write_wav_part_with` renders plugins offline already (waits for each
   block); VST3 must honour `kOffline` processing mode there.

## Tests

- Unit tests of the scanner (bundle layout per OS, built in a temp dir), the memory
  stream, normalized parameter mapping, state blob tagging (a CLAP blob still loads).
- A real plugin by hand, gated by an env var like CLAP's
  (`GSCORE_TEST_VST3=<bundle>[#class id] cargo test -p gscore-plugin`): find a free VST3
  effect for Linux the owner can install (e.g. from the owner's Downloads: ask; Dragonfly
  and LSP also ship VST3 builds). Never commit a plugin binary.
- A small test VST3 of our own would be ideal (like `examples/test_plugin.rs` for CLAP)
  but needs exporting the COM entry points from Rust: only if the `vst3` crate makes it
  reasonable; otherwise the gated manual test.
- `cargo xtask ci` before handing back.

## Risks and notes

- COM lifetimes: reference counting (`addRef`/`release`) must be exact; a wrong release
  crashes only the host process (watchdog bypasses the plugin), but leaks are silent.
- Some plugins need the controller and component on the same thread (the host's main
  thread), and `process` on the audio thread only: mirror the CLAP thread split in
  `serve.rs`.
- Linux VST3 editors are X11 only; the app stays native Wayland; the editor is a separate
  top-level X11 window owned by the host process.
- Report to the owner in plain words; let the owner hear a VST3 plugin before calling the
  step done (M24's done-when: plays a song through effects of his choice, opens their
  editors, saves and reopens with the same sound, a crashing plugin bypasses itself).
