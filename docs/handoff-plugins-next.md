# Handover: plugin hosting (M24), 2026-11-29 (session 2)

> **Current state (2026-11-29, after VST3 and the sound-chain work):** read
> `docs/handoff-plugins-instruments.md` first. VST3, the host fix, the scan blocklist,
> value texts, the mixer editor icon and plugin blocks on every chain place (track, drum
> part, bus, master) are built; the next task is P4, a plugin as a track's instrument.

Read first: `AGENTS.md` (section 2 rules, the M24 entry), `docs/plugin-hosting.md` (design
and as-built notes), and `docs/handoff-plugins.md` (the owner's original package list, with
status notes). The devlog has the day-by-day record (`docs/devlog.md`, entries for
2026-11-29).

Branch `plugins-settings`; the owner pushes and merges, agents do not. The working tree is
clean; the last commits are:

```
728f16aa Plugins: resync the audio pipeline after lost blocks
ae94a122 Plugins: a found-plugins window with hiding, saved tones in the sound chain, dialogs...
a5949ea5 Plugins: settings and folders, the entry always listed, editors one click away...
```

`cargo xtask ci` passes (fmt, clippy `-D warnings`, the workspace tests, `xtask layers`
including the wasm checks). `cargo xtask web --smoke` was **not** run this session; the
wasm app was checked with
`cargo check -p gscore-app --lib --target wasm32-unknown-unknown --no-default-features
--features web` and builds.

## What landed this session

### P1 — one plugin setting, folders, and a found-plugins window

- Settings › Audio I/O: one "Plugins (CLAP, VST3)" switch and the user's folder list
  (Add folder… through rfd, Remove). `Settings::plugin_folders` is searched before the
  standard folders (`CLAP_PATH`, `~/.clap`, `/usr/lib/clap`, …). The JSON key `plugins` is
  unchanged, so old settings load.
- "Found plugins…" opens the new window in `crates/gscore-app/src/app/plugin_list.rs`:
  every plugin in a table (eye to hide/show, name, maker, version, kind, where, id), a
  "Rescan folders" button and a "Plugin folders…" jump to Settings. Hiding is
  `Settings::hidden_plugins` (`library#id`); the chooser and the add-block menu leave
  hidden effects out, a block already holding one keeps playing.
- The plugin scan now lists instruments too (`Installed.plugins`); the effect chooser
  filters `is_effect()`.
- Tests: `plugin_folders_round_trip_and_are_cleaned`,
  `the_users_folders_come_before_the_standard_ones`,
  `the_found_plugins_window_opens_from_the_settings`.

### P2 — Plugin always in the add-block menu

- The board's empty-place menu and the track panel's "+ Add a block" always list Plugin.
  `PluginOffer` (`sound_chain.rs`) carries usable/scanning/reason; greyed with a tooltip
  when plugins are off, while scanning, or when nothing is installed (it names every
  folder searched).
- The `sound_chain_add_menu` snapshot is unchanged.
- Drum parts, buses and the master still have no Plugin entry: those chains have no plugin
  host behind them yet (design note step 2 open).

### P5 — editor buttons

- The board's block context menu has Open editor / "Bring editor to front"; the track
  panel's block row has a floating-window icon button. Opening an already-open editor calls
  `gui.show` again to raise the plugin's window. The parameter view's Open/Close stays.
- Still open: an editor entry in the mixer stomp box (its click still opens the Sound chain
  window). The mixer rows/strips do not carry the chain, so this needs plumbing for the
  first plugin block.

### P7 — export offset

- `write_wav_part_with` drops the frames the mix is held back (largest track-chain plugin
  latency, plus the master chain's) at the front and renders as many more at the end.
  Test: `wav::tests::a_late_plugin_does_not_shift_the_rendered_song`.
- Still open: the playing cursor runs ahead of the compensation (owner decision), and a
  plugin on a bus or drum part is not part of the export offset.

### P8 — saved tones, moved out of Settings (owner's correction)

- The Settings list was wrong and is gone. The Sound chain window's Tone menu now has a
  pencil and a trash can on every saved tone (rename and delete, both confirmed). The track
  panel's tone table has a trash can on every saved row too (besides right-click delete).
- `GuitarScoreApp::delete_saved_tone` / `rename_saved_tone` are shared; a renamed tone
  follows in each tab's basis and choice.
- Tests: `a_saved_tone_can_be_renamed_in_the_sound_chain_menu`,
  `a_saved_tone_is_deleted_from_the_sound_chain_menu_after_confirming`,
  `a_saved_tone_is_deleted_from_the_tone_table_after_confirming`.

### Side quests from the owner

- **File dialogs remember their last folder** (`Settings::last_dialog_dir`, kept across
  runs; a folder that is gone is ignored). `Tasks` holds the shared last-dir and starts
  every rfd dialog there.
- **Only one dialog at a time**: `Tasks::spawn_dialog` refuses a second dialog; while one is
  open, the app ignores keys and a full-screen egui sheet takes clicks so nothing behind it
  changes. Tests: `a_dialog_remembers_where_the_last_one_ended`,
  `only_one_dialog_is_open_at_a_time`.
- **Tests are silent**: `gscore-audio::silent_output()` recognizes a cargo test binary
  (path under `target/.../deps` or `target/.../build/<crate>/<hash>/out`). The internal
  synthesizer and the tuner render the whole callback (engine, clock, meters, timing all
  still exercised) and then write silence to the device. MIDI output is untouched, so MIDI
  tests still send. Test: `tests::a_cargo_test_binary_is_silent`.

### The owner's playback symptoms (open editor, repeated Stop/Start)

Owner report: with Dragonfly Hall Reverb, opening the plugin editor during playback made
the playback inaudible; Stop/Start 3-4 times also stopped it. Three changes in
`crates/gscore-plugin` address the mechanisms:

1. **Host reader hands sound blocks straight to the audio thread** (`serve.rs`). Before,
   the host main thread fetched `Process` messages and forwarded them; an editor call that
   kept that thread busy starved the audio. Only Start/Describe/Scan/OpenEditor/CloseEditor
   go through the main thread now. `Host::work` is the shared audio work sender.
2. **Packets the app-side audio is not taking are recycled** (`remote.rs`,
   `read_blocks`). They used to be dropped, shrinking the free pool; after enough stops or
   a burst the plugin had no packets left.
3. **The app-side pipeline resyncs after lost blocks** (`remote.rs`, `seq_turn`). If a
   returned block is more than `PIPELINE` blocks ahead of the expected one, it jumps to it
   instead of waiting forever; waiting advanced the expectation at exactly the rate the
   host sent, so a one-time gap was permanent. Unit-tested in `remote.rs`.

A gated manual test now checks the real path:
`GSCORE_TEST_CLAP="$HOME/Downloads/dragonfly-reverb-3.2.10-linux-x86_64/dragonfly-reverb-3.2.10/DragonflyHallReverb.clap"
cargo test -p gscore-plugin --test test_remote a_real_plugins_editor -- --nocapture`
(opens a window; skipped when the env var is unset). It passed here. **Ask the owner to
retest the inaudible-playback and repeated-stop cases**; if it still happens, the next
place to look is `RemoteEffect`'s `expected/next_seq` accounting against the actual
`SynthPlayer` stop path, and whether the host is killed by the watchdog.

## Still open (roughly in the owner's order)

- **P3 — VST3 hosting** (large). Not started. Design is in `docs/plugin-hosting.md`:
  `vst3` crate (coupler-rs, MIT/Apache-2.0), host code in `gscore-plugin`, same host
  processes, `PluginBlock` gets a format field (default CLAP), scan `.vst3` bundles,
  process stereo effects, parameters, component+controller state, latency, editor through
  `IPlugView` with `Linux::IRunLoop` on X11. Recheck the VST 3 SDK license first. The
  unsafe exception must grow to the VST3 module; update `xtask/src/unsafe_check.rs`.
- **P4 — a plugin as a track's instrument** (large). Not started. Needs CLAP note ports,
  note expressions for bends/slides, tempo/transport, the engine's fourth `TrackEngine`,
  saved tone state, SoundFont fallback. Builds on the host process.
- **P7 — plugin settings as DAWs take them** (owner agreed 2026-12-02). Done: the host
  no longer asks an open editor's plugin for its state every second (Padshop changed it
  every second by itself and flooded the history). The state comes when the editor
  closes, and when the app asks (`GetState`): before saving (waited for, at most 1 s) and,
  while an editor is open, at the autosave interval (into the recovery journal). Several
  reports in a row are one undo step (`c57d1a01`). Still open: one undo step per gesture
  (VST3 `beginEdit`/`endEdit` on `IComponentHandler`, CLAP param gesture events), and a
  change that is no parameter only marking the song changed (VST3
  `IComponentHandler2::setDirty`, CLAP `state.mark_dirty`).
- **P6 — Windows/Linux scaling and release packages** (investigation). Not done: editor
  `gui.set_scale` behavior, GDK_SCALE/Xft.dpi on XWayland, per-monitor DPI on Windows,
  starting the host from the AppImage/Windows package. Needs real machines.
  Windows, checked 2026-12-01 on a 175 % screen: the host package starts and plays (Surge
  XT, Waves); the host is DPI-aware from its start (before a plugin loads). A VST3 editor
  without `IPlugViewContentScaleSupport` (an old Waves TrueVerb) gets its window at the
  size it reports, as JUCE's host does: sharp, at 100 %. Stretching it by Windows does not
  work: in the GDI-scaled and the unaware thread setting alike the window grew and
  TrueVerb's OpenGL/DirectX picture stayed at 100 % in a corner, black around it (and once
  the app crashed in the AMD driver). Cubase shows it at 175 %, by means not known; newer
  Waves plugins scale themselves.
- **P5 remainder**: mixer stomp box editor entry.
- **P2 remainder**: plugins for drum parts, buses and the master (also the design note's
  open step-2 items), plus their chain knobs/latency.
- **P7 remainder**: decide with the owner whether the playing cursor should be delayed;
  bus/drum-part plugins in the export offset.
- **Older open**: blocklist for libraries that crash while scanned; the plugin's own
  value texts; a VST3 test plugin.

## Where to look / how to work

- `crates/gscore-app/src/app/plugin_list.rs` — the found-plugins window and hiding.
- `crates/gscore-app/src/app/plugin_view.rs` — choosing, parameters, editor; `PluginPanel`
  filters hidden plugins.
- `crates/gscore-app/src/plugins.rs` — `Plugins` (scan result, controls, editor requests),
  `Listed` (with `version`/`key`), `plugin_key`.
- `crates/gscore-app/src/app/sound_chain.rs` — `PluginOffer`, the board menu, tone menu
  rename/delete, editor opening, `plugin_offer`.
- `crates/gscore-app/src/app/tone_picker.rs` / `table.rs` — saved tone rows and their trash
  can (`PickerAnswer.delete`).
- `crates/gscore-app/src/tasks.rs` — dialogs (`spawn_dialog`, `last_dir`) and the silent
  test detection is in `crates/gscore-audio/src/lib.rs` / `synth_player.rs` / `tuner.rs`.
- `crates/gscore-plugin/src/serve.rs` — host threads and direct block dispatch.
- `crates/gscore-plugin/src/remote.rs` — host process client, packet pool, `seq_turn`
  resync.
- `crates/gscore-plugin/src/editor.rs` — the floating editor.

UI changes: let the owner look before accepting snapshots (`UPDATE_SNAPSHOTS=1` only with
approval). Plugin tests with a real library are manual via `GSCORE_TEST_CLAP=<file>[#id]`.

## Owner preferences from this session

- Saved tones do not belong in Settings › Audio I/O; they belong with the tones (Sound
  chain window / track panel), as above.
- The plugin list should be an extra window with a table, folder rescan and an eye to hide.
- Only one file dialog at a time, and the app should be locked while it is open.
- File dialogs should start where the last one ended.
- Tests must not play through the speakers, but **do not sacrifice tests** for that: the
  engine and timing still run, only the device buffer is silenced.
- The owner hears problems first; verify UI/audio changes on the real machine when possible.

## Session 3 (2026-11-29): review fixes and the owner's UX notes

Done on `plugins-settings` (02ec0112, 93c38594, 198e805a): the code review's five bugs
(reader thread ending silently, host work sender before its thread, export offset over
MAX_COMPENSATION, dialog lock lifted by other jobs' failures, tone rename/delete across
kinds), plugins on by default, one-size buttons in the plugin view, scroll bars only when
needed, the Found plugins window movable and without its own Close, "Played with" is
"Variants" under the kind tiles, saved-tone rename/delete beside the save buttons
(delete confirmed), a divider in Settings › Audio I/O after the Synthesizer/MIDI part.
Four snapshots updated: the owner should look at them (sound_chain_strings,
sound_chain_strike_bass, sound_chain_add_menu, mixer_stomp_track). Full `cargo xtask ci`
was not run after the last commits; app, plugin and audio tests and clippy pass.

Open from the owner's notes (in his words where useful). **Owner, 2026-11-29: "Yes, I want
all of your points that you wrote up"**: every item below is approved, the Mix knob in
item 2 included (dry/wet on every plugin block, default 100 % wet). Done since: the track
panel's chain row icons and mute toggle are as tall as the block's row (13 snapshots).

1. **Variants table height**: in `sound_chain_strings` only the first row shows; the
   "Computed" row looks cut off by the window's height. Check by eye; make the window grow
   or the table show every row.
2. **Blend a plugin with the dry sound**: "I do not see where I can blend in the plugin
   with the original sound, not sure if we should always offer it". Proposal: a Mix knob
   (dry/wet, default 100 %) on every plugin block, run in the chain around the external
   block (`gscore-guitar` chain_run: keep a dry copy of the stretch). Ask the owner.
3. **Plugin table style and categories**: the Found plugins table should look like the
   edit panel's table (`app/table.rs`) and group plugins by category like the edit panel
   (CLAP features: reverb, delay, distortion, eq, compressor, instrument, ...).
4. **Locked interface while a file dialog is open**: show why (a tooltip or a note on the
   lock sheet: "A file dialog is open") and, if possible, a click brings the dialog to the
   front (rfd gives no handle; maybe parent the dialog to the main window with
   `set_parent`, which also keeps it on top).
5. **Always on top**: plugin editor windows and file choosers should stay on top of the
   app by default (for plugins maybe a setting). File choosers: rfd `set_parent(&window)`
   with the eframe window handle. Plugin editors (other process, X11 on Linux): CLAP
   `gui.set_transient` with the app's window id (X11 window of the app under XWayland is
   not available when the app is native Wayland; check), Windows: owner window HWND.
6. **Keyboard shortcuts window**: the table should use the window's full width.
7. Earlier still open: P3 VST3, P4 plugin instruments, P6 scaling checks, mixer stomp box
   editor entry, plugins for drum parts/buses/master, the "none found" state of the
   effect chooser.

8. **Strike knobs grey when recorded plucks play** (owner 2026-11-29: "If the strike knobs
   do not work for string kinds that are not computed, we must grey out the knobs and
   indicate that these have no effects"). `string_sound.rs` `sound_knobs`, Strike group:
   with recorded plucks (`StringSound::pluck`, `None` = the kind's preset: bass, electric,
   steel play recorded; nylon has no recorded set) pick position + spot choice, hardness,
   roundness, pick noise and attack pitch do nothing for picked notes. Palm mute and palm
   bridge still work (palm mutes, dead notes and harmonics are always computed). Split the
   group: greyed strike knobs (`ui.disable()` in their own wrapped row) with a weak note
   ("Recorded plucks play the picked notes: these shape only palm mutes, dead notes and
   harmonics"), then the palm knobs enabled. The Output tab's tone, resonance and low cut
   are also ignored for recorded notes (`string.rs`: a recorded pluck brings its own
   output filters); grey those the same way. Snapshots change; owner looks first.

## Session 4 (2026-11-29): the approved list, items 1-6 and 8 done

All on `plugins-settings`; `cargo xtask ci` passes (fmt, clippy `-D warnings`, tests,
layers, wasm). Commits, in order:

```
abf86c9c Shortcuts window: the table spans the window's full width           (item 6)
b475ff19 Snapshots: note_tools follows the chain row's taller icons            (missed by dcb1ff12)
14035fae Sound chain: every Variants row shows for modelled strings            (item 1)
34a92ad2 Strings: strike and tone knobs greyed while recorded plucks play      (item 8)
03b4d75f Dialog lock: a note says a file dialog is open                        (item 4)
766e112a File dialogs and plugin editors stay in front of the app              (item 5)
29af0e75 Plugin blocks: a Mix knob blends the plugin with the dry sound        (item 2)
344a3b16 Sound chain: a saved tone's rename and delete always show             (owner note)
d61c0703 Found plugins: the side panels' table style, grouped by category      (item 3)
```

Notes per item:

- **6** `shortcuts.rs`: `column_widths` gives command/keys/buttons widths; the header
  cells set them. No snapshot (test: `the_shortcut_table_spans_the_window`).
- **1** `sound_chain.rs`: `STRINGS_EDITOR_HEIGHT` 320 for a track played by modelled
  strings (EQ chains keep 430); `min_scrolled_height` on the knob area so a growing
  window does not flash a scroll bar. The window is 70 px taller for string tracks.
- **8** `string_sound.rs`: `sound_knobs(.., recorded)`; split into `strike_knobs`,
  `palm_knobs`, `bridge_knob`, `output_filter_knobs`, `level_knob`; `knob_row(enabled)`.
  Three track panel tests and one app test now dial the palm mute (pick position is
  greyed for the electric's recorded pick). Test:
  `strike_and_tone_knobs_grey_while_recorded_plucks_play`.
- **4** `app/mod.rs` `dialog_lock_sheet`: a popup note near the bottom and the same text
  as the sheet's tooltip; cursor "not allowed". Raising the dialog on a click is left to
  the desktop: with item 5 the dialog is the app's child, which GNOME/KDE keep in front
  and focus. Test: `the_locked_app_says_a_file_dialog_is_open`. Not checked by eye on a
  real desktop.
- **5** `tasks.rs` `set_dialog_parent` (rfd base dialog with the eframe window as parent,
  refreshed each frame); `native_window_id` (X11 id or HWND) goes with `OpenEditor` to the
  host (`wire.rs` u64, 0 = none), which calls `gui.set_transient` (`editor.rs`, unsafe,
  SAFETY comment; `xtask/src/unsafe_check.rs` lists `src/editor.rs`; design note updated).
  **Owner check:** on native Wayland (the usual Linux desktop) the app has no X11 id, so
  plugin editors still float on their own; under X11 (`WINIT_UNIX_BACKEND=x11`) and on
  Windows they should stay above the app. No setting was added (the handover said
  "maybe"); add one if the owner wants editors free. File dialogs should now stay in
  front on Wayland too (xdg-foreign): please check on GNOME/KDE.
- **2** `gscore-guitar/src/external.rs` `Instance` (block + dry ring), `chain_run.rs`
  passes `settings.impulse.mix` (the place's mix, 1 for every plugin block made or saved
  before). Plugin view: a Mix knob under the plugin's name (`plugin_view.rs` `mix_knob`).
  Tests: `the_mix_blends_the_block_with_the_dry_sound`,
  `the_dry_sound_waits_for_a_late_block`,
  `turning_the_mix_down_while_playing_finds_the_dry_sound_ready`,
  `the_mix_knob_blends_a_plugin_with_the_dry_sound`. Not heard on the real machine yet.
- **Owner note "trash can and rename icon missing"**: they showed only for a saved tone
  chosen or saved inside the window. `working_tone` now also takes the saved tone the
  track plays or was dialed in from (so Save also writes over it then). Test:
  `a_saved_tone_chosen_in_the_track_panel_has_its_rename_and_delete_in_the_window`.
- **3** `plugin_list.rs`: `CATEGORIES` maps CLAP features to groups; rows painted like
  `table.rs` (one surface, soft lines, hover), group headers from
  `tone_picker::group_header` (now `pub(super)`), folded groups kept in egui temp data.
  Tests: `plugins_are_grouped_by_their_clap_features`,
  `the_found_plugins_table_matches_its_snapshot`.

**Snapshots for the owner to look at** (regenerated with `UPDATE_SNAPSHOTS=1`):

- changed by item 1 (string tracks' window taller): `mixer_stomp_track`,
  `sound_chain_add_menu`, `sound_chain_cab`, `sound_chain_delay`, `sound_chain_dragging`,
  `sound_chain_pickup`, `sound_chain_room`, `sound_chain_strike_bass`,
  `sound_chain_strings`;
- `note_tools` (the chain row's taller icons from dcb1ff12, not updated then);
- new: `sound_chain_strike_recorded` (item 8), `plugin_list_table` (item 3).

Still open:

- **Item 7 / P3 VST3**: not started. Recheck the VST 3 SDK license first; `vst3` crate
  0.3.0 (MIT OR Apache-2.0). The unsafe file list will grow again.
- P4 plugin instruments, P6 scaling checks, the mixer stomp box editor entry, plugins on
  drum parts/buses/master, the effect chooser's "none found" state (unchanged).
- The owner's ear: the Mix knob, and the earlier inaudible-playback/repeated-stop cases.

## Session 5 (2026-11-29): automatic song loudness; the rest of the list is open

The owner's four requests of 2026-11-29 (all approved, in this order). Done: **1**. Stopped
for budget before 2-4.

1. **Automatic song loudness** (done). Settings › Audio I/O, last line: "Even out song
   loudness" (`Settings::auto_loudness`, on by default). Code:
   `crates/gscore-audio/src/loudness.rs` (meter, `measure_loudness`, `RenderChoices`),
   `wav.rs` (`render_part_with`, `BusChoices::loudness_db`), `mixer.rs`
   (`set_loudness_gain`, `LOUDNESS_RANGE_DB`, glide), `Command::LoudnessGain`,
   `SynthPlayer::set_loudness_gain`; app: `app/song_loudness.rs` (debounce, job,
   setting line), `Playback::set_loudness_gain` / `sound_fingerprint` (`playback/chains.rs`).
   Target -14 LUFS measured before the master chain; with the default master the songs
   land at -13.0 to -13.8 LUFS (see devlog). The browser build has no measurement (gain 0).
   Tests: `gscore-audio` loudness tests (meter, gain heard, clamp, cancel), app unit tests
   (gain for quiet/loud, clamp, debounce, setting line), settings round trip,
   `an_open_song_is_measured_plays_levelled_and_the_setting_turns_it_off`.
   **Owner check by ear:** True Colors and a band song one after the other should now
   play about equally loud; a gain change after an edit should glide, not jump. Measuring
   costs one CPU core for ~20 s per song (release) after opening or editing.
2. **Plugin editors on top on Wayland** — not started. Findings: this machine is GNOME
   on Wayland with `DISPLAY=:0` (XWayland) and Dragonfly plugins in `~/.clap`, so it can be
   tried here. Plan: x11rb 0.13.2 (already in Cargo.lock through winit, MIT/Apache, pure
   Rust `RustConnection`, `default-features = false, features = ["res"]`) in
   `gscore-plugin`, no unsafe: in the host process find the editor's top-level window
   (`_NET_CLIENT_LIST` entries whose `_NET_WM_PID` is the host's pid, else XRes client ids
   by pid, else the title the host suggests) and send the EWMH `_NET_WM_STATE` add/remove
   `_NET_WM_STATE_ABOVE` client message to the root (Mutter is XWayland's window manager
   and honours it). To keep it above the app only, a new wire message
   `ToHost::KeepAbove(bool)` sent when the app's window gains/loses focus; only when there
   is no parent id (X11/Windows keep `set_transient`).
3. **Plugin chooser as the Found plugins table** — not started.
4. **Found plugins table: sort, filter, resizable columns, "Copy location"** — not
   started; share the table code with 3.

Changed snapshots: none (the setting is the last line of the Audio I/O tab; no snapshot
covers that tab's end). `cargo xtask ci` was not run in full this session; gscore-audio and
gscore-app tests and clippy were.
