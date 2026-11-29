# Handover: plugin instruments (M24 step 5 / P4)

> **Status 2026-11-29: built** (CLAP and VST3; Surge XT checked in both formats). See the
> devlog entry "Plugin instruments" and `docs/plugin-hosting.md` ("Step 5 as built").
> The "Other open items" below were done the same day (devlog), except the Windows/macOS
> VST3 editors, which need those machines.

For the next model. Read first: `AGENTS.md` (section 2 rules, the M24 entry),
`docs/plugin-hosting.md` (design and as-built notes), `docs/handoff-vst3.md` (VST3, now
built), and `docs/handoff-plugins-next.md` (the earlier session log). The devlog has the
day-by-day record; the entries from 2026-11-29 are the current state.

## Where the work is

The main checkout `/home/gerrit/git/github.com/Gerrit91/guitarscore` is on branch
**`plugins-next`**, clean, and `cargo xtask ci` passes. It is rebased on `vst3-hosting`:

```
5152ffcc  Plugins: on the mixer buses, completing the sound-chain places
049dd856  Plugins: on the master chain and on drum parts
72d83a13  Mixer: open the plugin's editor from its track's stomp box
2c2fda71  Plugins: show the plugin's own value texts in the parameter view
b5433041  Plugins: a blocklist for libraries that crash while scanned
58d38f1f  Plugins: the app and the CLI host plugins themselves
359b46a2  Merge branch 'main' into vst3-hosting
```

`vst3-hosting` is preserved at `58d38f1f` (VST3 plus the host fix). The owner pushes and
merges; agents do not. Work on a feature branch, never on `main`; commit only when
`cargo xtask ci` passes. Commits end with the attribution line from the conversation's
system reminder. UI changes: let the owner look before accepting snapshots.

## What is done (M24)

- **CLAP and VST3 effects** run in a host process per plugin, with the watchdog, bypass and
  Restart, parameters (with the plugin's own value texts), component/controller state,
  latency, offline export, and editors. VST3 editors are embedded in a top-level X11
  window owned by the host process (`src/vst3/x11.rs`); Windows/macOS editors are not
  built. See `docs/plugin-hosting.md`.
- **Plugin blocks work in every place of the sound plan**: a track's chain, a drum part's
  chain, each mixer bus (reverb, compressor, chorus) and the master. `Owner`
  (`crates/gscore-app/src/plugins.rs`) keys a plugin's control, parameters and editor by
  `Track`, `DrumPart`, `Bus` or `Master`; `ChainOwner`
  (`crates/gscore-app/src/playback/chains.rs`) maps a chain place to its owner. State is
  saved with the song's chain as one undo step; Restart rebuilds that chain.
- **Scan blocklist**: a library that crashes or hangs while scanned is not opened again
  (`Settings::blocked_plugin_libraries`), with an **Allow** button in the Found plugins
  window. A dedicated test CLAP library crashes on purpose.
- **App/CLI self-hosting**: the app and `gscore-cli` always start themselves with
  `--plugin-host`; a stale `guitarscore-plugin-host` from an older build is never used
  (that caused "the plugin did not answer in time" after the VST3 wire changed). Only
  `GSCORE_PLUGIN_HOST` (tests, deliberate) or a non-app tool uses the dedicated host.
- **Value texts**: the describe answer carries the plugin's text per parameter; the
  slider shows it at the described value and the number while moving.
- **Mixer stomp box**: a track with a Plugin block has a window icon beside the stomp box
  that opens or raises the plugin's editor.

Known snapshots for the owner to look at (from these sessions):
`plugin_list_table` (Format column), `compressor_bus_window`, `reverb_bus_window`,
`chorus_bus_window` and `mixer_stomp_reverb_bus` (the Plugin choice/button).

## The next task: P4, a plugin as a track's sound source

This is the last large piece of M24's done-when: "plays a song through CLAP effects and an
instrument of their choice". Design note step 5 in `docs/plugin-hosting.md`; P4 in
`docs/handoff-plugins.md`. CLAP first, then VST3.

### What exists and what has to change

- **The engine choice.** `gscore_play::TrackEngine`
  (`crates/gscore-play/src/performance.rs`) is `SoundFont`, `Modelled(StringKind)` or
  `MidiOut`; it is `Copy` and used for matching in the app/audio. The song's choice is
  stored as an id string (`SoundEngine` in `crates/gscore-app/src/app/song_state/mod.rs`,
  `settings::engine_id`/`engine_from_id`); the engine enum need only gain a unit `Plugin`
  variant, while the plugin descriptor and state live in the app's `TrackSound`/tone.
- **The source.** The Sound chain window's first box chooses MIDI synth / modelled strings
  / MIDI out (`crates/gscore-app/src/app/sound_chain.rs`, `track_engine.rs`). The first box
  gets a Plugin choice, with an instrument chooser (filter `Listed::is_instrument()`),
  the same parameter view/editor, and a plugin saved as `PluginBlock`-like data (library,
  id, name, vendor, state, values). A missing plugin falls back to the SoundFont with a
  message the user can act on.
- **Feeding notes.** `gscore-play::Performance` already has the per-note events (track,
  string, fret, pitch, start/end, bends, slides, vibrato, damping, ...); the MIDI and
  SoundFont paths derive from it. The plugin instrument must receive the same events at
  sample offsets inside each block, not the already-quantized MIDI:
  - **CLAP:** note ports (`clack-extensions` "note-ports"), `InputEvents` with
    `NoteOnEvent`/`NoteOffEvent`, note IDs, and pitch/expression (note expressions or
    MIDI 1 pitch bend), plus transport/tempo. `clack-host`'s `PluginAudioProcessor`
    already processes `InputEvents`; the host's `Processor` currently only takes audio.
  - **VST3:** an `IEventList` with note-on/off events, note IDs and pitch-bend/note
    expression events, and a `ProcessContext` with the song's tempo, time signature and
    playing/loop state (the current context is fixed at 120 BPM, 4/4). An instrument has
    no audio input bus: `vst3::Effect::new` currently refuses a plugin without an input,
    and `Processor` assumes input buses — add an instrument path (output bus only,
    `numInputs = 0`).
- **Host protocol.** `wire.rs` `ToHost`/`FromHost`, `serve.rs` (main and audio threads),
  `remote.rs` (app side). Add note events and transport to the block (`ToHost::Process`
  or a compact `Notes` side channel), with caps, sample offsets and note IDs. The audio
  thread's `Processor` buffers events (preallocated; no allocation while processing).
  `RemoteEffect` must still never wait on the audio thread.
- **The track chain.** An instrument's output goes through the track's effect chain, trim,
  fader and sends, as the modelled strings and SoundFont do. `ExternalBlock` is a chain
  block with stereo input; an instrument needs a source that *fills* silence (or a new
  `InstrumentBlock`/`InstrumentSource` in `gscore-guitar` implemented by
  `gscore-audio`). Keep `gscore-guitar` pure and wasm-clean; the plugin types stay in
  `gscore-audio`/`gscore-plugin` (both native only).
- **Latency.** The host process adds 512 frames; an instrument's own latency adds to it.
  The track chain's latency is already made up by the compensation delay lines; check that
  an instrument source's latency is included in `Meters::compensation`/export offset.
- **Export.** `gscore-cli wav`/the app's WAV export build chains with plugins offline
  (`write_wav_part_with`, `ExternalBlock::set_offline`). An instrument must render the
  same note events in offline mode (no device clock).
- **Tone/song state.** The plugin instrument is part of the track's sound (the song's
  `TrackSound`/`GuitarScore` state), not the GP file, like the effect blocks. Old songs
  without it load unchanged; a song with a missing plugin falls back.
- **UI/editor.** Reuse `plugin_view` for parameters and the editor. Add an `Owner` variant
  for the track source (e.g. `Instrument { track }`) so its control/editor/state are keyed
  apart from a chain place. The mixer strip and track panel source labels should say the
  plugin's name.

### Suggested order

1. A **CLAP instrument** with note ports and a **test CLAP instrument** (a sine or gain
   that responds to note on/off and pitch bend), a track source and the chain path; test
   note timing, pitch, latency and state without any installed plugin.
2. **VST3 instrument** with `IEventList`, output-only buses and tempo/transport; a test
   VST3 instrument (extend `examples/test_vst3.rs` or add one) or the gated manual test.
3. A real instrument by hand. There is **no instrument plugin in the owner's Downloads**
   (only Dragonfly and LSP effects), so ask the owner to install one (Surge XT, Vital,
   Dexed, Helm, ...) or use a free CLAP/VST3 instrument. Never commit a plugin binary.
4. UI/state polish, missing-plugin fallback, export, snapshots.

## Other open items (after P4)

- **Bus/drum-part plugin latency in the export offset** (a master plugin's latency is
  added; a bus's and a drum part's are not). Design note P7.
- **Windows/macOS VST3 editors** (Linux X11 is done; `has_editor` says no elsewhere).
- **A live restart when a plugin changes its latency while playing** (`Requests.restart`
  is read but the host does not remake the plugin around the audio thread).
- The owner's **ear** on the plugin blocks, the Mix knob, the value texts and the earlier
  inaudible-playback/repeated-stop cases.
- *Done 2026-11-29:* the **Found plugins** table's sort/filter/resizable columns/"Copy location" (session 5
  owner list), and the effect chooser as that table.
- P6 (scaling/release) needs real Windows/macOS machines.

## Tests and tools

- **Full definition of done:** `cargo xtask ci` (fmt, clippy `-D warnings`, workspace
  tests, layers incl. wasm). The browser has no plugins; `gscore-play`/`gscore-guitar`
  must stay wasm-clean.
- Plugin tests: `cargo test -p gscore-plugin` (test CLAP/VST3 plugins and the crash
  library); gated real plugins:
  ```bash
  GSCORE_TEST_CLAP="$HOME/Downloads/dragonfly-reverb-3.2.10-linux-x86_64/dragonfly-reverb-3.2.10/DragonflyHallReverb.clap" \
    cargo test -p gscore-plugin --test test_effect
  GSCORE_TEST_VST3="$HOME/Downloads/dragonfly-reverb-3.2.10-linux-x86_64/dragonfly-reverb-3.2.10/DragonflyHallReverb.vst3" \
    cargo test -p gscore-plugin --test test_vst3
  GSCORE_TEST_VST3="..." DISPLAY=:0 cargo test -p gscore-plugin --test test_remote a_real_vst3_editor
  ```
  LSP: `~/Downloads/lsp-plugins-1.2.37-Linux-x86_64/{CLAP/lsp-plugins.clap,VST3/lsp-plugins.vst3}`.
- `gscore-cli plugins --check <folder>` lists and checks effects (198 LSP VST3, 4
  Dragonfly passed on 2026-11-29).
- App snapshots: `UPDATE_SNAPSHOTS=1 cargo test -p gscore-app --test test_app <name>` or
  `--test test_multitrack`; look at the PNG before accepting. `kittest.toml` sets the
  tolerance.
- Current snapshots changed by this work (look): `plugin_list_table`,
  `compressor_bus_window`, `reverb_bus_window`, `chorus_bus_window`,
  `mixer_stomp_reverb_bus`.

## Pitfalls

- **Stale host binaries.** The app/CLI now host themselves; do not reintroduce a
  `guitarscore-plugin-host` preference. A stale host answered in an old wire layout and
  looked like "the plugin did not answer in time". `GSCORE_PLUGIN_HOST` is the deliberate
  override/test path.
- **`Effect::new` refuses no-input plugins** (instruments). Add a separate instrument
  path rather than weakening the chain-block check.
- **COM lifetimes** (VST3): the module is unloaded after every object; the module field
  is last in `Effect`. `addRef`/`release` must be exact; a crash only takes the host
  process, but leaks are silent.
- **Audio thread:** no allocation, locks, I/O or panics. Note events must be queued in
  preallocated buffers; the `RemoteEffect` pipeline must keep its fixed delay.
- **`gscore-play` is wasm:** do not put plugin paths, `std::fs`, threads or
  `gscore-plugin` types there. The plugin choice is data/ids; the native implementation
  is in `gscore-audio`.
- **`TrackEngine` is `Copy`** and matched exhaustively in several places; a unit `Plugin`
  variant and a separate app-side descriptor is the smallest change.
- **Unknown data:** the plugin's state is an opaque blob with the tone/song state, never
  in the GP file. Preserve old CLAP/VST3 blobs (VST3 is tagged `GV3\0`).
- **Owner's files:** check `corpus/` by hand for import/save changes; plugin work does
  not touch GP files.
