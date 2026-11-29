# Handover: finishing plugin hosting (M24)

> **Continuing after 2026-11-29:** see `docs/handoff-plugins-instruments.md` for the
> current state and the next task (P4, plugin instruments); `docs/handoff-plugins-next.md`
> has the earlier session log.

Owner's list, 2026-11-29. Read first: `AGENTS.md` (section 2 rules, M24 entry),
`docs/plugin-hosting.md` (design, what is built, the unsafe exception). State today: CLAP
effects work as chain blocks (host process per plugin, watchdog, Restart, floating editor,
latency made up, parameters in egui). Open from the design note: step 5 (a plugin as a
track's instrument) and step 6 (VST3). Work on a feature branch; `cargo xtask ci` is the
definition of done; UI changes: let the owner look before snapshots.

Each package below stands alone unless it names another.

## P1 One plugin setting and plugin folders (small)

- Today: Settings › Audio I/O has the switch "CLAP plugins (experimental)"
  (`crates/gscore-app/src/app/settings_window.rs` ~863, `Settings::plugins`); folders come
  from `gscore_plugin::scan::default_dirs` (`CLAP_PATH`, `~/.clap`, `/usr/lib/clap`; the
  hint text is in `plugin_view.rs` ~345).
- Wanted: one switch "Plugins (CLAP, VST3)" and a list of plugin folders the user edits
  (add with a folder dialog, remove), one list for every format, searched before the
  standard folders (CLAP's and, once P3 exists, VST3's: `~/.vst3`, `/usr/lib/vst3`,
  `%COMMONPROGRAMFILES%\VST3`, `/Library/Audio/Plug-Ins/VST3`). Keep the setting's JSON
  key working for old settings files (serde default / alias). Rescan when the list
  changes. Tests: settings round trip, scan uses the folders.
- *Done 2026-11-29 on branch `plugins-settings`*: "Plugins (CLAP, VST3)" switch, folder
  list with Add folder… (rfd) and Remove, stored as `Settings::plugin_folders` (serde
  default; `plugins` key unchanged), searched before the standard folders; a change
  rescans. Tests: `plugin_folders_round_trip_and_are_cleaned` (gscore-app) and
  `the_users_folders_come_before_the_standard_ones` (plugins.rs). VST3 folders join
  `default_dirs` with P3.
- *Added the same day*: "Found plugins…" opens a window of every plugin found in a table
  (eye to hide/show it in the chooser, name, maker, version, kind, where), with "Rescan
  folders" and a jump to the folder list. Hiding is `Settings::hidden_plugins`
  (`library#id`), kept across runs; the window is also reached from a Plugin block's
  chooser. Test: `the_found_plugins_window_opens_from_the_settings`.

## P2 "Plugin" always in the add-block menu (small)

- `sound_chain.rs` ~1690: the entry is only listed `if plugins` (setting on). Always list
  it; disabled (greyed, with a tooltip saying why: plugins off in Settings, or none found
  in the folders, naming them) when it cannot be used. Same in the side panel's
  "+ Add a block" list and for drum parts, buses and master if they get plugins.
  Snapshot test `sound_chain_add_menu` changes.
- *Done 2026-11-29 on branch `plugins-settings`* for the board's menu: always listed,
  greyed while plugins are off (tooltip: turn them on in Settings). *Then completed the
  same day*: the track panel's "+ Add a block" list has the entry too, and both grey it
  with "no plugins found" naming every folder searched (`PluginOffer`,
  `GuitarScoreApp::plugin_offer`). The snapshot `sound_chain_add_menu` is unchanged (the
  entry's label did not move). Drum parts, buses and master still offer no plugin (step 2
  open in the design note), so they have no entry yet.

## P3 VST3 hosting (large)

- Design decided (owner 2026-11-27, `docs/plugin-hosting.md` "VST3"): the `vst3` crate
  (coupler-rs, MIT/Apache-2.0, bindings only) and our own host code in a VST3 module of
  `gscore-plugin`, run in the same host processes as CLAP (`serve.rs`, `wire.rs` stay
  format-neutral). The unsafe exception grows to that module: every unsafe block with a
  SAFETY comment; add the file to the allowed list in `xtask/src/unsafe_check.rs`.
  Check the VST 3 SDK licence (MIT since 3.8) again before adding the crate.
- Scope: scan `.vst3` bundles (per-platform layout), describe, process stereo effects,
  parameters, state blob (component + controller), latency, editor (IPlugView: X11 window
  on Linux via `IPlugFrame`/run loop; the host must provide `Linux::IRunLoop`, HWND on
  Windows, NSView on macOS). `PluginBlock` needs a format field (default CLAP for old
  tones). Test with a free VST3 effect by hand (e.g. the owner's Downloads); automated
  tests need a small test VST3 or stay manual with an env var like `GSCORE_TEST_CLAP`.

## P4 Plugin instruments as a track source (large; design note step 5)

- Today the first block of a track's chain chooses the source: MIDI synth, PM synthesis,
  MIDI out (`sound_chain.rs`, `track_engine.rs`, `gscore_play::TrackEngine`). Add a fourth,
  "Plugin": an instrument plugin (CLAP note ports first, then VST3 via P3) fed the
  track's notes as note events, bends/slides as pitch expressions (CLAP note expressions;
  MIDI pitch bend for VST3), tempo and transport; its output goes through the track's
  chain. Offline export renders it (as effects already do). Saved with the song state /
  tone like the effect block. Missing plugin: fall back to the SoundFont with a message.

## P5 Editor buttons (small)

- Today "Open editor" / "Close editor" is only inside the plugin block's parameter view
  (`plugin_view.rs` ~230). Wanted: a button on the plugin's box on the board (and its
  context menu), on the side panel's block row, and in the mixer stomp box menu, so the
  floating window opens in one click. "Bring to front" if it is already open.
- *Done 2026-11-29*: the board's block context menu has "Open editor" (or "Bring editor to
  front" when it is open); the track panel's block row has a floating-window button; the
  parameter view stays. Opening an editor that is already open calls `gui.show` again,
  which raises the plugin's window in most plugins (CLAP has no separate "raise"). Still
  open: the mixer stomp box has no context menu yet (its click opens the Sound chain
  window, which is one more click).

## P6 Check on Windows and Linux; scaling (investigation)

- The editor gets `gui.set_scale(pixels_per_point)` (`gscore-plugin/src/editor.rs` ~68);
  some plugins ignore it. On Linux (XWayland) check GDK_SCALE / Xft.dpi and whether the
  plugin window is sized in physical pixels; on Windows check per-monitor DPI awareness of
  the host process (the app runs it as `--plugin-host`). Write down what works with
  Dragonfly and LSP (CLAP) and, after P3, a VST3. Release builds: make sure the host
  process starts from the AppImage / Windows package.

## P7 Latency (investigation)

- Built: compensation delay lines (`gscore-audio/src/compensation.rs`, up to 8192
  frames), host process adds 512 frames. Open (design note): the cursor runs ahead of
  what is heard by the compensation; WAV export starts that much later. Measure with a
  plugin of known latency (the test plugin reports 64) and fix the export offset; decide
  with the owner whether the cursor should be delayed.
- *Export offset fixed 2026-11-29*: `write_wav_part_with` drops the frames the mix is held
  back (the largest track chain's latency, plus the master chain's) at the front of the
  file and renders as many more at the end, so the song starts at frame 0. Test
  `wav::tests::a_late_plugin_does_not_shift_the_rendered_song` uses a 300-frame late
  stand-in. Still open: the cursor runs ahead by the compensation (owner decision), and a
  plugin on a bus or a drum part is not part of the offset (its own return is late; the
  dry tracks are not).

## P8 Deleting saved tones (answer + small UX)

- It exists: in the Sound chain window, choose the saved tone in the tone list at the
  top; the trash icon "Delete tone" appears next to "Save as…" (`sound_chain.rs` ~640).
  It only shows while that saved tone is the one loaded, which is hard to find. Small
  improvement: a delete entry (with confirmation) in the tone picker's list per saved tone,
  and in Settings a list of saved tones with rename/delete.
- *Done 2026-11-29*: a right-click on a saved row in the tone table (track panel) offers
  `Delete "name"…` and asks first (`PickerAnswer.delete`, the shared `alert` modal). The
  Audio I/O tab lists every saved tone with Rename… (a modal; a taken or empty name is
  refused) and Delete (confirmed). Both share `GuitarScoreApp::delete_saved_tone` and
  `rename_saved_tone`, which also follow a renamed tone in each tab's basis and choice.
  Tests: `a_saved_tone_is_deleted_from_the_tone_table_after_confirming`,
  `a_saved_tone_can_be_renamed_in_the_settings`.
- *Owner's correction, same day*: the Settings list was the wrong place. It is gone. The
  Sound chain window's Tone menu now has a pencil and a trash can on every saved tone
  (rename and delete, both confirmed); the tone table in the track panel has a trash can
  on each saved row too, besides the right-click. Tests:
  `a_saved_tone_can_be_renamed_in_the_sound_chain_menu`,
  `a_saved_tone_is_deleted_from_the_sound_chain_menu_after_confirming`.

## Addendum (2026-11-29): the owner's follow-ups

- The saved-tone list left Settings › Audio I/O (wrong place): rename and delete are in the
  Sound chain window's Tone menu, and the track panel's tone table has a trash can on each
  saved row. See P8 above.
- A "Found plugins…" window (Settings › Audio I/O and the Plugin block's chooser) lists
  every plugin in a table with maker, version, kind, where it is and its id, a folder
  rescan, and an eye that hides/shows it in the chooser. See P1 above.
- File and folder dialogs remember the last folder and only one opens at a time; while one
  is open the app ignores keys and a sheet takes clicks behind it. Tests:
  `a_dialog_remembers_where_the_last_one_ended`, `only_one_dialog_is_open_at_a_time`.
- Test runs are silent: the internal synthesizer and tuner render into a silent device
  buffer (a test binary is recognized by its path), so the engine, timing and checks are
  unchanged. Test: `a_cargo_test_binary_is_silent`.
- Opening a plugin's editor no longer starves the sound (the host's reader hands sound
  blocks straight to the audio thread), and blocks the audio side is not taking are
  recycled instead of dropped (the pool could run dry after a few stops). Regression test:
  `sound_comes_back_after_repeated_resets`.
