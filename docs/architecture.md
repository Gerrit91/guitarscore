# Architecture Overview

GuitarScore is a Cargo workspace of small crates in layers. A crate may depend only on
crates in lower layers; `cargo xtask layers` enforces this with the table in
`xtask/src/layers.rs` (the directory tree and the rules are in AGENTS.md section 5).

| Layer | Crate | Job |
|---|---|---|
| 0 | `gscore-version` | the build version baked in at compile time |
| 0 | `gscore-win-console` | lets the Windows GUI app (no terminal of its own) print to the terminal it was started from |
| 0 | `gscore-gp` | Guitar Pro song data, reading and writing GP3-5, GPX and GP7, and reading TuxGuitar 2.x (derived from `guitarpro`, MIT; changes in `docs/guitarpro.md`, `docs/tuxguitar.md`) |
| 1 | `gscore-model` | the document model: wraps the Guitar Pro song with views, positions, checked edits, issues and invariants |
| 1 | `gscore-gtk-loader` | finds and loads `libgscore_gtk.so` beside the app; a missing library leaves the eframe window |
| 2 | `gscore-io` | bytes to model and back: format detection, size limits, `catch_unwind` around the reader |
| 2 | `gscore-layout` | model to positioned draw operations: pages, systems, notation and tab; SVG and PDF output |
| 2 | `gscore-play` | the sequencer: model to timed MIDI events, the metronome, SMF export, the `Player` trait |
| 2 | `gscore-automation` | the local control channel (native only): JSON-lines protocol, token, loopback server and client, PNG and WAV helpers; `docs/automation.md` |
| 3 | `gscore-edit` | cursor, selection, clipboard, commands with undo and redo, the keymap |
| 3 | `gscore-audio` | `Player` backends: MIDI port (`midir`), SoundFont synthesizer (`rustysynth` + `cpal`), the browser worklet; the tuner |
| 3 | `gscore-update` | self-update (native only): install-layout detection, the bounded download, archive safety, and a journalled swap with rollback |
| 4 | `gscore-session` | opening, safe save and export, the recovery journal, autosave, settings files |
| 4 | `gscore-worklet` | the synthesizer compiled into the browser's AudioWorklet |
| 5 | `gscore-cli` | the headless tool |
| 5 | `gscore-app` | the egui/eframe application, desktop and browser |
| 6 | `gscore-gtk` | the Linux GTK 4 + WebKitGTK window: egui drawn in a `GtkGLArea`, the video in an overlay; loaded as `libgscore_gtk.so` |

Dependency restrictions: only `gscore-app` and `gscore-gtk` may use egui, and only
`gscore-app` may use eframe, winit, rfd or `wry` (the Windows/macOS system web view);
only `gscore-gtk` may use `gtk4`, `gdk4`,
`gdk4-x11`, `webkit6` or `egui_glow`; only `gscore-audio` may use `cpal`, `midir` or
`rustysynth`; only `gscore-model` and `gscore-io` may use `gscore-gp`. The crates up to
`gscore-edit`, plus `gscore-audio` and `gscore-worklet`, build for
`wasm32-unknown-unknown` (checked by `cargo xtask layers`).

## Model (`gscore-model`)

`Song` wraps `gscore_gp::Song` and is the only way to the Guitar Pro types. Reading goes
through views (`TrackView`, `MeasureView`, `BeatView`, `NoteView`) addressed by typed
positions (`TrackIndex`, `MeasureIndex`, `VoiceIndex`, `BeatIndex`, `BeatPosition`).
Writing goes through checked methods (in `edit/`) that validate first and return a
`Change` that can be reverted, so every command is transactional. Each measure carries a
stamp that changes when it is edited; layout caches by it. `issues` lists problems such as
unfilled measures; `compare` finds differences between two songs (used to verify a save).

## Layout (`gscore-layout`)

Layout is a pure function of the song, the settings and the font metrics:
`layout_track(song, track, options, fonts)` and `layout_tracks(...)` (several tracks in one
score) return a `Layout { width, height, pages, ops: Vec<DrawOp>, places }`. Coordinates
are in staff spaces (y down); colors are `ColorToken`s that a `Theme` (light, dark) maps to
RGB. Glyphs are referred to by SMuFL name (`Glyph`); engraving values come from the bundled
Bravura metadata (`MusicFont`).

1. `header`: title block, credits, tuning, tempo mark.
2. `measure`: each measure on its own, for every staff the track shows (standard notation,
   tab, slash notation, a percussion staff for drums). Beats of all voices are merged into
   columns by start time and spaced by length; `notation` spells pitches, places heads,
   stems, beams, ties and accidentals; `ornaments` and `marks` draw techniques, dynamics,
   repeats, sections and tempo. A `MeasureLayout` does not depend on its position, so
   `LayoutCache` keeps it per measure stamp: an edit lays out only what changed.
3. `measure::align`: with several tracks, one time grid per bar, so beats line up.
4. `system`, `arrange` and `score`: line breaking (automatic, bars per line, the file's breaks,
   or the layout arranger's rules per section),
   justification, the staves of each track stacked in a system.
5. `pages`: systems flow onto pages with the song's page setup (paper, margins, score
   size, header and footer), or onto one endless surface for the screen views.

`svg::to_svg` and `pdf::to_pdf` (fonts embedded as subsets) write the operations; the app
paints the same operations with egui. `Places` records where each system, measure and
beat column is, so the app draws the cursor and turns clicks into positions without
looking into the draw operations.

## Editing (`gscore-edit`)

- `Command`: every edit, with an id, parameters, `apply` and its undo (the model's
  `Change`). Commands write themselves as text lines, which the recovery journal stores and
  `gscore-cli edit` reads (`parse`); `info` lists them for `gscore-cli commands`.
- `Editor`: applies commands with undo and redo, memory-capped history.
- `Cursor` and `Selection`: where the user is (track, measure, voice, beat, string) and
  what is selected (beats in one voice, or whole measures); the clipboard copies and pastes
  either.
- `ActionId` and `Keymap`: what a key asks for, on `craft-keymap` (chords, the user's
  layout, step entry as a context); the built-in keymap is a text, the user's overrides
  live in the settings.
- `TabEditor`: owns the `Editor`, cursor and selection, turns actions into commands, and
  hands playback and saving back to the app as requests.

### Clipboard and recovery (2026-12-22)

The clipboard keeps the beat that was imported, including individual note velocities,
grace beats, the original order of bend points and opaque Guitar Pro properties. Re-entering
each effect through a separate edit used to reject some imported shapes and let
interactive editing rules change notes outside the selection.

`gscore-model::CopiedBeat` owns the data and clears cached timing and editor-local
tie bookkeeping. `gscore-edit` groups these beats by voice and bar. A `paste_beats`
command inserts a run into one voice after validating it against the destination.
All runs, deletions and bar header changes share one reversible batch. A dedicated
grace beat goes with the following main beat and consumes no extra destination beat.

Copy prepares a self-contained recovery payload before Cut can change the song.
The `v1` payload stores the JSON length and hex-encoded zlib data. Each run is
limited to 4,096 beats and 2 MiB each of raw and compressed data. Replay requires
a complete stream with the declared length and rechecks the beats. If the stored
fields change, keep a reader for old journal entries. Score files still use the
normal Guitar Pro writer.

## Playback (`gscore-play`, `gscore-audio`)

`gscore-play` turns a song into a `Sequence`: timed MIDI events per track, with the tempo
map and the played order of measures (repeats, endings). `timeline` and `order` walk the
song; `build` collects the sounding notes with their techniques (`sounding`, `effects`,
`strokes`, `graces`, `swing`, `pitch` for bends and slides on borrowed channels) and emits
the events; `click` adds the metronome and the count-in (joined to the song by `lead_in`);
`smf` writes a MIDI file; `wire` encodes a sequence for the browser worklet. The
`Scheduler` walks a sequence in time for any backend.

`gscore-audio` plays a sequence behind the `Player` trait: `MidiOutPlayer` to a MIDI port,
`SynthPlayer` on a thread of its own with `SynthEngine` (a SoundFont synthesizer plus the
metronome's own `click` voice; `render` never allocates or blocks), `WebPlayer` through the
AudioWorklet (`gscore-worklet` runs the same engine there). `TunerPlayer` plays the tuner's
reference tone. Milestone M22 adds a modelled guitar engine next to the SoundFont one
(`docs/milestones/m22-design-guitar-modelling.md`).

A track can be played by a hardware synthesizer instead (`TrackEngine::MidiOut`): the app
splits its sequence (`Sequence::with_tracks`) into what the main output plays and what each
MIDI-out port plays, runs one `MidiOutPlayer` per port beside the main player, sends every
transport command to all of them, and holds the MIDI start back by the main device's output
latency. The hardware's audio never returns, so its strip shows note activity rather than a
measured meter. A browser has no MIDI ports and falls back to the SoundFont.

Inside `SynthEngine` every track is a strip of the `mixer` (M22, 2026-11-07): its source
(the MIDI channels it plays on, each rendered apart by our fork of RustySynth in
`vendor/rustysynth`, or its modelled strings from `guitars`), its chain (`chains`, the
blocks of `gscore-guitar`), then fader and pan, then a post-fader send to the reverb bus;
the bus and the strips sum into the master. The song's volume, pan and reverb send (MIDI
CC 7, 10, 91) move the strips; the synthesizer stays at full volume and centred. Tracks
sharing a MIDI channel are one strip (the first owns it). `meters` publishes every strip's,
the bus's and the master's peak for the interface (atomics, no locks).

### Per-sound bus sends (2026-12-23)

The optional Send block, on its Internal tab, copies the stereo signal at its place in a sound's
chain. The dry path continues through later effects. Each of the three levels
in `gscore-sound-state` is either inherited or an explicit value from 0 to 127.
The order is reverb, compressor, chorus. Existing tones omit all three overrides.

`gscore-guitar` captures the block input in preallocated storage and reports
the latency of downstream plugins. `gscore-audio` aligns this signal with the
chain output. The mixer sends each sound separately before summing it into
the track, so overlapping notes keep their original routing. An inherited
bus takes the normal chain output. An overridden bus takes only the captured
signal. Both follow track fader and pan. The mixer runs each bus once.
The worklet receives the same settings. Live input uses the monitored chain
and its own existing bus returns.

## Session (`gscore-session`)

`open` reads a file with a size cap and imports it; `save` is the safe save (temporary
file, atomic rename, `.bak`, read back and compare); `export` writes other formats and lists
what they drop; `recovery` keeps the journal of commands and periodic snapshots on a thread
of its own and finds sessions to restore after a crash; `config` and `web` keep settings
(files on the desktop, `localStorage` in the browser; the shortcuts are part of them); `crash_report` writes
panic reports locally.

## The app (`gscore-app`)

A thin eframe/egui shell (wgpu renderer) that holds state and delegates; the same crate
builds for the desktop and the browser.

- `state`, `settings`: view state and settings as plain serializable data.
- `document`: one open song: its `TabEditor`, the saved revision, the layout cache and
  the recovery journal; layout runs inside `catch_unwind`.
- `tasks`: file dialogs, opening, saving and exporting on background threads, reported
  back through a channel polled once per frame.
- `playback`: the app's side of the player (output choice, metronome, count-in, loop,
  previews of a single beat).
- `keys`: egui's key events (with the text they typed) to the keymap's key presses.
- `canvas`: paints `DrawOp`s, culling what is off screen.
- `app/`: the window. `tab`, `tab_bar` (one tab per open song), `title_bar`, `toolbar`,
  `bars` (menus and status bar), `page` and `score_view` (the five score views, cursor,
  clicks, scrolling while playing), `edit_palette`, `edit_staff`, `edit_effects`,
  `edit_dynamics` and `tiles` (the left palette), `track_panel` (right panel), `grid`
  (song grid and mixer), `settings_window`, and the dialogs (tuning, tuner, bend and
  whammy editors, grace notes, tuplets, history, shortcuts, new song and track).
  `editing` turns keys into actions before any widget sees them; drawing is wrapped in
  `catch_unwind`, so a bug shows a notice instead of closing the window.

## Track performers and sound changes (2026-12-23)

The optional performer belongs to the track in GuitarScore's existing song
block. Keeping it outside individual sound settings lets the player switch
tones or reorder sounds without changing the assignment. The app groups
`SetTrackSound` with name edits for undo. The layout crate only sees score
names. It places each sound change on the measure's beat columns and uses
the badge rectangle for both drawing and hit testing.

## The command-line tool (`gscore-cli`)

`info`, `dump` (ASCII tab), `render` (SVG or PDF), `midi`, `midi-tracks`, `play`, `ports`, `convert`,
`edit` and `commands`, `bench`, `keymap`, `legend` and `gui`; `roundtrip-check` is hidden.
It shares opening, saving and the command parser with the app, so the whole pipeline can
be tested without a window.
