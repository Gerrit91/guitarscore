# Development Log

Terse entries, newest last: what landed, numbers, what is still open.

## 2026-11-01 — Status reset; M0 foundation repaired (M0 in progress)

Earlier entries claimed M0–M2 complete and M3 under way. They were removed: the tree did not
pass its own checks (fmt failed, clippy failed on an invalid `clippy.toml`, `cargo xtask` did
not exist, the only test was trivial) and most modules were 2-line stubs.

Landed:
- Single workspace (removed the stray second workspace in `crates/Cargo.toml`); `xtask` is a
  member, `cargo xtask` alias in `.cargo/config.toml`.
- Lints: valid `clippy.toml` (panic-family lints allowed in tests only);
  `arithmetic_side_effects` is now per crate (`gscore-io`, `gscore-layout`, `gscore-play`)
  instead of an unknown rustc lint applied everywhere.
- Toolchain pinned to 1.99.1 (`rust-toolchain.toml`, also CI); `guitarpro` pinned to rev
  `b62be7c`.
- `cargo xtask layers`: layer table, restricted GUI/audio crates, `[lints] workspace = true`
  in every crate, no `std::fs`/`std::thread`/`Instant`/`SystemTime` in core crates, wasm
  check of the core crates. `cargo xtask ci` runs the whole definition of done.
- `gscore-io` is bytes-only (file reading moved to `gscore-cli`); import rejects out-of-range
  fret/string values instead of truncating them; export returns "unsupported" instead of
  writing a file with only the title (data loss).
- `gscore-cli` no longer indexes `args`/`measures` or calls `process::exit` from the library.
- Removed unused inter-crate dependencies from stub crates and `gscore-app -> gscore-cli`
  (same layer).
- Tests: 10 (xtask 6, io 2, cli 1, model 1).

Open (M0):
- Panic hook / crash log not set up yet (AGENTS.md "Containment").

## 2026-11-01 — wasm check verified

- Installed `rust-wasm`; `cargo xtask layers` now runs the wasm check of all five core crates
  and passes. `gscore-io` passes too, contrary to the expected `zstd-sys` failure: clang
  compiles the C code for wasm. Building it therefore needs clang (present on GitHub's
  ubuntu-latest runners).
- Vendoring `guitarpro` stays a long-term goal (docs/gaps.md #1).

## 2026-11-01 — Crash reports; M0 complete

- `gscore-session`: `install_panic_hook(dir)` writes one report per panic (version, time,
  thread, location, message, backtrace) atomically (temp file + rename), then runs the
  previous hook. `default_crash_dir()`: XDG state dir on Linux, `~/Library/Logs` on macOS,
  `%LOCALAPPDATA%` on Windows, no extra dependency. Installed by `gscore-cli`; `gscore-app`
  installs it once it has a `main` (M4).
- `panic = "unwind"` spelled out in the dev and release profiles.
- Tests: 12 (+2: hook writes a report from a panicking thread; crash dir path).
- `cargo xtask ci` green, wasm check included.

M0 done. Open questions for M1, from the end-of-milestone architecture review:
- `gscore-model` is a separate model, while AGENTS.md's default plan is to wrap the
  `guitarpro` model directly so saving cannot drop fields. Decide before writing M1.
- Durations are `f32` (`Beat::duration`, `Note::duration`); rational durations are needed
  for exact measure-fill invariants.
- All model fields are `pub`, so invariants cannot be enforced by the type.

## 2026-11-01 — M1: gscore-model wraps the guitarpro song

Decision (maintainer): wrap `guitarpro::Song` (the "legacy" model, which every GP format reads
into) instead of converting to an own model, so saving cannot drop unmapped fields. Vendoring
`guitarpro` stays a long-term goal.

- `Song { inner: guitarpro::Song }`, private. Read-only views `TrackView`, `MeasureView`,
  `VoiceView`, `BeatView`, `NoteView`; value types `Duration` (exact reduced fraction of a
  whole note, dots and tuplets), `TimeSignature`, `StringNumber`, `Fret`, `Pitch`; index
  types `TrackIndex` ... `BeatIndex`, `BeatPosition`.
- Invariants checked on creation (`interop::from_guitarpro`): positive tempo, 1..=12 strings
  numbered 1..=n, MIDI-range pitches and frets, notes only on existing strings and at most one
  per string, note values powers of two up to 1/128, tuplets 1..=64, valid time signatures,
  every track has the song's measure count. Errors name the location
  ("track 1: measure 1: voice 1, beat 1: ...").
- `Song::issues()`: under- and overfilled voices (placeholder beats count as zero).
- `cargo xtask layers`: only gscore-model and gscore-io may depend on `guitarpro`; only
  gscore-io may use `gscore_model::interop`. Both verified by injecting violations.
- gscore-io no longer converts (the lossy note mapping is gone); `IoError::InvalidSong`.
  `gscore-cli info` prints tuning per track and the number of issues.
- Tests: 30 (model 17, xtask 7, io 2, cli 2, session 2). Tested instruments: 4-string
  bass, 6-, 7- and 8-string guitars; time signatures 4/4, 3/4, 7/8, 2/4 with triplets.

Open: edit methods (M5), more accessors (tempo changes, repeats, effects) as layout and
playback need them.

## 2026-11-01 — CLI help, all GP formats, note problems become issues

- `gscore-cli`: `--help`/`-h`/`help`, `help <command>`/`<command> --help`, `--version`;
  commands come from one table (`COMMANDS`), so new ones appear in the help automatically.
  Exit codes: 0 ok, 1 command failed, 2 wrong usage. `info` shows the format and lists the
  first 10 issues.
- `gscore-io`: format detected from the content (zip = GP7+, BCFZ/BCFS = GPX,
  "FICHIER GUITAR PRO v3/4/5" = GP3/4/5), not the extension; import returns
  `Imported { song, format }`; inputs over 64 MiB are refused.
- Maintainer's 26 `.gp` files: before, all failed (GP5 parser on zip data); then 21 failed the
  new validation. Note-level problems (several notes on one string, notes on missing
  strings, frets outside 0..=127) are now `Song::issues()` instead of load errors: they come
  from drum and piano tracks mapped onto tab strings. Now all 26 open; 4 have no issues.
- Found: guitarpro ignores GP7 tunings (see docs/gaps.md #1).
- Tests: 39.

## 2026-11-01 — guitarpro vendored; GP7 tunings fixed

- `vendor/guitarpro/`: copy of upstream commit `b62be7c` (library only; upstream tests that
  need unvendored files removed), workspace member with all lints allowed. Provenance and
  every change in `vendor/guitarpro/VENDORED.md`; row in `THIRD_PARTY.md`. Same dependency
  versions as before (lockfile only lost the git source).
- Fixed: GP6/GP7 import ignored the file's tuning (every track E standard) and numbered
  strings in reverse; export wrote them reversed. Regression tests fail before the fix.
  Maintainer's files: 238 tracks went from 1 tuning to 13 distinct ones (4-, 5- and 6-string).
- `cargo xtask layers`: vendored crates have no layer, are exempt from the workspace-lints
  check, and must not depend on GuitarScore crates.
- Tests: 39 own + 161 in the vendored crate.

## 2026-11-01 — gscore-cli on clap

- Maintainer approved clap 4.6.7 (derive) for `gscore-cli` only. Subcommands are a typed enum
  whose doc comments are the help; `try_parse_from` keeps parsing testable and never exits
  the process. Removed the hand-written parser, command table and help module.
- Gains: typo suggestions, standard `help <command>`, `-h` short / `--help` long help.
  Exit codes unchanged (0 ok, 1 failed, 2 usage). `Cli::command().debug_assert()` test.

## 2026-11-01 — Instruments and tunings

- Tunings print as note names (scientific pitch notation, sharps), lowest string first.
- Vendored guitarpro: reads GP7 `<InstrumentSet>` (type id and name) into the track; marks
  `drumKit` tracks as percussion (before: only via MIDI channel 10, which GP7 does not
  store there); `Track::has_tuning` is false when the file has no tuning, and the exporter
  then writes none.
- Model: `TrackView::instrument_kind()` (`Strings`, `Drums`, `Other`, from the last camelCase
  word of the type id), `instrument_name()`; `tuning()` returns `Option` and is `None` for
  non-string instruments (GP7 stores E standard on vocal and piano tracks), tracks without a
  stored tuning, and all-zero tunings.
- Maintainer's files: instrument types found: electricGuitar 126, drumKit 48, voice 28,
  electricBass 21, padSynthesizer 7, electricPiano 4, trumpet 2, acousticPiano 1,
  electricOrgan 1.

## 2026-11-01 — Song information, tuning names, first testdata tests

- `info` shows every song field (subtitle, album, lyrics by, music by, copyright, tab by,
  instructions, notes), aligned, `(not set)` when empty; model accessors on `Song`.
- Tuning names: the file's tuning label if set, else recognized from the interval pattern
  (standard incl. basses and 7/8-string, drop, double drop, open D/E/G/A/C, DADGAD family).
  Maintainer's band files: 134 tracks in Drop A, plus D#, C#, E, B standard and Drop B.
- Vendored guitarpro: reads tuning `<Label>`; GP7 metadata now uses the GP3-5 fields
  (tab author was stored as transcriber, composer overwrote the tab author, instructions
  went to comments; `WordsAndMusic` read).
- Found by the maintainer's test file: GPIF note strings count from the lowest string; upstream
  kept that order, which only matched its reversed tunings. After the tuning fix the notes
  sat on mirrored strings. Now converted on import and export (`flip_note_strings`).
  The new note test fails without this fix (checked).
- Tests over `testdata/`: song information, track/instrument/tuning, notes (pitch from string
  and fret), all `testdata/corrupt/` files rejected, ~1,500 truncated and byte-flipped
  copies of the test file never panic (also not internally). `info` reference file
  `testdata/basic/steel_guitar_dadgad.info.txt` (regenerate with GSCORE_UPDATE_GOLDEN=1).
- Tests: 51 own + 166 vendored.

## 2026-11-01 — Test file in all formats; parser hardening

- Maintainer exported the DADGAD file as GP7, GPX, GP5, ASCII tab, MIDI, PDF. Import tests now
  run over GP7/GPX/GP5 (same music; GP5 lacks notes, GP5/GPX lack instrument names). This
  verified the GP6 tuning order. `info` references moved to
  `crates/gscore-cli/tests/golden/` (one per format); `testdata/` holds only maintainer files,
  described in `testdata/basic/README.md`.
- Robustness test over damaged copies of all three files (4,357 inputs) found caught
  panics: GPX block table read past the end, GP5 direction pointing to a missing measure.
  Both fixed in the vendored crate; now zero internal panics.
- Memory limits in the vendored crate (128 MiB unpacked): GP7 zip entries (zip bombs),
  BCFZ declared size (up to 2 GB before), BCFS file sizes (negative became huge). Failed
  allocations abort the process and cannot be caught. `read_gpx` accepts plain BCFS.
- Tests: 53 own + 170 vendored.

## 2026-11-01 — guitarpro integrated into gscore-model and gscore-io

- Maintainer decision: stop treating guitarpro as vendored third-party code. Removed the unused
  modules (~21k lines), then split the rest (~10.4k lines, by a scanner script): data types
  to `gscore_model::gp` (no dependencies), reading/writing to `gscore_io::gp` (private).
  Inherent methods needing the reader's error type became extension traits; `Song`'s
  read/write methods are the `SongCodec` trait. `vendor/` is gone.
- `cargo xtask layers`: `gscore_model::gp` may only be used by gscore-io (like `interop`);
  the vendored-crate mechanism and the `guitarpro` dependency rule were removed.
- Workspace moved to edition 2024 (the derived code uses let-chains); four of our `if`s
  became let-chains on clippy's advice.
- Credits: README acknowledgements, `LICENSE-guitarpro` in both `gp` directories,
  `THIRD_PARTY.md`, history and change list in `docs/guitarpro.md`.
- Tests: 78 (the derived code's 22 tests now live in gscore-io and gscore-model). All
  maintainer files still import.

## 2026-11-01 — gscore-gp crate

- Maintainer decision: the Guitar Pro data and its reading/writing belong together, so the split
  from the previous entry became one crate, `gscore-gp` (layer 0): `src/model` (data, public)
  and `src/io` (reading/writing, private; entry points `Song::read_*`/`write*`). The
  extension traits are inherent methods again. gscore-model wraps its `Song` as before;
  gscore-io keeps format detection, limits and `catch_unwind`. Layers shift up by one.
- xtask: only gscore-model and gscore-io may depend on gscore-gp; gscore-gp is in the wasm
  check; the lint exemption is confined to that crate.
- AGENTS.md (architecture, decision 1 marked decided, rule 7, M2 note), README.md
  (rewritten: status, building, CLI, layout, credits), CLAUDE.md, architecture.md,
  THIRD_PARTY.md and docs/guitarpro.md updated.
- Tests: 78, unchanged in number (the derived code's 22 now run in gscore-gp).

## 2026-11-01 — Cleanup of leftovers

- Removed scaffold placeholders: `*Placeholder` structs and empty stub modules in
  gscore-play, -edit, -audio, -app, -layout and -session (the crates keep a doc comment on
  their future job; gscore-session keeps the crash reports); gscore-layout's unused
  dependency on gscore-model.
- gscore-io: removed the unused export stub and the `IoError` variants only it or nothing
  used (`Unsupported`, `ParseError`, `WriteError`).
- gscore-gp: removed 11 unused underscore-prefixed items, 3 unused trait methods, a
  test-only wrapper, and about 120 lines of commented-out code (incl. debug `println!`s).
- Removed stray files from the initial scaffolding: `test_gscore_io.rs` and `src/main.rs`
  in the repo root (never compiled), and the stale `crates/gscore-cli/README.md`.
  `docs/development.md` shows the current layers.
- Tests: 77 (the export stub's test went with it).

## 2026-11-01 — Milestones reordered

Maintainer decision: headless editing and saving before the UI. New order: M2 import + `info`,
`dump`, `roundtrip-check` (current); M3 save; M4 headless editing (command registry,
`gscore-cli commands` / `edit -c ... --script ...`); M5 layout; M6 read-only app view; M7
interactive editing in the app (cursor, keymap, recovery journal); M8 MIDI playback; M9
internal synth. `cargo-fuzz` deferred to "Later". Milestone references in crate docs,
gaps, parity, testdata README and CLAUDE.md updated.

## 2026-11-01 — `gscore-cli dump` (M2)

- ASCII tablature: one row per string (highest first, labelled with note names), beats as
  wide as their length (whole note = 24 columns, rounded up, at least text + 1), two
  dashes at each barline, `||` at the end, all voices merged on one exact time grid, dead
  notes `x`, ties `(5)`; wraps at measure boundaries (`--width`, default 80); `--track N`;
  non-string tracks are listed without tablature.
- For the DADGAD test file the grid is identical to Guitar Pro's own ASCII export, in all
  three formats (test compares against `testdata/basic/steel_guitar_dadgad.txt`).
- `Duration::checked_sub`; shared input reading (`gscore-cli/src/input.rs`); golden tests
  generalized to `tests/test_golden.rs` (`<file>.<command>.txt`).
- All 26 maintainer band files dump without errors.
- Tests: 85. M2 still open: `roundtrip-check`.

## 2026-11-01 — `roundtrip-check`; M2 complete

- `gscore_io::export_to_bytes(song, format)` (GP7, GPX, GP5 5.10, GP4 4.06, GP3 3.00) behind
  `catch_unwind`; import and export share `contain()`. Bytes only; safe-save is M3.
- `gscore_model::differences(a, b)`: song information, tracks (name, instrument, strings,
  tuning, tuning name), time signatures, and every beat (kind, length, notes); placeholder
  beats and empty voices ignored. M3 will reuse it to verify saved files.
- `gscore-cli roundtrip-check <file> [--to ...]`, hidden from `--help` (maintainer's wish);
  exit 1 with the list of differences.
- Findings (docs/gaps.md #2): GP7/GPX writer loses instruments and tuning labels (all 26
  band files differ); GP5 writer panics on every GPIF-sourced song (contained); GP5 ->
  GPIF adds a beat to the empty second voice; one band file gives unreadable GPX. Test
  file: GPX -> GPX and GP5 -> GP5 are clean.
- The panic hook now says "internal error, report written to ..." (it also runs for
  contained panics, so "crash report" was misleading).
- Tests: 90 (+3 ignored known gaps).

M2 (import, `info`, `dump`, `roundtrip-check`, corrupt-file and damaged-input tests) is
complete.

## 2026-11-01 — M3: writer fixes (first step)

Test-first with `roundtrip-check` and the formerly ignored tests:
- GP3-5 writer: lyric lines (panic), 64-entry MIDI channel table generated for songs from
  GP6/GP7 (panic or unreadable file; drums on channel 10), equalizer value counts (shifted
  the rest of the file).
- GPIF writer: placeholder-only voices stay empty; `<InstrumentSet>` and the tuning label
  are written (drum tracks from GP3-5 as `drumKit`).
- GPX container: files too large for the block table are refused instead of corrupted.
- Results on the 26 band files: GP7 -> GP7 all clean (was 0); -> GPX 25 clean, 1 too large;
  -> GP5 still failing (deferred, docs/gaps.md #2). Test file: all formats and the
  conversions between GP7, GPX and GP5 clean, except the expected loss of the instrument
  name in GP7 -> GP5.
- Tests: no ignored tests left.

## 2026-11-01 — testdata: note lengths and ornaments

- Added `testdata/basic/note_lengths.*` and `ornaments.*` (GP7, GPX, GP5 plus Guitar
  Pro's `.txt`, `.mid`, `.pdf` and `.png` exports; the README describes the music).
- `test_golden` now covers all nine files with `info` and `dump` references, 12 new
  golden files. `ornaments` must dump the same note grid in all three formats.
- A test pins the GP5 double-dot limitation: Guitar Pro 5 writes the 7/16 note (a
  double-dotted quarter) as 3/8, so measure 9 of `note_lengths.gp5` is 15/16 and `info`
  reports the issue. GP7 and GPX keep it. The future GP5 writer should drop the second
  dot and warn instead of failing (gaps #2).
- Checked both dumps against the PDF and Guitar Pro's tab export: durations, 3/5/6/7
  tuplets, dots, ties, dead notes and string assignment all match. Effects still do not
  appear by design (gaps #4).
- Found while comparing the exports: the GP6/GP7 reader ignores `<Whammy>`, so the dive
  bomb in `ornaments` measure 9 is lost on import (GP5 keeps it); recorded in gaps #4.
  GP5 also stores hammer-on flags only on the origin note, while GPIF has origin and
  destination; the model keeps one `hammer` flag.

## 2026-11-01 — dump: note and beat effect symbols

- `gscore-model` views now expose note effects (hammer, bend, ghost, accent, palm mute,
  staccato, trill, tremolo picking, vibrato, slide) and beat effects (pick/brush stroke,
  tapping/slap/pop, fade-in, whammy bar), so `gscore-cli dump` can print Guitar Pro's
  ASCII symbols without leaking `gscore-gp`.
- `dump` writes `L` on the origin of a tie (the continuation stays a plain fret), `h` on
  the first note of each hammer/pull pair, and `b`, `s`, `~`, `g`, `>`, `t`, `M`, `.`,
  `+`, `S`, `P`, `<`, `w`, `=`, `v`/`^`, `V`/`n` after the fret. Harmonics, let ring,
  grace notes and fingerings have no symbol in Guitar Pro's export.
- Reader fixes in `gscore-gp`: `HopoDestination` no longer sets `hammer` (GP7/GPX had two
  `h` per pair, GP5 one), and the whammy bar is read from GP7 `<Whammy>` and GP6
  `WhammyBar*` beat properties, so the dive bomb in `ornaments` survives and GP7, GPX and
  GP5 dump the same effects. Regression tests in `effect_tests`; docs/guitarpro.md 17-18.
- `ornaments` goldens now contain the effects. A test asserts the two `h`, the single
  `L` and every reference cell (`15b`, `15s`, `0g`, `0>`, `0.`, `2M`, `15w`). The
  note-grid comparison ignores symbols because GP5 also sets the accent bit for heavy
  accents and staccato. Testdata README and gaps #4 updated.

## 2026-11-01 — dump: Wikipedia ASCII-tab symbols, palm mutes under the staff

- The dump no longer copies Guitar Pro's ASCII legend. Note effects now use the usual
  ASCII-tab symbols from Wikipedia's table: `h`/`p` (direction from the next note's pitch
  on the same string, since Guitar Pro stores one hammer flag), `b` up / `r` release, `/`
  up / `\` down for slides (falling back to `S`/`s` when the target pitch is unknown),
  `~`, `tr`, `TP`, `t` for tapping, `*` for harmonics and `(fret)` for ghost notes.
  Concepts the table does not cover keep their letters: slap `S`, pop `P`, fade-in `<`,
  whammy `w`, brush `v`/`^`, pick stroke `V`/`n`; the tie `L` stays on the origin. Wah is
  not drawn at all.
- Palm mutes moved from a suffix (`2M`) to a row under the staff, aligned with the notes:
  `PM` starts a run, `-` carries it and `|` closes it (`PM------|`). A system without palm
  mutes gets no extra row. The row uses spaces where the staff has padding, so `PM` sits
  above the first muted fret.
- `gscore-model` exposes `NoteView::bend()`, `slides()` and `is_harmonic()`, plus
  `BendKind` (up/release) and `SlideKind` (in/out directions and shift/legato), so the
  dump can choose symbols without seeing `gscore-gp` types.
- Goldens for `ornaments` (GP7, GPX, GP5) regenerated; `test_golden` expects `0h`, `2p`,
  `(0)`, `15\`, `12/`, `7*`, `7~`, `15w`, asserts no `M` in the tab lines, and checks the
  `PM...|` row is aligned with the first muted fret. The DADGAD cross-format grid and the
  Guitar Pro layout comparison still pass. Testdata README and gaps #4 updated.
- Still open: hammer/pull and slide targets in the next measure fall back (`h`, `S`/`s`),
  and ties are matched within one measure only; both need a cross-measure pass.

## 2026-11-01 — dump: bend targets, harmonic nodes, let ring, legend

- Bends now name the target fret: the last bend point is the distance in semitones, so a
  whole-step bend on fret 15 prints `15b17` (odd semitones print `.5`). Release bends keep
  `r` and get a target only when the pitch moves. The `ornaments` bend now reads `15b17`.
- Harmonics use the `Harmonic`/`HarmonicKind` view: natural harmonics stay `*`, pinch and
  artificial harmonics print the node after the fret (`7[19]`) and tapped harmonics print
  `7(19)`. The node is the fretted note plus the stored harmonic offset; a file without
  one (GP5 pinch) prints `[?]`. Fixed a GPIF reader bug: Guitar Pro writes `HarmonicFret`
  before `HarmonicType`, so the fret used to be dropped; a regression test covers it.
- Let ring joins palm mute on rows under the staff, so `PalmMute`/`LetRing` share one
  annotation-row implementation (`PM----|`, `LR----|`). The rows are independent and
  stacked in `Annotation::ALL` order, so a system can print several at once (palm mute
  and let ring now; up/down picking later), and a row only appears where it occurs. Both
  marks are aligned with their first note.
- Direct shift/legato slides of at least an eighth note sit right against the note they
  slide to (`15\12` instead of `15\-12`) when every note in the column qualifies. Other
  effects still keep their separating dash.
- `gscore-cli legend` prints every symbol from the `Symbol`/`Annotation` enums the dump
  uses, so the tablature and its documentation cannot drift apart. The dump help text is
  current again.
- `test_golden` compares `legend.txt`, checks `15b17`, `7[19]`, `15\12` and both annotation
  rows, and strips bracketed harmonic nodes from the cross-format note grid (GP5 cannot
  store them). A wide dump also proves palm mute and let ring stack as two separate
  under-staff lines. Goldens regenerated for all three `ornaments` exports.
- Still open: `[?]` for GP5 pinch harmonics, and the cross-measure target/ties gap in
  gaps #4.

## 2026-11-01 — Review of the `more-tests` branch

- Bend unit: bend points are stored in quarter tones (`GP_BEND_SEMITONE` = 25 hundredths),
  but `Bend::semitones` passed them through and `dump` silently compensated. Now
  `Bend::quarter_tones` (a full bend is 4) taken from the highest point, so a bend that is
  released again keeps its reach (it reported 0); `dump`'s `bend_target` uses the same
  unit. Output unchanged.
- Legend: slap is `T` (thumb) instead of a second `S`; the legend shows examples (`(5)`,
  `7[19]`, `7(19)`) instead of `n` placeholders that clashed with `n` (pick stroke down). A
  test checks that every marker is unique.
- `Annotation::marks(note)` decides which notes a row covers, so a new row needs no change
  in the grid code.
- File sizes: effect types and accessors moved from `views.rs` (545 lines) to
  `gscore-model/src/effects.rs`; `dump.rs` (904 lines) split into `dump/{mod, symbols,
  grid, notation}.rs`. Unused `has_slide`/`is_harmonic` removed.
- Model tests for the effect accessors (bends, harmonic nodes, slides, simple note and beat
  effects); docs/guitarpro.md lists the harmonic-fret fix (19).
- Goldens: only `legend.txt` changed; all dump goldens are byte-identical after the split.

## 2026-11-01 — M3 complete: saving

- Verification: `differences()` compares beat and note effects field by field. That found
  the GP7 writer dropping whammy dips (10 band files) and, behind it, the reader dropping
  bend-and-release (214 notes): both ignored the GPIF middle value. Reader and writer now
  keep origin/middle/destination for bends and whammy (docs/guitarpro.md 20, 21). Complex
  bends (model kinds, `dump` release notation) are postponed by the maintainer (gaps #4).
- `gscore_session::save`: GP7 only; verify in memory, refuse losses unless allowed; temp
  file + fsync, `.bak` on first overwrite, atomic rename, directory fsync, byte-compare
  after re-reading from disk. `gscore-cli convert <file> -o <out> [--to] [--allow-losses]`.
- The GP7 XML writer is under the no-panic lints; `write_gpif_xml` returns `GpResult`;
  simile marks no longer round-trip through string slicing (docs/guitarpro.md 22).
- Results: all 26 band files and 9 test files round-trip and `convert` to GP7 with no
  differences; converted test files show identical `info` (except the format) and `dump`.
- Tests: 126.

End-of-M3 review: gscore-session now depends on gscore-io/gscore-model (layers 2/1, fine);
the CLI gained `format_arg` shared by `convert` and `roundtrip-check`. Open risks: whether
Guitar Pro opens our GP7 output (unverified), and the remaining unlinted `gscore-gp` code.

## 2026-11-01 — M4 complete: headless editing

- `gscore-model` gained checked editing methods (`src/edit/`): set/clear a note, set a beat
  length, insert/delete a beat, insert/delete a measure. Every method runs on a copy of the
  wrapped `gscore_gp::Song` and swaps it in only after validation, so a failed edit changes
  nothing (AGENTS.md rule 8). Each returns an opaque `Change`; `Song::revert` undoes it with
  the exact previous data, effects included. New `NoteValue` (note value + dots + tuplet)
  parses and prints `1/8`, `1/16..`, `1/8*3:2` and keeps the exact `Duration`.
- New measures decompose the time signature into exact rests (4/4 is one whole rest, 7/8 is
  a double-dotted half), inherit time and key signature, and are inserted in every track plus
  the measure header. Deleting the only measure is refused; insert/delete renumber headers,
  measure numbers and track links.
- `gscore-edit` is implemented: `Command` (id, label, `enabled`, `apply`), a static registry
  (`COMMANDS` with aliases, help and parameter metadata), a text parser (`id key=value ...`,
  1-based positions, `#` comments) and `Editor` (undo/redo, bounded history; failed commands
  never enter it). `set_fret` is the CLI name; `enter_fret` is an alias.
- `gscore-cli commands` lists every command and parameter; `gscore-cli edit <in> -o <out>`
  takes repeatable `-c "<command> ..."` and/or `--script <file>` and saves through
  `gscore_session::save`. A bad command or script line aborts before anything is written.
- Tests: apply-then-undo helper (undo must leave `differences()` empty), per-command tests,
  `panic_hunt` (every command x 8 song shapes x adversarial text and typed extremes),
  property test (random sequences on 8 songs: invariants hold, undo-all restores, redo-all
  returns), and a save round trip after every successful edit. CLI script
  `tests/scripts/edit_basic.gscript` + golden dump; `undo_all.gscript` restores the input.
- Tests: 179 (+53). `cargo xtask ci` green, wasm check included.

End-of-M4 review: `gscore-edit` parses text itself (clap stays in the CLI), and the model
owns undo data behind an opaque `Change`, so the command layer never sees `gscore-gp`. Open:
copy/cut/paste and the cursor/selection belong to M7; every model edit clones the whole song
(including embedded audio), which is correct but should become a per-region copy; tempo,
time signature and effect editing are not commands yet; undo history is in memory only.

## 2026-11-01 — Review of M4

- New measures: only voice 1 is filled with rests; further voices get an empty placeholder
  beat, as Guitar Pro stores unused voices. Before, voice 2 showed a full set of rests too.
- Undo of `insert_beat` into a measure without voices (GP7 empty bars) also removes the
  voice the insert created; before, an empty voice stayed behind. Test added.
- `Editor` keeps its undo history in a `VecDeque`, so trimming the oldest entry at the
  limit no longer shifts 10,000 entries per edit.
- `gscore-cli`: `report.rs` holds the difference listing and save messages shared by
  `convert`, `edit` and `roundtrip-check` (three copies before). Accepted losses now end
  with "... and N more" like refused ones, instead of stopping silently at 20.
- `gscore-edit/src/parse.rs` tests moved to `parse/tests.rs` (file under 400 lines).
- Measured: a single-note edit takes about 3.6 ms in release on a 172-measure band song (whole-song clone
  plus full validation); noted in docs/gaps.md #5 for M7.
- Open question for the maintainer: AGENTS.md section 7 says undo history should not be limited,
  rule 9 says to cap it by memory. The code caps by entry count (10,000); unchanged.

## 2026-11-01 — M5 started: first tablature layout

- Maintainer decisions: Bravura (SMuFL, with its metadata JSON) as the music font, Noto Sans as
  the text font, both SIL OFL 1.1 in `assets/fonts/` (rows in THIRD_PARTY.md); `serde_json`
  added to `gscore-layout` to read the metadata.
- `gscore-layout` implemented: `layout_track` turns one track into `DrawOp`s (lines,
  rectangles, glyphs by SMuFL name, text) in staff spaces with semantic `ColorToken`s.
  Modules: `header` (title block, credits, tuning, tempo), `measure` (columns of beats
  across voices, duration-based spacing, fret numbers with masks, rests, time
  signatures), `system` (greedy line breaking, justification), `staff` (lines, barlines,
  tab clef), `metrics` (Bravura metadata, Noto Sans digit widths), `theme` (light and
  dark palettes), `svg` (SVG output with stable two-decimal numbers).
- `gscore-cli render <file> -o out.svg [--track N] [--theme light|dark]`.
- Model: `BeatView::note_value()` (written note value, dots, tuplet); the view iterators
  (`measures`, `voices`, `beats`, `notes`) no longer borrow the view itself (`+ use<'a>`),
  so they chain with `flat_map`; `testing::one_beat_with_raw_notes` for odd-note tests.
- Robustness: an unreadable fret (a band song's piano and vocal tracks store `-7`) shows as
  `?` instead of failing the whole track; drum tracks return an "unsupported" error.
- Tests: SVG goldens for the three maintainer files (light, plus one dark), a 4-string bass and
  an 8-string guitar; properties over every test file and track (all coordinates finite
  and on the page, one fret number per shown note, deterministic), every string count,
  200-measure line breaking, empty songs, nonsense options. Tests: 205 (+26).
- Compared with Guitar Pro's PNG exports: header, fret positions, rests and line breaking
  look right; Guitar Pro shows standard notation above the tab, which is out of scope.
- Release timing on a 172-measure band song: 0.03-1.1 ms per track layout (8.7k draw ops for
  the busiest track), 2.2 ms to read the Bravura metadata once, up to 4.8 ms to write SVG.

Open (rest of M5, docs/gaps.md #9): effects, rhythm under the tab, repeats, pages,
measure-layout cache, PNG output (a rasterizer such as resvg needs maintainer approval).

## 2026-11-01 — M6 started: read-only app

- Maintainer decisions: eframe/egui 0.37 with the wgpu renderer (checked against PhotoCraft,
  which uses the same setup), egui_kittest for headless UI tests and offscreen snapshots,
  rfd 0.17 for file dialogs (XDG portal, no GTK). Rows in THIRD_PARTY.md.
- `gscore-session::open`: capped read plus import, shared by the CLI and the app (the read
  itself is now capped too, not only the size check).
- `gscore-app` (binary `guitarscore [FILE]`): menus (File › Open…, Quit; View › theme,
  zoom), track picker, zoom, page view with culling, status bar, dismissible notices.
  Files open on a background thread; layout, drawing and background jobs are wrapped in
  `catch_unwind`. Fonts (Noto Sans, Bravura) are compiled in; Noto Sans is also the UI
  font.
- `cargo run -p gscore-app --example snapshot -- <file> <out.png> [--dark] ...` renders the
  app offscreen to PNG.
- Tests: view-state unit tests; UI tests through the accessibility tree (open at start,
  no file, unreadable and non-GP files give notices, View menu switches theme, toolbar
  zooms); two snapshots (light and dark) in `crates/gscore-app/tests/snapshots/`, stable
  over repeated runs. Snapshots showed two bugs, fixed: `set_visuals` left egui's widgets
  light (now `set_theme`), and the absolute path in the status bar made images depend on
  the checkout location (now the file name). Tests: 216 (+11).

Open (rest of M6, docs/gaps.md #10): persist view state and window, recent files, zoom
shortcuts (with the keymap, M7), macOS file dialog on the main thread.

## 2026-11-01 — M7 started: MIDI playback and export

- Maintainer decisions: MIDI playback moves before interactive editing (M7 now, editing M8);
  `midir` 0.11 for MIDI output (ALSA via libasound on Linux).
- `gscore-cli gui [FILE]` starts the app as a process (the CLI cannot link the GUI: both
  are top-layer crates); `cargo gui` builds and runs it.
- Data-loss fixes in `gscore-gp` found on the way (docs/guitarpro.md 23-25): GP3-5 tempo
  changes above 255 BPM were clamped; GP7 repeat counts were off by one (plays vs.
  repeats) in both directions; GP7 programs (in `<Sounds>`) were not read, so every GP7
  track had the default instrument. Each with a regression test.
- Model (`playback.rs`): `Song::track_sound` (program, volume, pan, drums), `Song::repeat`,
  `Song::tempo_change`, `BeatView::tempo_change`, `TrackView::capo`,
  `TrackView::sounding_pitch` (open string + fret + capo; natural and artificial
  harmonics by their node), `NoteView::velocity`.
- `gscore-play`: playback order with repeats and alternative endings (bounded);
  `Sequence` (exact tick positions at 960 PPQ, ties held, dead notes short and soft, one
  channel per track, drums on channel 10); tempo map; SMF writer (format 1); `Player`
  trait and a pure `Scheduler` that backends drive with their own clock.
- `gscore-audio`: `MidiOutPlayer` on its own thread, commands through a bounded channel;
  output errors stop playback and are reported, never panic.
- CLI: `midi` (export), `ports`, `play [--port] [--track N] [--speed F]`.
- App: Play/Pause and Stop in the toolbar, a "MIDI out" port picker, the playing measure's
  number. Snapshots regenerated for the new toolbar.
- Checks: the sequenced notes of all three maintainer files match Guitar Pro's own MIDI export
  (pitches, start times within one tick of 480 per quarter, programs); end-to-end tests
  play through ALSA's "Midi Through" port and listen on it (CLI, audio crate, app).

Open (rest of M7, docs/gaps.md #11): bends/slides with channel borrowing, other techniques,
a playhead on the page (after the layout work is merged), mute/solo.

## 2026-11-01 — `gscore-cli gui` starts the desktop application

- New `gui [FILE]` subcommand: finds the `guitarscore` binary (next to the running
  `gscore-cli` first, so a workspace build's `target/<profile>/` pair works, then `PATH`),
  starts it with the optional file, and waits; a missing binary, a start failure and a
  non-zero application exit are all reported (exit code 1) instead of being swallowed.
  Still a child process, not a crate dependency, so `gscore-cli` and `gscore-app` stay in
  the same layer (AGENTS.md section 5).
- Tests: 4 (`gui` discovery order, directories are not binaries, missing binary, launch
  forwards the file and reports a failing application) plus help assertions.

## 2026-11-01 — layout: ornaments on the tab staff

- `gscore-layout` now draws the effects the model exposes, in tab conventions: tie
  continuation number is hidden and a tie curve joins it to the origin (the old `(5)` was a
  ghost-note mix-up), ghost notes are parenthesized, dead notes stay `x`. Hammer-ons and
  pull-offs get a slur below the numbers and an `H`/`P` letter (from the two frets); shift
  slides a line between them; legato slides a slur with `sl.`; slides in/out get a slash
  before/after the fret; bends a curve with an arrow and `1/2`/`full`/`1 1/2`; slight and
  wide vibrato are vector waves above the staff (no music-font glyph needed, so the golden
  SVG shows them anywhere); harmonics print `<7>` and `7 <19>`; accents use `>` and `v`
  (heavy), staccato a dot; trill/tremolo glyphs; bold `P.M.`/`let ring` rows 2.2 staff
  spaces below the staff with dashed runs and a closing tick; the whammy line ends with an
  arrow and its whole-step offset; beat-level legato is one slur over the run.
- Maintainer review: measures now reserve `Spacing::barline_padding` (1.2 staff spaces by
  default) at both ends, so a fret number keeps its distance from the previous and next
  barline. The fret's mask counts as part of its width, so the padding is the visible gap.
  Regression test `notes_keep_their_distance_from_barlines`.
- Second maintainer review: bend and whammy arrowheads are vector V strokes now (up for a bend,
  down for a dive), so they no longer depend on a music-font glyph; the shift-slide line
  moved 0.3 staff spaces above the string line so the staff line cannot hide it; vibrato is
  collected per column, so note vibrato and the beat's `VibratoWTremBar` both appear (all
  four wiggles in `ornaments` measure 6 now show); pinch harmonics print `PH` above the
  staff. Beat vibrato is imported and written back (`BeatEffects::vibrato`/`wide_vibrato`,
  docs/guitarpro.md 28).
- New `DrawOp::Curve` (cubic Bézier) for slurs and bends, drawn by the SVG writer and the
  egui canvas. The model gained `NoteView::accent()`, `vibrato()`, `BeatView::whammy_bar()`
  and `legato()`, plus `AccentKind`, `Vibrato`, `Whammy` and `Legato`.
- Data that used to be lost on import/save is kept: GPIF wide vibrato (`wide_vibrato` in
  `NoteEffect`) and beat-level `<Legato>` (`BeatEffects::legato`). The save comparison now
  checks accent kind, vibrato kind, legato and the whammy shape. docs/guitarpro.md 26-27;
  tests in `effect_tests`.
- Goldens: `ornaments.svg` regenerated (the only layout golden that changes; the other
  files have no effects). Rendered with `gscore-cli render` + `rsvg-convert` (Bravura
  installed through a temporary fontconfig dir) and compared with Guitar Pro's reference:
  slurs, slides, bend, vibrato, harmonics, let ring, whammy and palm mute all line up.
- Tests: layout now counts only notes shown in tab (ties excluded) and asserts the
  ornaments file really contains its texts, `H`/`P`/`PH`, the dot glyph and curves. Tests:
  221 (+5). Workspace fmt/clippy/tests/xtask layers green.
- Open (docs/gaps.md #9): cross-measure/system ornaments, rhythm under the tab, grace
  notes/fingerings, beat-level pick/brush/slap/fade-in marks, and per-chord ornament
  layout. Note positioning is the maintainer's next topic.

## 2026-11-01 — Layout polish and standard notation above the tab

- Polish (maintainer review of the goldens): ornaments above the tab get rows above the
  measure-number band; bends, vibrato and the whammy line follow their note's space; slides
  slant with the pitch; slide slashes keep a gap; rests are spaced by their drawn width; the
  tab time signature is smaller.
- Standard notation above the tab, as in Guitar Pro (new `notation` module): treble clef
  (bass clef below F1), written an octave above sounding; notes spelled with sharps and
  placed by staff position; accidentals per measure (ties keep theirs); noteheads by value
  (cross for dead notes), seconds side by side, ledger lines; stems from the font's
  `stemUpSE`/`stemDownNW` anchors, at least to the middle line; flags; beams per beat
  (dotted quarter in 6/8, 9/8, 12/8) with partial beams; dots; rests; ties; tuplet
  numbers. With notation, rests and the time signature appear in the notation only and
  measure numbers sit above it, as in Guitar Pro. `LayoutOptions::notation` turns it off.
- Spacing now uses each column's left and right extent (accidentals left, dots and flags
  right; beamed notes need no flag room), so 64th runs stay compact.
- Font: engraving defaults for stems, beams and ledger lines, and glyph anchors, are read
  from Bravura's metadata; new glyphs for clefs, noteheads, sharp, natural and the flags.
- Compared with Guitar Pro's PNGs: DADGAD identical in beams and stem directions; note
  lengths and ornaments match measure by measure (accidentals in ornaments m6 and m10 as in
  Guitar Pro). Goldens and app snapshots regenerated (maintainer review). Tests: 266 (+6).

Open (docs/gaps.md #9): key signatures, second voice, ties across barlines, tuplet groups
across beats, harmonic diamonds, notation-staff articulations.

## 2026-11-01 — M7: bends and slides on borrowed MIDI channels

- `gscore-play` now plays bends and slides. `MidiEvent::PitchBend` writes a 14-bit bend;
  a note with a bend or slide borrows a free melodic channel (AGENTS.md section 5, decision
  10), receives the track's program, volume and pan plus a 6-semitone bend range (RPN 0,0,
  then RPN null), and is released after a center reset. The rest of the chord keeps its
  pitch. Guitar Pro's own MIDI export sets the same six-semitone range (its first bend is
  at tick 5760 at 480 PPQ with a 2621 offset, ours at 11520 at 960 PPQ with 2730).
- Bends ramp to their highest point (a quarter note at most) and hold; release bends start
  at the bent pitch and return. Shift/legato slides go to the next note on the same string;
  in slides use the previous note when it lies in the slide's direction, otherwise a whole
  step; out slides move a whole step. Notes that cannot get a channel play without the pitch
  movement: `Sequence::degraded_pitch_bends` counts them and `gscore-cli midi`/`play` print a
  warning.
- `ChannelAllocator::free_channels`/`used_channels`; `MidiEvent::silence` also resets a
  stale bend (but not volume/pan, so pause/resume keeps its mix). The test support gained
  `TestNote`/`song_with_notes`/`song_with_notes_on_tracks` so bends, slides and chords can be
  built without a fixture.
- Tests: pitch-bend bytes and ramp/release shapes, RPN setup, synthetic bends/slides/chords,
  graceful degradation with all 15 melodic channels in use, SMF output, and the maintainer's
  `ornaments` file: 133 bend events on borrowed channels (Guitar Pro's own MIDI starts its
  bends at tick 5760 at 480 PPQ, ours at 11520 at 960 PPQ, the same bar), and an end-to-end
  test hears a pitch bend on ALSA's "Midi Through" port. Tests: 282 (+16).
- Open (docs/gaps.md #11): bend curves are simplified (the model keeps only the highest
  point), and whammy, vibrato, let ring, palm mute, grace notes and trills are still silent.
- Review fix: slides wider than six semitones (fret 5 to 12, say) stopped short. The range
  is sent per borrowed note anyway, so such a slide now sets a wider range (up to 24
  semitones); bends keep Guitar Pro's six. Tests: 284 (+2).

## 2026-11-01 — M8: interactive editing in the app (without the recovery journal)

- Maintainer decision: M8 now covers the cursor, keyboard entry, keymap and undo/redo in the
  app; the recovery journal and crash recovery are deferred.
- `gscore-edit`: `Cursor`, `ActionId`/`Action` (22 actions; ids are the keymap's),
  `Keymap` (text file `<key> = <action>`, typed characters and key names with modifiers,
  every problem reported with its line), `TabEditor` (actions to commands at the cursor;
  undo/redo put the cursor back where the edit happened; two fret digits within 500 ms make
  one fret and one undo step; Right at the end of an unfilled measure adds a rest as long as
  the current beat or what still fits, at the end of the last full measure a new measure;
  a digit in a measure without beats inserts its beat first). Copy/cut/paste answer
  "not implemented yet" (no selection).
- `gscore-model`: `NoteValue::filling` (the measure-filling rests, now public).
- `gscore-layout`: `Layout::places` (systems, measures, beat columns) with `cursor_rect`,
  `column_rect` and `hit`; `ColorToken::Cursor` and a cursor color in both themes. Goldens
  unchanged.
- `gscore-session`: `load_user_keymap`/`load_keymap` (`~/.config/guitarscore/keymap.txt`,
  capped, falls back to the built-in keymap and says why); re-exports `FileFormat`.
- `gscore-cli keymap [--check FILE]`: the actions with their keys and the built-in keymap,
  or a check of a keymap file.
- App: keys go to the editor before any widget sees them (not while a menu, dialog or text
  field has the keyboard); cursor box and beat column in the cursor color, scrolled into
  view; click to place the cursor; Edit menu with the keys from the keymap; File › Save
  (in place for `.gp`, otherwise Save As) and Save As… in the background with the
  safe-save procedure; a lossy save asks; closing the window or opening a file with
  unsaved changes asks (Save / Discard / Cancel); "(changed)" in the status bar and "•" in
  the title; the cursor position in the status bar; playback rebuilds after an edit.
- Layout after an edit: the whole shown track is laid out again (a 236-measure song:
  about 15 ms in release including SVG output); per-measure caching is still open.
- Tests: cursor moves, fret entry and the digit window, durations, measure filling and
  appending, undo/redo cursors, random actions on synthetic songs and the three maintainer files
  (undoing everything restores the song), keymap parsing and QWERTY/QWERTZ/AZERTY
  characters, egui event translation and IME, places and hits, keymap file loading, and the
  app driven by key events (typing, Shift+digit, `+` with and without Shift, Ctrl+Z, Ctrl+S
  saving in place with a backup, the unsaved-changes question, the Edit menu). App
  snapshots regenerated: they now show the cursor. Tests: 313 (+29).
- Open (docs/gaps.md #5, #10): selection and copy/paste, voice 2 entry, effects, playback
  from the cursor, incremental layout and per-region edits, default keys for
  `clear_note`/`previous_measure`/`next_measure`, the recovery journal.

## 2026-11-02 — M9: internal synthesizer

- Crates checked before starting: `rustysynth` 1.3.8 (2026-10-20, MIT, active: releases in
  October 2026, pure Rust, 16 channels with channel 10 as drums, RPN 0 pitch-bend range
  supported, `.sf3` refused) and `cpal` 0.18.2 (2026-08-16, Apache-2.0; ALSA on Linux,
  which PipeWire and PulseAudio serve). No bundled SoundFont yet.
- `gscore-play`: `Scheduler::jump` and `Scheduler::setup` (seek without allocating, for
  the audio callback); `PlayError::Device` reads "playback: …" (no longer MIDI only).
- `gscore-audio`: a shared `Transport` (play/pause/stop/seek/tempo over a `Sink`) now runs
  both the MIDI thread and the synth, so they behave the same. `SoundBank` (a loaded
  `.sf2`), `SynthEngine` (renders sequences offline or in a callback; its clock is the
  frames rendered, so timing is exact to one 64-frame block), `SynthPlayer` (loads the
  SoundFont and opens the default device on its own thread; the callback takes commands
  from a bounded channel, never allocates, locks or does I/O, hands replaced sequences
  back to be freed, catches panics and goes silent), `find_soundfont`
  (`GSCORE_SOUNDFONT`, `~/.local/share/soundfonts`, well-known Arch/Fedora/Debian files,
  any `.sf2` in the system folders). Feature `test-support`: a sine-wave SoundFont built
  in code, so tests need no third-party file.
- `gscore-cli play`: the built-in synthesizer by default (`--soundfont FILE` or the one
  found), `--port` for MIDI; without a SoundFont, the first MIDI port as before.
- App: the toolbar's "MIDI out" became "Output": the synthesizer (with the SoundFont found
  at start), "Choose SoundFont…" (dialog in the background) and the MIDI ports; "Loading
  sounds…" while the SoundFont loads; a failed synthesizer is reported and started afresh
  on the next play. App snapshots regenerated (toolbar text only).
- Tests: transport commands, SoundFont reading and refusal, note onset within one block
  and pitch (440/880 Hz), end, pause/resume, stop, seek, tempo scale, interleaving for
  mono/stereo/5.1 and integer formats with clipping, a model song through the synth,
  SoundFont discovery order, a broken SoundFont reported without blocking (player and
  app), and end to end on the default audio device (skipped without one). Tests: 328 (+15).
- Open (docs/gaps.md #11): no bundled SoundFont (licence and size to decide), the default
  device only, the chosen SoundFont is not remembered between runs, no WAV export.

## 2026-11-02 — Playback from the cursor (pulled forward from M12)

- Maintainer request: select a note and start playback there.
- `gscore-play`: `Sequence::tick_of(song, BeatPosition)`: the tick where a beat is first
  played (its measure's first pass plus the beats before it in its voice).
- App: Play starts at the cursor's beat. After a pause it resumes, unless the cursor moved
  meanwhile; then it starts at the cursor. After Stop or the end, Play starts at the
  cursor again. `Playback::position`, `GuitarScoreApp::document_mut`.
- `gscore-cli play --from MEASURE` (1-based; refused outside the song).
- Tests: `tick_of` with repeats, mixed lengths and positions past the last beat; the app
  plays from measure 3, resumes after a pause, starts at measure 1 after the cursor moved
  and at measure 2 after Stop; `play --from` errors and one measure on the device
  (skipped without one). Tests: 333 (+5).
- Still open (M12): from the first note of a selection, and the cursor following playback.

## 2026-11-02 — M10: performance

- Measured first (`gscore-cli bench`, release, the maintainer's largest files): an edit and the
  layout after it took 3.9 ms on a 172-measure, 16-track song (2.7 ms of it the
  whole-song copy every edit made) and 3.3 ms on a 415-measure song. The M8 note of
  "15 ms" included SVG output in a debug build. In a debug build (`cargo gui` until now)
  it was 21-31 ms, two frames: the slowdown the maintainer saw.
- `gscore-model`: edits are transactional per region. Note and beat edits (and their
  undo) copy and check only the measure they touch (`Song::edit_measure`); inserting and
  removing a measure check everything first and then change the song in place
  (`Song::edit_structure`), building and checking the new measures before inserting them.
  `Song::measure_stamp`: a number per measure that changes with the measure and is never
  reused. `Change::size_estimate`.
- `gscore-layout`: `LayoutCache` keeps each measure's layout by stamp (plus whether it shows
  its time signature) and lays out only new or changed measures; a moved measure reuses
  its layout with the new index. Track settings or options start it afresh. The app keeps
  one per track.
- `gscore-edit`: the undo history is capped at about 64 MiB as well as 10,000 entries
  (oldest first; the newest entry always stays).
- `gscore-cli bench FILE... [--check]` and `cargo xtask bench` (files from the arguments,
  `GSCORE_BENCH_FILES` or `testdata/basic`): opening, layout, sequencing, a note edit, a
  measure insert and edit-plus-layout, checked against the budgets now in AGENTS.md
  section 11 (16 ms key to layout, 2 s to open). `cargo gui` builds in release.
- After (release): edit-plus-layout 0.32 ms on the 172-measure song, 0.85 ms on the 415-measure one,
  0.59 ms on the 236-measure one; a note edit or a measure insert takes 1-9 µs whatever the song's length.
  Debug build: 2.4 ms and 8.8 ms. What still grows with the song: line breaking and
  drawing all measures (fine far beyond the budget), opening, and the playback sequence
  (built on Play: 3.7 ms on the 415-measure song).
- Tests: the cache gives exactly a fresh layout after 40 mixed edits and their undo on
  three files, with and without notation; one note edit lays out one measure, an inserted
  measure only itself; stamps change only for edited measures and move with inserted and
  removed ones; failed edits change neither song nor stamps; the memory cap. Tests: 338
  (+5).

## 2026-11-02 — `gscore-gp` under the workspace standards

- Maintainer request: apply the project's code rules to the crate copied from guitarpro.
- Removed the crate-level `allow` of every lint. The crate now passes the workspace lints
  (no `unwrap`/`expect`/`panic`, no indexing or slicing) plus `arithmetic_side_effects`
  and the lossy-cast lints, in library and test code; every file is under 400 lines
  (`gpif_import` 1,633 lines, `gpif_export` 840 and five more split into modules).
  About 760 findings, fixed file by file. Deliberate truncations (Guitar Pro tolerates
  junk in metadata fields) go through named helpers, so the bytes read and written stay
  the same. Details: docs/guitarpro.md change 29.
- Oracle: `info`, `dump` and round trips to `.gp`, `.gpx` and `.gp5` of all 78 maintainer and
  test files, compared after every step; identical except one GP5 round trip that now gets
  further (a correct track-name field; it then fails on the known 1/256 duration,
  docs/gaps.md #2).
- Crashes fixed, each with a test that panicked on the old code: over-long track and
  chord names in GP3-5 writing, repeat count 127 and 8-string notes in GP5 writing, a
  copyright without a line break, `Note::real_value` past the tuning, `PitchClass` display
  of B#/Cb, BCFS block numbers that overflowed. The library no longer prints. A song
  without tracks now writes to GP3-5 as an empty song (it panicked, contained by
  `gscore-io`). Opening times unchanged (`cargo xtask bench`). Tests: 346 (+8).
- Open (docs/gaps.md #1): rustdoc on the inherited public model fields.

## 2026-11-02 — M13: track and song grid (bottom panel)

- `gscore-model`: track edits with undo, one module (`edit/tracks.rs`):
  `insert_track` (rest-filled measures matching every header, tuning and instrument from
  the track before), `delete_track` (never the last one), `duplicate_track` (notes and
  sound, a unique name), `move_track` (final index), `rename_track`, `set_track_color`,
  `set_track_volume`, `set_track_pan`, `set_track_mute`, `set_track_solo`. A mixer value
  on a channel shared by several tracks clones the channel for that track first, so one
  slider does not move another track; undo restores the channel table too. Track edits
  leave measure stamps alone: a layout is per track, and the app's per-track cache is keyed
  by track index, so moving or renumbering clears the affected entry. Read-only
  additions: `TrackView::color/is_muted/is_soloed`, `MeasureView::has_notes`,
  `Song::section/any_soloed`, `TrackColor` and `Section`, and `settings_differences` (what a
  save may not keep: color, mute, solo, volume, pan; the command tests use it, the save
  path still compares only the musical content, docs/gaps.md #11).
- `gscore-play`: muted tracks are skipped, and while any track is soloed only soloed
  tracks play (an explicitly requested missing track is still an error).
- `gscore-edit`: ten commands (`insert_track`, `delete_track`, `duplicate_track`,
  `move_track`, `rename_track`, `set_track_color`, `set_track_volume`, `set_track_pan`,
  `set_track_mute`, `set_track_solo`), parsed from command lines, in `COMMANDS`, with
  `changes_tracks`/`changes_mix` for the app; `TabEditor::execute_command` runs one at the
  cursor. `Editor` merges consecutive volume or pan commands on the same track into one
  undo step, so dragging a slider is one undo. The shared apply-then-undo helper now
  compares `settings_differences` too.
- App (bottom panel, `app/grid/`): a track column (color, three-letter instrument tag,
  clipped name, M/S buttons, volume slider, pan knob; all keyboard/assistive-technology
  reachable) and a measure matrix (13 px per measure, measure numbers, section markers
  with their color, repeat signs with counts, alternative-ending numbers, a colored
  square where a track has notes, the playing measure and the edit cursor highlighted).
  Click moves the cursor to that track and measure; drag selects a measure range;
  Shift-click extends it. Right-click a track: add below, delete, duplicate, rename
  (window), move up/down. Every action goes through `gscore-edit`. The panel can be
  hidden from View › Track grid. The grid data (squares, sections, repeats) is cached per
  editor revision.
- Playback: `Playback::mix_changed` rebuilds the sequence and, while playing or paused,
  reloads it at the same tick, so volume, pan, mute and solo are heard at once.
- Tests: model track edits and undo, shared channels, sections and note squares; both
  command tests; `panic_hunt` (new commands run through it); parser cases; mute/solo in
  the sequencer; app tests for mute/solo/volume, a grid click moving the cursor and
  selecting a measure, and the row menu (duplicate, rename, delete). App snapshots
  regenerated (the grid is now in the frame; maintainer review needed). Tests: 365 in the merged tree (19 new; the merged base had 346).
- Still open (docs/gaps.md #11, #12): GP7 mixer persistence, the M15 track panel, and the
  selected measure range is not used by copy/paste or looping yet.
- Merge notes for the other agents:
  - M10 (merged before this entry was committed): track edits are in
    `gscore-model/src/edit/tracks.rs`. Adding, deleting, duplicating or moving a track uses
    the new `Song::edit_tracks`, which renews every measure stamp (a measure's layout
    includes all tracks); renaming, color and the mixer values use
    `Song::edit_track_settings` and leave stamps alone. `Document::forget_layouts` empties
    the per-track layout map after a structural track command so no entry stays under an
    old track index.
  - M12: the bottom panel is `app/grid/mod.rs` + `app/grid/matrix.rs`, shown with
    `Panel::bottom("track_grid")`, toggled by `ViewState::show_track_grid` and shown before
    the status bar. The M12 panel framework should take this over (visibility and size
    remembered, View menu) instead of adding a second bottom-panel mechanism.

## 2026-11-02 — M13 review fixes

- **Mixer settings survive a save.** The GP7 writer now stores what the GPIF format
  actually uses: `<PlaybackState>Solo|Mute|Default</PlaybackState>` for mute and solo,
  the RSE channel-strip `<Parameters>` (index 11 is the balance, index 12 the volume, as
  alphaTab's GPIF importer reads them) for volume and pan, and `<MidiConnection>` for the
  track's port and channels. The program is written from `midi_program_gpif` or, for
  songs from GP3-5, from the channel table. The reader reads all of these (preferring
  `<GeneralMidi>` for channels, as GP6 does), fills the channel table for GP7 files, and
  maps the RSE floats back to 0-127. `gscore-session` now counts
  `settings_differences` (color, mute, solo, program, volume, pan) as save losses, so
  anything a format cannot keep asks first instead of disappearing. Test: change volume,
  pan, mute, color and then solo on `steel_guitar_dadgad.gp`, save, reopen and compare
  every value; the existing three-file save test compares settings too.
- **Undo of a mixer change no longer breaks the channel.** When a shared channel was
  cloned for one track, the undo data recorded the clone as the previous channel and then
  removed it, leaving the track on a missing index. It now records the channel the track
  came from. The test uses a real 64-channel table (volume 90, pan 30) so the old bug is
  caught (it fell back to 104).
- **Live volume and pan.** `Player::send_event` sends one MIDI message through both
  backends (`gscore-audio`'s transport handles `Command::Send`), and
  `Playback::send_track_mix` sends CC 7/10 to the track's channel from the playing
  sequence. A slider no longer rebuilds the sequence or stops the player, so sounding
  notes continue; seeking re-sends the current mixer values because the sequence's setup
  holds the values from when it was built. Mute and solo still rebuild (they change which
  tracks play). The synth app test moves the volume slider while playing, checks that the
  position keeps advancing, and undoes it through the Edit menu without stopping.
- **Undo is live too.** `TabEditor::last_command` (set by edits, undo and redo) and
  `EditEffect` in the app choose between a direct mixer message, a sequence rebuild
  (mute/solo) and a full stop; Ctrl+Z of a volume change no longer stops playback.
- **Undo merging only within one drag.** `Editor::execute_with_merge` merges a volume or
  pan change only when the caller says the drag is still in progress; the grid passes that
  for a slider's `dragged` frames and not for a press or click, so two separate drags are
  two undo steps.
- **Stamp noise gone:** track edits no longer renew every measure stamp. A layout is per
  track, and the app's per-track layout map is keyed by track index (and dropped for
  structural track commands and their undo/redo), so only the affected track is laid out
  again. The model test checks that a rename and a move leave the stamps unchanged.
- **The grid paints only what is visible:** the measure and row ranges come from the
  scroll area's clip rect, so a long song no longer repaints every measure each frame.
- **Splits:** `gscore-model/src/edit/tracks/` (`mod.rs` 367 lines, `new_track.rs` 86) and
  `gscore-app/src/app/grid/` (`mod.rs` 193, `rows.rs` 298, `matrix.rs` 314, `mixer.rs`
  73); every file is under 400 lines.
- Tests: 369 (+4; save settings round trip, live transport message, sequence channel
  lookup and separate slider drags) plus the extended synth app test.
- Still open: the track panel (M15), and using the selected measure range (M14/M18).

## 2026-11-02 — M11: recovery journal and crash recovery

- `gscore-edit`: `Command::to_line` (the exact inverse of `parse_line`; exhaustive, so new
  commands must add themselves), `Command::position`/`measure`. `TabEditor` records what
  changes the song (commands, `undo`, `redo`; `take_applied`) and `replay`s it, which
  rebuilds the song and the same undo history. Feature `test-support`:
  `testing::panic_next_command` makes the next command panic (panic-injection test).
- `gscore-session`: `Journal` keeps one recovery folder per open document (`lock`,
  `meta` with the source path, `base` = the file's bytes as opened, `journal` with one
  checksummed line per entry, `snapshot.gp` + `snapshot` every 200 entries or 60 s,
  written to temporary files and renamed). A writer thread does all file work and syncs
  each batch; recording never blocks (a full queue buffers). `written()` counts entries on
  disk. A lock held while open tells a crash (lock released) from another running window.
  `find_sessions` lists crashed documents with edits since their last save (removing
  folders with nothing to recover), `recover` replays the journal on the base (or on the
  snapshot if that recovers more, for example with a damaged base) and stops at a damaged
  line, `discard` removes a folder. `open_with_bytes`, `default_recovery_dir`
  (`~/.local/state/guitarscore/recovery` on Linux).
- App: `GuitarScoreApp::with_options(.., recovery_dir)` (`main` passes the default);
  opening starts the document's journal in the background; every frame hands the edits to
  it; a save marks it (only if nothing changed while saving); closing a document or the
  app normally removes its folder. At the start, crashed documents are offered one by one
  (Restore, Discard, Later); a restored one opens unsaved, with its undo history, under a
  new journal that already holds the replayed edits before the old folder goes. A panic in
  a command is caught: nothing changes (the model edits a copy), a recovery snapshot is
  written, a notice says so, and editing goes on.
- Tests: commands round-trip through text; random keyboard sessions replay to the same
  song and undo history; journal lines with damage; recovery with its undo history,
  saved/closed sessions, a damaged journal end and a lost base (snapshot fallback); a test
  process killed with SIGKILL mid-edit is recovered up to everything it reported on disk
  (`written()`); in the app, restore with undo, Later and Discard, a normal exit, and an
  injected command panic. The process and app recovery tests passed 8 runs in a row.
  Tests: 357 (+11).
- Open (docs/gaps.md #7): view state is not restored; a crash within milliseconds of an
  edit loses that edit; snapshots clone the song on the UI thread; layout panics are
  contained but not injection-tested.

## 2026-11-02 — CI: install system dependencies (ALSA, software Vulkan)

Landed:
- `.github/workflows/ci.yml`: an "Install system dependencies" step
  (`apt-get install libasound2-dev pkg-config libvulkan1 mesa-vulkan-drivers`) before the Rust
  steps. `cpal`/`midir` pull in `alsa-sys`, which fails with "system library `alsa` was not
  found" on a bare Ubuntu runner. The snapshot test in `gscore-app` renders through wgpu, and a
  runner without a GPU has no adapter ("Failed to create render state … No adapter found");
  lavapipe (`mesa-vulkan-drivers`) is a CPU Vulkan adapter, which `egui_kittest` prefers.
- README: the Linux build note now names the Vulkan driver needed for headless snapshot tests.
- Open: the committed snapshots were generated on the maintainer's GPU; if lavapipe's output differs
  beyond kittest's default threshold (0.6, 0 failed pixels), regenerate them on the CI renderer.

## 2026-11-02 — M13 final: merge with M11, live mix without stale values

- Merged main (M11): the ten track commands have `Command::to_line`; track names are
  percent-encoded after `%%`. The journal records `Recorded` entries; a slider change merged
  into the undo step before is journaled as `merge <command>`, so replay rebuilds the same
  undo history. `Editor::execute_with_merge` reports whether it merged.
- Playback: a volume or pan change still goes to the player at once, and the sequence is
  then rebuilt and swapped in at the current position (`Scheduler::replace`,
  `Command::Replace`, `Player::replace`): no stop, no silence. Playing from the start,
  seeking and the borrowed channels of bends and slides now use the new values (before,
  the sequence's tick-0 setup restored the old mix). `resync_mix` is gone.
- Tests: track commands and odd names round-trip through text; replace keeps position in
  the scheduler and plays on without silence in the transport. Tests: 382.
- Open: an app-level test that checks the rebuilt sequence after a slider change; files
  over 400 lines (`gpif_import/mod.rs`, `gpif_export/mod.rs`, `model/edit/mod.rs`,
  `tab_editor.rs`, `sequence.rs`) and a line-count check in `cargo xtask layers`.

## 2026-11-02 — M15: the track panel

Landed:
- `gscore-model`: `Song::set_track_program`, `set_track_drums`, `set_track_capo`,
  `set_track_strings` (with `check_track_strings`, the same check commands use for
  `enabled`), `set_track_string_pitch`. Each is transactional and returns a `Change` that
  restores the old program, drum flag and instrument type/name, capo, string list, tuning
  label and the string's old pitch. Shrinking a track is refused while notes sit on the
  strings that would go; growing it adds lower strings in fourths (6 -> 7 gives the
  usual B standard). An explicit tuning clears the file's tuning name. `Pitch::parse`
  reads note names (`E2`, `C#4`, `Bb3`) or MIDI numbers; `program_name` gives the 128
  General MIDI names. `differences` now compares the capo.
- `gscore-gp`: GP6/GP7 `CapoFret` is read (track properties, else staff properties) and
  written (`docs/guitarpro.md` change 26). A GP7 file's capo used to be dropped on import.
- `gscore-edit`: `set_track_program`, `set_track_drums`, `set_track_capo`,
  `set_track_strings`, `set_track_string_pitch`, each with metadata, parsing, `to_line`
  (so the recovery journal replays them) and an `enabled` that matches `apply`. A comment
  now starts at a `#` that begins a word, so `pitch=C#4` keeps its sharp. New
  `rebuilds_playback` (mute, solo, drum kit, capo, strings, tuning) and
  `changes_track_display` (name, color) tell the app what playback must do. Consecutive
  color changes on one track merge into one undo step, like a slider drag.
- `gscore-app`: the right track panel (shown by default; View -> Track panel; a track
  row's "Edit track…" opens it): name, instrument kind, General MIDI program (the
  SoundFont preset the built-in synth plays), drum kit, color, string count, capo and each
  string's open pitch. Changes go through the commands above. A program change is sent to
  the player at once and the sequence is swapped in at the current position; mute, solo,
  the drum kit, capo and tuning rebuild in place, so they are heard without a stop; a
  rename or color change leaves playback alone. `gscore-layout` keys the measure cache on
  the capo too.
- Tests: 395 (+13): model edits and their undo/refusals, pitch parsing, capo reading and
  writing, command round trips through text, the new commands in `every_track_command`
  and in the random property sequences, shrink refusal, save/reload of the new settings,
  and the panel driven through its accessibility tree (program, drums, capo, string count,
  rename, View toggle, row menu). The two page snapshots were regenerated because the
  panel is now visible.
- Open: the program picker lists all 128 names without a search field; the "SoundFont
  preset" is the General MIDI program (a per-track SF2 bank beyond it is not stored); the
  panel has no volume/pan (the song grid does); the instrument type/name cannot be edited.

## 2026-11-02 — M12: app shell, settings, playback follow

Landed:
- `gscore-session`: `settings.json` in the platform config directory (XDG, macOS
  Application Support, Windows APPDATA), read and written with `serde_json` (1 MiB cap,
  temporary file and rename, a broken file falls back to the defaults with a problem for
  the user). `Journal::start_with_options`/`RecoveryOptions` set the snapshot interval and
  entry count (zero seconds: snapshots only by edit count). `open_with_progress` reads in
  64 KiB chunks, reports bytes read and checks a cancel flag between chunks and after the
  import (`OpenError::Cancelled`).
- `gscore-model`: `SongInfo`/`SongTextField`, `Song::set_text` and `set_tempo` with limits
  (4096 characters per field, 64 KiB of notes, 1-1000 BPM) and exact undo.
- `gscore-edit`: `set_song_text` and `set_tempo` commands (fields by id, text
  percent-encoded, `to_line` round trips). One Apply in the settings window is one undo
  step: the app breaks the merge before the batch and the batch commands continue each
  other. `break_merge` now consumes its barrier even when the next command does not ask to
  merge (found by the batch test). `changes_display_only` covers the song text and
  `rebuilds_playback` the tempo.
- `gscore-play`: `Sequence::beat_at` (the inverse of `tick_of`) maps a played tick back to
  a beat of a track and voice, repeats included.
- App: a settings window with Song, Audio and MIDI, and Editor tabs. The Song tab edits a
  `SongInfo` draft and applies the changed fields as commands (undoable); Audio offers the
  synthesizer/SoundFont and MIDI ports; Editor offers the theme, a keymap file (choose or
  reload, with the problem shown) and the autosave interval. Settings persist the theme,
  zoom, panel visibility and sizes, window rectangle, recent files, keymap path, autosave
  interval and audio output, and are restored at startup (the window size and position go
  to `eframe`); they are saved on exit and after changes. File > Open Recent, drag and
  drop to open, and `ctrl+=`/`ctrl++`/`ctrl+-`/`ctrl+0` zoom actions. Opening shows a
  progress bar (read share, then "Importing…") with Cancel (the result is dropped); a
  loading SoundFont shows an animated bar with Cancel. The cursor now follows the beat
  being played on the shown track (repeats included), the page scrolls with it, and
  pausing or stopping leaves it on the last played beat. Spacing, rounding and text sizes
  are set once for both themes; the toolbar uses our own painter-drawn icons with key
  hints (no third-party icon assets).
- Tests: 416 (+21): settings JSON round trip, missing/broken/oversized files; journal
  snapshot options; open progress and cancellation; song text/tempo commands and their
  merging; the settings window editing the title with undo; recent files; zoom keys;
  settings restoring the view; the sequence's tick-to-beat mapping; snapshots regenerated
  for the new toolbar and style.
- Open: the left panel is M14's edit palette. The autosave interval applies to documents
  opened afterwards. A Cancel during the import itself is honoured when the import ends
  (the importer has no cancellation hook). Clicking during playback does not seek. The
  settings window has no Page layout tab yet (M17). Settings are saved on exit and after
  choices, not after every frame.

## 2026-11-02 — M14: edit palette, selection, effects

Landed:
- `gscore-model`: rests (`set_beat_rest`), ties (`set_note_tie`), dead notes
  (`set_note_dead`), a measure's tempo, time signature, key signature and section marker,
  and a `Change::batch` that undoes several changes in reverse. Time/key signatures change
  the header and every track's copy; a tempo on measure 1 also sets the song's initial
  tempo. Header edits touch every measure's layout stamp. Voice 2 can be created by
  inserting its first beat (`InsertBeat` fills a missing voice up to voice 2).
  Full effect editing: `BendPoint`/`BendShape`/`WhammyShape` with all points,
  `NoteEffect` and `BeatEffect` setters on a note or beat, and `bend_shape()`/
  `whammy_shape()` accessors; each edit stores the previous effect for exact undo. The
  model tests cover every variant, invalid shapes and one-effect-at-a-time toggling.
- `gscore-edit`: commands `set_beat_rest`, `set_tie`, `set_dead_note`,
  `set_measure_tempo`, `set_time_signature`, `set_key_signature`, `set_section`,
  `clear_section`, `set_note_effect`, `set_beat_effect` and `batch` (an edit made of
  edits). Effect values have a command-line form (`effect=bend value=up:0:0,6:4,12:0`,
  `effect=accent value=heavy`), and a batch is a list of percent-encoded command lines,
  bounded to 32 nesting levels. `Selection` (beats in one measure/voice, or measures
  across every track) with copy, cut and paste: copying reads beats, durations, ties,
  notes, all note/beat effects, time signature, tempo and section; pasting generates
  commands and runs them as one batch, so it is one undo step and one journal line. The
  Copy/Cut/Paste actions are wired, and `TabEditor::set_entry_value`/`undo_depth` are
  exposed.
- App: the left edit palette (durations whole to 64th, dots, tuplets, rest, tie, dead,
  voice 1/2, measure tempo/time/key/section, and the effects matrix with bend and whammy
  point editors and a curve preview). Dragging on the page selects a beat range and paints
  it; grid measure selections are mirrored into the editor for copy/paste; playback can
  start at the selection's first note. The palette applies one command or one batch per
  click, so undo works as expected.
- Tests: 458 (+42): every new model edit and effect, command round trips and adversarial
  effects, batch undo, voice creation, selection copy/cut/paste (including copied effects),
  the palette (length, effect, tempo, voice), grid selection sharing, and the regenerated
  page snapshots with the left panel.
- Open: grace notes, chord diagrams and lyrics are not editable; measure paste only inside
  the existing song (insert measures first); a beat selection stays in one measure/voice
  (measure ranges cover tracks); the bend/whammy editors are point rows with a preview, not
  freehand dragging; playback still follows a bend's highest point, not its full shape;
  `dump` and the save comparison still summarize bends. See `docs/gaps.md` #4, #14.

## 2026-11-02 — M12/M14 review

Fixed after reviewing M12 and M14:
- The initial tempo (settings window, `set_tempo`) now also changes measure 1's tempo when
  it has one. GP6 and later files store the initial tempo there, and playback takes the
  measure's, so changing the song tempo had no audible effect until the file was saved and
  opened again. Undo restores both.
- Undoing a time signature gives every measure a new layout stamp, like the edit does (a
  cache keyed on stamps could show the undone signature on measure 1; the app was saved by
  dropping all layouts).
- Measure paste: tempo, time signature and section are set once per measure instead of
  once per track; voice 2 is pasted (created when the target lacks it) and target voices
  the copy lacks are cleared, so a pasted measure matches the copy; placeholder beats are
  no longer turned into rests; pasted notes carry only the effects they have (shorter
  journal lines). The paste code moved to `selection/paste.rs`.
- The edit palette re-reads its tempo, signature, key and section fields after every edit
  and undo and when another song opens (it read them only when the cursor changed measure,
  so undo or opening a file left stale values).
- Tests: model tempo/measure-1 and signature-undo stamps; a measure paste with voice 2 on
  two tracks; the palette's tempo field following undo/redo.
- Still open from the review: several files are above the 400-line soft limit
  (`gscore-model` `effects.rs` 826 and `edit/mod.rs` 773, `gscore-edit` `command.rs` 888,
  `parse.rs` 698, `info.rs` 662, the app's `edit_effects.rs` 699 and `edit_palette.rs`
  534); M14 lacks grace-note editing and M12 the Page layout tab (both in `docs/gaps.md`).

## 2026-11-02 — Selection UX

Maintainer feedback on the M14 selection, done:
- `Selection::Beats` is a range between two `BeatSpot`s (measure and beat) in one track
  and voice, so it crosses bar lines. `Selection::positions` lists the selected beats
  (placeholders left out); cut, clear, the palette and the page all use it.
- New actions `select_left`/`select_right` (Shift+Left/Right: the cursor moves one beat,
  never adding beats, and the selection follows it from where it started) and
  `select_beat` (Shift+Up/Down: the cursor's whole beat). Plain cursor moves end the
  selection. With a selection, `delete_beat` (Delete) and `clear_note` clear every selected
  note as one undo step and keep the beats; without one they work as before.
- Copying beats keeps them grouped by measure; pasting puts each group into the next
  measure from the cursor's (refused, unchanged, when the song is too short).
- Page: the selection is one solid band per system line (from the first selected column
  to the last; measure selections cover whole measures) instead of a box per column with
  gaps. A drag selects across bar and system lines in the voice it started in
  (`Places::hit_in_voice`), and the cursor follows it. While playing, only the moving
  column band is drawn, not the box around the string. A selection other than a measure
  range clears the grid's measure highlight.
- Tests: keyboard selection across bar lines, whole-beat selection and clearing, a bar-line
  copy/paste and cut (`test_selection.rs`); the band merging (`page.rs`); Shift+arrows in
  the app ending a grid selection.
- Open: the selection is not drawn in the song grid unless it is a measure range; a beat
  selection cannot span tracks.

## 2026-11-02 — Track panel and playback UX

Maintainer feedback, done:
- Clicking a beat on the page while playing continues playback from there
  (`Playback::jump_to`; the player silences sounding notes when it seeks).
- Track panel: strings are tuned by note name (a list from C0 to B7 plus semitone − and +
  buttons; no MIDI numbers shown); 16 preset colors as swatches next to the custom
  picker; a "Show" choice of notes and tabs, tabs only, or notes only; a top bar to add a
  track after the shown one, move it up or down, and mute or solo all tracks (one undo
  step, toggling back when all are already muted or soloed); a master row at the bottom
  with a volume slider (double-click: 100 %) and a pan knob.
- With a selection, the selection band is one darker shade everywhere; the cursor's own
  column band is not drawn inside it (it made one column darker than the rest).
- Model: `TrackStaves` (`TrackView::staves`, `Song::set_track_staves`, which lays out
  every measure again) and `MasterMix` (`Song::master_mix`, `set_master_volume`,
  `set_master_pan`, `played_sound` = a track's sound with the master applied, used by the
  sequence and the live mixer). Both are compared by `settings_differences`.
  `MASTER_UNITY` (97) is the neutral master: every GP7 test file stores Guitar Pro's
  untouched 0.76, so a plain linear reading would have played every file a quarter
  quieter than before.
- Commands `set_track_staves`, `set_master_volume`, `set_master_pan` (master drags merge
  into one undo step; the app sends every track's sound at once).
- `gscore-gp`: master volume/pan (`I01_VolumeAndPan`) and GP7's `PartConfiguration`
  (per-track staves) are read and written (`docs/guitarpro.md` 31, 32).
- Layout: per-track staves; "notes only" draws the notation staff alone (no tab staff,
  fret numbers or tab ornaments) and puts the cursor rows on it. The default output is
  unchanged (golden SVGs).
- Tests: `test_track_panel.rs` (presets, staves, note-name tuning, the bar, the master
  row, jumping while playing when a MIDI Through port exists), `test_staves.rs`, model
  `mix_tests`, `part_configuration` and `display_tests` in `gscore-gp`, command and parse
  cases. The page snapshots were regenerated for the new panel.
- Open: the master row has no number readout (its tooltip shows the percentage); the
  track panel's top bar has no "delete track" (the grid's row menu has it); dragging on
  the page during playback selects without moving playback.

Corrected the same day (maintainer): the action bar and the master row belong to the song grid,
not the track panel. The grid's header cell now holds add, move up/down, and mute/solo all
(above the rows' own M/S buttons), and a Master row under the last track holds the master
volume and pan (lined up with the rows' sliders and knobs). Inside a selection the cursor's
box is hidden as well. A click or measure selection in the grid during playback jumps there
too. Tests: `a_click_in_the_song_grid_while_playing_jumps_there`; snapshots regenerated.

## 2026-11-03 — M16 app design (first pass, with maintainer feedback)

Maintainer: the score looks good, the app around it looks amateur; adapt ideas from MuseScore 4
(not its code or icons). M16 is now "App design"; bundled SoundFonts moved to M19 and the
release to M20 (`AGENTS.md`).

Landed:
- Design tokens (`app/style.rs`): one soft-charcoal palette for all chrome (white text and
  icons), whatever the score theme; the light/dark choice now only changes the page
  ("Light score"/"Dark score"). The page floats on a canvas with a shadow.
- The window has no system frame: our own title bar with the menus, the song title
  centered and minimize/maximize/close (double click maximizes; dragging moves; resize
  edges replace the frame's).
- Toolbar in groups: file, edit, zoom; transport with position ("3 / 12") and tempo; the
  three panel toggles (palette, song grid, track panel); settings. The output picker and
  the track picker are gone from it (settings window and song grid have them).
- Panels have no title bars; their content sits in collapsible titled sections.
- Edit palette: tiles with music-font glyphs (Bravura) or drawn signs for note values,
  dots, tuplets, rest, tie and every technique; a chosen tile is lit, a second click
  turns it off. Every tile is an action with a description and its keys in the tooltip;
  keys run the same code as a click. Defaults: ctrl+1..7 note values, "." dot, r rest,
  l tie, x dead, g ghost, h hammer, s/S shift/legato slide, b bend, v/V vibrato/wide,
  a/A accent/heavy, p palm mute, i let ring, n natural harmonic, d/u pick down/up, D/U
  brush down/up, t tapping, < fade in, w whammy (all rebindable in the keymap file).
- Track panel: the first line is the track's color, its instrument icon and its name
  (click to rename in place; Enter renames, Escape cancels); sections Instrument,
  Appearance and Tuning as property sheets.
- Song grid: square cells without gaps, rows in line with the track column, the master
  row as the last line; instrument icons (guitar, bass, drums, keyboard, voice, other;
  from the drum flag, the General MIDI program, then the GP7 instrument name) replace the
  "STR"/"DRM" tags; the panel opens tall enough for eight tracks and the master row.
- Tests: palette keys work like the tiles; the in-place rename (Enter and Escape); the
  regenerated page snapshots.
- Open: the bass icon is close to the guitar's; the bend and whammy editors are still
  point rows; the settings window is not restyled yet; a key table for the new actions
  is not in `AGENTS.md` (the maintainer's spec); on Wayland the compositor decides whether an
  undecorated window can be moved by our title bar (it uses the standard request).

Maintainer feedback round (same day):
- Fixed: a second click on a technique tile did not remove it when the cursor's string
  had no note (the tile's state came from the cursor's note only, while the click acts on
  every note of the selected beats). A technique now counts as on when every target note
  (or beat) has it, so the tile is lit and a click takes it off all of them. Test
  `a_second_click_on_a_technique_removes_it_even_off_the_cursor_string`.
- Toolbar: file, undo/redo and the panel toggles on the left; the player centered on the
  bar (its width from the frame before); zoom and the settings on the right.
- Song grid height: the panel is as tall as its tracks (up to eight) and the master row,
  follows when tracks are added or removed, and is never taller than all its rows. Once
  the user drags its edge, that height is kept and saved (new settings key
  `grid_height_chosen`; the old `grid_height` held any height and is ignored).

Player bar check (maintainer): next to the position, the player shows how full the bar is in
the cursor's track and voice, in beats of its time signature: "4 / 4" with a green check
mark when exactly full, "5.5 / 4" in red with a red cross when too long, and "3 / 4"
muted without an icon while not full yet (at most two decimals, so a triplet gives
"3.33"). During playback it shows the measure being played. Placeholders count as zero,
like the measure issues. Tests: `bar_fill` unit tests (full, short, 4.5 and 5.5 over,
rounding) and the app reporting full and overfull bars to screen readers.


## 2026-11-03 — M18 playback (first slice): time, metronome, count-in, live track switching

Landed:
- Time readout in the player: "00:00 / 03:45" (elapsed / total. `gscore-play` gained a
  lightweight `Timeline` (played measures plus the tempo map, no events), cached per
  revision in `Document`. With a measure selection in the song grid the total is the
  selected bars and the position is measured from the selection's first measure, clamped
  to its length; without a selection it is the whole song. Tempo changes on a beat are
  honoured, as in the sequencer.
- Metronome and count-in icons in the transport. The metronome adds a click track on the
  General MIDI percussion channel (high wood block accented on the first beat of each
  measure, low wood block on the other beats); toggling it while playing swaps the
  sequence in place, without a stop. The count-in plays one bar of clicks at the start
  measure's tempo and time signature, waits for it to finish, then starts the song; it is
  cancelled by Stop and turning the toggle off starts the song at once. Both buttons are
  plain toggles for now (not saved in the settings).
- Changing tracks from the song grid during playback no longer interrupts it: clicking a
  track row (or a cell in the measure that is already playing) only switches the shown
  track and keeps the beat; only clicking another measure seeks.
- Reopen the last file at startup (on by default, "Startup" in the Editor settings tab):
  the open file is remembered in the settings; a file given on the command line wins, and
  a missing last file simply starts with the blank screen. Recent files, zoom, panels and
  window state were already remembered.
- Tests: timeline totals and measure ranges, click generation and count-in length, the
  time formatter and selection-aware position, reopening the last file (present, missing
  and disabled), a track switch during synthesizer playback, and a count-in running into
  the song with the metronome toggled live. Plain `cargo test --workspace`, clippy and
  `cargo xtask layers` pass.
- The page snapshots were regenerated for the new transport controls; the maintainer should
  review `crates/gscore-app/tests/snapshots/steel_guitar_dadgad_{light,dark}.png`.
- Open: the metronome uses the SoundFont's/peripheral synth's drum kit (no separate click
  sound choice); count-in is one bar only; playback does not yet loop a selection; the
  time readout and transport toggles are not in the keymap.

Maintainer follow-up (same day):
- Player navigation: `|◀` top of the score, `◀◀` one bar back, `▶▶` one bar forward
  and `▶|` end of the score. They move the cursor; while playing or paused they also
  seek the player, so the music carries on. Jumping outside an active loop turns the loop
  off (an explicit jump is a way out of it). Tests cover the bar and end jumps.
- The count-in got its own icon (a metronome followed by a play sign); the former
  circular arrow now means "loop selection", enabled when measures are selected. Loop
  boundaries are polled from the UI (every 16 ms while looping, instead of the usual
  50 ms), so a loop restarts within a frame of its end; a selection change outside the
  loop is followed on the next frame, and losing the selection turns looping off.
  Test `looping_the_selected_measure_restarts_at_its_beginning`.
- The count-in now builds the song's sequence before the clicks: `Playback::position`
  reports where the song will start while the count-in runs, and `current_measure` and
  the time readout use it. Starting at measure 3 with a count-in shows 00:04 / total
  during the clicks instead of 00:00, then continues from that tick. The pending sequence
  is kept in step with mixer, metronome and output changes.
- Tests: navigation, loop wrap, count-in readout at the start measure; page snapshots
  regenerated again for the four extra transport icons (maintainer review still needed).

## 2026-11-03 — App shell follow-up: settings, shortcuts, history, new song

- Time readout bug fixed: a leftover measure selection clamped the clock to the selection
  end while playback continued, so the seconds froze. While playing, the selection time is
  now only shown while playback is inside it; outside it the whole song's time takes over.
- Settings moved from Edit to the bottom of the File menu. The window opens centered at
  780×580 and has the app's own title bar: same chrome color and 34 px height, with a close
  button; it can be dragged and resized.
- Settings tabs are Song, Editor, Audio I/O (last). The Audio I/O tab offers every
  SoundFont found in the usual places in a dropdown when the synthesizer is selected
  (`gscore-audio`'s new `available_soundfonts`), plus the file chooser.
- Keymap editing no longer points at a text file. Settings → Editor → "Edit shortcuts…"
  opens a table of every action with its keys; a row can be changed (the new key replaces
  the action's old keys), reverted with an icon when it differs from the built-in keymap,
  or reset for everything with "Reset all shortcuts". Bindings are stored in the settings
  JSON (`keymap_bindings`) and loaded in `main`; a broken stored binding falls back to the
  loaded keymap with a notice. `enter_fret` keeps its fixed digit keys.
- New `gscore-edit` APIs: `Keymap::bindings/from_bindings/bind/unbind/revert_action`,
  `Editor::undo_commands/redo_commands/redo_depth` and the corresponding `TabEditor`
  labels, so tables can be built without exposing the history internals.
- History window (Edit → History…): every undoable change as a row, with "Undo" and, for
  undone rows, "Redo"; clicking one steps to that point. This is the same history that is
  written to the recovery journal.
- New song: File → New and a page-with-plus icon at the start of the toolbar create a
  one-track, one-measure 4/4 score (`Song::new_score`, model test). Save asks for a real
  `.gp` path because the placeholder is not writable in place.
- File icons: the open folder was redrawn, save is now a floppy disk, and the new-song
  icon was added.
- Tests: new song, Audio I/O tab, shortcut change/revert, history rows, keymap APIs,
  soundfont discovery, and the time-readout selection fallback. Snapshots regenerated for
  the new toolbar icons; settings window visually checked with
  `cargo run -p gscore-app --example snapshot -- <file> out.png --settings`.
- Open: the history window shows the in-memory undo history (bounded by memory), not the
  whole on-disk journal; switching a shortcut to one key replaces alternate defaults for
  that action; available SoundFonts are rescanned while the Audio I/O tab is open.

## 2026-11-03 — History details, shortcut capture, palette and mixer polish

- History: a clock icon next to Settings opens the same window. Rows are now newest first,
  with a UTC time (`HH:MM:SS`), the command label, its arguments (`track 2, measure 3,
  string 5, fret 7`, decoded text parameters, ...) and done/undone state. `gscore-edit`
  assigns stable ids to history entries (`Editor::undo_history/redo_history`,
  `Command::details`); the app timestamps ids with `SystemTime`, so undo/redo and history
  trimming keep their times without a clock in the core crates.
- Audio I/O: the SoundFont file chooser sits next to the dropdown and the full path is
  shown directly underneath. SoundFont controls are hidden while MIDI is selected, the
  MIDI port controls are hidden while the synthesizer is selected, and the input section
  now has an "Input" heading.
- Shortcuts: clicking Change captures the next key combination (esc cancels). A used
  combination names the action that owns it and offers "Replace it" or "Cancel"; no
  hand-written key text is needed. Tests cover a fresh binding and a replaced conflict.
- Edit palette: the Measure section moved below Techniques and Strokes and beat. A section
  title is typed in place and applied with Enter (empty Enter clears it, Escape reverts);
  the Set/Clear buttons are gone.
- Song grid: the track column and mixer band are wider, the volume slider no longer
  reaches the pan knob, and hovering/dragging the volume shows its level in decibels
  (0 = −∞ dB; 127 = 0.0 dB).
- Tests: command details, history timestamps, in-place section, shortcut capture/conflict,
  volume-to-dB; page snapshots regenerated for the history icon and wider grid.

## 2026-11-03 — New-track popup, mixer view, manager layout polish

- New track (the grid header or a track's "Add track below") now opens a small centered
  popup: name (prefilled with a free "Track N"), instrument symbol (guitar, bass, drums,
  keyboard, voice, other) and a preset/custom color. Create writes insert, rename, color,
  drums and program as one batch, so one undo removes the whole track. Enter creates,
  Escape cancels, and the new track is shown. Tests cover name, color and program.
- Instrument symbols are now authoritative for the string family (programs 40-51 show the
  generic symbol), so the "Other" choice can stick even when the copied preset is a guitar.
- Mixer view: the first icon in the grid header switches the bottom panel between the
  measure grid and DAW-style strips. Each track has a vertical fader, an activity meter, a
  pan knob, a greyed-out reverb knob (playback does not apply reverb yet), and underneath
  the fader its name, instrument preset and track-color bar. A master strip follows the
  tracks. The mode and its panel height are remembered.
- The meters are an estimate from recent note velocities scaled by the track's volume and
  decaying over a quarter note, not measured audio; this works for MIDI output too (the
  tooltip says so). The faders send the same live volume/pan commands as the grid.
- Mixer band geometry is now shared by track rows and the master row: wider track column,
  a dedicated decibel column, more space before the pan knob, and a dB readout that is
  always visible and highlighted while dragged (master included).
- Tests: new-track popup contents and results, mixer toggle and strip controls; snapshots
  regenerated for the wider grid and the mixer icon.

## 2026-11-03 — Mixer follow-up: mute/solo, dB scale, editable levels, activity LEDs

- Mixer strips now have M and S buttons (same commands as the grid) and a fixed bottom
  block: editable dB readout, mute/solo, name, preset and track-color bar. The block is
  pinned to the strip bottom with absolute rectangles, so names and colors no longer
  overlap the fader area.
- The fader and meter share exactly the same top and bottom. A decibel scale sits between
  them: 0, -6, -12 and -24 dB, positioned at the volume values that produce those levels
  (the fader travel is linear in MIDI volume, so the labels bunch towards the bottom).
- Clicking the dB readout turns it into a text field; Enter or focus loss applies the value
  (0 dB = 127, -60 dB or -inf = 0), Escape cancels. Invalid text leaves the level alone.
  The same works for the master strip.
- Grid rows (and the master row) now have a small green activity bar to the right of the
  pan knob: the compact form of the mixer meter, fed by the same estimated note activity.
- Tests: mixer mute/solo, typing -12 dB (maps to MIDI volume 32), activity indicators in
  the grid. Page snapshots regenerated for the wider grid; the mixer and new-track popup
  were rendered offscreen with the snapshot example.

## 2026-11-03 — Mixer fader layout, L/R meters, master mute/solo, activity LEDs

- The fader is now drawn by hand instead of egui's slider: a thin rail, a white rectangular
  thumb and a logarithmic travel from 0 dB (top) to -60 dB/silence (bottom). Its height is
  exactly the meter's height, and pointer dragging and Up/Down/Page/Home/End work.
- Two scales flank the strip: gain (0 to -54 dB, then -∞) left of the fader, meter level
  (0 to -60 dBFS) right of the L/R meter bars. Both use the same vertical positions.
- The meter is two segments (left and right), balanced by the pan knob and filled in dBFS,
  so the scale is accurate.
- Mute/solo-all moved out of the mixer header and into the master strip; per-track M/S are
  on every track strip. Pan and reverb knobs are centered in the column.
- Strips are wider and taller, with more padding around the fader, scales and bottom block.
  Names/presets/color bars stay pinned to the bottom.
- Grid rows and the master row now show a small green activity bar to the right of the pan
  knob, using the same estimated note-activity level as the mixer meters. Tests cover the
  mixer controls, M/S-all, and the decibel entry.

## 2026-11-03 — Mixer fader taper and +12 dB headroom

- The fader now uses a real logarithmic taper: fader position is the cube root of the MIDI
  volume, so 0 dB (at MIDI volume 32) sits about a third of the way down and the top is
  +12 dB. The gain labels are therefore *not* equally spaced; the meter stays on its
  equal-distance dBFS scale (0 to -60), matching the reference.
- The fader thumb, gain scale, L/R meter and meter scale all share the same top and bottom;
  the fader is drawn by hand (rail, white thumb, focus ring), with pointer dragging and
  keyboard control.
- The dB readout and grid volume labels now use the same +12 dB headroom mapping
  (`+12.0 dB` at volume 127, `0.0 dB` at 32, `−∞` at 0). Typing a dB value uses the same
  mapping; tests cover the new headroom.
- Mute/solo-all moved out of the grid header into the master row too, so the header is only
  view/add/move; the master strip in the mixer has the same pair.

## 2026-11-03 — Review of the app shell follow-up (commit cfc71a1)

Bugs fixed:
- Stored shortcuts froze the whole keymap: every settings save wrote all bindings, so a
  built-in shortcut added in a later version would never reach that user, and a keymap
  file was replaced wholesale. The settings now keep only the actions that differ from the
  built-in keymap (`shortcut_overrides`: action id plus all of its keys, empty when it lost
  them), applied over the built-in keymap or the keymap file (`Keymap::overrides` and
  `Keymap::apply_overrides` replace `Keymap::from_bindings`). An unusable stored entry is
  skipped and reported; the others still apply. The one-day-old `keymap_bindings` key is
  no longer read.
- `Keymap::bind(enter_fret, digit)` dropped the other nine digit keys. `enter_fret` keeps
  its fixed digits; `bind` refuses it (the shortcut editor never offered it).
- The Audio I/O tab listed the SoundFont folders on the UI thread on every frame
  (AGENTS.md "Never block the UI thread"). The search now runs on a background thread when
  the tab is first shown and on "Search again"; the dropdown says "Searching…" meanwhile.
- `available_soundfonts_in` moved the first file it happened to find to the top when no
  SoundFont was configured, so the list was not sorted (test extended).
- Keys reached the score while the new-track popup was open and its name field had lost
  focus (Escape/Enter or a shortcut could edit the song behind the popup).

## 2026-11-03 — Fader numbers that match what is heard

The previous mapping (0 dB at MIDI volume 32, +12 dB at 127) was not what playback does.
rustysynth, like the General MIDI recommendation, plays channel volume `v` at an amplitude
of `(v / 127)²`, and the master multiplies every track's volume by `master / 97`.

- Track gain is now `40·log10(v / 127)`: 127 is 0 dB (the top), 64 is −11.9 dB, 32 is
  −23.9 dB. Master gain is `40·log10(master / 97)`: 0 dB at the default, +4.7 dB at the
  top (until a track hits the MIDI maximum). The grid rows, the master row (which used the
  track mapping before), the strips' readouts, tooltips and typed dB values all use it;
  typing accepts `−` and a trailing `dB`, `-inf` is silence, and values above the top clamp.
- Fader travel is `(v / 127)^(2/3)`, i.e. `10^(dB / 60)` below the top: −6 dB at 79%,
  −12 dB at 63%, −24 dB at 40%, −60 dB at 10%. The gain scale is computed per fader (the
  master's 0 dB sits below its top) and thins out labels that would overlap.
- The meters used the volume linearly, and the master meter applied the master a second
  time (the sequence already plays the mixed volumes). The level estimate now uses the
  channel gain `(v / 127)²` of the played volume, and the master shows the loudest track.
- Tests: dB mapping both ways for tracks and master, fader taper round trip, typing −12 dB
  gives volume 64; page snapshots regenerated for the new readouts.

## 2026-11-03 — Master row: mute/solo in the tracks' column

- The master row placed mute/solo-all at fixed offsets from the left while the track rows
  place theirs from the right-hand mixer controls, so the two columns only met at one
  panel width. Both now use `mixer::mute_rect`/`solo_rect`. Test
  `the_master_rows_mute_and_solo_line_up_with_the_tracks`; snapshots regenerated.

## 2026-11-03 — Icons redrawn for their real size

The toolbar draws icons in a 14×10 box (10 px high). Rendered at that size, several from the
app-shell follow-up did not read: Open looked like a paper clip, Save was stretched to the
box's width (a battery rather than a floppy), New song's plus stuck out of the page, Grid's
cells became four dots, the metronome's weight was a blob and Count-in squeezed it to 7 px,
and the arc arrows of Loop and Revert ended in smeared strokes.

- Open is an open folder (back with tab, front flap tilted forward); Save a square floppy
  with a cut corner, shutter and label; New song a page with a folded corner and a plus on
  it; Grid a 2×2 table; the metronome has a thin pendulum with a small round weight, full
  height in Count-in too.
- Loop is two arrows chasing round a circle (repeat), Revert one arrow turning back; both
  use a new `paint_arc_arrow` with a filled head. Undo/redo shafts are level.
- Checked with an offscreen icon sheet at 2× (large and real size); page snapshots
  regenerated.

## 2026-11-03 — Toolbar: the player no longer covers the panel toggles

- The player was centered on the whole bar regardless of the side groups; with the new-song
  button the left group reached under it at 1000 px and the track-panel toggle was hidden.
  It stays centered where there is room and otherwise moves clear of both groups (the left
  one wins if even that does not fit). Test `the_player_never_covers_the_toolbar_groups`.

## 2026-11-03 — History window: full-width table, resizable columns, go to a point

- The table spans the window. Time, Change and State can be resized by dragging the
  handle at their right edge in the header (resize cursor, highlighted while dragged);
  Details takes the rest (at least 80 px) and shows its full text on hover when cut off.
  Built from plain egui (no `egui_extras`, which AGENTS.md says to ask about first).
- Undo/Redo buttons are replaced by a leading clock icon, "Go to this point in time": it
  brings the song to the state right after that change, undoing or redoing as many steps
  as needed. The current point is highlighted and marked, and a last "Start" row goes back
  to the song as opened.
- Rows are ordered by the undo/redo stacks (undone changes first, furthest first), not by
  sorting timestamps, and drawn with `show_rows`, so a long history only draws the visible
  rows. The snapshot example's `--history` now makes three edits and undoes one.
- Tests: column geometry, go to an earlier change, back to the undone one, and the start.

## 2026-11-03 — Player time readout: accuracy and cost

Checked against playback. The total and the playing position were right (repeats, tempo
changes on bars and beats, exact microsecond integration). Fixed:
- While stopped the clock said 00:00 while the measure readout showed the cursor's measure
  and Play starts at the cursor: with the cursor in bar 3 it read "00:00 · 3 / 9". The clock
  now shows the cursor's beat while stopped (`Timeline::tick_of`, sharing `beat_tick` with
  `Sequence::tick_of`, so both agree on where a beat lies). Test
  `while_stopped_the_clock_shows_where_play_starts`.
- The tempo readout only knew tempo changes on a measure; changes on a beat (which playback
  honours) were ignored. It is now the timeline's tempo at the shown tick
  (`TempoMap::bpm_at`, a binary search), which also replaces a per-frame walk back over the
  measures.
- Position and total come from the one cached timeline instead of mixing the sequence's
  tempo map (identical, but no reason for two sources or for cloning the sequence).

Cost per frame: the timeline is cached per revision; the readout does an Arc clone, two or
three `micros_at` walks over the tempo points, one `measure_range` scan of the played
measures and a binary search for the tempo, all negligible next to drawing.

## 2026-11-03 — Reverb and chorus sends per track

rustysynth has reverb and chorus built in and reads the per-channel sends (MIDI controllers
91 and 93); GP3-5 files keep both per channel. Only our side was missing.

- Model: `TrackSound::reverb/chorus` from the track's channel, `Song::set_track_reverb` and
  `set_track_chorus` (on the track's own channel, like volume and pan, so undo restores the
  shared channel). The save comparison checks both, so a format that drops them is reported.
- Commands `set_track_reverb` / `set_track_chorus` (parse, round trip, panic hunt, edit and
  undo tests); consecutive changes on one track merge into one undo step, like pan.
- Playback: `gscore_play::sound_events` is now the one builder of a channel's setup
  (program, volume, pan, reverb, chorus) for the sequence and for live changes in the app,
  which had its own copy. A knob is heard while it turns.
- GP7 has no per-track send (its reverb is an RSE effect), so the values are written as the
  track properties `GuitarScoreReverb` / `GuitarScoreChorus` (`<Number>`), only when
  non-zero: an untouched song is written exactly as before. Round-trip test in `gscore-gp`;
  `gscore-session`'s save test checks no loss is reported.
- Mixer strips: Pan, Reverb and Chorus knobs with captions (sends fill an arc up to their
  value; double-click sets 0). The master strip keeps only its pan.
- Sound change to note: every channel used to play with rustysynth's default reverb send of
  40, because no send was ever set. Now the file's value is sent, which is 0 (dry) for most
  songs, exactly as Guitar Pro stores and plays them.
- Test fix: `a_pitch_bend_reaches_the_port` stopped reading as soon as the player stopped,
  so a bend still queued in the MIDI port was missed under load; it now drains for 0.5 s.

## 2026-11-03 — Entered notes are heard

- Typing a fret plays that note at once with the track's sound (program, volume, pan,
  reverb, chorus, master mix; drums on the percussion channel), for 450 ms, at the note's
  sounding pitch (tuning, capo, harmonics) and velocity. It uses its own channel (15), and
  only while playback is stopped (entering a note stops playback anyway), so the song is
  never disturbed. Muted tracks stay silent.
- Only typed frets sound: undo, redo and paste that set frets do not.
- The first entered note starts the output if nothing is connected. While the
  synthesizer is still loading its SoundFont that one note is skipped rather than queued
  (it would sound late, cut short by its own note-off); the next ones are heard.
- Settings → Editor → "Play notes as they are entered" (on by default, remembered).
- Window title bars' close button now has an accessible label ("Close Settings", ...).
- Test `an_entered_fret_is_heard_and_undo_is_not` (real synthesizer with the test sine
  SoundFont; skipped without an audio device): pitch, note-off, silent undo, setting off.

## 2026-11-03 — Drum notation, dynamics, and marks in the score

Maintainer's request: drum notation, dynamics in the edit palette and the score, section names
(and the like) directly in the score.

- **Drum notation** (`gscore-layout/src/notation/drums.rs`): drum tracks were refused by
  layout. They are now written on a five-line percussion staff with the percussion clef,
  always (whatever the notation/tab switches say; a tab staff cannot show drum sounds).
  Each General MIDI drum sound has its usual place and notehead: bass drums in the bottom
  spaces, snare in the third space, toms rising from the floor tom to above the staff,
  closed/open hi-hat (cross/circled cross) and cymbals above, pedal hi-hat below; unknown
  sounds get a diamond on the middle line so they stay visible. Stems point up, no
  accidentals. Entry is unchanged: the "fret" is the MIDI note number. The layout cache
  keys on the drum flag, so toggling "Drum kit" lays the track out again. New glyphs:
  `unpitchedPercussionClef1`, `noteheadCircleX`, `noteheadDiamondBlack`,
  `noteheadTriangleUpBlack`, `repeatDot`, `dynamicPPP` ... `dynamicFFF`.
- **Dynamics**: model `Dynamic` (ppp to fff, Guitar Pro's velocities 15 ... 127),
  `BeatView::dynamic`, `NoteView::dynamic`, `Song::dynamic_at` (the beat's own, else the
  last earlier beat with notes in that voice, across barlines) and `Song::set_dynamic`
  (every note of the beat; undo restores each velocity). New notes take the dynamic in
  effect instead of always forte, as in Guitar Pro. The default is mezzo-forte: GP7 files
  store MF on every beat and Guitar Pro neither prints it nor starts new notes elsewhere.
  Command `set_dynamic` (parse, round trip, apply/undo, panic hunt); it rebuilds playback.
  Copy/paste carries a beat's dynamic. The save comparison now checks note dynamics.
  Palette: a "Dynamics" section with eight glyph tiles (the selected beats' mark
  highlighted) and the dynamic in effect at the cursor.
- **Marks in the score** (`gscore-layout/src/marks.rs`), decided in one pass over the
  track so measure layouts stay cacheable: framed bold section names, tempo changes
  (measure tempos and GP3-5 beat tempos, only where the tempo actually changes), repeat
  signs (thick-thin lines with dots on both staves, extra room so notes keep their
  distance), "x3" over an end repeat played more than twice, alternative-ending brackets
  ("1.", "2." with hooks), and dynamics under the notation staff (clear of low notes and
  the tab) or under the tab and its P.M./let ring rows. Rows above a system (endings,
  tempo, section) are only added where a system needs them, and push it down.
- Tests: drum map, drum layout (clef, heads, stems up, no fret numbers, cache), marks
  (sections, tempo, unchanged tempo not repeated, dynamics where they change incl. cache,
  repeats and endings), model dynamics, command and paste. Goldens unchanged (the test
  files are all mf). App snapshots updated: the palette's new Dynamics section (maintainer to
  review).
- Caught by `panic_hunt` before it shipped: `dynamic_at` walked back from the requested
  measure, so `set_fret measure=18446744073709551615` would loop practically forever. It
  now answers at once for positions outside the song (regression assertion in
  `new_notes_take_the_dynamic_in_effect`).
- Open: drum tab, custom drum maps and a feet voice; hairpins; D.C./D.S./coda; a
  dynamics key binding; the `fff` tile wraps to a second row at the default panel width.

## 2026-11-03 — Bend and whammy editors, score menus, window state, README

- **Bend and whammy editors** (`gscore-app/src/app/shape_editor.rs`): a graph with
  draggable square handles (snapped to position 0-12 and quarter tones, kept between their
  neighbours; click adds, right-click/double-click removes), value labels as bends are
  written (+½, +full) or in whole steps for the whammy (±6 steps, taller graph), built-in
  presets (bend: Bend, Bend/Release, Bend/Release/Bend, Pre-Bend, Pre-Bend/Release,
  Release; whammy: Dip, Dive, Release up, Inverted Dip, Return, Release down), user presets
  saved in the settings (`bend_presets`/`whammy_presets`, sanitized on load), a range menu,
  OK/Remove/Cancel. The bend and whammy tiles (now side by side) and their keys open the
  editor on the note's shape or a default (full-step bend, two-step dip); the windows are
  drawn outside the palette so they show with the section folded or the panel hidden.
- **Score drawing:** bends are a quarter ellipse entering a solid arrowhead at a right
  angle (new `DrawOp::Polygon`, in SVG and on screen); the whammy follows its real shape
  (`ColumnMarks::whammy` is now the `WhammyShape`) with the depth written above each
  turning point, no arrow. Goldens: `ornaments.svg` changed at both (maintainer to review).
- **Menus** (`page_menu.rs`): the score's right-click menu has Cut/Copy/Paste and Note
  (bend/whammy editors, techniques, slides and harmonics ticked when on, tie, rest, delete
  note, durations, beats), Bar (insert before/after, delete, select) and Track (edit,
  rename, add above/below, duplicate, move, delete) submenus; a right-click moves the
  cursor first unless it is inside the selection. The menu bar has the same Track, Bar
  and Note menus; Edit gained Cut/Copy/Paste. Grid actions run through one
  `apply_grid_action`. The page has the accessibility label "Score page".
- **Window:** the window state was never saved on Wayland (no position, so nothing was
  stored). `WindowState` now has an optional position and a `fullscreen` flag (old files
  load) and keeps the normal size while maximized; the app always opens maximized, or full
  screen if it was closed so. New action `toggle_fullscreen` (F11, View menu).
- **README** rewritten for newcomers: pitch, screenshots (`docs/media/`, rendered from the
  app offscreen), feature tour, honest status, keyboard table; build details kept below.
- Tests: shape editor (snap, move, insert, labels, presets valid, range), whammy turning
  points and labels, window state (Wayland, maximized, fullscreen, old settings), F11
  binding, UI tests for both editors and the menus. App snapshots updated (palette tiles,
  menu bar).
- Open: the whammy editor's "Return" shape is a guess (dive, hold, return); the
  full-screen switch and startup maximizing are not covered by headless tests; the
  screenshots need re-rendering when the UI changes.

## 2026-11-03 — Milestone M21 planned: pages, multi-track scores and print

- The maintainer made pages, multi-track systems and printing their own milestone (they were
  two bullets in M17): M21 in `AGENTS.md` section 9, next after M17, before the rest of
  M18 and before M19/M20. Scope: page setup (read from the GP file's `PageSetup`, which
  nothing used), pagination with headers/footers and breaks, multi-track systems with
  aligned columns, editing across staves, a page view, PDF/PNG/SVG export and print.
- Open for the maintainer (section 11): the PDF writer dependency (`pdf-writer` + `subsetter`
  recommended) and how printing works per platform. Needed: multi-track test files made
  with Guitar Pro, with their PDFs.
- Decided by the maintainer the same day: `pdf-writer` + `subsetter` for PDF, and PDF export
  before native printing. A multi-track test song from Guitar Pro is coming.

## 2026-11-03 — M21, first slice: pages and the page view

- **Layout** (`gscore-layout`): `LayoutOptions::page_height` (`on_pages()` sets A4; `None`
  keeps the endless page). Pages are stacked top to bottom with `PAGE_GAP` between them; a
  system that would run into the bottom margin (plus room for the page number and what
  hangs below the staff) starts the next page, and a page always takes at least one
  system. `Layout::pages` lists the page rectangles (one for the endless page), which the
  PDF export will cut by. "Page n/N" at the bottom of each page. The measure cache ignores
  the page height, so switching views lays out no measure again (tested). Goldens
  unchanged (they use the endless page).
- **App:** View › Page view / Endless view (remembered in the settings as `page_view`;
  pages by default, like Guitar Pro). Each page is its own sheet with a shadow on the
  canvas; the status bar shows "Page 2 of 5" for the cursor's page. Cursor, clicks,
  selection and scrolling work unchanged across pages (same coordinate space).
- Tests: `test_pages.rs` (pages stack with the gap, systems inside their page above the
  margin, no empty page, page numbers, endless page unchanged, cache kept on switching,
  odd page heights, a page too small for a system); a UI test for the View menu switch
  and the setting. App snapshots updated (the page is now a full A4 sheet).
- Bench (`cargo xtask bench`, release): within budget on the test files (edit and
  layout 0.023 ms on `ornaments.gp`); the maintainer's large files were not at hand. Paging adds
  one comparison per system.
- Open in M21: page setup from the GP file and a Page layout settings tab, running
  header and copyright footer, vertical justification, manual system/page breaks and bars
  per system, pages side by side when zoomed out, PDF export, multi-track systems (waiting
  for the maintainer's test song).

## 2026-11-03 — M21: page setup, breaks, header and footer, PDF export, pages side by side

- **Page setup in the file** (`gscore-gp`): GP7 keeps it in `Content/BinaryStylesheet`, a
  binary list of named values (u32 count; per entry a name, a type byte and the value:
  bool, i32, f32, text, color). New codec `io/gpx/stylesheet.rs` reads all 591 entries of
  Guitar Pro's file and writes them back byte for byte; the page size, orientation,
  margins, scale and the page-number, copyright and running-header switches go into
  `PageSetup` and back. A file without a style sheet gets one only when its page setup is
  not the default (only the page keys; not yet tried in Guitar Pro itself, maintainer to check).
  GP3-5 keep their own page setup (the running-header bit is masked off).
- **Line breaks**: GP7's per-track `<SystemsLayout>` (bars per line, "3 3 3 3") becomes a
  line break at the first bar of each line, and is written back from the breaks, so a
  Guitar Pro file is broken where Guitar Pro breaks it (the ornaments golden now matches
  Guitar Pro's PDF line for line). Page breaks (`LineBreak::Page`, a GuitarScore addition)
  and the bars-per-line limit are GuitarScore attributes on `<Track>`
  (`gsPageBreaks`, `gsBarsPerSystem`); GP5 keeps page breaks as line breaks.
- **Model and commands**: `PageSetup` (mm, percent scale; checked: paper 70-1000 mm,
  margins leave 40 mm, scale 50-200 %; odd file values are moved into range), `PaperSize`,
  `SystemBreak`; `set_page_setup`, `set_system_break` (alias `set_line_break`),
  `set_bars_per_system` (alias `set_bars_per_line`), all undoable, journaled, in the CLI,
  the property test and the panic hunt. The save check compares page setup, breaks and
  bars per line, so a format that loses them is reported before writing.
- **Layout**: options from the page setup (`with_page_setup`: paper, four margins, staff
  space by scale); line breaking honours forced breaks and the bar limit; placement in two
  passes: systems onto pages (page breaks, footer room, running-header room), then lines
  spread down every page that ended full (at most 6 spaces more per gap), then drawing.
  Page number at the bottom right as Guitar Pro does, copyright at the bottom of page 1,
  "title by artist" atop later pages.
- **PDF** (`gscore-layout/src/pdf`, `pdf-writer` 0.15 + `subsetter` 0.2 without default
  features, approved by the maintainer): one PDF page per layout page, vector drawing from the
  same `DrawOp`s, Bravura (CFF, CIDFontType0 via FontFile3/OpenType) and Noto Sans
  (TrueType, CIDFontType2) embedded as subsets with ToUnicode maps, title and producer in
  the document information. A small OpenType reader (cmap 4/12, hmtx, head, hhea) gives
  glyphs and advances, so no further dependency was needed. `pdfinfo`/`pdffonts`/
  `pdftotext` accept the output (A4, fonts embedded and subset, text extracted); the
  ornaments PDF is 88 KB and matches Guitar Pro's PDF of the file in its line breaks.
- **App**: Settings › Page layout (paper A4/Letter/A5/A3/custom, orientation, margins,
  score size, header and footer switches; one undo step; "Guitar Pro defaults"); Bar menu
  "Line break / Page break before this bar" (ticked when set); Track › Bars per line; File
  › Export PDF… (background job, written next to the target and moved into place); pages
  side by side when they fit the view's width (`canvas::Arrangement` maps layout and shown
  coordinates for painting, the cursor, the selection and clicks). `gscore-cli render`
  writes PDF for a `.pdf` output.
- Tests: style sheet codec (round trip, truncation, unknown types, clamping), GP7 page
  setup and breaks read and saved (`page_tests.rs`), model setters and undo, parse
  round trips and errors, line breaking with breaks and limits, PDF structure and errors,
  CLI render, the export job, the arrangement mapping, a UI test for the menus and the
  Page layout tab. Golden `ornaments.svg` changed (Guitar Pro's line breaks; maintainer to
  review); app snapshots updated (the song's margins, page number at the right).
- Bench: within budget on the test files (edit and layout 0.019 ms on `ornaments.gp`).
- Open in M21: multi-track systems and editing across staves (waiting for the maintainer's
  test song), native printing, PDF of several tracks; the minimal style sheet written for
  files that had none is untested in Guitar Pro.

## 2026-11-03 — Playback over empty bars, page turns while playing, page setup preview

- **The cursor follows over empty bars** (`Sequence::beat_at`): Guitar Pro stores a bar
  that was never filled without any voice, and `beat_at` gave up on a measure without the
  cursor's voice, so the cursor (and the view) stayed on the bar before until notes came
  again. It now lands on the bar's first beat; the page already had a place for it.
- **Page turns while playing** (`page.rs`, `cursor_scroll`): the view used to scroll the
  minimum to keep the playing beat visible, a line at a time. While playing it now stays
  put until the beat leaves the view and then puts that line at the top (with room for the
  bar numbers and section names above), so a whole screen of what follows shows; a jump
  back for a repeat does the same. Editing still scrolls just enough. Tested as a pure
  function; checked in the app with screenshots during fast playback.
- **Page setup preview**: Settings › Page layout shows the first page as the draft would
  print it (and "Page 1 of N"), before Apply; it is laid out again only when the draft, the
  track or the song changes, with its own layout cache. For it, the measure cache key now
  leaves out everything that only places measures on pages (paper, margins, staff size,
  header and footer): changing the page setup re-breaks lines without laying out a single
  measure again, in the preview and in the score.

## 2026-11-03 — Silent audition when no output can be started

- A typed fret no longer reports every output failure. The first entered note still starts
  the output, but if that fails (CI without ALSA MIDI, a machine with no MIDI port) the
  note is simply entered silently; only pressing Play reports the problem. Before, each
  typed note put "playback: MIDI support could not be initialized" in the notice bar,
  which also failed two editing tests on CI.
- Test `a_note_that_cannot_be_heard_does_not_interrupt_editing` (bogus MIDI port):
  the fret is entered and no notice appears.

## 2026-11-03 — Staff section in the edit palette; repeat and double-barline editing

- **Edit palette**: a new Staff section at the very top, with nine icon tiles that open
  small dialogs: tempo (a note with `=`), time signature (4/4), key signature, section
  marker, start repeat, end repeat (both open the repeats and endings dialog), double
  barline, line/page break, and bars per line. The old inline Measure property sheet is
  gone; tempo, time, key and section moved into the dialogs. The repeat and barline icons
  are drawn to fit the tile; the note and time-signature icons use their own faces. A tile
  lights up when the bar has the feature (section, repeat start/end, double bar, break,
  fixed bars). OK is one command per dialog, so one undo step.
- **Model and commands**: `Song::set_repeat` and `Song::set_double_bar` (both in the
  song-wide measure header), `Song::double_bar`, and the commands
  `set_repeat measure=.. start=.. end=.. endings=..` and
  `set_double_bar measure=.. double_bar=..` with info, parse round trip, undo, panic hunt
  and property coverage. `set_repeat` rebuilds playback; both drop the layout cache.
- **Layout**: `MeasureMarks` carries `double_bar`; a double barline is drawn as two thin
  lines. A final barline and an end repeat still win over it.
- Tests: model setters and undo, parser round trip, a UI test for the repeat, barline and
  break dialogs (and their undo), a new snapshot of the Repeats dialog; the two app
  snapshots changed for the new panel (maintainer to review).
- Open: D.C./D.S./coda, fermatas and free time; per-track double barlines (Guitar Pro's
  measure headers keep one per score, as repeats do).

## 2026-11-03 — Staff icons: endings, swing feel and fermatas

- **Icons**: the Staff section now has 12 tiles. Tempo is a note with `=`, the time
  signature is a stacked 4/4, start and end repeat are separate icons, alternative endings
  have their own bracket icon, and new tiles cover swing feel and fermatas. The repeat
  dialogs no longer contain the endings: start repeat, end repeat and alternative endings
  each open their own small dialog.
- **Feel**: `Feel` (straight, eighth/sixteenth triplet, dotted eighth/sixteenth) per
  measure, `Song::feel`/`set_feel` and `set_feel`/`set_triplet_feel`. GP3-5 keep the
  standard eighth/sixteenth triplet feel; GP7/GPX keep all five in the new `gsFeel`
  attribute on `<MasterBar>`. Playback and `.mid` export swing eighth/sixteenth notes
  (two-thirds/one-third) or dotted pairs (three-quarters/one-quarter) through a piecewise
  time warp per measure; an incomplete final pair stays straight so the bar end does not
  move. The cursor and the time readout use the same warp.
- **Fermata**: `Fermata` (very short to very long), `Song::fermata`/`set_fermata` and
  `set_fermata`; one per measure for now. Drawn above the staff (`Glyph::Fermata` and a
  new marks row). GP7/GPX keep it; GP3-5 do not, and the save check reports it.
- Tests: model setters and undo, GPIF feel round trip, a layout test for the fermata glyph
  and row, CLI round trip, the UI test for all new dialogs, snapshots for the feel and
  fermata dialogs. App snapshots updated.
- Open: fermata playback, fermatas below the staff, several fermatas per measure, and
  dotted feel in GP3-5.

## 2026-11-03 — Review of the staff editing commit; palette icons and staff dialogs

Review of fa7447c ("Improve staff editing"), found and fixed:

- **GP7 swing was lost on import and export.** The commit claimed GPIF has no triplet-feel
  field and wrote a private `gsFeel` attribute instead. GPIF has `<TripletFeel>` on
  `<MasterBar>`; real Guitar Pro files with swing opened straight, and files saved here
  carried swing only for GuitarScore. `gsFeel` is gone; `TripletFeel` (gscore-gp) and
  `Feel` gained the dotted and Scottish feels Guitar Pro has (seven in all), with
  Scottish (short-long, 1:3) timing in playback. GP3/4 wrote "swing" for any feel; now
  only for eighth-note swing.
- **The feel was not shown on the score.** The measure where the feel changes now gets
  Guitar Pro's mark above the staff ("♫ = ⌐3¬♩♪", dotted and Scottish forms, "♫ = ♫" back
  to straight), after a tempo mark at the same bar. `set_feel` now drops the layout
  cache. Test `a_feel_is_written_where_it_changes`.
- The Section tile showed a segno (the D.S. sign); it is now a framed "A" (rehearsal mark).
- A fermata was written with offset `0`; GPIF offsets are fractions, now `0/1`.

Palette and dialogs (maintainer: the icons looked cheap next to Guitar Pro's, the dialogs
lifeless):

- **Tiles**: no fill at rest, only on hover or when chosen, as a printed palette. Faces
  are Bravura glyphs where the font has the sign (repeat signs, double barline, fermata,
  time-signature digits, key-signature sharps, the swing triplet, tuplet numbers 3, 5:4,
  7:4 in the music font's italic digits), engraved filled ties and slurs, and bold or
  bold-italic lettering for text marks (P.M., let ring, tap/slap/pop, harmonics). Faces
  moved to `tile_faces.rs`.
- **Dialogs**: choices are rows with the engraved sign, the name and one line on what it
  does, chosen with a click (fermata, feel, repeats, barline, break, bars per line). The
  key signature is a circle of fifths (majors outside, relative minors inside, the key
  signature engraved in the middle, enharmonic spelling for keys with 5-7 accidentals).
  The tempo has a one-color metronome that swings at the tempo when clicked, the tempo
  name, a slider, Italian presets and tap tempo. The time signature shows engraved digits
  with steppers and presets; the section shows its framed mark in its color; endings are
  bracket tiles.
- Snapshot example: `--scale S` and `--click LABEL` (repeatable) to render a dialog.
- Tests: snapshots for the key and tempo dialogs, all app snapshots updated (maintainer to
  review); unit tests for the circle, tap tempo, tempo names, Scottish timing.
- Maintainer's idea, done the same day (below): an effect or dynamic chosen plays its beat.

## 2026-11-03 — Signatures and feel hold; effects heard in playback and on a click

- **Time and key signatures and the feel hold up to the next change** (maintainer: a swing set
  at a bar must go on for the following bars). Setting one at a bar changes that bar and
  the following ones that carried the same value, up to the next bar with a value of its
  own, as one undoable batch (`edit/headers.rs` `reach`, tests in `edit/reach_tests.rs`).
- **Effects in playback**: vibrato (slight and wide, a pitch wave on a borrowed channel,
  added to a bend or slide), ghost notes softer, accents and heavy accents louder,
  staccato half length, palm mute short and a little softer, let ring held to the next
  note on its string (at most a whole note more), tremolo picking as 32nd notes, brush
  strokes spread over a 32nd note (down from the low string). The sequence builder was
  split: `build.rs` collects notes and emits events, `effects.rs` holds the effects.
- **Hearing an edit** (maintainer: clicking vibrato should play the note with vibrato):
  `Sequence::beat_excerpt` is one beat alone with all its effects, from tick 0. The app
  plays it after a palette effect, dynamic or dead note, and after an effect shortcut
  (not undo, redo or paste), when "Play notes as they are entered" is on and the song is
  stopped. The excerpt borrows the player; Play, Stop or a mix change ends it and loads
  the song again (`playback/preview.rs`).
- Tests: `test_effects.rs` (vibrato bends both ways on a borrowed channel, ghost and
  accent velocities, palm mute and let ring lengths, brush spread, the excerpt), unit
  tests in `effects.rs`, and an app test that the vibrato tile plays its beat and Play
  then plays the song.
- Open: trills, the whammy bar, fade-in and grace notes in playback; a palm-muted note
  keeps the track's sound (no muted-guitar program).

## 2026-11-03 — Question dialogs, slide and history icons

- **Unsaved changes, recovery and "Save as Guitar Pro 7"** (maintainer: lifeless, no close
  button): one modal look in `alert.rs`: the app's title bar with its close button
  (closing is Cancel, or Later for recovery; Escape too, Enter takes the main answer), a
  large icon (an amber warning triangle; a circular arrow round a clock for recovery), a
  headline, a line of explanation and the answers right-aligned, the main one in the
  accent color.
- **Icons**: shift and legato slides join two notes, so they show a dot at each end (the
  legato one with a slur); the history button is a counter-clockwise arrow round clock
  hands.

## 2026-11-03 — Effects really heard (maintainer: mf silent, no vibrato, staccato not short)

- **mf was silent**: choosing the dynamic a beat already has (mezzo-forte is the default)
  made no command, so nothing played. The palette now plays the beat anyway.
- **Vibrato too subtle**: rendered offline through rustysynth, the slight vibrato swung
  only ±25 cents (3 % pitch spread), hard to hear on a plucked note. Now ±50 cents slight,
  ±100 cents wide. Test `a_vibrato_is_heard_as_a_changing_pitch` (gscore-audio) measures
  the pitch of the rendered sound.
- **Staccato rang on**: rustysynth has no release-time control, so a shortened note kept
  ringing for the SoundFont's release. Staccato (now at most an eighth note) and palm-muted
  notes play on a borrowed channel whose expression (CC 11) drops to zero at the note's
  end, so they stop dead; the next note on that channel resets it. Damped notes without a
  free channel only lose the cut (not counted as degraded pitch bends).

## 2026-11-03 — The first click is heard; Play after a heard beat; rests; hints

- **Vibrato and accent "not played"** (maintainer, with FluidR3_GM): rendering the maintainer's
  song and SoundFont offline showed both working (vibrato 215-227 Hz, accent +4 dB). The
  real cause: the synthesizer starts on first use and FluidR3 takes seconds to load; a
  palette click meanwhile was dropped, so the second click (which turns the effect off)
  was the first one heard. A beat chosen while the SoundFont loads now plays once it is
  ready (`Playback::poll_preview`).
- **Play right after a heard beat** sometimes paused instead: the player still reported
  the excerpt as playing. Ending an excerpt now always counts as a fresh start.
  `Playback::preview_sequence` exposes the excerpt for tests.
- **Rest tile** (maintainer: the rest did not take the chosen length): a beat without notes (a
  rest, such as a new bar's whole rest, or an empty beat) becomes a rest of the palette's
  length; beats with notes keep theirs; where the cursor has no beat (an empty GP7 bar) a
  rest of that length is inserted. Test
  `the_rest_tile_enters_a_rest_of_the_chosen_length_in_an_empty_bar`.
- The "Put the cursor on a note" lines under Dynamics and Techniques are gone; the greyed
  tiles say it in their tooltip.

## 2026-11-03 — Bend, whammy and harmonic previews; the harmonic editor

- **Bend and whammy curves are played** (`gscore-play` `curve.rs`): bends follow every
  drawn point (they played only their highest point before) and the whammy bar bends
  every note of its beat (it was silent). The test helper's bends now look like Guitar
  Pro's (up by the middle and held; a release starts bent).
- **Listen** in the bend, whammy and harmonic editors plays the draft: the commands run on
  a copy of the song (no undo step, nothing journaled) and the beat is played from it
  (`listen_to`). A beat chosen while the SoundFont loads now waits as a built excerpt, so
  a draft is heard as drafted.
- **Harmonic editor** (maintainer: artificial and pinch harmonics could not be entered; one
  tile and a window instead of five): one Harmonic tile opens it. Kinds as segments;
  touched harmonics (artificial, tapped, pinch) take a touch point in frets above the note
  (+12, +7, +5, +19, +24, +4 or any), stored as the node's fret; a natural harmonic warns
  when its fret is no node. A picture after the classic diagram of a string's partials:
  the vibrating length (from the nut, or from the fretted note) with 1-6 loops, the chosen
  partial shaded, a fret ruler and the touch point. The model works out what it sounds
  ("Sounds A3: the 3rd partial, an octave and a fifth up"). The harmonic keys still toggle
  their kind. Files: `harmonic_editor.rs`, `harmonic_diagram.rs`; the editor windows' glue
  moved to `edit_effects/editors.rs`.
- Found on the way: egui panics on a character no bundled font has ("▶"); the Listen
  button paints its triangle.
- Tests: curve unit tests, `a_drawn_bend_is_followed_point_by_point`,
  `a_whammy_dive_bends_every_note_of_the_beat`, the harmonic tile test, and Listen in the
  bend editor plays a bend without an undo step.

## 2026-11-03 — Four voices

- Maintainer: up to four voices, four buttons without the "Voice" label, tooltips "First
  voice" ... The palette shows 1-4 (tooltips name the voice; 3 and 4 note that GP3-5 keep
  two). The model creates a voice the measure lacks (up to the 4th, with empty voices
  before it) at its first beat, and undo removes all it created; paste handles four
  voices. GP7 files already read and write four voices; GP3-5 keep two (the save check
  reports more).
- Tests: `a_fourth_voice_is_created_with_the_ones_before_it_and_undone`,
  `notes_go_into_the_third_and_fourth_voice`.
- Open: standard notation draws only the first voice (voices 2-4 show in the tab and play).

## 2026-11-03 — Listen on tied beats and while paused

- Maintainer: Listen (bend, harmonic) was silent. Reproduced with the maintainer's song, FluidR3
  and the built-in synth: after playing and pausing, the cursor sat on a beat of tied
  notes; the excerpt took them as the continuation of the chord before and had nothing to
  strike. An excerpt now strikes the tied notes at its beat anew (in the song a tie still
  continues the note). Test `an_excerpt_of_a_tied_beat_strikes_its_notes`.
- A paused song no longer blocks hearing a beat (Play then starts at the cursor); a
  playing song or count-in still does. Listen says in the status bar when it cannot play
  and why (song playing, no note, output problem, SoundFont loading); palette clicks stay
  quiet about it. `Playback::preview_beat` returns `Heard`; `Playback::output_state` for
  tests.

## 2026-11-03 — A bend no longer drops at its end

- Maintainer: the default full-step bend fell back at the very end, which the graph does not
  show. Cause: a pitch reset right after the note-off pulled the still-ringing release
  back down; a heard beat also ended at the note-off, where the player centers every bend.
  Now no reset follows a note (a borrowed channel is set again when next borrowed), a
  borrowed channel stays reserved for a quarter note after its note for the release, and
  an excerpt runs on a whole note for the release, then fades its bent channels and
  silences them. Rendered with FluidR3: 225 Hz up to 248 Hz, held through the release,
  then quiet.
- Found on the way: a channel an excerpt borrowed can be a track's own channel in the
  song's sequence, and a damped note left its expression at 0. Every track setup now
  sends full expression. Test `a_bent_note_keeps_its_pitch_through_its_release`.

## 2026-11-03 — The synthesizer loads when a song opens

- The first note of a session waited seconds for FluidR3 to load because the built-in
  synthesizer started on the first audition or play. `Playback::preload_synth` starts it
  when a document becomes the open one (`replace_document`, so opening, a new song and a
  recovered session alike); MIDI output is untouched, and a synthesizer that failed before
  is retried on the next open. The toolbar's "Loading sounds…" now shows during that load.
- `Playback::is_connected` reports whether an output is connected (test and diagnostics).
  Test `opening_a_song_starts_loading_the_synthesizer`.

## 2026-11-03 — Songs open in tabs instead of replacing each other

- Maintainer: opening a song silently closed the current one; no way to have several songs open.
  The app now keeps one tab per open document. Opening a file, a new song, or a recovered
  session opens a new tab (the current one is left untouched); File › New opens a small
  "New song" dialog (title and tempo, prefilled "New Song" / 120 BPM so it needs no
  typing), which creates the score in a new tab.
- A tab shows a dot (•) before its title while it has unsaved changes, and its close
  button asks Save / Discard changes / Cancel first; closing a clean tab just closes it.
  Closing the last tab leaves an empty workspace. Closing the window asks about each
  changed tab in turn before it closes.
- Under the hood: `GuitarScoreApp` holds `tabs: Vec<Tab>` plus `active`; `Tab` groups a
  `Document` with the per-document view state (shown track, measure selection, track
  panel, edit palette, mixer, rename, new-track dialog, history stamps). Theme, zoom,
  panel visibility and page view stay shared on `ViewState` (maintainer's choice). Playback
  follows the active tab (`song_changed` + `preload_synth` on switch). `ViewState` lost
  its `track`/`selection` fields; tests read them through `shown_track()`/`selection()`.
- Public API: `tab_count()`, `tab_document(index)`, `active_tab()`, `shown_track()`,
  `set_shown_track()`, `selection()`, `set_selection()`. Tests
  `opening_another_file_opens_it_in_a_new_tab`, `the_new_song_dialog_creates_a_one_measure_score_in_a_new_tab`,
  `closing_a_changed_tab_asks_before_closing_it`. App snapshots regenerated (tab strip).
- Follow-up (maintainer): the tab strip now sits below the player bar and between the side
  panels (created after them, so it spans only the central column). Each tab is a single
  rounded widget with its close icon inside on the right (hover shows a circle); the
  accesskit labels are "Tab N: title" and "Close tab N".

## 2026-11-03 — Reopen all the tabs from last time, not just one

- Maintainer: the app remembered only the last open file; it should remember every tab that was
  open. The settings now store `open_files` (in tab order) and `active_file`, computed from
  the live tabs whenever `settings()` is taken (open, save, exit). At startup they are
  reopened one after another through the single-open task queue, each file skipped if it is
  gone, and the tab that was active is selected again when the queue drains. A file given on
  the command line still opens on its own (no restore).
- `Document` gained a `reopenable` flag: opened files and recovered-with-a-source are
  reopenable; a brand-new song and a recovered-without-a-file song are not (they are not
  backed by a real path until saved). `Document::unsaved` builds the former, and
  `mark_saved` makes a document reopenable.
- `Settings.last_file` is still written (and read as a fallback) so older settings, or an
  older build, still reopen something. The Settings label is now "Reopen the tabs from last
  time at startup". Tests `every_open_tab_is_restored_at_startup`,
  `a_missing_tab_is_skipped_at_startup`, `closing_and_reopening_remembers_every_open_tab`.
- Also made the shared test helper `settle` step-based instead of `Harness::run`, which
  used to trip its step limit while the "Opening…" bar repainted (a latent flake).

## 2026-11-03 — The opening progress lives in the status bar

- Maintainer: the "Opening…" bar was a top panel, so the whole page jumped when it appeared and
  disappeared. It now shows inside the always-present bottom status bar (`status_bar` in
  `bars.rs`): label, a slim progress bar (or a small spinner before the size is known),
  "Importing…", and a Cancel link, with the active document's counts/page/cursor still on
  the right. The status bar requests a repaint while it shows progress. Removed the
  `Panel::top("opening")` block from `mod.rs`; the settled status bar is unchanged, so the
  app snapshots still match.

## 2026-11-03 — Busy spinner in the status bar, one tab per file, nicer close hover, recent files when empty

- The toolbar's busy spinner moved to the status bar, next to the file name (and next to
  "No file open"), so a save/dialog/export no longer shifts the toolbar groups. The
  "Opening…" progress already lives there.
- Opening a file that is already open now switches to its tab instead of adding a duplicate
  (`GuitarScoreApp::open` -> `find_open_tab`, comparing canonical paths; an in-flight open
  of the same path is ignored via `Tasks::opening_path`). Choosing it from Open Recent still
  moves it to the top of the recent files. Startup restore skips duplicates too.
- A tab's close icon now gets the same red hover background as the window close button
  (white X on `style::CLOSE_RED`, shared with `title_bar`), not a circle.
- The empty workspace (`page.rs::empty_workspace`) suggests the recent files as links (name
  plus parent folder, full path on hover; clicking opens it), with an "Open a song" heading
  and a short hint. Tests `the_same_file_is_never_open_in_two_tabs`,
  `the_empty_workspace_suggests_recent_files`.

## 2026-11-03 — Review of the tabs branch: stable tab ids, window close, one open at a time

- Data loss fixed: when a Save started from the window-close question failed (or its
  Save-As dialog was cancelled), `closing_window` stayed set, so the *next* close request
  skipped the unsaved-changes check, closed the window, and `on_exit` deleted the recovery
  journals. Every way a save ends without success now goes through `abandon_save`, which
  also calls off the pending window close; a close request while a question or save is up
  just keeps the window open. Test
  `a_save_that_fails_while_closing_the_window_asks_again_on_the_next_close` (fails before).
- Tabs now have a stable `TabId`; `Then::CloseTab` and `saving_tab` hold it instead of an
  index. Before, closing another tab while a save (or its Save-As dialog) was pending
  shifted the indices: the save could mark the wrong tab saved, or the follow-up "close"
  could remove a different, unsaved tab without asking.
- Only one save runs at a time (its result does not say which tab it was for); a second
  one says so in the status bar instead of mixing the two up. A dirty tab's close question
  no longer replaces a question that is already up.
- Opens form a real queue: a file chosen while another opens waits in `pending_opens`
  (deduplicated) instead of racing it. The queue advances when the running open ends in
  any way, including Cancel (before, a cancelled open during startup restore stalled the
  rest of the restore until some later open finished). A panicking open now reports as
  that open's failure, so the queue cannot stall on it. Test
  `a_file_chosen_while_another_opens_waits_its_turn`.
- Note: `cargo xtask ci` runs in the directory baked into the xtask binary
  (`CARGO_MANIFEST_DIR`); a binary built in another worktree tests that worktree. Touch
  `xtask/src/main.rs` if the failure paths point elsewhere.

## 2026-11-03 — Section titles out of their frames and with box glyphs

- Root cause: Guitar Pro (GP6/GP7/GPX) writes a section's text as
  `<Text>\n<![CDATA[Chorus]]>\n</Text>`; the GPIF reader kept the newlines. The score's text
  layout then had an empty first line, so the title was painted one line below its frame,
  and the section dialog showed the line breaks as boxes before and after the name. The
  reader (`src/io/gpif_import/mod.rs`) now trims section text and letter and falls back to
  the letter when the text is blank. Tests: `gscore-gp`'s `section_tests`.

## 2026-11-03 — A calmer default section color, track colors in the section dialog

- The default section color was Guitar Pro's pure red (`0xFF0000`), which jars in the song
  grid's dark ruler. GP6/GP7 files store no marker color, so the value is ours to choose:
  `gscore-gp`'s `Marker::DEFAULT_COLOR` is now a light grey (`0xB0B0B0`), and
  `gscore-model`'s `Section::DEFAULT_COLOR` points at it, so the importer, the app and the
  CLI (`set_section` without `color`) agree. GP3-5 files keep their stored color. The grey
  is a palette entry ("Light grey", next to "Grey"), so the dialog outlines it.
- The section dialog no longer has a bare color button: it offers the same preset swatches
  as the track panel's Appearance section, plus the custom picker. The swatch grid moved to
  `app/swatches.rs`; the track panel and the new-track dialog use it too (the new-track
  dialog had its own copy).
- `TrackColor::from_parts` replaces three copies of the `r*0x10000 + g*0x100 + b` formula.
  Tests: `gscore-model`'s `colors_assemble_from_their_parts`, `gscore-gp`'s `section_tests`
  (marker color); the section dialog and the grid were checked with the offscreen snapshot.
  The seven `gscore-app` snapshots were regenerated: the only change is the added "Light
  grey" swatch in the track panel (the dialogs' background).

## 2026-11-03 — Key signatures in the score

- Key signatures were never drawn, and accidentals assumed C major, so every score looked
  like C major. The layout now reads the key per measure (`Song::key_signature`) and:
  - draws the sharps/flats after the clef at the start of every system, and at a key change
    in the middle of a system (with naturals cancelling the accidentals the old key had and
    the new one does not). The notation staff carries them; a tab-only score shows them on
    the tab staff, centered on a five-line frame;
  - spells notes in the key: pitch classes the signature alters use its flats/sharps, other
    pitch classes keep sharps (as Guitar Pro does for accidentals);
  - starts each measure's accidental state from the key signature, so an F sharp in G major
    or a B flat in F major needs no accidental, and a natural cancels the signature's alter.
- The key (and the key before a change) is part of the per-measure layout cache key, so a
  key edit or its undo lays out exactly the affected measures again; `test_cache` compares a
  key change against a fresh layout. Line breaking now takes a system-start width per
  measure, since the clef is followed by a different number of accidentals on each system.
- Files: `notation/pitch.rs` (key alters, spelling, key-signature positions per clef),
  `notation/draw.rs` (`KeySigLayout`, start widths), `measure/*` (the signature and its
  room), `lib.rs`/`system.rs` (per-system prefixes), `glyph.rs` (`accidentalFlat`). Tests:
  `crates/gscore-layout/tests/test_keys.rs` (sharp and flat keys, suppression, cancellation,
  tab-only, drums) and `test_cache`. Rendered `note_lengths.gp` with an E-flat key: the signature appears on each system, and a natural
  is written on the E that the key would flatten.

## 2026-11-03 — Second voice in notation, ties across barlines

- Notation now writes every voice, not only the first. A column holds one item per voice
  (`Vec<Option<NotationItem>>`), all voices share the measure's accidental state, and each
  voice is drawn with its own stems, beams and ties. With two or more voices the first
  points its stems up and the rest down; a notehead of a lower voice that would sit exactly
  on the first voice's position moves right by 0.6 staff spaces. The layout gives the
  column the extra room and the second voice is offset only when it collides. Dynamics
  below the staff still use the lowest head of any voice.
- Ties across barlines: after a system is placed, adjacent measures draw the tie from the
  last notehead with the destination's staff position to the tied head in the next
  measure's first column, on the notation staff and on the tab (where the continuation has
  no fret number). At a system break the tie becomes a short outgoing fragment at the end
  of the line and a short incoming one at the start of the next; nothing is drawn across
  systems. Ties work per voice and the tab matches the note on the same string.
- Playback already played all voices and held ties across barlines; tests now cover it.
  The tie bookkeeping (`on_string`) is keyed by (voice, string) instead of string alone, so
  a tie in one voice can never extend another voice's note on the same string.
- Files: `notation/{mod,draw,beams,pitch}.rs`, `measure/{mod,draw}.rs`, `lib.rs`,
  `gscore-play/src/build.rs`. Tests: `crates/gscore-layout/tests/test_voices.rs` (second
  voice, collision offset, tie across a barline on both staves, fragments at a system
  break, a tie in the second voice) and three new `gscore-play` tests (cross-barline tie,
  every voice plays, no cross-voice tie). Rendered a copy of `steel_guitar_dadgad` with
  voice 2 (stems up/down, both in the tab) and a tied note across a barline (curves on both
  staves). All app snapshots stay unchanged (the test files have one voice and no
  cross-barline ties).

## 2026-11-03 — Grace notes

- GP6/GP7 store a grace note as a whole beat marked `<GraceNotes>`; the model kept it as an
  ordinary beat, so its 32nd/16th length made the measure longer than its time signature
  and the grace notes were drawn as normal notes. `Beat` now carries a `grace` flag (set by
  the GPIF reader, used by the writer instead of the "all notes have a grace effect"
  guess), and `BeatView::is_grace` exposes it.
- The model counts a grace beat as zero length (`VoiceView::total_duration`), so measures
  are no longer reported overfull. Layout and playback skip it when advancing time:
  - Layout draws the grace notes just left of the next beat's main note, as small heads
    with a stem, flag and the acciaccatura slash on the notation staff, and as small
    slashed fret numbers on the tab (`measure/mod.rs`, `measure/draw.rs`, with the grace
    group's width reserved in the column). GP3-5 grace effects attached to a normal note
    are drawn the same way.
  - Playback plays each grace note as a 32nd just before its beat (at the beat when it is
    the first sound of the song, where no time is available), and does not lengthen the
    song (`gscore-play/src/build.rs`; the beat clock and cursor lookups skip grace beats).
  - A grace beat at the end of a measure gets a column of its own before the barline.
- Editing grace notes (creating or removing them) is not implemented yet; they are read,
  drawn and played. The cursor skips grace beats (and clamping after an edit does too), and
  the note/duration/copy commands treat them as ornaments, so editing cannot turn one into
  a normal note by accident.
- Tests: `crates/gscore-layout/tests/test_graces.rs` (no time, small notation head and tab
  number, GP5 attached grace) and two `gscore-play` tests (grace beat and attached grace
  sound with their beat). Checked on a synthetic both-staves song (small slashed head
  before the main note).
- `Beat` gained a field: the GPIF round trip keeps its
  grace beats (`<GraceNotes>` count survives).

## 2026-11-04 — Review of the last four commits; readable and audible grace notes

- Maintainer: grace notes were almost unreadable and could not be heard.
- Drawing (`gscore-layout/src/measure/graces.rs`, new; the grace code moved out of
  `measure/{columns,draw}.rs`):
  - Graces were placed from the main note's *center* (`x - grace_width`), so they ran into
    its notehead, fret number and accidental; the column reserved `max(grace, accidental)`
    instead of the sum. Columns now keep the main note's own left extent (`main_left`) and
    the graces end left of it, with room for their flag and slash.
  - Notation: cue size 0.65; their own accidentals (against the key signature,
    `Clef::place_grace`); ledger lines; stems always up, one eighth flag (the GP5 grace
    duration unit was misread as a note value and gave four flags); the acciaccatura slash
    crosses stem and flag instead of the head.
  - Tab: fret numbers at 0.78 of the normal size instead of 0.6, and no slash (it covered
    the digit, which read like "Ø10").
- Playback (`gscore-play/src/graces.rs`, new; `effects::one_note_per_string`):
  - Cause: a grace note lasted a 32nd (44 ms at 170 BPM) while the previous note on its
    string rang on over it at full level until the beat. Offline with FluidR3 the previous note was 2.2x the grace note's level in that
    window; now the grace note is 3.4x what is left of the previous note.
  - A grace note sounds about 75 ms (between a 32nd and a 16th), a note still ringing on
    the same string stops when the next note there starts, appoggiaturas (on-beat graces)
    take the beat and delay the main note on their string, and at the very start of the
    song the graces play first instead of together with the main note.
  - The beat excerpt (palette clicks, notes as entered) plays a beat's grace notes too, and
    a brush stroke no longer spreads the grace notes as if they were chord notes.
- Key signatures (review of f361b20): chromatic notes are now spelled with flats in flat
  keys (A flat, not G sharp, in B flat major), as Guitar Pro writes them.
- Section titles (db73d8e) and the modelling plan (7dd4242): reviewed, no changes.
- Tests: `test_graces` (graces clear of the main accidental, own sharp, readable unslashed
  tab number, ledger lines), `test_sequence` (a grace note cuts the ringing note, the
  excerpt plays the grace first), unit tests for grace placement and lengths, one note per
  string, and flat spelling. `testing::song_with_graces` builds such songs.

## 2026-11-04 — Entering grace notes

- Maintainer: grace notes must be enterable, with a dialog for the speeds. (Ghost notes were
  already enterable: `g` and the palette.)
- One form for editing: the model keeps a grace note attached to its main note
  (`NoteEffect::Grace(Option<Grace>)`; `Grace { fret, speed, on_beat, dead }`, speeds
  fast/normal/slow = 64th/32nd/16th, `gscore-model/src/grace.rs`). `NoteView::grace`
  returns the same type, so layout, playback and the dialog read what commands write.
- Files (`gscore-gp/src/model/grace.rs`, docs/guitarpro.md #37): reading a GP6/GP7 file
  folds each grace beat into its main note where nothing is lost; writing `.gp`/`.gpx`
  turns attached grace notes back into grace beats, and the GP3-5 writer folds (or leaves
  out) grace beats. Grace beats that do not fold (a grace note on a string the main beat
  does not play, an eighth-note grace, one with its own vibrato) stay as they are: drawn
  and played, not edited. The save check now compares grace notes and grace beats, so a
  lost grace note is reported.
- Command text: `set_note_effect ... effect=grace value=5:normal:before` (`:on` for on
  the beat, `:dead` appended for a dead one, `none` to remove), journaled like every other
  effect.
- App (`grace_editor.rs`): the "Grace note" palette tile (a slashed grace note, next to
  the harmonic tile), `Shift+G` and Note › Grace note… open the dialog: the fret with quick
  choices one or two frets below/above the main note, a dead-note switch, the three speeds
  as engraved 64th/32nd/16th notes with what each does, and before/on the beat as
  engraved acciaccatura/appoggiatura signs. Listen plays the beat with the draft; OK applies
  it to every selected note, Remove takes it off. The harmonic editor's button row and
  Escape/Enter handling are shared with it.
- Playback: a grace note now lasts its written value, at least 40/60/90 ms for
  fast/normal/slow, so the speeds stay apart and audible at any tempo.
- Tests: fold/unfold round trip and the cases that must not fold (`gscore-gp`), set/
  change/remove with undo (`gscore-model`), the command text round trip and bad values
  (`gscore-edit`), an extreme grace in `panic_hunt`, grace lengths per speed
  (`gscore-play`), the dialog via `Shift+G`, OK and Remove via the palette tile
  (`test_editing`). Checked with `gscore-cli edit` on `note_lengths.gp`: three grace notes
  (slow before, fast on the beat, dead) save as `.gp`, reload, and render.

## 2026-11-04 — Tuplet tiles and the tuplet dialog

- Maintainer: tiles for triplets and sextuplets like Guitar Pro's, and a dialog for every kind
  of tuplet.
- Palette: the "3", "5:4", "7:4" tiles became Guitar Pro style bracket tiles: a triplet
  (`⌐3¬`), a sextuplet (`⌐6¬`) and `⌐n:m¬` with a corner triangle that opens the dialog
  (it shows the chosen tuplet, such as `⌐5:4¬`, when one without a tile of its own is
  chosen). The bracket tiles are half as wide again as the others (`tiles::wide_tile`); the
  bracket is drawn by `tile_faces::tuplet_bracket` with Bravura's tuplet digits.
- Dialog (`tuplet_dialog.rs`): the chosen tuplet as a large engraved bracket, steppers for
  "n in the time of m" (n 2-32, m 1-32), what it means in a line, and the common tuplets as
  engraved signs with an explanation (triplet, sextuplet, quintuplet, septuplet, nonuplet,
  decuplet, and the duplet and quadruplet of 6/8). OK sets the palette's tuplet and the
  selected beats' length, Remove takes the tuplet off; no Listen (a length has nothing new
  to hear). The harmonic editor's button row takes an optional Listen for it.
- Actions: `tuplet_six` (sextuplet) and `tuplet_other` (opens the dialog); `tuplet_five`
  and `tuplet_seven` keep working from the keymap without tiles. No default keys.
- Checked: 9:4, 2:3, 10:8 and 6:4 beats save as `.gp` without a reported loss (GP3-5's
  fixed tuplet list does not apply to GPIF). Test: `test_editing` (sextuplet tile, dialog
  with a common tuplet, steppers to 9:4, Remove).

## 2026-11-03 — Release workflow and build version (M20 groundwork)

- New `.github/workflows/release.yml`: on a published GitHub Release it builds `guitarscore`
  and `gscore-cli` in release mode for Linux (x86_64, tarball), Windows (x86_64, zip) and
  macOS (universal Apple Silicon + Intel via `lipo`, tarball), and attaches the archives to
  the release with `softprops/action-gh-release`. Each archive carries the binaries plus
  `LICENSE`, `README.md`, `THIRD_PARTY.md` and the two OFL font licenses.
- New `gscore-version` crate (layer 0, dependency-free): its `build.rs` bakes the version in
  at compile time — the `GSCORE_VERSION` variable when the release workflow sets it to the
  tag, otherwise `<crate version>-dev+<short git sha>`. `gscore-cli --version` now prints it,
  and the app shows it (and the build SHA) in a new Help → About GuitarScore window.
- The binaries are self-contained (fonts compiled in). Nothing is signed/notarized yet, so
  macOS shows Gatekeeper and Windows SmartScreen — that is a later M20 task.
- Open: run the workflow once on a real tag and confirm each archive opens on its platform
  (the bundled SoundFont and the AppImage follow in the next entry).

## 2026-11-03 — Bundled SoundFont and a Linux AppImage

- The built-in synth now finds a SoundFont shipped next to the executable: `gscore-audio`'s
  `find_soundfont`/`available_soundfonts` check `<exe dir>/FluidR3_GM.sf2` and
  `<exe dir>/soundfonts/*.sf2` (after the user's own folders, before system fonts). A
  source build has none, so nothing changes there. Tests cover the order (the user's own
  folder still wins over the bundled default).
- Release archives now bundle FluidR3 GM (MIT, ~141 MB): a `soundfont` job apt-installs
  `fluid-soundfont-gm` once and shares the `.sf2` with the Linux, Windows and macOS jobs, so
  a downloaded build has sound out of the box. It is not committed to git (over GitHub's
  100 MB file limit); `assets/soundfonts/FluidR3-LICENSE.txt` records the license and source.
- Linux gains a single-file AppImage (`GuitarScore-<tag>-x86_64.AppImage`), built with
  linuxdeploy + appimagetool from `packaging/guitarscore.desktop` and a new icon
  (`packaging/guitarscore.svg`/`.png`); the GPU/driver libraries are left to the host.
- Open: the AppImage and the bundled-SoundFont archives still need a real-tag run and a
  handful of distros (Ubuntu, Fedora, Arch) to confirm they start and make sound.

## 2026-11-04 — Releases build on pre-releases; a new app icon (M20)

- The release workflow runs when a **pre-release** is published on GitHub
  (`release: prereleased`), not on every published release. The maintainer checks the
  attached assets on the pre-release, then unticks "pre-release" to make it the full
  release, which builds nothing again. `overwrite_files` lets a re-run replace the assets.
- App icon: the old pick-shaped icon was too close to Guitar Pro's. The real icon is
  postponed (maintainer); until then a placeholder: a white G (Noto Sans Bold) with an eighth
  note (Bravura) in front of it on a blue disc that fades from light in the middle to
  deep blue at the rim, both glyphs as outlines, so the SVG needs no fonts. The app now
  sets it as the window icon (it showed eframe's default), uses the app id `guitarscore`
  to match the desktop file (and its `StartupWMClass`) so docks on Wayland find the icon,
  and shows it in Help › About. `gscore_app::APP_ICON` holds the PNG for both. Tests
  `test_icon.rs` and `help_about_shows_the_version` (Help › About had no test).
- The baked-in build SHA went stale: `gscore-version`'s build script reran only when
  `GSCORE_VERSION` changed, so a local build after a new commit still showed the old SHA
  in Help › About. It now also reruns when git's HEAD, the current branch or the packed
  refs change (paths from `git rev-parse --git-path`, so worktrees work too).
- Tests: the app snapshots were stale since Help › About added a "Help" menu to the title
  bar (the only difference; regenerated). `opening_a_song_starts_loading_the_synthesizer`
  failed about one run in three: `settle` called `Harness::run`, which panics when the
  toolbar repaints for more than 4 frames while the song and the SoundFont load (the player
  is measured again as its contents change). `settle` now steps until nothing is busy and
  `try_run` settles (15 of 15 runs green).
- Open: the real app icon (postponed); a first pre-release run on GitHub (it was not run
  from here); Windows `.exe` and macOS `.app` icons (both packages are plain archives so
  far); the rest of M20 (macOS file-dialog fix, name check, user guide, public test
  files, signing).

## 2026-11-04 — Beat effects and notation articulations drawn and played

- Maintainer: the "Strokes and beat" effects were neither drawn nor played, and some symbols
  were missing on the notation staff.
- Drawn: pick strokes (down and up bow signs), tapping, slapping and popping (`T`, `S`,
  `P`, as Guitar Pro writes them) and fade-ins (an opening hairpin) in a row of their own
  above the top staff, reserved like the fermata row (`marks::Rows`); with notation it sits
  above the notation staff and rises over a high note in its column. Brush strokes get a
  vertical arrow beside the chord on the tab and on the notation staff, pointing the way the
  palette tile does.
- Notation staff (it showed no ornaments before): accents, heavy accents and staccato
  opposite the stem (staccato in a space), ghost notes in parentheses, natural harmonics
  as diamond heads, tremolo picking as strokes through the stem, slurs for hammer-ons,
  pull-offs, legato slides and beat-level legato, lines for shift and legato slides, and
  short lines for slides into and out of a note (`notation/marks.rs`). With notation
  shown, accents, staccato and tremolo are written there only, as in Guitar Pro; tab-only
  keeps them on the tab. A dynamic below a low note clears its accent.
- A notation-only staff now also shows what lived only on the tab: trill, "PH", vibrato
  and the whammy line in a band above it, P.M. and let ring below it (the dynamics move
  below those rows). Bends are still drawn on the tab only.
- New glyphs (`articAccent*`, `articStaccato*`, `articMarcato*`, `stringsDownBow`,
  `stringsUpBow`, `noteheadDiamondWhite`, `noteheadParenthesis*`), and a test that every
  glyph's code point is the named glyph in the bundled Bravura (font advance against the
  metadata's).
- Played (`gscore-play/src/strokes.rs`): a pick stroke strikes a chord string by string
  within a 128th note in its direction, an upstroke at 90%; tapping 85%, slapping 115%,
  popping 125%; a fade-in swells its notes' expression from 0 to full over the note on a
  borrowed channel; a note reached by a hammer-on, pull-off or beat-level legato is not
  picked (80%). The beat preview (Listen) plays them too. The crate doc listed the whammy
  bar as unplayed; it has been played for a while.
- Golden: `ornaments.svg` regenerated (the notation staff gains the slurs, slides, accents,
  staccato, ghost parentheses, legato slur and harmonic diamond; it now matches Guitar
  Pro's export of that file much more closely). Tests: `gscore-layout/tests/test_effects.rs`
  (tab, notation and notation-only), new playback tests in `gscore-play/tests/test_effects.rs`.
- Open: trills are still not played; artificial, pinch, tapped and semi harmonics keep a
  normal head on the notation staff (their text stays on the tab); bends on a notation-only
  staff; a dynamic under a chord with a down-stem beam can touch the beam (older).

## 2026-11-04 — Advanced ornaments: drawn, played and in the palette

- Maintainer: everything in `testdata/basic/advanced_ornaments.gp` must be read, written, drawn,
  played and editable from the palette, with Guitar Pro's `advanced_ornaments#1.png` as the
  reference.
- Brush and arpeggio arrows: a roll down is drawn as an arrow pointing **up**, as Guitar Pro
  does; the brush arrow is on the tab only (the notation keeps it only when the tab is
  hidden), and the two brush palette tiles were swapped to match.
- Layout (`gscore-layout`): Guitar Pro's beat text in a new row above the staff; `(7)` for
  a tie carried into a measure's first column; tuplet brackets with `n:m` (a number over a
  beam when the group is exactly one beam group, otherwise a bracket, including rests);
  a large cross instead of the rest/notes of a dead slapped beat; `P.S.` and a scrape
  wiggle for pick slides; a circled T and a small arc for left-hand taps; fingering signs
  left of the heads; circled string numbers above or below the staff; wavy arpeggio arrows
  on both staves; `rasg.`; `H`/`P` and slurs for grace-note hammers; `tr` on both staves
  and the trilled fret as `2 (4)` on the tab; tremolo picking with one to three strokes
  by speed (under the tab number and through the notation stem); fade-in, fade-out and
  volume-swell hairpins. The model's `Grace` gained `hammer`; `NoteMarks`, `ColumnMarks`,
  `ChordMarks`, `Head` and `Rows` carry the new state. New modules `ornaments/symbols.rs`,
  `measure/grace_marks.rs` and `notation/tuplets.rs` keep the files from growing further.
- Playback (`gscore-play`): arpeggios spread over an eighth; rasgueados strike three times;
  a dead slapped beat plays short muted hits on every string; a pick slide is a quick run of
  muted notes to the next note; trills alternate with the trilled fret at 16th/32nd/64th
  speed; tremolo picking uses its speed (8th/16th/32nd) instead of always 32nds; fade-out
  and swell ramp expression; left-hand taps and grace-note hammers are played as legato
  (softer). The crate doc no longer lists trills as unplayed.
- Palette (`gscore-app`): tiles for left-hand tap, string number, the two pick slides, both
  arpeggio directions, dead slapped, `rasg.`, fade out and volume swell. The trill and
  tremolo tiles show a corner triangle; a click on the sign toggles the default, a click on
  the corner opens a small engraved dialog (`edit_effects/dialogs.rs`) for the trill fret
  and speed or the tremolo speed. New actions and menu entries; no default keys.
- Tests: `advanced_ornaments` is in the layout testdata and golden lists
  (`tests/golden/advanced_ornaments.svg`, maintainer review pending); GPIF import tests for the
  new beat and note fields, pick-slide flags, trill pitch conversion and grace hammers;
  `.gp` round trip without losses; playback tests for every new effect and the whole file;
  a palette test clicking the new tiles. `note_lengths.svg` and `ornaments.svg` were
  regenerated (tuplet brackets instead of per-beam numbers, beat text, trill/tremolo
  changes; maintainer review pending).
- Open: `edit_effects.rs` (835 lines) and `notation/draw.rs` (655) are past the ~400-line
  guideline and should be split in a later cleanup; the fade hairpins sit above the
  notation staff with the other beat effects (Guitar Pro prints them above the tab); the
  beat effects' row placement is otherwise unchanged from the previous entry.

## 2026-11-04 — Tie beat, beat text, fingerings and the last ornament fixes

- A dead slapped beat no longer draws a rest behind its large cross on the notation staff:
  the rest suppression moved before the beat-kind match in `notation::beat_item`.
- Fades moved from "Strokes and beat" to **Dynamics**: fade in, fade out and volume swell
  are dynamics markings; the dynamics section now ends with a "Fades" row. Every tile that
  opens a dialog (bend, whammy, harmonic, grace, trill, tremolo, fingering, beat text) now
  shows the corner triangle, and the whole tile opens the dialog (the tiny corner alone was
  too hard to hit).
- New **Tie beat** tile: `set_beat_tie` in the model ties every note of a beat to the note
  on its string in the previous beat (also across a barline), so a chord continues as one;
  `Command::SetBeatTie`, `gscore-cli` support, undo and `panic_hunt` coverage. The tile is
  highlighted when the whole beat is already tied.
- New **Beat text** tile and dialog: Guitar Pro's beat text, separate from a section title.
  `Song::set_beat_text` + `ChangeKind::BeatText`, `Command::SetBeatText`, the
  `set_beat_text` CLI command, an undoable app dialog, and a text row already drawn above
  the staff.
- **Fingering** tiles and dialogs: one for the left hand (0-4, t) and one for the right
  hand (p i m a c), opening a small dialog that picks the finger by clicking its engraved
  sign; Remove clears it. Both apply to the selected notes through the existing
  `NoteEffect::Finger`.
- Pick slides now follow the pitch change between the two notes on the **notation** staff
  (a wavy, slightly slanted scrape) instead of a horizontal line; the tab keeps its
  string-line wiggle. New `ornaments::symbols::draw_slanted_wiggle`.
- Fixed a `panic_hunt` hang: `previous_beat` searched every index down from a hostile
  `beat=18446744073709551615`, now it stops at the voice's beat count.
- Tests: model tests for whole-beat ties and beat text (with undo), command round-trip
  cases, a palette test for the tie-beat, beat-text and left-hand-fingering tiles, and the
  regenerated layout/app snapshots. `cargo xtask ci` is green.

## 2026-11-04 — Review of the advanced-ornament commits

- Grace notes: the command language lost a grace note's hammer-on (`grace_text` never
  wrote it, `parse_grace` always read `false`), so a journal replay or a pasted command
  dropped it. The form is now `fret:speed:timing[:dead][:hammer]`.
- Rasgueado playback: the extra strikes were copies of the whole note shifted later, so
  each strike overlapped the next on the same key and the last one rang past the beat into
  the next note (strings are cut to one note before the rasgueados are added). Each strike
  now ends where the next begins and the last keeps the note's end; a note too short for
  three strikes is struck once.
- Palette: the pick slide down and up tiles had the same face; the wiggle now slants with
  the direction. The beat text dialog read its text before the frame's input. Removed a
  duplicated `Fx::on_note` wrapper.
- Open (older layout design): the rows above the staff (beat text, fermata, sections) are
  at a fixed height, so a high note's ornament can touch them (bar 7 of
  `advanced_ornaments`: "Left hand tap" and the circled T).
## 2026-11-04 — Browser (wasm) build and AudioWorklet player

Landed:
- `cargo xtask web [--smoke]`: builds `gscore-app` for `wasm32-unknown-unknown` with
  WebGL2 (`--no-default-features --features web`), runs wasm-bindgen, optionally wasm-opt,
  and writes the static site to `dist/web` (`index.html`, `guitarscore.js`,
  `guitarscore_bg.wasm`, `assets/`, `manifest.json`, `sw.js`). Sizes: 13.5 MiB raw,
  5.4 MiB gzip, 3.0 MiB brotli with `wasm-opt -Oz`; 16.1 MiB raw without it.
- Platform split in `gscore-app`: desktop entry in `main.rs`, browser entry in `web.rs`
  (eframe `WebRunner`, glow). `rfd` dialogs are async in the browser; open reads checked
  bytes and imports with `gscore_session::open_bytes`, save uses the new
  `gscore_session::save_bytes` plus the browser's download handle. Drag and drop reads
  `DroppedFile::bytes_async`. `web-time` replaces `Instant`; threads are avoided (imports
  run on the UI thread after the bytes arrive).
- `gscore-session/src/web.rs`: settings and shortcuts in `localStorage`, with size caps and
  the same fallback-with-problem behaviour as files; the recovery journal is still
  file-based and is not written in the browser (gap).
- `gscore-audio`: `cpal`/`midir` are `cfg`-gated to native; `web_player` creates the
  AudioWorklet and sends commands. New `gscore-worklet` crate (L4, cdylib) wraps
  `SynthEngine` with wasm-bindgen; `gscore-play::wire` is a checked binary sequence format
  (round-trip and damaged-message tests). The main thread compiles the worklet wasm and
  sends the `WebAssembly.Module`; the worklet defines UTF-8 globals, uses `initSync`, and
  renders stereo blocks. A site-level `assets/soundfonts/default.sf2` is optional.
- `cargo xtask layers` now also compiles `gscore-audio` and `gscore-worklet` for wasm.
- Smoke test: `--smoke` serves the site and drives headless Chromium over a dependency-free
  DevTools client (`xtask/src/cdp.rs`), checking the app marker and the worklet port, with
  screenshots. `worklet-check.html` is built into the site for that check.
- Docs: `docs/web.md`.

Open: browser recovery journal/autosave; SoundFont picker in the browser; PDF export in
the browser; multi-threaded import (web worker) if opening large files becomes noticeable;
`xtask web --smoke` needs Chromium and Python 3.

## 2026-11-05 — Review of the browser build

- Saving in the browser failed or lied: Save on an opened `.gp` (which saves in place)
  and "Save anyway" after a loss warning had no save handle and always failed ("try Save
  again"), and rfd's web save showed its own "click here to download" overlay whose
  Cancel still reported success, so a song that was never downloaded was marked saved.
  The browser save now starts the download itself (Blob + link, URL revoked later); Save
  and Save As both download under the song's name.
- With no recovery journal in the browser, closing or reloading the tab lost unsaved
  edits silently: the page now asks first (`beforeunload`, set from the editors' dirty
  state every frame).
- Playback: a Play, seek or tempo change sent while the SoundFont was still loading was
  dropped by the worklet; it now waits and takes effect when the font is loaded. A new
  SoundFont keeps the loaded song. The player reports loading until the worklet answers
  `loaded`, and a site without `assets/soundfonts/default.sf2` says so on Play instead of
  playing silence. A dropped `WebPlayer` (a failed one is restarted on Play) closes its
  `AudioContext`; browsers allow only a few.
- Browser chrome: no minimize/maximize/close buttons or window dragging in the title bar
  and no File > Quit (the browser owns the tab); the start no longer shows a red notice
  that only said how to open a file.
- Not done: `cargo xtask web` writes the smoke screenshots and `worklet-check.html` into
  the site directory (they would be deployed with it); clippy for the wasm target fails on
  older `drop_non_drop` lints in `gscore-session` (CI does not lint wasm).

## 2026-11-05 — M21: multi-track scores and editing across staves

- Maintainer's test file `testdata/basic/multi_staff.gp` (six tracks: four guitars, bass,
  drums) with Guitar Pro's pages as the reference.
- **Layout** (`gscore-layout`): `layout_tracks` (and `LayoutCache::layout_tracks`) stacks
  every shown track's staves in each system. Each measure is still laid out per track and
  cached per track; `measure/align.rs` then puts one measure of every track on one time
  grid (a gap is the larger of what its length asks and what any track's notes there
  need; a column spanning other tracks' beats keeps its own room) and lines up the key
  and time signatures and the first beat. The cache keeps the alignment per measure and
  reuses it while the tracks' layouts are the same (by identity). The top track carries
  measure numbers, sections, tempo, endings and repeat counts; every track keeps its
  barlines, repeat signs, dynamics, fermatas, beat text and beat effects. Short names
  ("el.g…", cut to fit) stand in the left margin as Guitar Pro writes them, one line
  joins all staves, the header lists each track's name and tuning, and the gap between
  tracks grows for notes above or below a staff (drum cymbals under a bass tab).
  `layout_track` is the one-track case of the same code (`score/`), so every single-track
  golden is unchanged. `Layout::tracks` holds each track's places; `Layout::hit` finds the
  track and beat under a point.
- **Multitrack line breaks**: GP7 keeps them apart from each track's (`<Score>`'s
  `ScoreSystemsLayout`, "4 4 2"); read, written back, compared on save, and used when
  several tracks are shown (a page break on any shown track applies; a track's bar limit
  does not). New command `set_score_line_break measure=N on=true|false` with undo,
  journal, CLI and property test; in the app, Bar › Line break and the palette's break
  dialog set it while several tracks are shown.
- **Model**: track edits (add, delete, duplicate, move, and their undo) now renew every
  measure stamp, since the cache keeps measures per track index (the old test that pinned
  the opposite was changed); `TrackView::short_name`; `Song::score_line_breaks`.
- **App**: View › One track / All tracks / Tracks shown (a tick per track; the cursor's
  track always shown), per tab; action `toggle_multitrack` (no default key). Clicks,
  right-clicks and drags work on any staff and move the cursor and the track picker there;
  Up past the top string and Down past the bottom one go to the track shown above or
  below, at the same time in the bar. PDF export writes the shown tracks.
- **CLI**: `render --track N` repeats for several tracks; `--all-tracks`.
- **Bench** (`cargo xtask bench`, release) gains an all-tracks case; on the maintainer's files:
  A 415-bar, 6-track song: edit and layout 3.8 ms with every track shown (0.6 ms
  one track), a 215-bar, 9-track one 2.6 ms; within the 16 ms budget.
- Tests: layout (`test_multitrack.rs`: places per track, stacking, aligned measures and
  beats, multitrack breaks, hits per track, marks once, cache reuse, errors), goldens
  `multi_staff.svg` and `multi_staff.all.svg` (maintainer review pending), model (multitrack
  breaks with undo, stamps on track edits), command round trip, CLI render and round
  trip, app (View menu, Up/Down across tracks, Bar menu break with undo, snapshot
  `multi_staff_all_tracks.png`).
- Differences from Guitar Pro's pages: our default spacing is wider, so Guitar Pro's
  "4 4 2" bars per line become 3 per line where 4 do not fit (5 pages instead of 3);
  later systems keep horizontal short names (Guitar Pro rotates them); no bracket or brace.
- Open: hiding empty staves, native printing, the bars-per-line limit and the Settings
  page preview for several tracks, which tracks are shown is not remembered between runs,
  inserting or deleting a bar does not move the multitrack breaks after it.

## 2026-11-05 — Hiding empty staves; score zoom and interface zoom apart

- Maintainer: hiding empty staves next; the other open M21 points go to the backlog (AGENTS.md
  M21). Ctrl+- shrank the whole interface while Ctrl++ zoomed only the score.
- **Empty staves** (`LayoutOptions::empty_staves`: `Shown`, `Hidden`,
  `HiddenButPrimary`): with several tracks, a track without a note in a system's bars is
  left out of that system; the first system shows every track (as Guitar Pro); the
  topmost drawn track takes the system's marks and measure numbers. A hidden track keeps
  an empty place per system (system numbers stay in step; nothing hits it; ties into a
  hidden bar are skipped). View › Hide empty staves (remembered) keeps the cursor's track
  in the app, so it stays editable; PDF export and `render --hide-empty-staves` hide every
  empty staff. On `multi_staff.gp` the empty guitars drop out of every line after the
  first.
- **Zoom**: the cause was egui's built-in keyboard zoom of the whole interface, plus our
  key reader passing egui's name of the minus key (U+2212 `−`), so `ctrl+-` never matched
  the keymap and egui shrank everything, while `ctrl++` matched and zoomed the score. Now
  egui's keyboard zoom is off; `ctrl+=`/`ctrl++`, `ctrl+-` and `ctrl+0` zoom only the
  score; Ctrl+Shift with +, - and 0 make the interface larger, smaller or normal (read
  from the key event with its position, since Shift changes the character: `+` is
  Shift+= on QWERTY, Shift+0 is `=` on QWERTZ), also in the View menu; the interface size
  is remembered in the settings.
- Tests: layout (systems with tracks left out, marks on the topmost drawn track, hits,
  the primary track kept), app (View menu option, Ctrl vs Ctrl+Shift zoom and the
  settings), key reader (Ctrl+minus), the zoom key table for QWERTY and QWERTZ.

## 2026-11-05 — Browser build plays out of the box (GeneralUser GS 2.0.3)

Landed:
- Font choice: rendered 13 General MIDI programs (piano, nylon/steel/clean/overdriven/
  distortion guitars, acoustic/finger/slap basses, strings, choir, pad, kick) through
  `SynthEngine` with GeneralUser GS 2.0.3 and FluidR3 (`gscore-audio/examples/
  render_soundfont.rs`, writes WAVs and prints RMS/peak). Every program is audible with
  sane levels; GeneralUser is about 2–7 dB below FluidR3 and has no silent or extreme
  preset, so rustysynth's modulator support is adequate for this font. The maintainer should
  still listen to `/tmp` WAVs of both before a public release.
- Pinned font: GeneralUser GS 2.0.3 from commit `9704918` (2026-02-23), 32 319 396 bytes,
  SHA-256 `9575028c…88cfe`, GeneralUser GS License v2.0. The `.sf2` is not committed.
  `cargo xtask web` downloads it once into `target/web-soundfont/`, verifies size and
  SHA-256 every build (in-tree SHA-256 with reference tests), and writes the file, license
  and `soundfont.json` into the site. `--soundfont PATH` (size + RIFF header checked) and
  `--no-soundfont` (silent, says so) are the alternatives.
- Browser playback loads it automatically: the manifest is fetched, the body read as a
  stream (real progress in the toolbar) and the bytes transferred to the worklet, not
  copied on the UI thread. The browser's `Output` default is the synthesizer; web.rs
  preloads it when the editor starts; the Audio tab names the bundled font and hides MIDI
  and folder-search controls.
- Service worker: SoundFonts live in `guitarscore-soundfonts`, which survives app-cache
  changes and is pruned to the manifest's current file; the manifest is network-first,
  the font cache-first, and partial (206) responses are never cached.
- Smoke test: the app page waits for `data-guitarscore-sound=loaded`; the worklet page
  loads the font, plays middle C through an analyser and requires non-silent samples.
  Results: font ready in ~0.6 s from page start (local server, 30.8 MB) and worklet RMS
  ~0.0073 — well above silence. Screenshot: `dist/web/smoke-worklet.png`.
- Site size: wasm 13.56 MiB raw / 5.39 gzip / 2.99 brotli, JavaScript 90 KiB, SoundFont
  30.82 MiB raw / 27.94 gzip (most hosts do not compress `.sf2`).
- Credits and docs: THIRD_PARTY row, license beside FluidR3's, About window names the font,
  `docs/web.md`, README build options, gaps.

Open: choosing another SoundFont in the browser; the worklet parses 30 MB on the audio
thread at startup (measured under 1 s; acceptable, but a worker-side parse would be
needed for a much larger font); maintainer listening check.

## 2026-11-05 — Review of the browser SoundFont

- Reviewed the cheaper model's `web-soundfont` work (rebased onto main as
  `web-soundfont-review`; only the devlog conflicted). It follows the handoff: pinned and
  hashed download at build time, automatic load with progress, transfer to the worklet,
  its own service-worker cache, an audible-note smoke test, credits.
- Fixed: the downloaded font was copied chunk by chunk into the app's wasm memory and
  then back out for the worklet, which grew the memory by 30 MB for good (wasm memory
  never shrinks); the chunks are now joined as a JavaScript array and transferred.
  `--soundfont PATH` copied GeneralUser GS's license next to someone else's font; it no
  longer does (the build says to add the font's own license). The About window gave any
  font GeneralUser's license, and the toolbar named the bundled font even when the site's
  manifest names another; both use the manifest's name now. The smoke-test marker said
  `loaded` when the audio output never started. The Audio tab was one function with the
  whole desktop code re-indented in a `cfg` block; now a desktop and a browser function,
  the desktop one unchanged from main.
- Also fixed an older race in the desktop synthesizer: it cleared "loading" before it
  stored the error of a broken SoundFont, so for a moment a failed font looked loaded
  (`the_player_reports_a_bad_soundfont_without_blocking` failed now and then).
- Checked: `cargo xtask ci`; `cargo xtask web --smoke` (font loaded 0.6 s after page start
  locally, worklet RMS 0.0074). The maintainer's listening check of GeneralUser GS is still open.

## 2026-11-05 — Browser build in an nginx image

- `Dockerfile` (nginx:1.29-alpine) copies `dist/web` and `docker/nginx.conf`; it builds
  nothing (maintainer: build in GitHub Actions, copy the artifacts). The release workflow's new
  `web` job runs `cargo xtask web` and pushes `ghcr.io/<owner>/<repo>-web:<tag>` and
  `:latest`. Checked locally: image 176 MB, wasm served as `application/wasm` with gzip,
  the SoundFont cached for a year, everything else revalidated. The workflow job itself
  is untested until the next pre-release.

## 2026-11-05 — File › Export: MIDI, GP7/GP6/GP5/GP4/GP3 and PDF together

- The single "Export PDF…" entry became a File › Export submenu: PDF (the printed score),
  MIDI, Guitar Pro 7 (`.gp`), Guitar Pro 6 (`.gpx`), 5 (`.gp5`), 4 (`.gp4`) and 3
  (`.gp3`). The app had no MIDI export at all; the CLI's `midi` subcommand already did.
- MIDI export builds the same `Sequence` playback uses (all tracks, tempo changes,
  repeats, techniques) and writes a format-1 SMF in the background; the status bar says
  how many tracks and measures went in.
- Score export goes through the new `gscore_session::export`: serialize with
  `gscore_io`, read the bytes back in memory to list what the target format drops, then
  write next to the target and move it into place (no half file). Older GP versions warn
  in the menu and the status bar reports how many details they could not keep; files that
  cannot be read back at all are an error, not a silent conversion.
- Tests: `gscore-session::export` writes and replaces a GP3/GP4 file, reports no losses
  for an empty song and never leaves a temporary file; `ExportFormat` keeps the menu's
  extensions unique and maps the score entries to their `FileFormat`.

## 2026-11-05 — Dialog indicator on every dialog tile; beat text in Staff

- The small corner triangle that the technique tiles use for "this opens a dialog" now
  marks every tile that opens one: all twelve Staff tiles (tempo, time and key signature,
  section, repeats, endings, swing, fermata, barline, break, bars per line) and beat text.
  `tiles::dialog_tile` draws it; faces themselves are unchanged, so dialog choice rows
  (which reuse `paint_face`) stay clean.
- Beat text moved from Note input to the Staff section: it is a bar-level mark that opens
  a dialog, like its neighbours. `t` opens it (as in Guitar Pro); tapping moved to
  `shift+t` (`T`), since `t` used to be tapping. The dialog focuses its text field in the
  first frame, so typing continues straight away and Enter still applies. Escape cancels.
- The score keys are now also held back while a palette effect editor is open (bend,
  whammy, harmonic, grace, trill, tremolo, beat text, fingering), not only while a staff
  dialog is: with the text field unfocused, `r` or `x` used to edit the score behind the
  dialog.
- Tests: the app snapshots of the staff dialogs and the page updated (the corner marks and
  the moved tile), the keymap still parses (`t` and `T` are distinct bindings).

## 2026-11-05 — A chosen instrument symbol per track

- The track panel's Instrument section gained **Symbol**: a menu of fifteen symbols
  (electric and acoustic guitar, bass, drums, piano, organ, synthesizer, voice, violin,
  trumpet, saxophone, flute, banjo, ukulele, other), each drawn with the painter like the
  toolbar icons. The icon shows next to the menu, in the panel header, in the song grid
  and in the mixer; the symbol is only the picture, the preset still decides the sound.
- Until now the icon was *derived* from the General MIDI program and the GP7 instrument
  name, which is still the fallback when no symbol is chosen (`instrument::derived`).
- Unusually for the model, the symbol is stored separately from `instrument_type`: that
  type also decides whether a track has a tuning and tablature, so choosing a violin icon
  on a guitar track must not turn its tab into "other". `Track` gains `symbol`, written as
  the GPIF property `GuitarScoreSymbol` and read back (`docs/guitarpro.md` change 38);
  GP3-5 export drops it, like other GuitarScore-only data.
- `Command::SetTrackSymbol` (`set_track_symbol track=… symbol=…`) with apply-then-undo
  coverage, a `panic_hunt` value and `settings_differences` so a test notices the change.
- Tests: symbol ids are unique and round-trip; a chosen symbol wins over the derived one;
  GPIF write/read keeps it and leaves the instrument type alone; the app snapshots updated.

## 2026-11-05 — Tuning in its own dialog

- The track panel's inline string list (one note menu per string, plus count and capo) did
  not read as a tuning and made the panel long. It is now a **Tuning…** button under the
  preset (disabled for tracks that are not string instruments), showing the current
  tuning's name.
- The dialog shows the strings as a headstock (string 1, the highest, at the top; lower
  strings drawn thicker), one note menu and − / + per string, a **Common tuning** menu
  with sixteen presets across 4 to 8 strings (E/Eb/D standard, Drop D, double drop D,
  DADGAD, Open C/D/G, B standard, Drop A, the 4/5-string bass tunings), the string count,
  the capo, and Reset to standard. OK turns the whole draft into one `Command::Batch`, so
  it is one undo step. A string count that would remove strings carrying notes is refused
  with the model's message and the dialog stays open.
- Tests: the panel test drives the capo and string count through the dialog; a new
  snapshot (`tuning_dialog`) covers the layout; preset/default tuning lengths are unit
  tested.

## 2026-11-05 — A visible rename button; rename dialog in the common layout

- Clicking the track's name already edited it in place, but nothing said so. The track
  panel header now has a pencil button ("Rename track") next to the name; it opens the
  same rename window the grid's context menu uses. The in-place edit stays.
- The rename window used egui's default frame, title bar and button row, unlike every
  other dialog. It now uses `style::window_frame` with the custom title bar, a hint line,
  a full-width field focused at once, and Cancel / accent Rename buttons, with Escape and
  Enter. A new pencil icon (`Icon::Rename`) is drawn like the other toolbar icons.
- Tests: the panel test renames through the button; a snapshot (`rename_track_dialog`)
  covers the window; the string-tuning test drives the new tuning dialog.

## 2026-11-05 — A tuner with a sine reference tone

- A tuning-fork button left of Settings opens the **Tuner**: a drawn headstock and tuning
  fork, the chosen note's name and frequency (A4 = 440 Hz by default), a picker over C1 to
  C8, the shown track's open strings as quick choices, and Play/Stop (Space toggles too).
- The tone is a new `gscore_audio::TunerPlayer`: a 12 ms faded sine at 0.25 of full scale
  on the default device. Like the synthesizer it opens the device on its own thread, its
  stream lives in a worker thread, and the audio callback only reads two atomics (the
  frequency and whether it should sound), so it never allocates, locks or blocks. A device
  failure is reported in the window; editing goes on. Closing the window fades it out and
  detaches the worker (never waiting for a device on the UI thread). The browser build has
  a stub that says the tuner is not available there yet.
- Tests: the note-to-frequency mapping (A4, the octave, the low E) and the audible-range
  guard; a new `tuner_dialog` snapshot covers the window and the picture.

## 2026-11-05 — Section titles in the grid's master row

- Section titles used to sit at the bottom of the ruler, where repeat signs (`|:`, `:|`),
  alternative-ending labels and the repeat count (`×2`) are drawn too, so a marker could
  clip into them. They now go into the master row below all tracks, clipped at the next
  section's marker and free to run into the room after the last measure. The ruler keeps
  only the colored start line, which still lines up with the measure.
- Tests: a new `grid_section_title` snapshot adds a "Chorus" section and shows it in the
  master row under its measure, clear of the number.

## 2026-11-05 — Dynamics palette without the status line

- The Dynamics section no longer prints "In effect here: mf (mezzo-forte)" or the "Fades"
  caption. The highlighted dynamic tile already says what the selection has, and the
  hairpin tiles below read as fades on their own. `DynamicsSnapshot` no longer computes the
  cursor's dynamic; its test drops that assertion. Snapshots updated.

## 2026-11-05 — Tuner: the Stop button and semitone buttons

- Stop did nothing: it cleared the pending note instead of telling the player to stop. The
  window now passes a `ToneRequest` (play or stop) and acts on both.
- Small − / + buttons beside the note move it a semitone, clamped to the picker's C1–C8.
- Tests: the semitone step and its clamping at both ends.

## 2026-11-05 — Export menu width

- The Export submenu no longer carries a long explanation under the formats: it stretched
  the menu to that line's width. The entries say enough, and the older formats still
  explain their losses in a tooltip.

## 2026-11-05 — Larger toolbar icons

- The toolbar's icon buttons draw their glyphs larger (a 3.5 px shrink instead of 6) while
  keeping the same layout size. Making the buttons themselves wider pushed the zoom group
  under the player at a 1000 px window; the panel's icon buttons keep the compact size.
- Snapshots updated.

## 2026-11-05 — Instrument symbols as a grid

- The track panel's Symbol dropdown became a grid of the fifteen symbols: one click
  chooses, like the palette tiles. The selected one is filled with the accent color.
- Tests: the panel test chooses Banjo and undoes it; snapshots updated.

## 2026-11-05 — Brushes and arpeggios in a dialog

- The brush and arpeggio tiles (and keys) open a dialog instead of toggling directly: the
  direction (with the engraved sign), **How quick** (1/4 to 1/64) and whether the spread
  **starts on the beat** or **ends on it** (its last string lands on the beat). OK sets the
  stroke on every selected beat; Remove clears it; one undo step.
- Model: `Stroke { direction, speed, on_beat }`; `BeatEffect::BrushStroke` and `Arpeggio`
  carry it. `BeatView::stroke(kind)` reads it; the direction-only accessors stay for the
  layout and the dump. The brush's existing GP3-5 speed field is used; the arpeggio's speed
  and both timings are GuitarScore additions (`GuitarScoreBrush`/`GuitarScoreArpeggio`
  GPIF properties), so GP7 keeps them and GP3-5 keep the brush speed only.
- Playback: the spread length is `4/ speed` quarter notes (1/32 for a brush, 1/8 for an
  arpeggio by default) instead of two fixed constants, and "ends on the beat" moves the
  roll earlier so the last string lands exactly on the beat.
- Tests: model round trip of a stroke's speed/timing; playback onset tests for a 16th
  spread and for an arpeggio ending on the beat; GP7 round trip of both strokes and GP5 of
  the brush speed; an app test sets 1/16 and "ends on the beat" through the dialog, with a
  new `brush_dialog` snapshot.

## 2026-11-05 — Every dialog closes with Escape

- The windows had grown different habits: About, History, Settings and New song ignored
  Escape. They share `style::dialog_body` now: the standard inner frame and margins, and
  "Escape closes me". Shortcuts (which has its own filter field and key capture) closes on
  Escape too, after an active capture has been cancelled by the first press.
- Shared modal behaviour: the score's keys are held back while About, History, New song,
  the rename window or the tuning dialog is open, not only for the other dialogs, so a
  stray key no longer edits the song behind them.
- Tests: one test opens About, Settings, History and New song and closes each with Escape.

## 2026-11-05 — The header is the track's property strip

- The first line of the track panel is now interactive: the color bar opens a **color
  picker** (the presets and the custom picker, moved out of the Appearance section), the
  instrument icon opens the **symbol picker** (the grid, instead of a row of fifteen
  symbols in the panel), and the name still edits in place (with the pencil button as the
  second way). The Appearance section keeps only the staves.
- Every tile that opens a dialog now uses `tiles::dialog_tile`, so the corner mark also
  appears on brushes and arpeggios (and stays on the bend, whammy, harmonic, grace, trill,
  tremolo and fingering tiles).
- Tests: the preset-color test opens the color picker first; new `symbol_picker` and
  `color_picker` snapshots; snapshots updated.

## 2026-11-05 — Review: MIDI export against Guitar Pro, stroke timing, tuner picture

- MIDI export is now checked against Guitar Pro's own `.mid` export for every reference
  in `testdata/basic` (`.gp` and `.gpx`): same notes (within a tick) and programs. Two
  differences are on purpose and allowed for: we play pick slides, trills and tremolo
  picking as notes where Guitar Pro bends one, and we strum brushes and pick strokes where
  its export strikes the chord at once; we also send no program change on the drum
  channel.
- The check found a playback bug: Guitar Pro 7 stores a drum note as an articulation
  number, and 44 of them (half-open hi-hat 92, ride edge 93, chokes, cowbell and conga
  variants, ...) are not General MIDI sounds. They played as the wrong sound or nothing;
  `gscore-play/src/drums.rs` maps them as Guitar Pro's drum kit does, for main notes and
  flams. GP6 drum notes are not read at all yet (`docs/gaps.md`).
- MIDI export wrote only the tracks that were audible: a muted track, or every track but
  the soloed one, was missing from the file. It now writes every track.
- A brush or arpeggio that ends on the beat did not land on it when its notes were shorter
  than the spread (the onsets were clamped to the note length), nor on the first beat of
  the song (no room before it: the spread was cut at tick 0 and the strings landed after
  the beat). Starting earlier only lengthens a note, so nothing is clamped now, and with no
  room before the beat the spread shrinks to what there is.
- The tuner shows the tone as a sine wave instead of the headstock and tuning fork:
  denser for higher notes, in the accent color and moving while it sounds, gray at rest,
  fading out at both ends. The open-string buttons show which one is chosen; Space no
  longer toggles the tone a second time when a button has focus; Play opens the audio
  device again after it failed instead of keeping the broken one.

## 2026-11-05 — Instrument symbols redrawn

- All fifteen symbols are redrawn as flat one-color silhouettes in one shape language:
  the guitars, bass, ukulele and banjo lie on the same diagonal (head up to the right,
  scaled to the box's diagonal), each with one distinguishing feature: horns and a solid
  body (electric), an outline with a soundhole (acoustic), a longer neck and four pegs
  (bass), a small outline (ukulele), a round rim with a bridge (banjo). Drums are a
  snare with crossed sticks; piano a keyboard; organ pipes with tapered feet; synth a
  panel with knobs over keys; trumpet, saxophone, flute, a microphone, a violin with its
  bow, and two beamed eighths for "other".
- A `Pen` in `instrument.rs` draws in the symbol's own turned coordinates, so the shapes
  are written once and stay crisp from 18 px up. The new `instrument_symbols` snapshot
  shows every symbol at 18, 24 and 64 px on light and dark.
- Derived symbols: GM programs 24 and 25 (nylon and steel string) and instrument names
  with "acoustic", "nylon" or "steel" now get the acoustic guitar; 26-31 stay electric.

## 2026-11-05 — Dynamics clear the notes they span; CI snapshot tolerance

- A dynamic under low notes ran into them: it only avoided the lowest head of its own
  column, while a mark like `fff` spans the neighbouring notes and their accidentals,
  and where the fixed gap above the tab ran out it was pulled back up into the notes.
  Now each column knows its lowest ink (`MeasureLayout::column_depth`: notehead, accent
  or staccato below it, accidental, a stem pointing down), a dynamic goes below the
  deepest column its glyph spans, and the gap between notation and tab grows in a system
  that needs it (for its dynamics, or for notes hanging lower than the gap allows) instead
  of being the same everywhere. Other systems keep the usual gap.
- Test: alternating `f`/`fff` under low eighths with accidentals; no dynamic's box
  touches any other glyph, and every one stays above the tab. Golden SVGs: the
  eight-string example gets one space more above its tab, three dynamics of
  `multi_staff` move a fraction of a space lower.
- CI: GitHub's software renderer failed every app snapshot by 1-3 antialiased pixels;
  `kittest.toml` now allows 10 (a real change fails hundreds).

## 2026-11-05 — A long track name no longer widens the track panel

- After renaming a track to a long name the track panel grew: the name label was
  shortened to all the width left, and the rename button after it stuck out by its own
  width, which an egui side panel answers by growing (987 to 1019 px in the test). The
  rename button now takes its place at the header's right edge first and the name is
  shortened to what remains; the in-place name field is sized to the room left, its
  margin included.
- Test: the track panel test checks that the full-width tuning button keeps its right
  edge while a name is edited and after a long name is entered.

## 2026-11-05 — Staff test file, slash notation, five views, metronome volume

- **Tuplets no longer change note values.** The dot and tuplet tiles changed every
  selected beat to the palette's value, so taking a triplet off a previously eighth note
  left a quarter. They now keep each beat's written value and change only its dots or
  tuplet; a tab-only staff repeats the tuplet numbers (3, 5, 6, 7) it used to hide.
- **Legato slides** draw only their slur and "sl."; the shift-slide's straight line no
  longer crosses it. Golden SVGs updated.
- **Slash notation** is a third per-track staff (GP7 `PartConfiguration` bit 2, saved and
  loaded): rhythm slashes with stems, beams, rests and tuplets, combinable with notation
  and tab. The track panel has three icon switches and always leaves one on.
- **Five score views** (View menu, saved in settings, old `page_view` read as either page
  vertical or screen vertical): page vertical, page horizontal, page grid, screen vertical
  and screen horizontal (the score is laid out on one line and scrolls right).
- **Metronome volume** is a knob in the mixer view only; it scales the click velocities
  (0 is silent) and is saved in the settings. The grid view has no knob.
- **The edit palette** stays on the cursor and selection from when playback started,
  instead of following the playing cursor.
- **`testdata/basic/staff.gp`** now drives tests for clef changes (treble, bass, alto,
  tenor), free time (parenthesized signature and "Free time"), simile marks (simple and
  both halves of a double), octave signs (8va/8vb/15ma/15mb), chord diagrams (name and
  shape), repeats, alternative endings, key changes and time signatures. Clefs, ottava and
  simile marks are written back; chord diagrams are read and drawn but not yet written.
- Tests: `cargo test --workspace`, clippy `-D warnings`, `cargo xtask layers`; the app
  snapshots were regenerated for the three staff icons.

## 2026-11-05 — Clef and free-time editing; slash and playback-view fixes

- The Staff section of the edit palette gained **Clef** and **Free time** tiles. The clef
  dialog chooses treble, bass, alto or tenor for one track's bar; free time turns the
  metronome off for the bar and writes its signature in parentheses. Both are ordinary
  commands (`set_clef`, `set_free_time`) with undo, parse lines, panic-hunt coverage and a
  UI test.
- Slash notation alone now draws a start line as tall as its five-line staff (it borrowed
  the tab staff's six-string height), and a slash staff's clef is included in the prefix
  even beside a tab staff, so a repeat sign on the first bar no longer runs into it. The
  rhythm slashes are thicker and their stems leave the slash at its end.
- Playing in a side-by-side page view now scrolls to the whole page; the screen views
  scroll just enough to show the playing column. Only the printed vertical page view still
  turns over line by line, so the page or screen no longer slides partly out of view when
  the music wraps.

## 2026-11-05 — Bar-repetition tiles; free time as a switch

- The Staff palette has **Bar repeat** and **Double bar repeat** icons. The first toggles a
  one-bar (simple) simile mark; the second sets the two halves of a two-bar repetition on
  the current and next bar as one undoable batch, and clears the pair again when clicked.
  Backed by `set_simile_mark` (parse, panic-hunt and model/UI tests).
- Free time is now a one-click switch tile with a dotted-line icon instead of a dialog; the
  clef tile's glyph was shrunk to fit its tile.

## 2026-11-05 — Palette icons, bar repeats, slash staff and mixer review

- **Palette icons fit their tiles**: a test paints every tile face (staff, note input,
  effects, dynamics, tuplets, staff switches) and fails when ink reaches the tile's edge;
  a snapshot (`palette_faces`) shows them all. Music glyphs are centered on their ink, so
  the slanted *f*, *ff* and *fff* sit in the middle like the other dynamics.
- **Staff palette**: clef, key, time signature and tempo come first; beat text sits next to
  the section tile. The double barline, the bar repeats and free time are on/off switches
  without the dialog corner (the barline dialog is gone); free time shows a dashed barline.
- **Bar repeats** use Bravura's signs as Guitar Pro prints them: a one-bar sign in the middle
  of its bar, a two-bar sign once on the barline between its pair, the bars' own notes
  hidden. They **play** the bars they repeat (repeats of repeats followed), matching Guitar
  Pro's MIDI export of `staff.gp` (now part of the MIDI reference test). The tiles are only
  enabled where there are bars to repeat, and setting or clearing one never leaves half a
  pair behind.
- **Free time** bars end with a dashed barline, as in Guitar Pro.
- **Key changes** inside a line keep a small gap after the barline (the first flat touched
  an end-repeat's thick line).
- **Slash notation** is drawn as Guitar Pro does: the top staff, one line, no clef or key,
  stems up from the slash's upper end (down from the lower end in voice 2), hollow slashes
  for halves and wholes, a whole rest hanging from the line; one line joins it to the
  staves below at each system start. With slash notation alone, the time signature sits on
  its line. GP7's `PartConfiguration` bit 2 is read as the slash staff again: Guitar Pro's
  print of `staff.gp` (bit set, with notation and tab) shows all three staves.
- **Track panel**: the three staff switches are palette-style tiles (treble clef, TAB clef,
  rhythm slash) without the "Show" label; a chosen tile that cannot be switched off stays
  legible.
- **Rest tile**: a second click on rests it just made brings their notes back (undo)
  instead of doubling the rest's length.
- **Mixer**: the metronome strip has a fader and level field like the others and a
  metronome symbol; the master strip shows a small waveform. New `mixer_view` snapshot.
- **Side-by-side page views while playing**: a page taller than the window no longer leaves
  the playing line out of view after turning to the next page. A page that fits is still
  shown whole; a taller one is scrolled to with the playing line at the top, as the
  vertical view turns over.
- **Vertical screen view while playing** turns over like the printed page view: when the
  playing line leaves the view, it goes to the top instead of the view creeping down a
  line at a time.
- **Screen views** are paper from edge to edge (no page edges, shadow or grey canvas). The
  vertical screen fits the room between the panels exactly (it was a margin wider and
  scrolled sideways), and the space around the score grew from 24 to 32 points so the
  panels' shadows stay clear of it. New `screen_view` snapshot.
- **Horizontal screen view while playing** turns over a screen at a time: once the playing
  column leaves the view, it goes to the left edge (with a little room before it) instead
  of the view creeping along bar by bar.
- **Loop selection** is enabled by a selection made in the score too (it loops the bars the
  selection spans), not only by bars selected in the grid; while disabled, its tooltip
  says why.
- **Metronome meter**: the mixer's metronome strip shows the clicks as they play, during the
  count-in and with the metronome on. The count-in follows the metronome volume and clicks
  whether or not the metronome is on.
- **Track panel**: a "Sound" section, a placeholder for now ("Coming soon!").
- **Selection while playing**: a selection is not drawn during playback (it could cover the
  playing note); it stays selected, so a loop still plays it, and shows again on pause or
  stop.
- **Count-in** rework: the count-in bar and the song are one sequence (`gscore_play::lead_in`),
  so the song follows the last click exactly and the playing cursor starts with the music
  (before, the song was started when a frame noticed the clicks had ended, a little late,
  and the cursor caught up). An interrupted count-in starts again from its first click at
  the cursor's new place instead of finishing the old bar, and a click on the score or the
  grid while playing counts in again there when the count-in is on.
- **Tuner tone**: low notes get overtones (up to about 2.4 kHz, at most twelve partials
  falling off as 1/k^1.3) at the loudness of the old sine, so a low E or a bass's B can be
  heard and tuned to; high notes stay nearly pure.
- **Metronome sound**: the clicks are General MIDI's Metronome Click and Bell (keys 33 and
  34) instead of the wood blocks, and the built-in synthesizer plays a click of its own for
  them (two damped partials like a wood block, the accent higher and longer), whatever the
  SoundFont has there. The wood blocks were average in FluidR3 and nearly silent in the
  bundled GeneralUser GS; the new click is well above the guitars. MIDI output plays the
  external synthesizer's own metronome sounds.
- **Metronome settings tab** (Settings › Metronome): click volume (the same as the mixer's
  metronome fader), the click sound (wood block, electronic beep or cowbell, each with a
  Listen button), the count-in switch, its length (1 to 4 bars) and whether a looped
  selection is counted in again each time it starts over. All are saved in the settings.
  The sound reaches the synthesizer as controller 3 on the percussion channel (undefined in
  General MIDI), so the desktop and browser synthesizers both follow it.
- **Looping a note selection** starts at the first bar of the loop (after the count-in, if
  on), like every later pass, instead of at the first selected note.
- **Free time over several bars** is marked once: "Free time" and the parenthesized time
  signature on the run's first bar only (each bar keeps its dashed barline), and no time
  signature after the run, as Guitar Pro prints it.
- **GP7 tracks with two staves** no longer shift the tracks after them: a master bar lists
  one bar per staff, and every track now reads its first staff's bar. A synth's
  second staff pushed each later track onto its neighbour's bars, so one vocal
  track showed the next one's part (and a bass clef). A second staff itself is not read yet,
  and pitched tracks without strings still lack notation (`docs/gaps.md` #2).

## 2026-11-06 — v0.1.0 released; AGENTS.md and gaps tidied; M22 is next

- v0.1.0 is tagged (maintainer). AGENTS.md section 9 now lists the finished milestones in one
  line each, M22 as the current milestone (maintainer: playback sequence first, then all
  sounds at full quality), what is still open from M18-M21, and a backlog with the points
  found since (pitched tracks without strings, second staves, lyrics, beat-text
  collisions). The sound plan (section 8) marks stages 1-2 done and stage 3 set aside;
  decided questions moved to a "Decided" list; a branch rule joined the working
  agreements (feature branches only, check the branch before each commit, the maintainer
  merges).
- `docs/gaps.md` rewritten as a short list of current shortfalls (17 items in five
  groups); the history of each item stays in this devlog. CLAUDE.md's branch note
  updated.
- Documents reviewed against the code: AGENTS.md section 5 (directory tree with
  `gscore-version`, `gscore-worklet`, `web/`, `packaging/`, layer notes, the browser build
  as a fact) and section 6 (`cargo xtask ci` as the definition of done; the `corpus`
  feature never existed, so corpus checks are by hand until `cargo xtask corpus` is built,
  now in the backlog; app snapshots and golden-update variables); `docs/architecture.md`
  rewritten (a layer table, model, layout with pages and PDF, editing, playback, session,
  app and CLI as they are now); `docs/development.md` workspace list; `docs/usage.md`
  metronome, count-in and loop; `docs/parity.md` playback row and milestones;
  `docs/guitarpro.md` changes 40 (slash bit) and 41 (bars per staff);
  `docs/milestones/m22-design-guitar-modelling.md` status and the maintainer's M22 decisions.

## 2026-11-06 — M18 finished (speed, WAV, directions, fermatas); lyrics, fingerings and chord diagrams

- **Playback directions**: `playback_order` follows D.C., D.S., coda, double coda and fine
  after unrolling repeats. Each jump happens once, `to coda` only after an "al coda"
  return, and Fine only when the return asks for it. `Song::direction` exposes the sign.
- **Fermatas** hold the end of their measure in real time without moving a tick: a
  `TempoMap` pause (carried through the browser's wire format) keeps note ticks and MIDI
  export unchanged. Very short to very long hold 1/4 to 3 quarter notes.
- **Speed**: the transport has a 50-120 % dropdown (also a slider in Settings › Practice).
  A speed trainer raises it by a chosen step every N loop passes up to 100, 110 or 120 %;
  both are stored in the settings. Previous/next bar during a count-in now starts a new
  count-in at the new bar instead of stopping.
- **WAV export**: `gscore-audio::write_wav` renders offline with the SoundFont (16-bit
  stereo, 44.1 kHz, two-second tail), `File › Export › Audio (WAV)` writes it in the
  background, and `gscore-cli wav` does the same without the GUI.
- **Lyrics**: five lines, parsed into syllables (`[...]` hidden, `+` joining), placed on
  the beats and drawn under the lowest staff. GP3-5 keep them per measure; GP6/GP7 keep a
  syllable on each beat, and the model writes both. A Staff-palette "Lyrics…" dialog edits
  one line (start measure and text) with undo.
- **Chord diagrams**: a "Ch" tile opens a dialog for the name, base fret and a fret (or x)
  per string; the diagram is drawn above the beat, edited and removed with undo. GP7
  export now writes the `DiagramCollection` and each beat's `<Chord>` instead of dropping
  them.
- **Fingerings** were already read, drawn and editable from the technique tiles; a test
  now covers them along with the new dialogs.
- Tests: directions and their one-shot jumps, fermata time in timeline/sequence (ticks
  unchanged), speed/trainer unit tests, WAV header/rendering, lyric distribution and GP7
  round trip, chord grid validation and GP7 round trip, app dialogs. Snapshots updated for
  the two new palette tiles.
- Open: directions are not drawn in the score yet (`docs/gaps.md` #11); lyric editing is
  line-based, not per syllable; WAV export has no progress or cancel.

## 2026-11-06 — The build version follows git tags

- Tagging `v0.1.1` changed nothing in a local build: `gscore-version` only knew the
  release workflow's `GSCORE_VERSION` and otherwise printed `<crate version>-dev+<sha>`.
  Worse, the crate version was `0.1.0` in every crate's own `Cargo.toml`, so the root
  `[workspace.package] version` was never used. All crates (and xtask) now inherit it with
  `version.workspace = true`, and it is `0.1.1`.
- The version is now `GSCORE_VERSION` if set, else `git describe --tags --match 'v[0-9]*'`
  (`v0.1.1` on the tagged commit, `v0.1.1-3-g1a2b3c4` after it), else
  `<crate version>-dev+<sha>` (no git, or a shallow CI clone without tags). The order lives
  in `src/choose.rs`, shared by `build.rs` (`#[path]`) and unit tests in `lib.rs`. The
  build script also watches `refs/tags`, so a new tag triggers a rebuild of the version.
- The crash report printed `CARGO_PKG_VERSION` of `gscore-session`; it now uses
  `gscore_version::VERSION` like the CLI and Help › About.
- Open: no `--dirty` marker, since the build script does not rerun on working-tree edits
  and the marker would go stale.

## 2026-11-06 — M22 step 0: the performance, and MIDI derived from it

- First, golden files lock what playback sends (`crates/gscore-play/tests/test_golden.rs`,
  `GSCORE_UPDATE_GOLDEN=1` to regenerate): every testdata song in GP7, GPX and GP5, an
  excerpt of every beat, the metronome with count-in and lead-in, 16 small songs with one
  effect each and a crowded-channel song. Only the repository's own files: songs of other
  bands are under copyright and stay out (maintainer, 2026-11-06).
- `gscore_play::Performance` is the engine-neutral form: tracks (sound, instrument kind,
  open-string pitches with the capo) and notes (string, fret, key, velocity, start, end,
  onset, `Attack`, stroke direction, palm mute, dead, harmonic, let ring, damped, grace,
  fade, `PitchShape`). The builder (`build::collect`) no longer touches MIDI channels; the
  new `midi` module allocates them, borrows channels for moving, damped and fading notes
  as before, and emits the events. All goldens are unchanged.
- Trills are a picked note followed by legato fret changes, hammer-ons and legato are
  legato attacks, left-hand taps their own attack, slaps and pops theirs, a pick slide's
  steps are scrapes. A natural harmonic keeps its harmonic pitch as the key.
- `PitchShape` is public with `cents_at(offset)` and `reach_cents()`; the MIDI path still
  samples it exactly as before.
- `Sequence` carries `performance: Arc<Performance>` (empty for a count-in), moved with
  the events by `lead_in` and the excerpt. The worklet's wire format is now `GSQ3` and
  carries the tracks and notes after the events (checked caps, damaged input is an error).
- Tests: strings and frets, attacks, trill frets, technique flags, bend and vibrato in
  cents, note-ons match the performance's notes, excerpt and lead-in timing, wire round
  trip of three testdata songs.
- Open: the velocities still contain the MIDI path's technique shading; palm-muted and
  dead notes are shortened in the performance as the SoundFont path needs them.

## 2026-11-06 — M22 step 1: the modelled strings, first version

- New crate `gscore-guitar` (see `docs/milestones/m22-design-guitar-modelling.md`, "The string engine"):
  `StringVoice`, a digital waveguide in tune within 2 cents everywhere, with pluck,
  legato, bend, palm mute, dead notes, release and damping; presets nylon, steel,
  electric, bass. Tests: tuning over the range and at three sample rates, decays, palm
  mute and dead notes, a bend and a hammer-on reaching their pitch (the hammer-on keeping
  the string's energy), determinism, a parameter hunt (NaN and infinities in every input),
  and no allocation while playing (`stats_alloc`, a dev-dependency only; maintainer OK).
- `PerformanceTrack::engine` (`SoundFont` or `Modelled(StringKind)`),
  `Performance::model_guitars`, `Sequence::with_modelled_guitars`, and
  `Performance::by_start` (built off the audio thread). Both on the wire.
- `SynthEngine` plays modelled tracks with a pool of 16 x 8 voices; their MIDI note-ons
  and bends do not reach the SoundFont (note-offs do, so switching while playing leaves no
  stuck note). Stop, pause, seek and load silence the strings.
- Listening: Settings › Audio I/O "Modelled guitars and basses (experimental)" (playback,
  palette previews, WAV export), `gscore-cli play/wav --modelled`. On the testdata songs
  the strings come out about as loud as FluidR3 (RMS), with higher pick peaks, no clipping.
- Maintainer's requests: a sample rate setting (automatic or 44.1/48/88.2/96 kHz, falling back
  to the device's with a notice; WAV export follows it) and an audio CPU meter at the
  bottom right of the status bar (the callback's render time over the buffer time): a
  small green bar filling from the bottom (red from 90 %), named and given in percent on
  hover.
- `cargo xtask bench`: one second of 16 tracks x 6 ringing strings in 57 ms (budget 250).
- Open: the maintainer's listening check; amp and cabinet next (step 2); the browser shows no
  CPU meter (the worklet has no clock to measure with).

## 2026-11-06 — Less synthetic strings, and knobs to dial them in

- The maintainer heard the low notes as "a synthesizer with slight distortion". Causes: a
  fixed loss filter lets a low string's highs ring about four times longer (it goes round
  its loop less often); the pluck was a rectangular pulse (a pulse-wave synth's
  spectrum); nothing coloured the raw string. Now the loss filter is designed from two
  decay times (fundamental and 2 kHz, "brilliance"), the pluck blends pulse and triangle
  ("roundness") rounded in Hz by hardness, and each string has a resonant tone lowpass.
  Test: a harmonic at 1.98 kHz fades at the same rate on E2 and E4.
- String sound dialog, opened from the track panel's Sound section (which shows the
  modelled strings' switch and the track's kind of string): strike, string and tone
  knobs per kind, explained on hover, heard live (also while playing), kept in the
  settings, sent to every new synthesizer, used by WAV export (`AudioExport`). Listen
  plays a phrase built as a `Performance`; Preset restores the built-in values.
- Levels against FluidR3 on the testdata songs: RMS a little above, peaks close, no
  clipping.
- Open: the browser build does not take the knobs yet (the worklet has no message for
  them); the mixer colours the maintainer asked for go to another model.

## 2026-11-06 — The sound chain: cabinet, body and room impulse responses, reverb

- Maintainer's request: an impulse response loader for the acoustic guitar and a way to chain
  effects, shown as a pedal board (six boxes in a fixed row, cables between them, the
  strings first and fixed). Also asked: a cab block is an IR loader (yes: one block,
  "Cabinet / body", with low and high cut); a reverb from a room's impulse response
  (yes: the "Room" block, a stereo convolution reverb) next to the computed one.
- `gscore-guitar`: FFT, staged partitioned convolver, WAV impulse responses, Freeverb,
  `ChainSpec` / `PreparedChain` / `Chain` with `BlockSettings`. Tests: convolution equals
  direct convolution over every stage, WAV formats and damaged files, a unit response, a
  stereo room whose tail stops, everything finite, no allocation while running.
- `gscore-audio`: `ChainSet` (an instance per track of a kind), `SynthPlayer::set_chain`
  prepared on the synth thread, `set_chain_settings` straight to the callback, chains in
  WAV export. Test: a room rings on after a palm-muted note.
- App: the Sound chain window, IR file dialog, chains in the settings, the track panel's
  button opens the chain (its first box the String sound dialog). Snapshots of both
  windows.
- Details and costs in `docs/milestones/m22-design-guitar-modelling.md`, "The effect chain".

## 2026-11-06 — Less synth bass, presets, and choosing what plays a track

- The maintainer dialed in a Steel sound (now the built-in Steel preset) and still heard a
  synth-bass character; roundness made it worse. Measured on low E: the fundamental was
  the loudest partial throughout (harmonic 4 down 12-14 dB), a nearly sine bottom, where
  a real steel string's harmonics 2-4 are louder than its fundamental, and a real tone
  moves (two directions of vibration). Now: a second loop per string (second vibration,
  detune), the output blended with the force on the bridge (bridge), and a low cut.
  Harmonics 2-4 gain 4-5 dB against the fundamental at bridge 0.6; the Steel preset uses
  0.85 and a 110 Hz low cut.
- String sound window: Played by (SoundFont or any kind of string, default from the
  preset), named presets per kind in the settings, the four new knobs, two columns.
  The Sound chain window lost its kind buttons and follows its track. The track panel's
  Sound section only shows what plays the track and opens the chain.
- Open: a track's own choice of player is kept with the open document by track index,
  not in the file (maintainer to decide how to store it); after moving tracks it can point at
  the wrong one.

## 2026-11-06 — Long rooms without stutter; the reverb's cuts

- The maintainer's test IRs (Voxengo, 39 stereo 44.1 kHz files of 0.02-8 s; license allows use,
  not redistribution, so they stay out of the repository) stuttered. The average load was
  low (1.3 % of a core for a 4 s hall) but the long-tail stage did a whole frame in one
  sample: 1.3-1.6 ms inside one 64-sample block. The large stages now spread their work
  over an extra block (`Fft::advance`, resumable); worst block 0.13 ms, average about 3 %.
- The computed reverb got a low cut and a high cut on its sound (the room block had them).
- Asked whether Guitar Pro files can carry our own data (a track's player): a GP7 file is
  a ZIP (`Content/score.gpif`, `BinaryStylesheet`, `PartConfiguration`,
  `LayoutConfiguration`, `Preferences.json`, `VERSION`); an extra entry of ours would be
  read back by GuitarScore and most likely ignored by Guitar Pro, but probably dropped
  when Guitar Pro saves the file again. Untested against Guitar Pro itself. GP3-5 and GPX
  have no such room. Waiting for the maintainer's decision.

## 2026-11-06 — Mixer: mute in red, solo in amber, silent tracks recede

- Mute ("M") is red and solo ("S") amber, in the song grid's track column, the master row
  and the mixer strips: an ordinary button at rest (no color of its own, as the maintainer
  asked), the whole button filled while engaged (white ink on red, near-black on amber,
  since white on amber is hard to read). `style::Tokens` gained `mute` and `solo`, so the
  two states can never be confused with each other or with the blue accent.
- `TrackRow::audible`: a track is heard when it is not muted and, if anything is soloed, is
  itself soloed. Silent tracks recede everywhere: the grid's measure squares and the
  track's color swatch, name and instrument icon are darkened (`mixer::sounding_color`,
  ×0.38), and the mixer strip's name and color band likewise; the master strip dims while
  every track is muted.
- Snapshot tests: `mixer_mute_solo` and `grid_mute_solo` (one track muted, another soloed,
  with the rest silenced by the solo) beside the updated `mixer_view`. All other snapshot
  diffs are only the tinted M/S buttons in the grid and mixer.
- Open: the page's staves of silent tracks are not dimmed. `gscore-layout` has no opacity
  or "silent" color token, so that needs a design decision (per-op alpha or a parallel
  token set) and would touch every golden.

## 2026-11-06 — The Room block's Length knob

- `BlockKind::Room` now carries the length (`BlockKind::room(response, length)`), and
  `ChainSpec::prepare` really stretches the response there: the factor is clamped to
  0.5-4 and 1 plays the recording as it is; if lengthening ever failed, the recording
  plays unchanged rather than the place going silent. It lives in the block, not in
  `RoomKnobs`, because it changes the response (new spectra, new buffers), not a value the
  audio thread can take at once.
- Sound chain window: the Room block's first knob is *Length* (×0.5 to ×4, log), the
  recording's own at 1.00×. Because a new response has to be prepared, the room is built
  again when the knob is let go (a click or an arrow key applies at once) instead of on
  every step of a drag: `BlockSetting::same_structure` leaves the length out, and the
  window calls the new `Playback::rebuild_chain`. The prepared value and the stored one
  therefore only differ while the knob is being dragged.
- Kept in the settings (`BlockSetting::length`, 1.0 for older files; `room_length()` fits
  whatever a hand-edited file holds), used by playback and by WAV export, which share
  `chain_spec`.
- Tests: a guitar-chain test that a ×3 room still rings where the recording has died away
  and that a ×0.5 one dies sooner; the spec carries the length; older settings read as
  1.0; the window's snapshot `sound_chain_room` with the knob at the top, and a drag that
  stores the new length.
- Open: the length is applied per kind of string (all its tracks), like every other chain
  setting; the computed Reverb has its own size instead.

## 2026-11-06 — A reverb bus in the mixer; the engine is chosen in the chain window

- The mixer has a **Reverb** strip between the tracks and the master: a computed reverb that
  every modelled track sends into, its own level (a fader with dB, stored in the settings)
  and a mute. The **send** is the track's own Reverb knob (MIDI CC 91), now heard on the
  modelled strings too: post-fader, post-pan, summed mono, the room making it stereo again.
  The bus runs all wet (its reverb's mix is 1), so the sends alone decide how much each
  track gives it and nothing is counted twice. The SoundFont keeps its own reverb (its CCs
  go to rustysynth), so the bus is the modelled tracks'.
- Per track, the chain already had its own instance, so a track's reverb amount is now its
  own while the room's sound is still shared by the kind of string.
- Engine: `Guitars` keeps the bus chain, the sends and its level/mute, runs it after the
  tracks (it rings on after the sends stop, and a muted bus keeps its tail running);
  `SynthEngine::set_reverb_bus` / `set_reverb_bus_settings`; the player prepares it on the
  synth's thread like a chain and re-sends it with a new player; WAV export renders it too
  (`ReverbBusChoice`).
- Tests: a palm-muted note whose track sends 120 into the bus rings on after the strings
  are silent, a lower level is quieter and a muted bus gives nothing back; the mixer test
  turns the fader down and mutes the bus; snapshots of the mixer with the new strip.
- Also in this change: the track panel's **Preset** (the synth program) moved to its Sound
  section, with a small **stomp box** beside it that opens the Sound chain; the **Played
  by** row is gone. The chain window's first box chooses the engine (MIDI synth or modelled
  strings of a kind) and opens the strings' sound, and a chain preset keeps that choice
  (`ChainPreset::engine`), so choosing a preset switches the engine too. The String sound
  window keeps only the knobs.

## 2026-11-06 — The track panel no longer grows by itself

- The Sound section's preset combo took its width from the panel's own width minus a fixed
  amount, and the stomp box beside it then needed a few pixels more, so the resizable panel
  grew a little on every repaint (each mouse move). The width is now reserved for the icon
  and capped (90-260 px), so the row fits what it is given. Test: twenty mouse moves leave
  the panel's first label where it was, in both directions.

## 2026-11-06 — The reverb bus opens its own window, with a computed or a recorded room

- The bus strip's **Edit…** button opens the bus's window: **Computed** reverb, **Room
  (impulse response)** (a WAV, with *Load WAV…*) or **None**, with the block's knobs. The
  three knobs that used to sit on the strip are in the window now (a recorded room has its
  own set), and the strip keeps the level, the mute and the way in.
- `ReverbBus` holds a `BlockSetting` instead of three loose values; it is sanitized to a
  reverb, a room or nothing (a cabinet is not a reverb) and its mix is always 1, because the
  bus runs all wet - the tracks' Reverb knobs are the sends, its fader the return.
- The bus is prepared again when the kind of reverb or the file changes (the player
  remembers what the running bus was built from); knobs, level and mute go straight to it.
- Tests: the window's choices turn the bus off and back on, its knobs are there and it has
  no Mix; the settings' sanitizing; a snapshot of the window.

## 2026-11-06 — The sound chain window says the preset, not the track; the track panel cannot cover the window

- The window's title is **"Sound chain — Preset: …"** (a saved preset, Built-in or Changed); the
  track name and the explanatory line are gone, so the board follows the title directly, and
  the preset list with Save as… came down to the bottom, above Listen/Close.
- The first box is what plays the track: **MIDI** (with the synth's preset) or **Strings**.
  The engine options are two now, **MIDI synth** and **PM Synthesis**; the kind of string
  moved to the String sound window, which a click on the Strings box opens (the extra button
  is gone). The two boxes' names are also their accessibility labels ("Block 0: MIDI").
- The track panel (and the edit palette) can no longer take the window over: the width is
  clamped so the score and the other panel keep their room, a stored or hand-edited size is
  fitted (non-finite ones mean "not chosen"), and **View › Reset panel sizes** puts them back
  without editing the settings file. This is the way out of a window covered by a panel a
  saved size had grown. Tests: 5000 px, infinity and NaN stored widths leave both panels in
  their halves.

## 2026-11-06 — Every preset in the dropdown; the bus shows what reaches it

- The chain preset list is no longer filtered by the kind of string: every preset is shown
  (by name), and choosing one loads its own kind - the sound and the chain go to that kind,
  and a preset saved with a modelled engine switches the track to it too (so a nylon preset
  on an electric track comes back as nylon).
- The bus strip's meter shows the loudest send into it through its own level (an estimate
  from the tracks' activity and their Reverb knobs, like the tracks' meters), and the bus
  window says who feeds it: tracks played by PM synthesis; SoundFont tracks keep the synth's
  own reverb.

## 2026-11-06 — The strings' sound lives in the chain window; knobs instead of sliders

- The separate String sound window is gone. Selecting the first box on the board shows, in
  the same window: what plays the track (MIDI synth or PM Synthesis), the kind of string
  (when modelled) and its sound - strike, string and tone - as round knobs with their value
  under them and the explanation on hover (drag sideways, double-click for the default;
  frequencies turn logarithmically).
- The chain blocks' knobs (size, damping, width, mix, gain, cuts, a room's length) are round
  knobs too, in one row under the block, in the chain window and in the reverb bus window.
- The window's title names the track's instrument preset ("Sound chain — Preset: Jazz
  Electric Gtr", the one the track panel's Preset shows); the saved chain presets are the
  list at the bottom.
- A tall window no longer starts over the toolbar (dialogs keep 80 px below the top edge).

## 2026-11-06 — Typed knob values, a block's own menu, and presets that land where you look

- Clicking a knob's value under it opens a small field: type a number (comma or point),
  Enter or leaving the field takes it (clamped to the knob's range), Escape cancels. A knob
  also takes the arrow keys (a hundredth of its range a step) once clicked.
- A chain block's menu moved to the block: right-click offers Bypass (or Hear it again) and
  Remove; the editor no longer has a Remove button, it says so.
- The engine buttons read "MIDI synth" and "PM Synthesis" (no "(preset)" suffix).
- Choosing a saved chain preset now lands on the kind the window shows, unless the preset
  names a modelled engine (then it brings its kind) - so selecting a preset always moves the
  knobs in front of the user, even when it was saved on another kind of string.
- Tests: a preset saved on an electric track, chosen after the track's instrument was
  changed to a steel string, loads onto the steel chain; typing into a knob's value; the
  block menu's Remove.

## 2026-11-06 — A preset brings its kind of string with it

- Choosing a saved chain preset now switches the track to the kind of string the preset was
  made for (its sound and chain are that kind's), so a "Natural Steel 1" preset turns an
  electric track into steel strings - the model itself changes, not just values on whatever
  kind was showing. A preset saved on the SoundFont keeps the track on the SoundFont (it has
  no modelled sound to switch to); an older preset, from before the engine was part of one,
  was made for modelled strings and brings them (its kind).
- "Built-in" keeps whatever plays the track and resets the sound and chain of the kind on
  screen.
- Test: a steel preset with a reverb block, dialed in on an electric track, comes back as
  steel strings with the block after choosing it.

## 2026-11-06 — A chain block's box and editor, tidied

- The editor no longer repeats the bypass as a checkbox (the mute under the block does it,
  and its menu offers it too) and drops the "right-click to remove" hint; it shows just the
  block's name and its knobs.
- A cabinet or body block reads "Cab" on the board - "Cabinet / body" was cut off at the
  box's width; the menu that offers it keeps the full name.

## 2026-11-06 — Saving over a preset, deleting it, and a box that never overflows

- A preset being worked on is remembered (not just recognised by its values): move its knobs
  and the list says "«name» *", with a **Save** button that overwrites it and a **Delete**
  button for it - no "Save as…" with the same name again. "Save as…" stays for a new name,
  and the old "Delete…" menu went: select a preset, then Delete.
- The chain window's box text is cut to the box (an impulse response's file name used to
  spill over the neighbouring box): 13 characters for the title, 12 for the file's name,
  smaller detail text, clipped to the box.

## 2026-11-06 — Loop works without a selection: the song repeats

- The Loop button in the transport is always usable in a song now. With nothing (or only a
  single beat's cursor) selected it turns looping on and plays the whole song again from its
  start at the end; with bars or beats selected it loops those bars, as before. The "select
  bars first" disabled hint and the rule that dropped looping when the selection went away
  are gone (a song without measures keeps it off).
- Tests: Loop turns on and off with no selection and with a single beat selected; the score
  selection test now expects the button to be usable without one.

## 2026-11-06 — An Amp block in the sound chain

- New block **Amp** (first in the menu of an empty place), computed in `gscore-guitar::amp`:
  three voices (Clean, Crunch, Lead: one to three soft-clipping stages, lopsided like a
  tube), run 4× oversampled so hard distortion does not alias; Gain, Bass, Mid, Treble,
  Speaker (a built-in 4×12, blended out to 0 when a cabinet IR follows in a Cab block) and
  Level. The box shows "Amp" and the voice. Choosing a voice or turning a knob is heard at
  once (no rebuild). Saved in the settings as `voice` (`clean`/`crunch`/`lead`), `drive`,
  `bass`, `middle`, `treble`, `speaker`; Level is the block's `gain_db`.
- Calibrated on the modelled strings: their output is hot (a power chord peaks near 4), so
  the amp pads its input; Clean plays at the strings' level, the voices within about 3 dB.
- Knob types moved from `chain.rs` to `knobs.rs` (the file passed 500 lines).
- Tests: more gain more harmonics, clean stays clean, little aliasing at 3 kHz, voices about
  equally loud, silence stays silent, tone stack and speaker responses, a power chord through
  every voice and gain bounded, distortion squashes the attack, knobs while playing, no tail,
  no allocation; settings round trip; the playback chain gets the amp. Cost (ignored test):
  0.9 % of a core per track in release.

## 2026-11-06 — A new reverb, and a Drive pedal

- **Reverb** rebuilt (maintainer did not like the Freeverb copy): a feedback delay network after
  Geraint Luff's published design (Signalsmith Audio, MIT article; our own code, no
  dependency, so the browser build keeps working). Four diffusion stages for a dense onset,
  eight drifting delay lines fed back through a Householder matrix for the tail. New knobs
  Decay (0.3 to 30 s, exact), Pre-delay (0 to 250 ms) and Modulation (the tail's drift, the
  shimmer of a big hall); Size now reaches a cathedral; Damping shortens the highs' decay.
  Size and pre-delay glide while turned. The knobs sit in two rows: the room, then its
  output. Same block, so saved chains and the reverb bus keep working; reverbs saved before
  get the new knobs' defaults. A fresh reverb bus is a large hall (size 0.9, 5 s, 30 ms).
  1.3 % of a core per reverb (release).
- **Drive**: an overdrive pedal (mid-hump kind): only what lies above 720 Hz is clipped, the
  lows pass clean; Drive, Tone, Level. In front of the Lead amp with Drive low and Level up
  it tightens the low end (test).
- Oversampling shared by the amp and the drive (`gscore-guitar::oversample`).
- Tests: decay time within 35 %, dense after 100 ms in a cathedral, sides differ, long runs
  finite and dying, damping darkens, pre-delay waits, matrices keep energy, about as loud at
  every size and decay; drive: mids distort and lows stay clean, level, silence; drive into
  amp tightens the lows; no allocation with both; settings (old reverbs read); snapshots of
  the drive and the reverb's knobs.

## 2026-11-06 — Blocks dragged along the sound chain

- A block on the board can now be **dragged to another place** with the mouse: the block
  follows the pointer (painted on a tooltip layer, with its knobs' bypass state), the place
  it would land in is outlined in the accent, and the place it came from is drawn recessed.
  Dropping it moves it there and the places in between slide one place toward the old one
  (`rotate_left`/`rotate_right`, so the order the sound passes the blocks in follows the
  board). A drop on its own place, or anywhere off the board, changes nothing; Escape
  cancels (egui's drag payload). The knobs and the impulse response travel with the block.
  `set_string_chain` sees the new structure and prepares the chain again, so the moved order
  is heard at once.
- Empty places and the first box (what plays the track) are not draggable; the mute under
  each block and the context menu (bypass, remove) work as before.
- Tests: `move_block` both directions, knobs travel, no move for the same or an off-board
  place; an app test drags a block past another and back with the mouse
  (`drag_box` in `test_track_panel.rs`) and checks the chain in the playback; snapshot
  `sound_chain_dragging` of the frame while the block hangs at the mouse.

## 2026-11-06 — Each track has its own tone

- Maintainer's report: dialing in a 30: Distortion Guitar track, then a 29: Overdriven Guitar
  track, gave the first one the second's sound. The string sound and the chain were kept
  per kind of string (both are electric), not per track.
- Now each track has its own tone (the sound of its strings and its chain), changed for
  that track alone. A track without one plays its kind's default (the settings' values,
  so earlier dialed-in sounds become the default for new tracks). A tone belongs to the
  kind it was dialed in on; on other strings that kind's default plays.
- Engine (`gscore-audio`): a string model and a chain per track, by the song's track index
  (a beat excerpt or the Listen phrase keeps it, so they sound like their track); a new
  chain brings its own knob values (it used to take those kept for the chain it replaced).
  Playback sends only what differs per track. Export applies the tracks' engine choices and
  tones.
- Words: the chain window's saved presets are now **Tones** ("Tone", "Save as…", "Tone
  name"); its title names the track (the MIDI box shows the GM preset). Maintainer's decision
  on tones written down in `docs/milestones/m22-design-guitar-modelling.md` (Tones).
- Not yet: tones are not saved with the song, and do not follow a moved or deleted track
  (as the engine choice does not); both come with keeping tones in the song and the GP7
  file.
- Tests: two tracks of one kind keep their own sound and chain (engine), a beat excerpt
  plays with its track's tone, export resolves own tones and kinds, and the maintainer's steps in
  the app (two electric tracks dialed in one after the other).

## 2026-11-06 — No more stutter while a long reverb dies away

- Maintainer: stopping with a long reverb tail took 100 % CPU and stuttered. The reverb itself
  costs the same through its whole tail (1.2 %); the drive and amp before it did not: a
  long tail keeps the chain running on the silence after the strings stop, and their
  filters decayed into denormal numbers (below 1e-38), which the processor handles up to a
  hundred times slower. Measured: half a core per track for a drive, an amp and a 20 s
  reverb, from the first second after the notes.
- Every filter in `gscore-guitar` (biquads, one-poles, allpasses, DC blockers, the reverb's
  damping shelf) now sets outputs below 1e-20 (400 dB down) to exactly zero: 2.4 % through
  the tail.
- Tests: after a note and a second of silence, a drive and an amp put out exact zeros
  (failed before: 2.6e-30); ignored timing tests for the tail with and without blocks in
  front, and for the whole engine after Stop.

## 2026-11-06 — The electric guitar gets a pickup

- Maintainer: the electric string lacked realism, the pick attack and the mid-range overtones.
  First the pickup (the pick attack comes next): the string used to be heard as an
  acoustic one (its swing and its force on the bridge, then a lowpass).
- `gscore-guitar::pickup`: the pickup hears the string where it sits, a comb that follows
  the pitch (bends too). Single coil or humbucker (two spots side by side), its position
  as a share of the string from the bridge; the voice's resonant tone filter is the coil's
  resonance. Electric preset: humbucker at the bridge, 3 kHz, resonance 1.8.
- Window: a **Pickup** row in the strings' knobs (None, Single coil, Humbucker; Position;
  Bridge, Middle, Neck). Choosing a type sets Tone and Resonance to its coil's peak. The
  knob row that was called "Tone" is now **Output**, so it is not mistaken for the saved
  tones.
- Settings written before have no pickup in their sounds: each kind's preset decides (an
  electric gets the humbucker, steel, nylon and bass none).
- Cost: the strings benchmark (96 strings ringing) went from 244 to about 280 ms per second
  of audio on a busy machine, over its 250 ms budget; it was at the edge before. The
  zero-flush of the last change is no longer in the string loop's own filters (a string
  stops being computed once silent), which won some of it back.
- Tests: the neck pickup has no octave, the bridge pickup's mids against the fundamental,
  the humbucker's even comb, no pickup changes nothing, a plucked open A through bridge,
  middle and neck pickups (loudness, in tune), older settings, and the window's buttons.
  The amp tests now play fixed strings without a pickup, so they measure the amp alone.

## 2026-11-07 — A tone belongs to the track preset, kept on this machine

- Wanted: a tone changed for a program (say 27) is kept on this machine for that program;
  reopening the track, or another song using program 27, plays it; switching back to
  Built-in removes it.
- So a tone is the **preset's**, not the track's: `Settings::preset_tones` (by General MIDI
  program: the kind of string it was dialed in on, the string sound and the chain). The
  Sound chain window edits the shown track's preset; every track with that preset, in every
  song, plays it. **Built-in** in the tone row forgets it (the kind's default plays again).
  This also fixes the earlier report the other way round: 29 and 30 are different presets,
  so they keep different tones (two tracks of the *same* preset now share one, by design).
- The per-track tone map of 2026-11-06 (`Tab::track_tones`, `TrackTones`, `tone_of`) is
  gone; playback keeps `preset_tones` and resolves a track's tone from its program
  (`Playback::tone`, `preset_tone`, `preset_kind`, `set_preset_tone`). A preset's tone of
  another kind of string changes which strings its tracks play, so `with_engines` now
  derives the default kind per program from the preset tones
  (`Sequence::with_modelled_guitars_where`), the same answer the window shows.
- Saving a tone under a name (the library) and deleting it work as before; a library tone
  is *given* to a preset by choosing it, and "Save" writes the preset's current knobs back
  over that library tone.
- Tests: the settings round trip drops a broken tone (unknown kind, program past 127,
  a second tone for one program), a tone saved before pickups gets its kind's; the app's
  steps — dialing 27's pick position stores it for preset 27 (not for the kind) and leaves
  the bass's 33 alone, a 30 track gets its own and 27's stays, and Built-in removes the
  overwrite from the settings and the sound again.
- Still open: the maintainer's four tones are seeded into a settings file by hand (they name
  private impulse responses, so nothing ships); the tones are not in the song file, and
  the impulse responses they name are absolute paths.

## 2026-11-07 — Mixer, step 1: our own fork of RustySynth

- Maintainer's plan (decided 2026-11-07): a real mixer. Every track a strip (its source, the
  SoundFont or modelled strings, then its chain, fader and pan after the chain, the song's
  volume and pan automation moving our fader), post-fader sends to the reverb bus and to a
  compressor bus (a Comp send per track), the buses into the master, real meters. Chorus
  becomes a chain block, not a bus. Tracks sharing a MIDI channel get linked strips (one
  signal: shared meter, fader, pan, sends and chain; mute and solo stay per track), with an
  Unlink that moves one to a free channel. Later: a track can be played by a hardware
  synthesizer (MIDI out per track, held back by the audio latency).
- Step 1, the fork: RustySynth 1.3.8 (MIT, Nobuaki Tanaka) copied to `vendor/rustysynth`
  and used through `[patch.crates-io]`, outside the workspace (its lints are not ours).
  `SynthesizerSettings::split_channels` and `Synthesizer::render_channels` render each
  MIDI channel into its own stereo block (reverb and chorus off in that mode); `render`
  still plays their sum. Its two `unsafe` uses are gone: the sample data is read in 64 KB
  chunks and decoded little-endian. Changes listed in `vendor/rustysynth/FORK.md`, licence
  in `THIRD_PARTY.md`. The engine does not use the split yet (step 2).
- Checked: FluidR3_GM loads the same 74,098,056 samples (same checksum) in the same time
  (85-95 ms) as with the crates.io release.
- Tests (`gscore-audio/tests/test_split_channels.rs`): a channel's notes reach only its
  output (a pan reaches its side), the channels add up exactly to the unsplit synthesizer,
  also when rendered in uneven pieces; an ignored test times a large SoundFont.

## 2026-11-07 — Mixer, step 2: every track a strip in the engine

- `gscore-audio::mixer`: the synth engine renders each MIDI channel apart (the fork of
  step 1, its reverb and chorus off) and mixes every track of the sequence as a strip:
  its source (the channels it plays on, borrowed ones for bends included, or its modelled
  strings), its chain, then fader and pan, then a post-fader send to the reverb bus; bus
  and strips into the master. Chains and the reverb bus moved there from `guitars`, which
  now only renders each track's strings.
- Chains for SoundFont tracks too (`Chain::process_stereo`/`process_in_place`: a stereo
  input). Playback sends one for every track; a SoundFont track gets its preset's own tone's
  chain, if one was dialed in, not the kinds' defaults (those are the modelled strings'; an
  amp on a SoundFont distortion guitar, or a guitar chain on a piano, would surprise). The
  chain window shows a SoundFont track's chain as it plays. SoundFont tracks now send into
  the reverb bus with their Reverb knob (their own reverb is gone); the bus window says so.
- The song's volume, pan and reverb send (CC 7, 10, 91: setup, automation, the mixer's
  live changes) move the strip; the synthesizer is held at full volume and centred (also
  after a reset of all controllers). Same square law and equal-power pan as RustySynth's,
  so levels did not change (test: exact ratios).
- Tracks sharing a MIDI channel are one strip: the first owns the channel's sound, a
  later one has none of its own (the interface will show them linked, step 3).
- `gscore-audio::meters`: every strip's level after its fader, the reverb bus's and the
  master's, as falling peaks (20 dB in 1.7 s) in atomics; `SynthEngine::meters`. The
  interface still shows the estimates until step 3.
- Lost for now: the SoundFont's chorus (CC 93): it becomes a chain block (maintainer).
- Tests (`test_mixer.rs`): fader square law and equal-power pan, a SoundFont track's own
  chain leaves the other alone, meters show the real levels and fall when stopped, a
  SoundFont track's send reaches the bus, a live fader change, two tracks on one channel.

## 2026-11-07 — Mixer, step 3: the mixer shows the real levels, calmly

- The mixer's meters show what the engine measures (every track after its fader, the
  reverb bus, the master) whenever the built-in synthesizer plays; with MIDI output or in
  the browser they keep estimating from the notes (their tooltip says which). The song
  grid's activity bars follow them.
- Maintainer: the meters were too nervous; hold the peaks briefly, then fall slowly. Each side
  now has a bar that holds a peak for 0.3 s and then falls 20 dB in 1.7 s, and a peak mark
  (a line in the bar's color at that height) that stays 1.5 s at the highest level, then
  drops quickly to the bar. Computed in the engine (`meters::Ballistics`), so it does not
  depend on the frame rate; the window redraws while any meter still moves.
- `SynthPlayer::meters` hands the engine's meters (made on the audio thread) to the app.
- Found while planning the linked strips: our sequencer gives every melodic track its own
  MIDI channel whatever the file says, so tracks share one only when they are drums (all
  on channel 10, as General MIDI wants) or past 15 melodic tracks.
- Tests: the bar holds and falls at its rate, the mark stays longer and never shows below
  the bar, silence rests at exactly zero; an estimate is split by the pan.

## 2026-11-07 — Every drum track has a channel and a mixer strip of its own

- Maintainer's choice: several drum tracks (a kick, a snare, toms as separate tracks) no longer
  share channel 10 and one strip. `ChannelAllocator`: the first drum track gets 10, a
  further one the next fresh channel (taken from those free for bends); past the channels
  they share 10 again, and melodic tracks sharing round-robin never land on a drum
  track's channel (they would play drums).
- RustySynth fork: `set_percussion_channel` makes any channel play drums (the percussion
  banks; it starts on the standard kit). The engine marks the loaded sequence's drum
  channels (`Sequence::drum_channels`). Checked with FluidR3: a kick on a second drum
  channel is sample for sample the one on channel 10.
- General MIDI devices play drums on 10 only: `Sequence::general_midi` moves every drum
  track there, used by the MIDI output (live mixer changes too) and the MIDI file export.
- Found on the way: the browser worklet's wire format did not carry the sequence's tracks,
  so since the mixer (step 2) the browser had no strips and its faders, pans and reverb
  sends did nothing. The tracks travel now (channel and sound); format `GSQ4`.
- AGENTS.md decision 10 updated. Tests: the allocator (drum tracks apart, melodic sharing
  never on a drum channel), a sequence with two drum tracks and its General MIDI form (and
  a live change), the engine's two drum strips with a chain on one, any channel as drums,
  the wire round trip with tracks, a fader in a sequence sent to the worklet.

## 2026-11-07 — Mixer, step 4 (engine half): the CA-76 compressor and a compressor bus

- `gscore-guitar::compressor`: a compressor after the 1176 family of FET compressors
  ("CA-76"): input into a fixed threshold, output make-up, attack 20 µs-0.8 ms, release
  50 ms-1.1 s (program dependent: slows after sustained compression), ratios 4, 8, 12, 20
  and All (every button in: harder, overshooting, more color), a little FET second
  harmonic growing with the reduction, mix, stereo linked. A chain block
  (`BlockKind::Compressor`); `Chain::take_gain_reduction` for a meter.
- `gscore-audio`: the reverb bus generalized to `Bus::{Reverb, Compressor}`; the
  compressor bus is stereo and fed by each track's comp send (post-fader). Meters for the
  bus and gain-reduction needles per track and for the bus.
- Not done (budget): the app side of the block and the bus, export of the compressor bus,
  engine tests for the bus. Handed over to the next mixer session.

## 2026-11-07 — Mixer, step 4 (the rest): the compressor in the app, the bus in the mixer

- **The block:** `BlockChoice::Compressor` ("Comp" on the board, "CA-76 · <ratio>" under
  it): `BlockSetting` keeps input, attack, release, the ratio as a settings enum
  (`comp_ratio`: 4, 8, 12, 20, all) and reuses `gain_db` (output) and `mix`; older settings
  read (serde defaults). `app/amp_knobs::compressor_knobs`: the ratio buttons stacked like
  the amp's voices, Input, Output, Attack, Release and Mix as round knobs, and the
  **gain-reduction meter** (a 0 to -20 dB bar) read from `Meters::reduction(track)`; the
  chain window repaints every 30 ms while any meter moves. `chain_spec` maps the block;
  a bus never runs an amp or a drive (sanitized away).
- **The bus:** `CompressorBus` in the settings (a CA-76 at "All", input +18 dB, output
  -12 dB, 0.2 ms attack, 150 ms release, mix 1), sanitized to a compressor or nothing.
  Playback's reverb-bus plumbing is generalized: `SentBus` (prepared? what it runs) per
  bus, `bus_parts` (the one block a bus runs: reverb, room, compressor, cabinet) and
  `send_bus` (prepares when the block or file changed, otherwise sends knobs, level and
  mute); `set_/store_/send_compressor_bus`, `export_buses`.
- **The mixer:** the reverb strip became `bus_strip` (one drawing, `BusChange`s mapped to
  actions), so the **Comp strip** (fader, level field, mute, Edit…) sits between the
  reverb bus and the master; `Readings` has its meter (`Meters::compressor()`), and its
  own window (`app/compressor_bus_window.rs`: the CA-76 or None, the knobs and the bus's
  gain reduction from `Meters::bus_reduction()`, repainting while it moves).
- **WAV export:** `write_wav_with` takes `BusChoices { reverb, compressor, comp_sends }`
  instead of the single reverb bus; the app fills it from `Playback::export_buses()`
  (`comp_sends` is still empty until step 5's Comp knobs).
- Tests: the compressor bus (fed by `set_comp_send`: silent and resting with no send,
  its meter and needle with one, silenced by its fader and mute), a compressor in a
  track's chain (level down against a dry track, needle returns to rest after Stop), a
  CA-76 flattens a strummed chord's crest factor (5.3 to 2.6), and the app's steps: the
  Comp strip's fader and mute, its window's defaults, knobs, None/CA-76 switch, snapshots
  `sound_chain_compressor` and `compressor_bus_window` (the mixer snapshots changed: the
  new strip is in them).

## 2026-11-07 — Mixer, step 5: a Comp knob per track, and the song carries its mix

- Maintainer's idea: keep our own state in a field Guitar Pro already keeps, so a file keeps it
  when Guitar Pro saves it again. The song's free-text notes ("Notices") carry a marked,
  single-line block (`[GuitarScore 1]{...}[/GuitarScore]`, `app/song_state.rs`): each
  track's send into the compressor bus and the tone it plays when that is not its kind's
  built-in default. The block is taken out of the notes when a song opens (the user sees
  only their own notes) and written back on save (`Song::with_notes`, the app's
  `start_save`); a foreign or broken block is dropped, never a panic.
- A track's tone now has three layers: the one that came with the song (wins), the preset's
  (the maintainer's local overwrite), the kind's default. The Sound chain window edits the
  song's tone when the song brought one, otherwise the preset's; Built-in clears both.
  `Playback::tone(track, program, kind)` resolves it, for playback, export and the window.
- The mixer strip has a fourth knob, **Comp** (send into the compressor bus, 0-127): it is
  the song's, so no undo step; the strip is a little wider for the four knobs. Playback
  sends them to the engine (`set_comp_sends`, again after a synthesizer restart) and the
  WAV export renders them.
- Tests: the block round trips (and a foreign, broken, future-version or truncated block
  loses nothing), the app's steps: a comp send and a tone dialed in, saved, and a fresh app
  with default settings hears both from the file, with the block hidden from the notes.

## 2026-11-07 — A 4-band parametric EQ block

- `gscore-guitar::eq`: low cut, four bands (a low shelf, two bells, a high shelf) and a
  high cut; each band has frequency and gain, the bells a width (`q`), the shelves the
  gentle fixed slope of `Biquad::shelf`. Per side, knobs fitted into their ranges
  (`knob_ranges::{EQ_GAIN, BAND_FREQ, BAND_Q}`), denormals flushed by the filters.
  `BlockKind::Eq`, `BlockSettings::eq`.
- The window's block: "EQ" on the board, "4 bands" under it, twelve round knobs (Low cut,
  each band's Freq and Gain, the bells' Q, High cut) in two rows; `eq_knobs` in
  `app/amp_knobs.rs`. Snapshots `sound_chain_eq`.
- Tests: every band lifts and cuts at its own frequency (the shelves measured inside their
  corner), a bell's width decides how far it reaches, the cuts and shelves measure as
  asked, a flat EQ is flat, a broken settings file is fitted and never makes NaN, and the
  no-allocation test runs an EQ while its bands are retuned.
- Maintainer asked for a 4-band parametric EQ while the drums handoff was under way; it is the
  block the drum part tones are built from.

## 2026-11-07 — Drums, step 2: a drum channel's parts (fork)

- `vendor/rustysynth`: a percussion channel's voices are summed into six parts as well as
  into the channel (kick, snare, hi-hat, toms, cymbals, the rest, by General MIDI key;
  `PARTS`, `drum_part`), filled in `render_split_block` and read with `part_block`. So the
  mixer can give every drum its own chain while a drum track stays one strip. Recorded in
  `FORK.md`.
- Tested through the engine's test SoundFont (`testing::sine_drum_soundfont`, a preset in
  the percussion bank): the parts of a drum channel add up to exactly its block, a kick, a
  snare and a hi-hat land in their own parts and nowhere else, and a melodic channel has
  none.
- Still to come (steps 3-6 of the drum-kit plan): the engine's part chains and drum
  bus, the default part tones, the window's row of parts, and the export check.

## 2026-11-07 — The mixer strips select their track

- Maintainer: clicking a strip's background in the mixer view selects the track, and the
  selected strip has the grid view's selection background. `track_strip` is a click
  target now (its children - knobs, fader, mute, fields - still take their own clicks) and
  pushes the same `GridAction::MoveCursor` the grid's track row does: the cursor goes to
  that track's measure and the track panel shows it. The selected strip gets
  `selection.bg_fill × 0.18`, as the row does.
- `strips()` takes the `GridView` (it needs the shown track, the cursor's measure and the
  metronome reading) instead of only the metronome.
- Tests: a click beside the fader of the third strip selects track 3 (panel and cursor),
  a click on the first goes back, snapshot `mixer_selected_track`; the mixer snapshots
  changed (the strips are click targets now).

## 2026-11-07 — Drums, step 3 and 4: the drum bus in the engine, and the part tones

- The engine plays a drum track as one strip whose sound is split: the fork's parts (step
  2) go each through its own chain, the parts are summed, then the track's own chain (the
  drum bus), fader, pan and sends as for any track. `Mixer::set_part_chain` /
  `set_part_chain_settings` (prepared off the audio thread through the player's chain
  queue, `Command::PartChain*`), a `DrumParts` view of the fork's blocks, and the strip's
  gain-reduction needle takes the deepest of the parts'.
- `chain_settings::DrumPart` (kick, snare, hi-hat, toms, cymbals, percussion) and the
  maintainer's first tones: EQ (low cut, body, boxy mids out, click/crack in), a CA-76, a short
  room on the snare and toms; the hi-hat and cymbals only EQ; the drum track's own chain
  (when it has no tone of its own) is a light compressor that glues the kit.
- Playback sends the part chains when a sequence is loaded (`send_drum_parts`).
- Tests: a chain on the kick's part turns the kick right down and leaves the snare alone,
  a part the kit does not use changes nothing; every part's built-in tone is usable.
- Export: `write_wav_with` takes the drum parts' chains too (`PartChoice`), and the app
  fills them from `Playback::export_parts()` with the same built-in part tones, so a
  rendered WAV has the drums processed as they are heard.

## 2026-11-07 — Drums, step 5: the window's row of parts

- The Sound chain window of a drum track has a **Part** row: the kit itself (the track's
  own chain, the drum bus) and Kick, Snare, Hi-hat, Toms, Cymbals, Percussion. Choosing a
  part shows that part's chain on the board; the first box (the source) goes back to the
  kit, and the tone/preset row is hidden (a part has no preset). **Built-in** forgets a
  part's own tone.
- The part tones are kept in the settings (`drum_parts`, by part, like `preset_tones`), so
  every drum track's kit plays them; `Playback::{drum_part_chain, set_drum_part_chain,
  drum_parts, store_drum_parts}` and the export use the dialed-in ones. A part's impulse
  response (a Room on the snare, say) is loaded like a block's (`PickedImpulse` carries the
  part now).
- The window and playback now agree on the drum bus: a drum track with no tone of its own
  shows and plays `default_drum_bus_chain` (the window used to show an empty chain, since
  the kind's defaults are cleared for SoundFont tracks).
- Tests: the drum track's window shows the kit's compressor, the kick's EQ and compressor,
  a moved knob is kept as the kick's tone in the settings, Built-in forgets it, and the kit
  board comes back; snapshot `sound_chain_drum_kick`.

## 2026-11-07 — MIDI out per track

- A track can now be played by a hardware synthesizer: the Sound chain window's first box
  offers **MIDI out** next to MIDI synth and PM Synthesis, with a port and a channel (both
  automatic until chosen; the port list is refreshed when MIDI out is first chosen). The
  app keeps the route in the open tab (`Tab::midi_outs`), like the other per-track engine
  choices.
- `TrackEngine::MidiOut` marks the track in the performance. `Sequence::with_tracks` splits
  a full sequence without rebuilding it from the song: the main output gets every track
  except the MIDI-out ones, each MIDI port gets its own tracks (and no metronome clicks).
  Track positions in events and in the performance are renumbered, so modelled strings on
  the remaining tracks keep working; a chosen channel moves that track's own events there
  (borrowed channels for bends stay independent).
- `Playback` now runs the main output plus one `MidiOutPlayer` per needed port. Every
  transport command (play, pause, stop, seek, tempo, replace, count-in, loop, excerpt)
  goes to all of them; the main output keeps the UI's position and state. The MIDI players
  hold their start back by the synthesizer device's reported output latency
  (`SynthPlayer::latency`, `MidiOutPlayer::set_delay`), so both sources line up. A port that
  cannot be opened is reported, and the other tracks still play.
- Mixer: a MIDI-out track's strip shows its note activity (estimated from the full
  sequence) instead of a measured level, since its audio never returns; its comp/reverb
  sends no longer feed the app's buses. Volume, pan and program still go to the device.
- The browser has no MIDI ports: a saved MIDI-out choice falls back to the SoundFont there,
  and the option is not shown.
- Tests: `Sequence::with_tracks` keeps the clicks and renumbers notes/tracks; the app's
  route split (port, channel, no clicks on the hardware output) and its MIDI-out choice
  from the Sound chain; snapshots `sound_chain_midi_out` (new) and `sound_chain_strings` /
  `sound_chain_pickup` (the third source button).

## 2026-11-07 — The chorus block

- `gscore-guitar::chorus`: a stereo chorus, two short delay lines swinging around 14 ms,
  the right side a quarter cycle ahead (the width), rate 0.05-5 Hz, depth 0.2-8 ms, mix;
  linear-interpolated reads, ring-buffer index math bounded by the buffer (the module
  allows the arithmetic lint for that). `BlockKind::Chorus`; a mono signal is made stereo
  before it, so the sides differ as they should.
- The chain window's block: "Chorus" on the board, "stereo" under it, Rate, Depth and Mix
  as round knobs (`chorus_knobs`); offered in an empty place's menu (the mixer's step 5,
  item 2: the GM Chorus knob still does nothing).
- Tests: a dry chorus passes the signal exactly, an all-wet one moves the sound and keeps
  the two sides apart without silencing it, a broken settings file never makes NaN or a
  huge signal, and reset leaves silence.

## 2026-11-07 — Review of the mixer's last steps, before merging into m22-string-engine

- Reviewed `b5f80e8..0124f34` (compressor block and bus, comp send and the song's notes
  block, EQ, drum parts and drum bus, chorus, MIDI out per track). Fixed:
  - A drum track's part chains were stored by the song's track index but looked up by the
    strip's place in the sequence: with a muted track before the drums, under solo or in a
    beat preview, the drums got no part chains (or another track's). Now both are the
    song's track (test: drums behind a muted track).
  - Every sequence rebuild (Play, a mixer change, a beat preview) prepared all six part
    chains of every drum track again, rooms included, cutting their tails and loading the
    synthesizer's thread. Playback now remembers what each part was given and sends only
    a changed chain, or only its knobs.
  - Drum tracks that have to share channel 10 (more tracks than channels) each played the
    whole channel's parts (doubled); now only the channel's maintainer does, as for any shared
    channel.
  - `vendor/rustysynth/target` (7.7 MB of build output) and the vendored crate's own
    `Cargo.lock` had been committed (in `d902739`): removed, and ignored now. They stay in
    the branch's history.
  - The chorus joins the no-allocation test; two comments tidied.
- Left for the maintainer: the song-notes block stores a tone's chain with the impulse
  responses' absolute file paths (visible in Guitar Pro's Notices, useless on another
  machine; the earlier decision was name and checksum). And a seek while playing restarts
  a MIDI-out track at once, without the audio latency hold-back that Play has.

## 2026-11-07 — Part A of the song-state handoff, 1-2: the file keeps what we add

- `gscore-gp`: a GP7 track's `<Sounds>` and `<AudioEngineState>` are kept verbatim (a
  second, lightweight pass over `score.gpif`) and written back on save, so opening and
  saving no longer loses the RSE sound its author chose. `Track::gpif_sounds` /
  `gpif_audio_engine`; tests in `gpif/raw_tests` and `gpif_import/sounds_tests.rs`;
  `docs/guitarpro.md` item 43.
- `gscore-app::app::song_state`: the state block in a song's notes is now compact JSON,
  deflated (`miniz_oxide`) and base64-encoded, split into ASCII lines of at most 200
  characters, each `::GS1:<part>/<count>:<crc32>:<chunk>` with a CRC-32 (`crc32fast`)
  over the whole payload. Reading is all-or-nothing: a missing, doubled or edited line, a
  wrong checksum or a future version drops the whole block instead of half a state. The
  base64 keeps lines under GP3-5's 255-byte notice limit and survives a code page that
  would mangle an umlaut. The old `[GuitarScore 1]{json}[/GuitarScore]` line is still
  read and replaced on save.
- Tests: base64 round trip at every length, broken base64, multi-line blocks with every
  line within limits, truncated blocks never half-applied, legacy migration, and non-ASCII
  tone names travelling intact.
- Still open: track state carries only the compressor send and the tone; the track's name
  and instrument are not matched on read yet, and the state does not yet live in
  `gscore-model` (so track insert/delete does not move it), nor are song-wide buses and
  drum parts stored.

## 2026-11-07 — Part A, 3: the block knows which track it means

- A track entry now carries its identity as well as its number: the track's name, General
  MIDI program and whether it is a drum kit (`TrackIdentity`). On opening, an entry goes to
  the track with its number when that is still the same track; otherwise to the one
  remaining track with the same name and instrument; otherwise it is dropped, never
  applied to the wrong track. An instrument changed in Guitar Pro (a guitar tone on a
  piano) is dropped. Blocks written before identities existed still go by number.
- Two entries never land on the same track (a hand-edited block with a repeated number
  keeps the first).
- Tests: reordered and inserted tracks, a deleted track, a changed instrument, ambiguous
  names, old blocks without identities, and an identity with non-ASCII text surviving the
  block.

## 2026-11-07 — Part A, 4: the per-track state lives on the track

- `gscore_gp::Track` gains `sound_state`: GuitarScore's opaque JSON payload for a track
  (what plays it, its tone and chain, its sends, ...), never written to a Guitar Pro file
  (the app saves it in the notes block). Because it sits on the track itself, every track
  command already carries it: a moved track keeps it, a duplicate copies it, a delete takes
  it away and undo restores it, and a new track starts without one (`fresh_track` clears
  it).
- `gscore-model`: `TrackView::sound_state`, `Song::set_track_sound_state` (undone through
  `ChangeKind::TrackSoundState`, payload bounded at 256 KiB). It is app-owned and has no
  field in the file, so `differences` (which drives the save loss report) leaves it alone;
  the test compares the states directly after each undo.
- Test: set on two tracks, then duplicate, move, delete, insert and clear, with undo after
  each (and an explicit check that the payloads came back); a missing track and an
  oversized payload are refused without changing the song.
- Still open: the app still reads and writes its four tab maps; wiring it to this field is
  next.

## 2026-11-07 — Part A, 5: the app keeps a track's sound on the track

- The four per-tab maps (`track_engines`, `midi_outs`, `comp_sends`, `track_tones`) are
  gone. A track's sound state is the document's: `TrackSound` (`engine`, `midi_out`,
  `comp_send`, `tone`) is that JSON payload, read with `TrackSound::of_song` and keyed by
  nothing but the track. The Sound chain window, the mixer's send knob and the preset
  tone dialogs all go through the new undoable `Command::SetTrackSound`, so every change
  is one undo step (a slider drag merges by `continues`), is journaled, and travels with
  the document: a track insert, delete, duplicate or move carries it, and undo restores
  it. `details()` prints only the payload's size.
- Opening a song applies the block to the tracks (`SongState::apply_to_song`) before the
  `Document` exists, so the journal replays on a song that already has it and no edit can
  drop it. Every edit (and every undo) hands the document's state to playback
  (`sync_song_sound`); the player ignores what did not change.
- Saving resolves what each track **actually** plays: its song tone, else the preset tone
  of this machine, else the built-in one. Anything not built-in is stored in the block,
  as is the resolved engine when it is not `SoundFont` and the MIDI-out route, so another
  machine hears the same song.
- `differences` stays without the payload (no file field holds it, so the save's read-back
  would report a loss every time); the model undo test checks the payloads directly.
- Tests: block round trip through the new shape and old flat entries, engine/tone/route
  resolution, a saved-and-reopened song with default settings (mixer send, tone, engine),
  and the command parse round trip. Three snapshots show the song as modified after a
  sound change — it is a real edit now; reviewed and updated.
- Still open: song-wide buses (reverb, compressor) and per-track drum part chains and
  levels; the round trip through GP3/4/5/GPX, recovery and the journal.

## 2026-11-07 — Part A, 6: the mixer's buses belong to the song too

- `gscore-model`: the song has its own opaque `sound_state` (no GP field; saved in the
  notes next to the tracks' payloads), set by the undoable `Song::set_sound_state` with
  the same 256 KiB bound as a track's. `ChangeKind::SongSoundState` carries the previous
  value, so undo restores it.
- `gscore-edit`: `Command::SetSongSound { state }` (`set_song_sound`, `state=`, `none` to
  clear) with `details()` printing only the size and consecutive changes merging into one
  drag step; it joins the parse round trip and `panic_hunt`.
- `gscore-app`: `Buses { reverb: Option<ReverbBus>, compressor: Option<CompressorBus> }`
  is the song's payload; a bus the song does not set follows this machine's settings
  (`song_buses`). The mixer strips and both bus windows read the song's effective buses
  and write them with `SetSongSound`, so adjusting a bus marks the song modified, is one
  undo step per drag, is journaled, and travels in the notes block. Bus edits no longer
  write `settings.reverb_bus`/`compressor_bus`, and `settings()` no longer copies what
  playback runs back into the settings, so a song's buses never leak into the machine's.
- The compressor-bus snapshot now shows the song modified and the score scrolled to the
  cursor (a bus change is an edit like any other); reviewed and updated.
- Still open: per-track drum part chains and levels; the block round trip through
  GP3/4/5/GPX, recovery and the journal.

## 2026-11-07 — Part A, 7: a drum kit's parts belong to its track

- `TrackSound` gains `drum_parts` (`DrumPartSound`: the part's id, its chain and its
  level 0-127), so the Sound chain window's part row writes the **song's** copy of the
  drum track instead of the machine-wide settings: each drum track has its own kick,
  snare, ... chains and levels, a part the song does not set follows the machine's kit
  (the old `settings.rs` `drum_parts`, or the built-in tone), and Built-in forgets the
  song's own again. All of it goes through `Command::SetTrackSound`, so a part is one
  undo step per drag and travels with the song.
- The engine gained the part **level**: `SynthEngine::set_part_level` and
  `Command::PartLevel` scale a part after its chain, and `PartChoice` carries it so WAV
  export matches playback. `Playback` keeps the song's per-track parts
  (`TrackDrumPart`, sync'd after every edit) over the machine kit;
  `track_drum_part_chain`/`track_drum_part_level` resolve the two, and
  `export_parts` uses them.
- The part window shows a level slider under the part row; a part the song owns offers
  Built-in, a part that only follows the kit does not (so the machine's setting is never
  silently overwritten).
- Tests: the block round trip with two parts (a chain and a level, one at unity), the
  window writes the track's payload rather than the settings and Built-in clears it, the
  mixer's level scales only its part, and `sound_chain_drum_kick` shows the slider.
- Still open: the block round trip through GP3/4/5/GPX, recovery and the journal.

## 2026-11-07 — Part A, 8: tests through every format, recovery

- The state block now round-trips through **every format we write** (GP3, GP4, GP5, GPX,
  GP7), not only the default GP7 save: a state longer than one line with a non-ASCII tone
  name and the user's own notes comes back byte for byte. The app gained `gscore-io` as a
  test-only dependency for the writer/reader.
- A tone dialed in for a preset (a setting, not the song's) is still written as the tone
  the track actually plays, so a fresh app with default settings hears it; a song's own
  muted reverb bus likewise survives save and reopen.
- Crash recovery: a mixer send changed in a song and then a crash comes back after Restore
  with the same per-track payload, and undo from the restored document clears it — so
  `Command::SetTrackSound` (and `SetSongSound`, its bus siblings) really reach the journal
  and replay.
- Part A is complete: GuitarScore's own sound state (per track: engine, MIDI route, comp
  send, tone, drum parts and levels; per song: reverb and compressor buses) lives in the
  document, is edited by undoable commands, is journaled, and is saved in the notes block
  of every format. Part B (the PM tone library) is next.

## 2026-11-07 — Part A, review fixes

- A track keeps its state after a save to GP3-5: those formats cut a track name to 40
  bytes and keep only what Windows-1252 holds, so a long or non-Latin name came back
  different and the entry was dropped. Names now also match as those formats store them
  (`gscore_model::track_name_in_binary_formats`, from `gscore-gp`'s field writer). Test
  through every format with a long, a Cyrillic and an umlaut name.
- Another instrument (program or drum kit) drops the track's kept GP7 `<Sounds>` and
  `<AudioEngineState>`, and a new track no longer copies its neighbour's, so Guitar Pro
  does not play the old instrument's RSE sound; undo restores them (`RseSound` in the
  program and drum changes).
- Sound edits merge into the undo step before them only while the primary pointer button
  is held, and every new press ends the step: the Sound chain and bus windows used to
  merge separate drags, clicks and even a reverb and a compressor change into one step.
  App test: two clicks are two steps, two knob drags are two steps, undo goes back one
  drag at a time.
- Saving resolves what plays a track from the tab being saved, not the open one
  (`track_player_in`, `track_tone_in`); a Save As finished after switching tabs used to
  mix the open song's engine, tone and MIDI route into the saved one.
- Performance: each tab reads its sound state once per editor revision (`Tab::sound`);
  the setters no longer clone the whole song on every drag frame to read one track's
  payload; the per-frame sync hands the song's sound to playback only when the open tab
  or its revision changed (the buses are still compared, as they follow the settings).

## 2026-11-07 — File menu: Save As

- "Save As…" from the File menu and the toolbar did nothing: both called `save_as`,
  which only works for a tab whose save was already prepared (`saving_tab`), so it found
  none and gave up. They now call `save_as_active`, which picks the active tab, still
  refuses while another save runs, and then asks for a `.gp` path. Unit test: with
  nothing being saved the active tab is chosen, and a running save is not disturbed.
- Part B, step 1: the built-in tone library (`tone_library.rs`): 18 named tones in six
  families (Clean, Crunch, Lead, High gain, Acoustic, Bass), each a full `Tone` (strings,
  sound and computed chain, no IR files) with a description, a default tone for every
  guitar and bass program, and a fallback for other programs. Not wired into the UI yet.
- Part B, step 2: a track with no tone of the song or its preset now plays its General
  MIDI program's built-in library tone (`Playback::default_tone_for`), in the app, the
  sequencer and the WAV export alike; a track switched to another kind of string still
  gets that kind's tone. The per-kind settings remain the fallback for programs without
  a tone. Tests: 27 and 30 start on different electric tones, a bass-switched track gets
  a bass tone, and export resolves every modelled track's model and chain.
- Part B, step 3: the shared sound picker (`app/tone_picker.rs`): a filterable, scrollable
  table about eight rows high, grouped by General MIDI family, by drum kit, or by our tone
  family plus the user's saved tones; the current choice is highlighted and scrolled into
  view and a tone's description shows on hover. Pure row builders and filter are tested;
  not wired into a window yet.
- Part B, step 4: the track panel's Sound section now shows the shared source switch (MIDI
  synth / PM synthesis / External MIDI) and the matching table below it: General MIDI
  programs (drum kits for a drum track), our built-in tones plus saved ones for PM, and a
  port, channel and the programs for a hardware synthesizer. Choosing a PM tone gives that
  track the tone (kept in the song), and plays the Listen phrase unless the song is
  playing. PM synthesis is now the default for string tracks (settings default on; the
  checkbox stays as the machine-wide escape hatch). The Sound chain window shares the
  source switch and lists the same tones (saved ones first) in its compact Tone combo, so
  both views always show the same choice. Snapshots regenerated (the panel's taller Sound
  section); tone chains are capped at two blocks each so the board keeps room.
- Part B, step 5: a GP7 file's RSE sound starts a string track on our nearest built-in tone
  (`song_state/rse.rs`, reading only Guitar Pro's path, name and effect ids; the RSE
  material itself is never used). The track panel shows "RSE: <name>" beside the tone.
  Tests: the repository's Jazz, Overdrive-plus-American-Clean and Steel RSE sounds map to
  Warm Jazz, Clean Single Coil and Steel Fingerpicked; drums are not mapped; an explicit
  GuitarScore tone always wins.
- Navigation and selection (2026-11-07): empty bars are cursor stops and are covered by
  selection bands (drawn from each bar's extent, on every shown track); navigation follows
  written order, so repeats and alternative endings do not move the cursor; Home/End and
  Shift+Home/End go to the track's ends (also Cmd+Left/Right on macOS); a grid drag inside
  one row selects that track's bars, leaving the row selects all tracks, and a ruler click
  selects all; copy, cut, delete and paste follow the selected track. Copy with only the
  cursor on a note copies that note (fret and effects) and Paste puts it on the cursor's
  string, leaving the beat's other notes; beat selections still paste whole beats, and a
  paste without room reports it. Tests: `test_navigation`, `test_written_order`,
  `test_selection`, `test_editing` and `test_app`.
- Part B, step 6: app tests for the switcher and the picker. A tone clicked in the track
  panel belongs to that track alone and comes back in a fresh app after saving; the source
  switch keeps both the General MIDI program and the modelled tone across PM → MIDI →
  PM, and the Sound chain window shows the same source; a drum track lists the kits and
  its PM button is disabled; a hardware synth shows the port, channel and program table.
  Switching the source clears the table's filter, which would otherwise hide the other
  list's rows.

## 2026-11-07 — Navigation handoff: copy and paste, Shift+Up/Down, the grid's selection

- **Ctrl+C / Ctrl+V never pasted in the app** (the tests passed): egui's window layer
  turns Ctrl+V into a Paste event only when the system clipboard holds text, and sends no
  key press at all. GuitarScore's copy put nothing there, and the app is built without
  eframe's `clipboard` feature, so egui's own clipboard stayed empty and Ctrl+V never
  arrived. Copy and Cut now also put a line of text on the clipboard
  (`TabEditor::clipboard_text`, "GuitarScore: fret 2", "… 3 beats"), so the next Ctrl+V
  arrives as a paste. The app test sends Copy and Paste as the desktop does
  (`copy_and_paste_work_as_the_desktop_sends_them`); the older tests sent key presses the
  desktop never sends.
- **Shift+Up/Down extend the selection a line up or down** on the page, as in a text
  editor: `select_line_up` / `select_line_down` ask the app (`Request::SelectLine`), which
  finds the beat at the same place on the neighbouring system in the layout drawn last
  (`page::line_spot`, `Document::shown_layout`) and answers with
  `TabEditor::extend_selection_to_spot`. Past the first or last line they go to the
  track's start or end. Selecting the cursor's whole beat (`select_beat`) keeps its action
  without a default key.
- **The song grid shows every selection, over its squares:** a selection made in the
  score marks the bars it spans in its track's row, a grid selection one track's row or
  all rows; drawn after the squares in the score's selection color and shade, with an
  outline, the ruler likewise. Snapshots `grid_score_selection`, `grid_track_selection`
  (reviewed).


## 2026-11-07 — Mixer next round, items 1-3: chorus bus, master chain, drum parts

- **Chorus bus:** `gscore_audio::Bus::Chorus` is a third bus next to reverb and
  compressor. The mixer takes MIDI CC 93 like CC 91 (the synth's own chorus stays off)
  into each strip's Chorus send after the fader; the bus runs a chorus block all wet and
  hears the sends in mono, returning a stereo signal. `ChorusBus` in the settings (level,
  mute, chorus knobs), travels with the song like the other buses, is rendered by WAV
  export, and has its own window from the strip's stomp box. Default: 0.6 Hz, 3 ms depth,
  mix 1 (the block's 14 ms centre).
- **Stomp box on every strip:** tracks, buses, the master and drum parts open their sound
  chain from the same icon; the buses' "Edit…" buttons are gone. A drum track's ▸/◂ arrow
  opens its six part strips (meter, fader, mute, solo, stomp box) beside it; the open state
  lives in the tab.
- **Master chain:** the master runs a `Chain` (stereo) after the tracks and buses and
  before its fader. It is prepared off the audio thread, stored in the song's state
  (`Buses::master`), follows this machine's empty default when the song has none, has its
  own board window from the master strip, and is rendered by WAV export. The metronome's
  click is still added after the mix, so a master compressor or limiter never pumps with
  it (test: the click is unchanged by a -30 dB master amp).
- **Drum kit:** all built-in part tones and the drum-bus compressor are gone
  (`default_drum_part_chain` / `default_drum_bus_chain` return empty chains); the kit plays
  exactly as the SoundFont renders it until the maintainer designs the defaults. Every part has
  a level (square law, unity 127), mute and solo inside the kit, and a meter after its
  chain and level; all three travel in the song per drum track. Engine tests cover the
  chorus send, master chain versus click, and part level/mute/solo.
- Snapshots regenerated: `mixer_view`, `mixer_mute_solo`, `mixer_selected_track`,
  `mixer_drum_parts`, `mixer_stomp_track`, `mixer_stomp_master`,
  `mixer_stomp_reverb_bus`, `chorus_bus_window`, the bus windows (their background
  changed) and `sound_chain_drum_kick` (empty kit defaults).

## 2026-11-07 — Track panel sound menu, default tones and notices

- **The Sound section is quieter and easier to scan:** "Played by" and the long explanatory
  paragraphs under the source switch are gone (the source buttons say what they are), the
  stomp box is a large pedal icon (the same shape as the reference: meter, knob and
  footswitch), and the RSE line under the tone picker is removed.
- **The tone table is one dark surface**, not a dark box per row with panel gaps between;
  rows span the table's width, soft lines separate the items, and hover and the current
  choice still light up. Its groups are an accordion: the header's triangle folds a family
  (or "Saved", or the drum kits) shut and opens it again; a filter shows its matches in
  every group. The filter is a magnifying-glass icon in the table's top-right corner (the
  size and look of the zoom icons); it opens a small field over the table, so the filter
  takes no row of its own.
- **The maintainer's saved tones are the program defaults:** for each General MIDI guitar and
  bass program, the default is the saved preset of the same kind whose name best matches
  the old built-in tone (so "Metal Guitar 1" starts the metal programs, "Lead Guitar 1"
  the lead, "Classical Guitar 1" nylon, "Natural Steel 1" steel, the first electric preset
  the clean programs, and so on). All steel-string acoustic programs take "Natural Steel 1"
  and all nylon-string ones "Classical Guitar 1", even when other acoustic presets exist.
  With no saved preset of a kind, the built-in library still answers.
  `Playback::default_tone_for` and the WAV export use the same choice.
- **Default tones arrive at the mixer at the same loudness:** a saved preset keeps the
  chain levels the maintainer dialed in (so an amp preset is not boosted past a clean one);
  only its string sound is set to the machine's level for its kind, which lifts the clean
  electric preset saved at 0.35 to the kind's 0.597. A built-in fallback has its chain's
  output trims cancelled as well, by adjusting one block's output level (amp, drive,
  compressor, cabinet or room), never its drive or tone. Applied when a default is sent to
  the engine or exported, not to the tone saved in the settings (so the pickers still
  recognise it).
- **The preview is the first chord and the whole chain:** the demo phrase is one strummed
  chord on a guitar and one note on a bass (plus a short tail); choosing a tone syncs
  playback's tones before the excerpt starts, so its amp, cabinet, room and reverb play,
  not just the strings. The Sound chain window's Listen does the same.
- **Notices:** the top notice bar now goes away by itself after 15 seconds (Dismiss still
  works at once), and the status bar at the bottom shows the same notice in red beside the
  working spinner and file name (truncated, full text on hover). Test:
  `a_notice_also_shows_in_the_status_bar_beside_the_spinner`.

## 2026-11-07 — Ties on the rhythm slash-notation staff

- A rhythm slash now carries its beat's tie: `slash_column_items` marks the slash's head
  tied when any note of the beat continues a tie, so `draw_ties` joins it to the slash
  before it within the measure.
- Ties across a barline are drawn on the slash staff too (`draw_barline_ties`, through
  `last_slash_head`), with the same outgoing/incoming fragments at a system break as the
  notation and tab staves. Tests: `test_staves::slash_notation_shows_a_tie_within_the_measure`
  and `..._across_a_barline`.

## 2026-11-07 — RSE mapping: the sound's name decides, and GM 34 is a picked bass

- Guitar Pro's RSE sound **name** now decides the instrument and an explicit style before
  the stored path and effect chain. one song's rhythm guitar track is named "Distortion Guitar" but
  stored under `Stringed/Electric Guitars/Clean Guitar` with a British stack: it now starts
  on "Modern Metal Rhythm" instead of "British Crunch". Genre words such as "Blues" do not
  override a clean chain (`staff.gp` still maps to "Clean Single Coil").
- Its bass track is named "Electric Bass (pick)" with the same stale guitar
  path: the name makes it a bass, and "pick" makes it "Pick", so it no longer falls through
  to an electric-guitar tone.
- GM program 34 (Electric Bass (pick)) now maps to the built-in **Pick** tone, not Clean
  Finger. A saved "Clean Bass 1" therefore stands in only for the finger/acoustic bass
  programs; pick and slap programs keep their own built-in Pick and Slap until the maintainer
  saves presets for them.

## 2026-11-08 — Built-in tones are data, and `cargo xtask tones` imports them

- **The tone library is now `crates/gscore-app/data/tones.json`**, embedded with
  `include_str!` and parsed once: the 18 designed tones plus the GM 24-39 program map. The
  library's API (`all`, `find`, `for_program`, `default_for_kind`) is unchanged; the
  `build_tones()` Rust table and its constructors are gone, so `cargo xtask tones` can edit
  the data without touching code. A malformed file falls back to the plain `Clean` tone; a
  test parses the embedded file and checks every program names a tone.
- **`cargo xtask tones import --preset NAME --program N`** copies a saved tone from
  `settings.json` into the library: strings, chain, name, family and description, and
  points program N at it. It is a faithful copy (no level changes). `--ir drop` replaces
  impulse responses with the computed speaker/nothing; by default the paths are kept and
  warned about, since the files are not bundled yet.
- **A chain's output level (`ChainSetting::output_db`) is the leveling point.** It is a
  scalar after every block and before the mixer's fader, carried through `ChainKnobs` to
  `gscore-guitar::Chain` (which applies it at the end of `process_in_place`, clamped to
  ±24 dB), so leveling a tone never changes how hard an amp or a drive is fed. The Sound
  chain window has a "Chain output" knob under the last box.
- **`cargo xtask tones normalize [--tone NAME] [--target DB] [--static] [--dry-run]`** is
  the separate leveling pass. By default it renders a fixed reference note (A2, velocity
  0.8, 2 s) through each tone's own strings and chain, measures the RMS from 0.2 to 1.5 s,
  and sets the output knob so the note reaches `--target` (default -24 dBFS RMS); the
  shipped 18 placeholder tones were leveled this way (outputs from +17.5 to -14.7 dB, the
  clean sounds up, the high-gain ones down). `--static` keeps the old cheap estimate (the
  level trims cancelled at the output knob) without rendering. `list` shows the saved
  tones and the programs they currently stand in for; `check` validates the library.
- Playback no longer cancels a built-in tone's chain trims: it applies only the machine's
  string level for the kind, so the measured output level is what plays.
- The `tone_tool` module is `gscore-app`'s only non-wasm part of the tooling; `xtask`
  stays dependency-free and shells out to the `tones` example. Tests cover the embedded
  file, the copy, IR keep/drop, normalization and the dry run.
- Built-in tones may now point at an impulse response file (a path only, not bundled):
  `chain_spec` already skips a block whose file cannot be read and shows a notice.

## 2026-11-08 — The EQ gets its curve, handles and columns

- **A public EQ response** (`gscore-guitar::EqResponse`): one filter per band and cut, the
  gain of each and their sum at any frequency. `Biquad::gain_at` is no longer test-only, and
  `Eq` and `EqResponse` build a band with the same helper, so the picture is the sound. A test
  checks the drawn response against every filter's gain (and against a rendered sine).
- **The Sound chain's EQ block** now draws 20 Hz to 20 kHz (log) by ±18 dB: the total curve,
  each band's own curve faint behind it, both cuts, the 0 dB line and a labelled grid. Each
  band has a colored dot; dragging it sets frequency and gain, Shift+drag or the wheel sets a
  bell's Q, and double-click resets the band (a cut resets to its default frequency). The
  value tooltip follows, and the knobs and handles share the values.
- **The knobs are columns**, one per cut and band, low to high, each titled in its band's
  color: Low cut, Band 1 (Freq, Gain, shape), Band 2/3 (Freq, Gain, Q), Band 4 (Freq, Gain,
  shape), High cut. The EQ is laid out outside the other blocks' wrapped knob row.
- New snapshot `sound_chain_eq` (a dedicated 1200×1000 harness, since the block is taller than
  the small snapshot window), and an app test that drags Band 2's handle and checks its
  frequency and gain in the chain.
- Outer bands (1 and 4) are switchable between their shelf and a bell: a compact Shelf/Bell
  toggle in each column sets `BlockSetting::eq_band_shape` (new, serde-defaulted), carried to
  `EqKnobs::band_shape` and fitted per band (middle bands stay bells; a hand-edited file
  cannot put a shelf there). An outer bell shows its Q knob and handle like bands 2 and 3.
  `EqResponse` and the filters use the per-band shape. App test: toggling each outer band
  changes the song's setting and adds or removes its Q. The cuts' 12 dB/oct slope and a live
  spectrum are still open (the spectrum needs an analysis path like the meters).

## 2026-11-08 — Sound changes are edits, with undo and "modified"

- **Editing a track's tone, chain or string sound in the Sound chain window is now the
  song's edit, not a change to the GM preset.** `GuitarScoreApp::set_track_tone` always
  stores the tone on the track (`Command::SetTrackSound`, mergeable so one knob drag is one
  undo step). Before, a track with no tone of its own wrote the preset's local tone in the
  settings, which changed every song with that program without an undo step and without the
  document turning modified even though a save would resolve it into the song.
- The Sound chain's board now shows a chain the song carries on a SoundFont track too (it
  used to require a preset tone), and requests the next frame after applying an edit so a
  single click (a block added or removed) is on screen at once.
- Tests: an app test on a track first reset to Built-in adds a Reverb, checks the song's
  own tone (the preset's settings are untouched), marks the document modified, drags the
  Mix knob (one undo step), then undoes and redoes it. The old preset-tone tests now check
  that each track keeps its own tone and that Built-in clears it. `panic_hunt` and the
  recovery test already cover `Command::SetTrackSound`.
- A preset's local tone (`preset_tones`) remains a machine setting with no undo; the editor
  no longer writes it, `cargo xtask tones import` still can.

## 2026-11-08 — Copy/paste and drag for chain blocks and chains

- **Right-click a block** in the Sound chain or the master chain: Copy block, Copy chain,
  Paste block (replace that place), Paste chain (replace the whole board). An empty place's
  menu offers Paste block and Paste chain too, plus Copy chain. The clipboard lives in the
  app for the session, so it travels between tracks, drum parts and the master; it is not a
  settings file entry.
- **Drag a block** still moves it on its own board. The payload now carries the block and
  says which board it came from, so dropping it on another board copies it (the master
  chain's board, the only other board that can be open beside the Sound chain), dropping it
  on a drum part's button copies it into that part, and dropping it on a track's or a part's
  mixer strip copies it into the first empty place and opens that chain so the block is
  seen. A full chain says so in the status bar; a drum track's own strip points to its parts
  instead of silently losing the block.
- Pasting a chain replaces every place and the chain's output level. Pastes and drops go
  through `SetTrackSound`/`SetSongSound` and are undoable song edits.
- Tests: a block copied from a track pastes into another track, then its chain pastes into a
  drum part (undone); a block dragged from a track board onto another track's mixer strip
  (undone); a Kick block dragged onto the Snare part button (undone). Existing board drag
  tests still pass with the typed payload.

## 2026-11-09 — Mixer: part strips tinted, bus stomp boxes by the names

- **A drum kit's part strips** now carry a light wash of the drum track's color (the track
  color lifted toward white at a low opacity), so the parts read as one group beside the
  strip they belong to. The wash sits over the previous faint strip background and keeps
  the meters, faders and white labels readable.
- **The reverb, chorus and compressor bus strips** open their window from the stomp-box icon
  on the name row, exactly where a track's and the master's icons sit; their top row is
  free. The bus names reserve room for the icon, as the tracks' do.
- Mixer, drum-part, track-stomp, bus-stomp and bus-window snapshots were regenerated and
  checked.

## 2026-11-09 — Palm mutes: longer, beefier, more of the note (M22 rest, 2.1)

- **The performance keeps a palm mute's written length and velocity** and no longer stops
  it dead (`shape_note`). The SoundFont path, which has no palm-muted samples, does what it
  did: `midi::derive` plays a palm mute as an eighth at most, at 85 %, cut at its end. The
  MIDI goldens did not change.
- **The string** damps a palm-muted note with a shelving loss filter (pole plus zero, flat
  below its corner at the fifth harmonic), run twice in the loop: the highs above a few kHz
  go within tens of milliseconds while the fundamental rings 0.9 s (60 dB) on a low E,
  shorter up the neck. The old one-pole could not reach that ratio and clamped the loop
  gain: the fundamental died in about 0.3 s and the pitch went
  as much as 10 cents flat (the second, detuned vibration took over). Now within 1.3
  cents. Open strings compute exactly as before.
- The palm-muted strike keeps the pick's hardness and is 1.4 times stronger, so the
  fundamental starts about as loud as an open note's. A note's end while palm muted damps
  with the stronger of the palm and the finger's release.
- Tests: against the same note open on electric, steel and bass (fundamental within 6 dB,
  attack kept, still sounding well past an eighth, highs 20 dB down or more, within 2 cents,
  low strings ringing longer); a new note on the string ends a palm-muted one (string and
  engine from a score); the shelf design. Engine tests that used a palm mute only as a short
  damped note now use staccato.
- Open: the maintainer's listening check of the reference passages' chugs and power-chord riff,
  clean and through the Lead amp with Tight; a palm-mute amount knob if wanted.

## 2026-11-10 — A Palm mute knob

- The maintainer found the palm mute "merely improved" and asked for a knob. **Palm mute** (in
  the string sound's Strike row, 0 light to 1 heavy, double-click for 0.5) is part of the
  string model and so of every tone, preset and track sound; sounds saved before it get
  0.5, which is yesterday's sound exactly. It moves the fundamental's decay (2.7 s to
  0.3 s on a low E), the highs' (0.075 s to 0.012 s) and how many harmonics the palm keeps
  (the 8th to the 3rd) on a log scale. Only palm-muted notes on the modelled strings change.
- The shelf design no longer moves its pole down when the asked-for highs are out of reach
  at the corner (it took the fundamental too: a heavy mute died before 0.1 s); it stays
  at the corner.
- Tests: light to heavy falls faster and is darker, in tune, the pitch still heard; the
  knob changes nothing on an open note; an old settings entry reads as 0.5 and the model
  clamps the knob; the knob is in the window. `sound_chain_strings` and
  `sound_chain_pickup` and `mixer_stomp_track` snapshots regenerated (the knob in the
  Strike row).

## 2026-11-10 — The pick's attack (M22 rest, 2.2)

- **Click and scrape** (`gscore-guitar/src/pick.rs`).
  - The click is a bipolar slip-off pulse, 0.6 ms (soft pick) to 0.1 ms (hard).
  - The scrape is noise above 1.2 kHz dying in a few milliseconds.
  - Both go into what the pickup or bridge hears, not into the loop: the note is
    unchanged after 50 ms.
  - New knob **Pick noise**, 0 to 1, default 0.5, in the string sound's Strike row.
- **A hard pluck starts sharp**, by the square of its strength, and settles within about
  50 ms: tension modulation on top of the bend. New knob **Attack pitch**, cents at full
  strength, 0 to 20, default 4.
- The slip-off pulse in the loop is the existing strike rounding: its width already
  follows hardness.
- Both knobs are part of the string model and every tone, with the same defaults for every
  kind of string.
- Tests:
  - the click is heard (more level in the first 4 ms, brighter) and the note after 50 ms
    is the same;
  - a hammer-on makes no click;
  - a hard pluck starts sharp, more with the knob and less when soft, and is in tune from
    80 ms.
- Snapshots `sound_chain_strings`, `sound_chain_pickup` and `mixer_stomp_track` show the
  knobs.
- Strings benchmark (this machine): `main` 335 ms, palm mutes 337, pick attack 341 (budget
  250; it was already over on `main`).
- **Found on the way:** `test_amp.rs` `power_chord` never cleared its scratch block, so the
  "chord" was a running sum of everything played: bass-heavy and about 25 dB too hot.
  - The pick's scrape left a tiny offset in that sum, which moved the drive test.
  - Fixed: the strings now add straight into the output.
  - With a real chord, "a drive in front tightens the low end" is false even on the old
    code. It is ignored, and the loudness test now checks an absolute bound.
  - The amp's input pad and the drive were tuned against that signal, which fits the
    maintainer's findings (the drive kills the chug, gain 10 not metal). See
    the M22 plan, 2.7; to be decided.

## 2026-11-11 — The amp recalibrated, a Tight knob on the drive

- **Input pad 0.15 → 0.5** (+10.5 dB), measured on real strings: a hard chord on the
  electric preset's humbucker, peaks against the body (crest factor) at half gain.
  - The old pad came from a mis-summed test chord (fixed 2026-11-10), so on real strings
    Clean was untouched and Crunch mild (crest 6.2 and 3.5 against 6.9 dry) while Lead was
    already saturated (1.4).
  - Now Clean breaks up a little on a hard chord (5.8), Crunch crunches (1.9), and Lead
    has 10 dB more gain at every setting.
  - A first try at 1.6 (+20.6 dB, matching the sustained level the old test chord gave)
    squashed even the crunch to a square (1.46) and broke up the clean voice: too much.
- **Trims:**
  - Clean gives the pad back exactly (unity at no gain).
  - Crunch and Lead at half gain are as loud as before (+14 and +22 dB over the dry chord),
    so tones and mixes keep their level.
  - The drive at its default Drive is as loud as before (-0.2 dB).
- **Drive › Tight** (0 loose, 90 Hz, to 1 tight, 720 Hz, the old fixed value; default
  0.5): the low cut of the clipping path.
  - Measured through a lead at Drive 0.5 and 1, the low band (below about 250 Hz) against
    the whole: amp alone 0.47; the old drive 0.27 and 0.23 (the chug the maintainer missed);
    Tight 1 the same; Tight 0 0.43 and 0.51; the default 0.36 and 0.39.
  - In the chain window and stored with the block (older settings get 0.5).
- Tests:
  - the calibration on real strings (clean stays clean, a crunch crunches but keeps some
    peak, a lead more);
  - the voices keep their levels;
  - Tight keeps the chug loose and thins it tight;
  - the drive's tests at string level;
  - the amp's unit tests' sines scaled with the pad so they keep their meaning.
- Audible change: every amp and drive block. Same loudness at half gain, more
  distortion for the same knob, and a fuller low end through a drive at the default
  Tight. Tones dialled in on the old Crunch or Lead may want less Gain.
- Built-in tones with an amp or a drive: Texas Blues, British Crunch, Classic Rock Rhythm,
  80s Lead, Singing Sustain, Modern Metal Rhythm, Djent Tight. Their knobs are unchanged
  (the maintainer's designs), so the Crunch ones are clearly dirtier now: for the maintainer's ear.

## 2026-11-11 — A computed acoustic body (M22 rest, 2.3)

- `gscore-guitar` `Body`: a low cut below the air resonance, then eight narrow bells for
  the air, top, back and the higher plate modes; Dreadnought and Classical tables.
  - It runs once per modelled track on the sum of its strings. Commuted synthesis swapped
    back, since all parts are linear.
  - It stops computing once silent in and rung out (1 s).
- String sound › Body row: None, Dreadnought, Classical, with **Body** (mix, 0.8) and
  **Size** (0.5).
  - Steel defaults to a dreadnought, nylon to a classical body, electric and bass to none.
  - Sounds and built-in tones that do not name a body get their kind's (`BodySetting::
    Unset`, as pickups).
  - The bodies are not reset on stop or seek: they ring out with the strings' quick fade
    instead of clicking.
- Tests:
  - the air and the top at their frequencies, at least 6 dB over the floor, little below
    the air;
  - Size moves them;
  - a strummed chord within 2 dB of the bare strings, ringing briefly and then silent;
  - None or no mix change nothing, and broken values stay finite;
  - an old steel sound gets the dreadnought;
  - the engine plays a steel track through it (the air resonance heard).
- Snapshots `sound_chain_strings`, `sound_chain_pickup` and `mixer_stomp_track` show the
  Body row.

## 2026-11-11 — A tempo-synced digital delay block

- Maintainer's wish for leads, with the acoustic body.
- **Delay** chain block (`gscore-guitar` `echo.rs`):
  - Time: **Sync** to a note value (1/2, 1/4., 1/4, 1/4T, 1/8., 1/8, 1/8T, 1/16., 1/16,
    1/16T; default 1/8) or **Free** (1 ms to 2.5 s; default 350 ms).
  - **Feedback** (0 to 0.95, default 0.35) and **Level** (the echoes under the full dry
    signal, default 0.35).
  - **Low cut** (120 Hz) and **High cut** (6 kHz), passed by every repeat.
  - **Ping-pong** (0 middle, 1 alternating; default 0).
  - A changed time glides over about 40 ms.
- **Tempo:**
  - `Scheduler::bpm` is the written tempo at the position times the playback speed.
  - `SynthEngine` hands it to every chain (tracks, drum parts, buses, master) before each
    block (`Chain::set_tempo`); WAV export renders through the same path.
  - A delay keeps its chain ringing while echoes are on their way, since the chain's own
    tail hold (0.5 s of silence) would cut an echo that comes later.
- Settings: `delay_sync`, `delay_note` (`dotted_eighth`, ...), `delay_ms`, `delay_feedback`;
  the level, cuts and ping-pong use the block's `mix`, `low_cut`, `high_cut` and `width`.
- Tests:
  - an echo on a dotted eighth at 100 BPM, and free time ignoring the tempo;
  - repeats fading and alternating with ping-pong, and the trail's end known;
  - a new tempo gliding, and a broken value emptying the lines;
  - the engine echoing a half note after a second at 120 BPM and after two seconds at
    half speed (a 1.4 s silence first);
  - the settings round trip;
  - the window: sync, a note value, free time.
- New snapshot `sound_chain_delay`.

## 2026-11-11 — Drums: a hi-hat on one side, missing hits, ring, part pans

The maintainer reported drum beats that sometimes do not play, a sound on one side only for a
few beats, drums too quiet and too short, and asked for a pan per drum part. Measured on
FluidR3_GM (the maintainer's SoundFont):

- **One side only:**
  - FluidR3's hi-hats (and its snare) are stereo: two regions, panned left and right, in
    one exclusive class (the choke group).
  - RustySynth reused any sounding voice of the class, including the voice this very
    note had just started for the other side, so every hi-hat played on the right only
    (left 0.0000, right 0.0064).
  - Fork fix: a note-on id per voice; a region never chokes its own note's voices.
  - The hi-hat is now on both sides (0.008 / 0.012, as the kit pans it), and the snare,
    which lost half too, is about 6 dB louder.
- **Missing hits:**
  - RustySynth plays 64 voices at most and steals the least important one beyond that.
  - Five of six band songs reached 64 in busy passages (the MIDI through FluidR3), and a
    stolen voice is a missing hit or half of a stereo drum.
  - The engine now asks for 256 (RustySynth's most); the busiest song peaks at 107.
- **Ring:**
  - On a drum channel a note-off no longer cuts a one-shot sample: a crash written as a
    sixteenth rings out. Looped samples still release.
  - A drum struck again releases its last hit, so voices do not pile up.
- **Parts lined up:** the mixer read each drum part as the fork's last whole block while the
  channels were copied from the current read position. An audio callback of another
  size than 64 frames shifted the parts against the channels (dropped and repeated
  stretches). The fork now copies the parts with the channels.
- **Part pans:**
  - Each drum part strip has a Pan knob where a track has its knobs (its name stays in
    the labels below).
  - The pan moves the whole stereo hit: towards a side the far channel fades and folds
    into the near one at 0.7, so half of a stereo sample is not lost as with a balance.
  - Kept with the song (`pan` in the part's state, written only off centre), undoable as
    one step per drag, in WAV export too.
- Louder: the fixes make the snare and hi-hats about 6 dB louder and every drum ring out.
  The kit's default part tones are still the maintainer's to design (they stay dry).
- Tests:
  - a stereo hit in a choke group on both sides, and the next hit of the group choking
    it;
  - a drum ringing past its note-off while a melodic note stops, and retriggers not
    piling up;
  - parts adding up to the channel for calls of any size;
  - a part's pan moving the whole hit and only its own part;
  - the pan saved and read back;
  - the mixer's pan knob as one undo step.
- The test SoundFont builder takes zones now (`stereo_choke_drum_soundfont`); the old
  fonts come out byte for byte the same.
- Snapshot `mixer_drum_parts` shows the pan knobs.

## 2026-11-11 — The drum kit wandering left and right with the band

The maintainer: cymbals wander from left to right in a song with all its tracks playing, not
with the drum track soloed (a band's cover, measured locally only, never in the repo).

- Through the engine with FluidR3, every drum part's balance was the same with and
  without the band, but the drum track's own balance swung from -16 to +12 dB with the
  band (-4 to +1 dB soloed): its strip's pan was being changed.
- **Cause:**
  - Short (staccato, so "damped") crashes borrowed a melodic channel like a damped
    guitar note, which handed that channel to the drum strip.
  - When a guitar next borrowed the same channel, its setup (its own pan, 21 or 110)
    came before its note-on and so reached the strip that borrowed it last: the whole
    kit sat hard left or right until the next time.
  - Those crashes were also lost: a borrowed channel is melodic (no drums there), and a
    drum strip only hears its own channel's parts. That was one of the "missing beats".
  - Two guitars sharing borrowed channels moved each other's pan and volume the same way.
- **Fixes:**
  - A drum track's notes always stay on the kit's channel (`midi::drum_note`: no pitch
    shape, no damped end, no fade; drums do not bend and ring out whatever their
    note-off). MIDI out and MIDI files get this too.
  - The mixer takes volume, pan and sends only from a strip's own channel; a borrowed
    channel's setup no longer reaches any strip.
- After the fix the drum track's balance with the band equals its soloed balance, and the
  formerly lost crashes are heard.
- Tests:
  - a staccato hit on a drum track never leaves the kit's channel;
  - a borrowed channel's setup moves no strip, while a track's own channel still sets
    its strip (a mixer unit test).


## 2026-11-11 — Maintainer's review requests: grid click, Stop, gliding cursor, spacing, tuplets, speed

Branch `review-ux-requests` (off main e9bfca9).

- **Grid click:** a plain click on a bar (matrix or ruler) puts the cursor on its first
  beat, drops the selection and the loop that came with it, and plays on from there.
  Shift-click selects from the cursor's bar (or extends the selection); dragging still
  selects. `GridAction::Place`.
- **Back to the start on Stop:** Settings › Editor › Playback, off by default. Starting
  from a stop remembers the first played beat and the selections (`PlayOrigin`, kept over
  pauses); Stop restores them. Only an explicit Stop; the song ending does not.
- **Gliding cursor:** Settings › Editor › Playback, on by default. `Sequence::beat_span_at`
  gives the playing beat with its start/end ticks (swing included); `Places::glide_rect`
  puts the column that far towards the next beat, or the next bar's first beat when it is
  played next on the same line, else the barline. Repaint every 16 ms while it glides.
  The view still follows the beat itself.
- **Cursor bar:** the cursor's bar gets a 5 % tint of the cursor color (also while
  playing; not while a selection is shown).
- **Spacing for fast notes:** below a quarter every halving divides the space by 1.5
  (`Spacing::halving_ratio`; was 1.3 both ways), min space 1.8 -> 1.5. In the maintainer's
  solos the limit was collisions, though: columns kept apart by their widest fret number
  on any string. Now `measure/gaps.rs` checks string by string: same string keeps the gap,
  neighbouring strings may not overlap, others only the minimum space; notation is checked
  on its own staff.
- **Tuplets on the tab** (no notation staff): moved from a 0.9-size number above the staff
  to the first row under it, number 1.2 in a gap of the bracket, hooks up to the notes;
  P.M./let ring rows move down a row in those bars. Single-note groups get a bracket wider
  than the number. The reference picture (imgur) could not be fetched: done after
  Guitar Pro's usual look, maintainer to compare.
- **Speed:** range 25-150 % (was 50-120), the speed list has a typed field on top, the
  trainer's "Up to" is a typed percentage (`TRAINER_TARGETS` removed).
- Goldens and app snapshots rewritten (bar tint, spacing, tuplet row): maintainer to approve.
- Bench (release): layout note_lengths 0.070 ms, multi_staff all 6 tracks 0.362 ms. The
  strings bench is over its 250 ms budget as on main.

## 2026-11-12 — Review round 2: Stop, smooth cursor, squeezed lines, slurs, speed field

Branch `review-ux-requests`.

- **Back to the start:** the maintainer stops with Space (play/pause). With the setting on,
  Space while playing now stops and goes back as well (off: it pauses as before).
  Also: the synth's state lagged a Stop by one audio buffer, so the cursor could follow
  "playing" once more. A pause or stop the callback has not carried out yet (sent within
  300 ms, device open, no error) now reports its own state; a pending Play does not (its
  seek is not done, the position would be old). The callback counts commands as carried
  out only after publishing the state they leave. Test: `stop_goes_back_to_...` (real
  audio, toolbar Stop and Space).
- **Smooth cursor:** the synth published its position once per buffer, so the gliding
  cursor moved in steps. `clock.rs`: the callback publishes the buffer's start tick, a
  time stamp and ticks per second; `Player::display_position` (default: `position`)
  carries it on to now, at most 250 ms, never back by jitter (< 0.1 s of play). Only the
  cursor uses it; loops and count-ins keep the exact position. The page glides the beat
  playing at the frame's own tick (no jump back when the cursor lags a frame).
- **Squeezed lines:** a line of bars that Guitar Pro keeps on one system came out a few
  spaces too wide here, so its last bar stood alone on a line. Columns now
  keep a floor (what the notes need); a line may squeeze the room above the floors to
  60 % (`MIN_SQUEEZE`) to take another bar. Multi-track systems are not squeezed
  (aligned columns' floor = their space). The solo track went from 7 to 6 pages.
- **Hammer-ons/pull-offs** (maintainer's reference picture): the slur goes over the two fret
  numbers (under them on the lowest string), the H/P letter in a row above the tab staff,
  so the numbers can stand close.
- **Tab tuplets** bolder: bold number 1.25, line 0.16.
- **Speed field:** the number is a typed field (click to type, drag to change), a slim
  arrow beside it lists 30-150 % in 10 % steps; together as wide as the old dropdown (the
  toolbar's zoom group still fits at 1000 px).
- Goldens and app snapshots rewritten: maintainer to approve.

## 2026-11-12 — An audible body, tabs for the strings, a window that keeps its size

- **The body:**
  - The maintainer heard no difference between None, Dreadnought and Classical. Measured: the
    first body (eight narrow bells in series, each a few hertz wide) changed a strummed
    chord by under 2 dB in any octave band.
  - Rebuilt (`gscore-guitar` `body.rs`): a low cut, a broad radiation curve (eight
    filters), and sixteen narrow band-pass modes rung from the curve, each standing out
    of it by a few dB and ringing on briefly.
  - At the maintainer's suggestion the Dreadnought is fitted to a reference impulse
    response of a dreadnought. Only its figures were taken: the
    third-octave response, its narrow peaks and its decay (-20 dB after 16 ms).
  - It is now within 1.8 dB of the reference per third octave on average: the air near
    95 Hz up, a deep scoop at 400 Hz, the mids down, a notch near 2 kHz, a strong
    presence from 3 to 9 kHz.
  - On a strummed steel chord, against no body: about -10 dB at 500 Hz to 1 kHz and +6 dB
    from 4 to 8 kHz, about as loud overall.
  - The Classical is warmer and darker on top.
  - `Biquad::bandpass` is new.
  - Tests:
    - a strummed chord's boxy mids well down against the low end;
    - the classical body darker on top than the dreadnought;
    - the dreadnought within 2.5 dB of the reference's figures;
    - size moving the resonances, the ring and then silence, none or no mix changing
      nothing;
    - the engine playing a steel note through it (its fourth harmonic, at the 400 Hz
      scoop, well down against the fundamental).
- **Tabs:** the strings' box no longer shows every knob group at once: Strike, String,
  Pickup, Body and Output are tabs above one row of knobs, and the tab chosen stays while
  the window is open.
- **A window that keeps its size:**
  - The chosen box's knobs sit in an area of one height, the tallest editor's (the EQ's,
    430 px; less on a small screen, then it scrolls).
  - The slot above the board (the tone's rows, or a drum part's level) has one height
    too.
  - Switching boxes, parts or tabs no longer moves or resizes the window. The strings'
    and the EQ's window are now equally tall.
- **CI:** the GitHub runner's GPU anti-aliases the EQ's curve and the compressor bus's
  needles a little differently. Those two snapshots failed with 20 and 23 pixels off by up
  to 1.5 (YIQ), none above 2. They now use a colour tolerance of 2 per pixel
  (`curve_tolerance`), still with no pixel allowed past it.
- Snapshots: every Sound chain window (the fixed size), the strings' (tabs) and the
  mixer's stomp-box view were regenerated.
- Open (maintainer, for later): in the clef selection window the clefs do not fit into their
  selection boxes.

## 2026-11-12 — Kind tab with pictures, a divider, a smaller window

- **Kind tab:** which strings play the track is now the strings' first tab, named Kind
  (maintainer: not "Strings", not "Played by").
  - Four large picture tiles (124 px, the pictures 92 px) in the instrument symbols'
    flat shape language, with their names below.
  - Nylon: a classical guitar with a rosette, a wide tie-block bridge and an open
    slotted headstock. Steel: a dreadnought with a pickguard, a pin bridge and tuners.
    Electric and Bass: the track panel's own symbols.
  - Bare on the panel, filled when hovered or chosen, as the palette's tiles
    (`app/string_kinds.rs`, `instrument::paint_strings`).
- **A divider** separates "Played by" from the tabs.
- **Smaller window:**
  - With the strings' knobs on tabs, the EQ-sized editor area left most windows half
    empty.
  - The area is now 250 px, enough for every editor but the EQ's. A chain with an EQ
    in it takes the EQ's 430 px.
  - Switching boxes still never resizes the window; only adding or removing an EQ does.
- `cargo xtask tones --list` names `list` (the commands are plain words).
- Tests: the Kind tab shows the four kinds and is the first; tests that type into a
  knob choose the Strike tab first. Snapshots of the Sound chain windows regenerated.

## 2026-11-12 — `cargo xtask tones programs`

- Lists the guitar and bass programs (24-39) with their General MIDI names, the kind of
  string each plays and the built-in tone it starts on.
- With a settings file (optional here), it also shows the saved tone standing in for a
  program or that the program has its own tone on this machine.
- Test: the sixteen programs with their names, kinds and tones, a saved tone and an own
  tone marked.

## 2026-11-12 — Imported tones remember their saved tone; `cargo xtask tones update`

- The maintainer imported a saved tone for program 28 and the list still said "own tone on
  this machine", while another imported program said "saved": the two notes were about
  this machine's settings, not about the import.
- `import` now records on the built-in tone which saved tone it came from, with a
  fingerprint of that saved tone (`source` in `tones.json`; only the tool reads it).
- `programs` shows `[saved: NAME]` for an imported tone, with "changed: run `tones
  update`" when the saved tone was edited since, or "no longer in the settings".
- What plays on this machine instead of the built-in tone is a separate note:
  `[this machine: own tone]` or `[this machine: NAME]` (a saved tone matched by name).
- `update [--dry-run]` copies every changed saved tone again; the built-in name, family
  and description stay, and a tone whose saved tone is gone is left alone.
- Tones imported before this carry no reference: importing them once more links them.
- Test: an import is listed as saved, a changed and a deleted saved tone are marked, a
  dry run writes nothing, the update copies the changed one and keeps its description.

## 2026-11-12 — A program plays an imported tone or its plain strings, nothing else

- The maintainer's model: a program's default is a built-in tone imported from one of the
  saved tones, or nothing. Three other mechanisms are gone:
  - **Per-program tones in the settings** (`preset_tones`), leftovers of the one day
    (7 November) when the Sound chain window wrote them. They overrode the default and
    even decided a program's kind of string. An older settings file's list is ignored
    and gone at the next save; `PresetTone` stays as the song's per-track tone.
  - **The eighteen made-up tones** in `tones.json` ("none of them should be used, it's
    better to have an empty sound"). A program without a tone plays the kind's strings
    as the settings have them, with no effects. An empty library is valid.
  - **Name matching**: a saved tone no longer stands in for a default because its name
    resembles the built-in one's (`saved_default_for`).
- With the made-up tones went the mapping of Guitar Pro's RSE sound to the nearest of
  them (`song_state/rse.rs`): a GP7 file opens on its programs' defaults. Songs that
  already carry a tone keep it.
- A bass still ignores a tone the song carries and plays its program's default.
- `tones list` shows what was imported from each saved tone; `tones programs` shows
  `(none)` for a program without a tone and no "this machine" notes any more.
- Tests no longer depend on which tones the library holds: lookups and the picker's rows
  are tested on a small library made in the test, the window tests pick a saved tone.
  The snapshots that show the track panel's tone table were regenerated; they still
  show the embedded library, so an import changes them.

## 2026-11-12 — Generic icons for the kinds of strings

- The maintainer found the instrument pictures on the Kind tab too busy ("not guitars"): the
  tiles are small again (100 x 70 px, a 36 px icon and the name).
- The icons are generic, a few strings lying across, showing what tells the kinds apart:
  - nylon: three smooth, fairly thick plain strings;
  - steel: thinner, heavier downwards, the lower two wound;
  - electric: thin strings over a pickup and its pole pieces;
  - bass: two heavy wound strings.
- `instrument.rs` is back as it was.

## 2026-11-12 — A built-in cabinet modelled on a Marshall 4×12

- A Cabinet block without a file plays a computed cabinet (`gscore_guitar::
  built_in_cabinet`). Loading a WAV into the block replaces it, as before.
- It is modelled after the maintainer's reference impulse response, a Marshall 1960A with
  G12M speakers and an MD 421 at the cap. Only its figures were taken: the third-octave
  response, the breakup peaks and the decay (-20 dB after 13 ms).
- A chain of 17 filters, fitted within 2.0 dB per third octave on average:
  - a low cut near 90 Hz, a body from 150 to 400 Hz;
  - a dip around 1.1 kHz, presence from 2.4 to 4 kHz;
  - a fourth-order fall above 5 kHz that levels off above 10 kHz;
  - narrow cone peaks.
- Rendered once into a 200 ms response, unit energy as a loaded file, and played by the
  same convolver (mix, gain and cuts as for a file).
- The board's box says "built-in 4×12" for a cabinet without a file.
- Tests:
  - the fit to the reference's figures;
  - the response made once, at unit energy, died away by 100 ms;
  - a cabinet without a file plays it, a file replaces it, a room without a file stays
    empty.
- Found on the way: `dismissing_an_open_error_shows_the_empty_workspace` fails when the
  repository sits at a very long path (the notice with the long file path is wider than
  the test window), also on plain `main`; at the repository's own path it passes.

## 2026-11-12 — The Cab block: built-in responses in a dropdown, the bodies moved there

- The block is called **Cab** in its menu, on the board and in its editor (was "Cabinet /
  body").
- Choosing a Cab no longer opens the file dialog: it starts on its built-in response.
  Only a Room still asks for its file.
- The editor's dropdown offers:
  - **Rock**, the 4×12 after the maintainer's Marshall 1960A / G12M impulse response;
  - **Acoustic**, the dreadnought body;
  - **Classical**, the classical body;
  - **Load file…**.

  A loaded file shows its name there; picking a built-in one drops the file. The choice is
  stored as `cabinet` (`rock`, `acoustic`, `classical`); older blocks read as Rock.
  Another built-in response is a structural change, so the chain is prepared again.
- **The acoustic bodies moved into the Cab block** (maintainer's wish):
  - `body_response` renders each body once into a 0.4 s impulse response at unit
    energy.
  - The string sound's Body tab, `StringModel`'s and `StringSound`'s body fields and the
    engine's body per track are gone.
  - Saved sounds keep their old body fields, unread.
  - The body's Size knob is gone (a response is fixed); its Body knob is the block's
    Mix.
- **Open for the maintainer:** the built-in acoustic tones in `data/tones.json` played through
  the string sound's body. They need a Cab block on Acoustic or Classical to sound the same
  again. The library was left alone: the maintainer has uncommitted changes in it.
- Tests:
  - the bodies as shared responses at unit energy that fade to silence;
  - a steel track through an Acoustic cab (its 400 Hz scoop heard);
  - a file-less cab playing its chosen response, another response being a structural
    change, a file replacing it;
  - the window: a Cab starts on Rock with no dialog, and the dropdown offers the bodies
    and loading a file.
- New snapshot `sound_chain_cab`; the strings' tabs (no Body), the menu and the windows
  regenerated.

## 2026-11-12 — Guitar Pro's RSE sounds as placeholders for the built-in tones

A GP7 file names the RSE sound of every track. The made-up mapping from those sounds to
made-up tones is gone; in its place the tone library (`data/tones.json`) has a table `rse`
from a sound's name to one of its tones, filled by the maintainer:

- The name is the instrument (the last part of the sound's path) and the sound's own name,
  `Distortion Guitar/Hard Rock` (`rse_sound::key`). Only the first sound of a track counts.
  Nothing of the RSE preset itself is read or used.
- `cargo xtask tones rse PATH...` lists the sounds the guitar and bass tracks of Guitar Pro
  files use, how often, on which kind of string, and the tone each starts on.
  `rse --map SOUND --tone NAME` and `rse --unmap SOUND` edit the table; `import --rse SOUND`
  maps while importing. `check` refuses a mapping to a tone that is not in the library.
- A track whose sound is mapped starts on that tone, ahead of its program's
  (`Playback::track_default_tone`), in playback and in audio export. It is a default: nothing
  is stored in the song, so a changed mapping is heard the next time, and a bass follows it
  too. A tone the song carries still wins on a guitar. The tone must be of the track's kind
  of string, as for a program.

## 2026-11-13 — v0.2.0 preparation

- `tones normalize` measured a tone over 0.2 to 1.5 s of its reference note. A muted tone
  is over by then, measured silent and got the largest output level (+24 dB: "Muted
  Guitar"). A note that has died away is now measured over its first 0.2 s, and a tone that
  makes no sound at all keeps its output level.
- The browser build compiled with ten dead-code warnings for desktop-only code (audio
  export, MIDI out, the tone tool's helpers); they are marked as such.
- `docs/gaps.md` (sound section), `docs/usage.md` (modelled guitars, tones, sound chain,
  mixer) and the README brought up to date; version 0.2.0.
- A save test waited for the save before the Ctrl+S key had been handled (the key is
  queued until the next frame), so on a slow machine the song was reopened before it was
  written (`a_songs_mixer_state_travels_in_its_notes` on CI). The three tests that save
  this way step one frame first.
- Hammer-on and pull-off slurs in the tab touched the fret numbers: their ends sat 0.42 of
  the number's size from the string line, about the digits' top. Now 0.62, with a flatter
  bow (0.4) so the slur stays under the next string.
- "Return to where playback started on Stop" is on by default for v0.2.0 (the gliding
  cursor already was). A settings file that stores the choice keeps it.
- The browser build crashed on every edit ("RuntimeError: unreachable"): the edit history
  stamps each entry with `std::time::SystemTime::now()`, which panics on
  `wasm32-unknown-unknown`, and after a panic the page is dead, so Play "crashed" too. The
  app now reads the time through `crate::SystemTime` (`web_time` in the browser), and a
  test forbids the `std` clocks in the app's sources. Checked in headless Chromium: new
  song, a tone from the track panel, typed frets, Play.
- The browser played every guitar clean: the app sent the string models, tones' chains,
  buses and drum parts only to the desktop synthesizer. They now cross to the worklet as
  `gscore_audio::SoundMessage` bytes (`sound_wire.rs`, round-trip tested;
  `SynthEngine::apply_sound` prepares the chain), through `WebPlayer`'s calls, which
  mirror `SynthPlayer`'s; the app picks the player with `sound_player!`. The worklet keeps
  the sound for a SoundFont that arrives later. Checked in headless Chromium: the
  messages the app posts were replayed into the built worklet in Node; after choosing
  "Overdriven Guitar 1" the same note came out six times louder with a crest factor of 3
  instead of 17.
- `docs/gaps.md` has the browser build's gaps in one section (sound, files, app), for
  later work.
- Browser: tracks panned right lost level and a hard-right track was silent. The
  AudioWorklet node was made with its defaults (one input, one output), and such a node's
  output has as many channels as its unconnected input: one, so the right channel the
  worklet rendered was dropped. The node is now a source (no input) with a stereo output.
- Without measured levels (MIDI output, the browser) the mixer showed the compressor and
  chorus buses as silent whatever was sent into them (a leftover from before the Comp
  knobs existed). They are estimated like the reverb bus now: the loudest send, through
  the bus's level. The sends themselves did reach the browser's synthesizer (recorded:
  `CompSend` messages while the knob is dragged; the replayed note is louder with it).


## 2026-11-13 — Update check and release checksums

- Releases get a `SHA256SUMS` file (every asset's SHA-256, written by the release job);
  README says how to check a download with it on each system.
- Update check (maintainer decisions: notify and link only, never download or replace itself;
  asked once at the first start; `ureq` 3.5 with rustls/ring and Mozilla's roots, desktop
  only). `update.rs` asks `api.github.com/.../releases/latest` on a thread of its own
  (20 s timeout, answer capped at 1 MB, user agent `GuitarScore/<version>`, nothing else
  sent) and compares by semantic versioning; a `git describe` build counts as its tag,
  `-dev` as its version. The link must be this project's releases page, notes are cut at
  4000 characters. `app/updates.rs`: the first-start question (after crash recovery and
  other questions; dismissing asks again next start), a daily check after a yes (quiet
  when offline), Help › Check for updates (says "latest version" or why it failed), the
  "Update available" window with the notes (headings and bullets lightly formatted) and
  Skip this version / Later / Download (opens the release page). Settings › Editor ›
  Updates switches the daily check. Settings: `check_for_updates`, `update_checked_at`,
  `skipped_update`. Only the desktop binary asks (`enable_automatic_update_check`), so
  tests and the snapshot tool never contact anyone. New snapshots `update_question`,
  `update_available`; `--ignored github` test does the real request (passed).
- Open: verifying a download against SHA256SUMS in the app only makes sense once it
  downloads; signing (M20) before any self-update.

## 2026-11-13 — Built-in tones under fixed names again

- Since 9a0cb5b the built-in tones were named after the saved tone they were imported
  from (`tones import` took the preset's name unless `--name` was given), so the pickers
  showed "Metal Guitar 1", "Clean Bass 1" and the like. Maintainer: the names are fixed, an
  import must not change them, and every tone stands on its own even when two have the
  same settings.
- `tone_library::PROGRAM_TONES`: one tone per program 24-39 with a fixed name, family and
  description (the pre-9a0cb5b names: Nylon Classical, Steel Fingerpicked, Warm Jazz,
  Clean Single Coil, Classic Rock Rhythm, Modern Metal Rhythm, 80s Lead,
  Clean Finger, Pick, Slap, Driven; 28 is Muted Overdriven Guitar (maintainer's name); new for the bass programs that had none: 32 Round
  Acoustic, 35 Smooth Fretless, 37 Bright Slap, 39 Deep Round). `import --program N`
  fills program N's tone and keeps its name; `--name`, `--family` and `--description`
  are refused; a saved tone of another kind of string than the program's is refused.
  `validate` (`tones check`, and every write) refuses a tone that is not a program's,
  under another name, or with another family or description.
- `data/tones.json` migrated: each program's sound copied into its own tone (26 and 27
  both carry the "Clean 1" sound, all eight basses "Clean Bass 1"; the source link is
  kept, so `tones update` refreshes each). "Natural Steel 1" had no program and is gone
  (in git history). The tool writes the file back byte-identical.

## 2026-11-13 — Review fixes (update check, tone names)

- Tones with the same settings (26/27 "Clean 1", every bass "Clean Bass 1") were named by
  the first match, so every bass track showed "Round Acoustic" and every program 27 track
  "Warm Jazz". `current_tone_choice` now prefers the track's default tone among equal
  ones. Still open: choosing a non-default tone with the same settings as the default
  shows the default (the song keeps a track's tone by its settings, not by name); it goes
  away once the maintainer dials in their own sounds.
- `tones check`/`import`/`update` refuse a tone of another kind of string than its
  program's (`update` could copy a saved tone whose strings changed, and the tone would
  never play).
- Update check: a yes to the first-start question checks at once (it waited for the next
  start), and an app left open checks again a day later.
- Not fixed (browser, other session's code): `gscore-worklet` keeps every sound message
  after the SoundFont loaded, though they are only replayed once.

## 2026-11-13 — A calmer vibrato

- Maintainer: the vibrato was too strong and hectic. It swung ±50 cents (slight) and ±100
  cents (wide), a whole semitone and more, and its speed was a third and a half of a
  beat: 6 Hz at 120 BPM but 10 Hz at 200 BPM. Now ±25 and ±50 cents at 5 and 4 Hz,
  whatever the tempo (`effects::vibrato_period`, from the tempo where the note starts;
  `build::collect` makes a tempo map for it). The playback speed slider still slows it
  along with the song. Event goldens rewritten (only pitch bends changed).
- Not done: a vibrato that fades in after the attack, as a player's often does.

## 2026-11-13 — Closer dynamics on the modelled strings

- Maintainer: fff is too far from f. The strike's level followed `velocity ^ 1.3` and its
  hardness `0.4 + 0.6 × velocity`: fff measured 3.47 dB above f (RMS over a second, low
  E, electric) and much brighter. Now `velocity ^ 1.0` and `0.55 + 0.45 × velocity`:
  2.68 dB, and a smaller jump in brightness; ppp to fff spans about 18.5 dB instead of 24
  (`VELOCITY_LEVEL_EXPONENT`, `VELOCITY_HARDNESS` in gscore-guitar's string.rs; test
  `fortississimo_is_only_a_little_louder_than_forte`).
- Not changed: tracks on the SoundFont synth follow the SF2 standard curve (fff 5 dB
  above f); the velocities themselves stay Guitar Pro's (15 to 127).

## 2026-11-13 — Gaps 6 to 9: pitched tracks, a limiter, performance, browser crashes

- **Pitched tracks (gap 2, was "6" in the maintainer's list):** already fixed on 2026-11-06
  (13d748d); the gap entry was older. Checked all 26 band files: every first-staff note's
  string and fret on the stand-in tuning gives its GP7 `Midi` pitch, `gscore-cli midi`
  skips no note, and a voice track draws as notation only (its clefs follow the file).
  Gap rewritten; what is left is note entry on stand-in strings and second staves.
- **Safety limiter** (`gscore-audio/src/limiter.rs`): stereo-linked peak limiter without
  look-ahead at the very end of `SynthEngine::render_block`, after the master meter:
  ceiling -0.5 dBFS, hold 10 ms, release 150 ms; bit-exact below the ceiling (the gain is
  kept as a deficit below 1, which does not stall in f32 near 1). Desktop, WAV export and
  the worklet all get it. Sixteen loud tracks: the mix reaches 1.49 × full scale, the
  output stays at 0.944. Tests: unit tests plus `tests/test_limiter.rs`.
- **Strings 358 → 231 ms** (`cargo xtask bench`, budget 250): `floor` in the delay line's
  read was a libm call (x86-64 without SSE4.1) → truncation; the Lagrange weights are kept
  while the delay holds (a "glide" whose step is below one ulp keeps them too) and worked
  out directly while it really moves (keeping them then was slower); the loss filter is
  solved as a quadratic instead of 24 bisection steps (redesigned every block while a
  string bends). All bit-exact except the loss design (within 1e-5 of the old search; a
  test keeps the search for comparison). Measured by switching parts off (no profiler on
  this machine): the second vibration costs about 105 ms of the old 358, the output's
  three filters 52, the pickup 13.
- **Whole-engine benchmark** (`gscore-audio/examples/engine_bench.rs`, `--check` in
  `cargo xtask bench`, budget 500 ms per second): 470 ms at first. The built-in cabinet
  was 200 ms long; past 40 ms it is 84 dB down, and at 1 920 samples the convolver needs
  only its first stage: 403 ms. A silent drum part with its tail over no longer runs its
  chain. Per track per second: amp about 9 ms, cabinet 4, compressor 2.7, EQ 1.2, a
  computed reverb 14 (left out: rooms belong on the bus).
- **Browser crash screen** (gap 30): the panic hook calls the page's `guitarscoreCrashed`,
  which hides the canvas and offers the unsaved songs for download. The app hands the page
  a GP7 copy of each tab with unsaved edits once they rest for a second
  (`app/web_rescue.rs`), kept in JavaScript outside the wasm instance. `song_with_state`
  now builds the song for Save and for the copies alike.
- **Stale browser build** (gap 31): the worker's install fetched the shell through the
  HTTP cache, and the visit after a deploy was served by the old worker. Shell fetched with
  `cache: "reload"`; the page reloads once on `controllerchange` (not on a first visit).
- **Smoke test** (`xtask/src/web/page_checks.rs`): a song dropped on the canvas and a
  typed fret give a rescue copy (6 845 bytes, a zip); the crash screen offers it; a
  simulated deploy runs at the next visit (with the reload switched off it fails: "still
  runs the previous build"). The deploy check runs last on the app page: putting the built
  files back is one more deploy to the page.
- Seen on the way: `cargo clippy` for wasm fails in `gscore-session` (`drop(File)` is
  `drop_non_drop` there); CI checks wasm with `cargo check` only, so it is not caught.
- Not done: a limiter meter or block, a storage-backed journal in the browser (copies are
  in memory only), the amp's cost.

## 2026-11-13 — Second staves kept and played; GP6 drums

- **Data loss found:** saving a GP7 file dropped every track's second staff (a piano's
  or synth's bass): hundreds of notes were lost, and the save check could not see it because
  the staves were never read.
- Maintainer chose a full staves model (every staff equal everywhere). Stage 1 (86478aa):
  `gscore-gp` `Track::staves`, GPIF read/write of every staff; `gscore-model`
  `StaffIndex`, `StaffView`, every measure edit and its undo on every staff, a new bar
  keeps its staff's clef, validation and the save comparison per staff. All 26 band
  files round-trip with every staff note for note the same (checked per staff against
  the original XML).
- Stage 3 (78116c9): `TrackView::on_staff`; playback walks every staff at its own
  tuning, a staff's strings numbered from 12 × its index so staves never cut each other.
- Stages 2b (positions with a staff, editing) and 4 (drawing) are in
  the staves handoff (done since).
- **GP6 drums** (78c9853): element and variation mapped to GP7 articulations, checked
  against `multi_staff.gpx` and its GP7 twin: its drum events now equal the GP7 file's
  (golden rewritten; one kick differs, edited in the GP7 file). Drum bars are written
  with the `Neutral` clef (were `G2`).
- Not done: GPX export writes drum notes the GP7 way; drawing and editing second staves.


## 2026-11-13 — Second staves drawn and edited

- **Layout** (`gscore-layout`): a row of a system is a (track, staff) pair; `layout_with`
  makes one `Part` per staff through `TrackView::on_staff`. A track's staves stack closer
  than tracks (4 vs 5 spaces), each in its own clef with its own key and time signatures,
  joined by one line and a SMuFL `brace` (stretched over the group), with the name once
  beside them; a track with several staves is notation only, as Guitar Pro writes a
  keyboard. `LayoutCache` and `Places`/`TrackPlaces`/`Hit` carry the staff
  (`staff_places`, `hit_in_voice_on`). Fix on the way: `Notation::octave_up` is now set
  for string instruments only, so a piano's bass staff is written at pitch instead of an
  octave high. New golden `two_staves.all.svg` (maintainer approval of the picture still
  needed) and `tests/test_second_staff.rs`; no existing golden changed.
- **Positions** (`gscore-model`, `gscore-edit`, `gscore-app`): `BeatPosition.staff`,
  `Song::beat`/`measure_at`/`staff`, `edit_measure_at`/`edit_measure_of` (every edit that
  takes a position uses them), `Cursor.staff`, `Selection::Beats.staff`. Up/Down cross
  from one staff to the next and back; clicks, right-clicks and drags take the staff under
  the pointer; the cursor, its scroll and the page readout use that staff's places.
  `Command::to_line` writes `staff=` only for a later staff (an old line means staff 1),
  and the parser reads it. Number of touched files is large because every `BeatPosition`
  literal gained `staff: StaffIndex::new(0)`; staff 0 behaves exactly as before.
- **The rest**: measure copy/paste takes every staff of a track; `Song::issues` walks
  every staff (with its own strings) and `Issue` carries the staff; the track panel lists
  each staff's tuning; `beat_excerpt` plays only the staff being edited. The two-staff
  song is in `common::test_songs()`, so apply/undo and `panic_hunt` run on it, plus a hunt
  over `staff=2` for every command with a position.
- `cargo xtask ci` green. Not done: the tuning dialog still edits the first staff only,
  MusicXML with staves, `gscore-cli dump` and the lyrics editor per staff.

## 2026-11-13 — The mixer in the View menu, on F3

- New action `toggle_mixer` (label "Mixer", bound to F3 in the built-in keymap) shows the
  mixer in the bottom panel instead of the measure grid and back; the grid's own
  Mixer/Grid button and the new View entry run the same code
  (`GuitarScoreApp::toggle_mixer`), so the choice is saved to the settings as before. The
  View menu entry is selectable (ticked while the mixer shows) and writes F3 beside it;
  the action needs no open song, like the other view actions. App test:
  `f3_and_the_view_menu_switch_between_the_song_grid_and_the_mixer` (key and menu, both
  ways, remembered in the settings). `docs/usage.md` lists F3.

## 2026-11-14 — Transposition: sound or notes, from the toolbar or a window; the tuner in Tools

- **Transposition** (maintainer's design, in steps): the toolbar's control is the tuning fork, the
  value in semitones (0 by default, click it to type one) and a small split pair (− over +).
  The fork switches the transposition on and off (A/B); it starts off and is only clickable
  once there is a value. The value is GuitarScore's own (`Track::transpose_sound`), *not* the
  format's `<Transpose>` block: Guitar Pro's own `<Octave>-1</Octave>` on a guitar is its
  written-vs-sounding octave (our notation's `octave_up`), and the MIDI in every `testdata`
  `.mid` shows it does not move the sounding pitch — so existing files play exactly as
  before, and the value travels in the song's notes (`TrackSound::transpose`, applied on
  open, collected on save). Playback adds it in `TrackView::sounding_pitch`; the layout uses
  `written_pitch`, so the score and the tab stay.
- **The transpose window** (Tools › Transpose…): whole song or the shown track, the sound
  (`transpose_by`/`transpose_track_by`, clamped to an octave) or the notes themselves with
  "Change the fingerings" (`transpose_notes`: each note is re-fingered by target pitch —
  its own string first, then the nearest that can hold it; a note that cannot be placed
  fails the whole edit unchanged). Drum kits are left alone. One undo step each.
- **The tuner** moved to a Tools menu before Help, with the transpose window; its toolbar
  button now draws a sound wave (the fork became the transposition's).
- **The tuning dialog** has a play button per string (a reference tone of its open note,
  filled with the accent color while it sounds, and the same button stops it); close and OK
  silence it.
- **Toolbar layout fix:** the transport could grow over the right group's buttons and take
  their clicks (the width feedback oscillated with the position readout). The transport now
  gets the room between the groups, its readout keeps fixed widths (so it does not shift
  while the clock counts) and drops its parts in order of importance (time, measure, bar
  fill, tempo) on a narrow window; the SoundFont loading progress moved to the status bar.
  Tests that assert the readout use a wider window (`wide_app_with`).
- Tests: model (`edit/transpose_tests.rs`: sound vs written, per-track, notes re-fingered,
  a note that cannot move, the switch, undo), command round trips and `panic_hunt`, and app
  tests for the toolbar control, the window and the tuning play/stop buttons. App snapshots
  regenerated: the menu bar gained Tools, the toolbar gained the transposition control.

## 2026-11-14 — A drum room, stems, input trim and meters, solo-safe buses

- **Drum room.** Each drum kit's parts now send into one short room of the kit's own
  (`gscore_audio::drum_room_spec`/`drum_room_knobs`: a computed reverb, size 0.25, decay
  0.6 s, no meaningful pre-delay, all wet), the way a room's overheads glue a kit
  together. The mixer keeps one prepared chain per drum track (built on the synth's
  housekeeping thread like the other chains, never in the callback), accumulates the
  parts' post-fader sends into its input, runs it while it rings, and adds its return to
  the kit *before* the track's own chain, fader and bus sends — so the kit's processing
  and its reverb/compressor sends hear the room, and a bus stem's sends do too. Every part
  has a **Room** knob (0-127, 0 dry) in its mixer strip and beside its level in the sound
  chain window; it is saved in the song's drum-part block (`DrumPartSound::room`) and
  exported (`PartChoice`/`StemPart`, `SoundMessage::DrumRoom`/`PartRoom`). Web, wire and
  worklet carry the two messages.
- **Input meter and trim.** Every track has a trim before its chain (−24..+24 dB,
  `TrackSound::trim_db`, saved with the song and used by the WAV export), and an input
  meter that shows what reaches the chain after it (`Meters::input`, `Which::Input`,
  `SoundMessage::Trim`). The Sound chain window has the "Input trim" knob and the small
  stereo "in" meter beside the chain output, so an amp or a compressor can be driven by
  how hard the input hits it instead of the track's level.
- **Stems.** File › Export › Stems (WAV)… writes one WAV per track (its own sound through
  its chain, fader and pan, without the buses or the master) and one per mixer bus (only
  what the bus returns, through `StemPart::Buses` and the mixer's `dry` switch), into a
  chosen folder; `gscore-cli wav <file> --stems DIR` writes the tracks' files.
- **Solo-safe buses.** Checked and pinned: solo filters only the sequence, so a soloed
  track's sends still reach the reverb, compressor and chorus buses, and solo never mutes
  a bus (`a_soloed_track_keeps_its_sends_in_the_buses`).
- Tests: the room's tail and its proportion to the send, the trim against the input meter,
  `PartRoom`/`DrumRoom`/`Trim` wire round trips, the part Room knob as one undo step, and
  bus stems carrying only the bus. App snapshots regenerated for the trim row and the
  parts' Room knob.

## 2026-11-14 — A kit room to edit and send the whole kit into, chain-output meters, safer deletes

- **Soloing a drum part solos its track.** A part's solo is only useful when the rest of
  the song falls silent with it, so the solo buttons of a kit's parts now set the drum
  track's own solo too (one undo step, `Command::Batch` with the part's state). Un-soloing
  the last soloed part un-solos the track; another part still soloed keeps it on. The
  track's own Solo button is unchanged.
- **A kit-wide Room send and an editable room.** The drum track's strip now has a Room
  knob beside Reverb/Chorus/Comp (short captions on a kit's strip, five knobs in the same
  width): the whole kit, after the parts' levels and before its chain, into the kit's
  room. The parts' Room knobs and this one feed the same room. "Kit room…" in the Sound
  chain window opens the room (the computed reverb's size, decay, pre-delay, damping,
  modulation, width and cuts, always all wet), stored with the song
  (`TrackSound::drum_room`/`drum_room_send`, default `default_drum_room`: size 0.25, decay
  0.6 s). Knob changes are sent as settings, not rebuilt, so the short tail is not cut;
  `DrumRoom`/`DrumRoomSettings`/`TrackRoomSend` join the wire (new message numbers 16, 18,
  19). The WAV export and stems render the room and both sends (`RoomChoice`).
- **The chain-output meter.** Next to "Input trim" there is now the same small stereo
  meter beside "Chain output", showing what leaves the chain (after its output level,
  before the fader): `Meters::chain_output`, `Which::ChainOutput`.
- **Delete a note alone.** The Delete key now runs its own action (`delete`, "Delete note
  or beat"): it clears the note under the cursor when the cursor's string holds one, and
  removes the whole beat only when that string has no note, so a chord can be edited note
  by note (the cursor on an empty string still deletes the beat). Rests do not count. The
  menus' "Delete beat" (`delete_beat`) still removes the beat.
- **The input trim starts at −6 dB.** The chain input meter showed the modelled strings'
  plucks near −2..−6 dBFS (steel −1.9, electric −5.5, bass −6.1 at the old settings), so
  it sat in the red on every tab. The trim is now stored as `Option<f32>` and defaults to
  −6 dB: the meter is green, `xtask tones normalize` keeps working relative to it, and the
  knob shows the pad and can be changed per song. (`tones normalize` also reports the
  reference note's peak and the strings' input level now.) Turning the amp's or drive's
  input down by 6 dB makes the built-in tones cleaner; the tone library's outputs were not
  regenerated for this.
- **The tempo and repeat dialogs** got the same small split −/+ pair as the transposition:
  a beat per minute slower/faster, and one repeat fewer/more.
- Tests: a kit room round trip (window, payload, Default), the kit Room knob as one undo
  step, a part's solo soloing its track (and the last part un-soloing it), Delete on a
  chord note vs. an empty string, and the input trim's new default. Snapshots updated for
  the five-knob drum strip, the two chain meters, the trim value and the Kit room button.

## 2026-11-14 — The sound-chain entry on every mixer strip is a named bar

- The tiny 14×14 stomp-box icons at the bottom of the mixer strips were hard to find. Every
  strip now has a full-width, framed bar between its knobs and its fader, with the stomp
  box and the words "Sound chain" (a track, a drum part or the master) or "Edit…" (a bus),
  highlighting on hover and carrying the same accessible labels and tooltips as before.
  The bar takes 21 points from the fader (which stays generous); the drum parts arrow
  stays in the corner. A second row of send knobs was the other option, but it would have
  cost every strip (buses too) 40 points of fader and still needed a label; the bar is a
  larger target than the icon and says what it does. The chain is also still reachable from
  the track panel. Mixer snapshots regenerated.

## 2026-11-14 — Two rows of knobs on a mixer strip; a larger way into the sound chain

- The one-row strip with a thin "Sound chain" bar still read as cramped, so the strip now
  has two knob rows: pan, reverb and chorus above; the compressor send and (for a kit) its
  Room send below, with full captions. Under them the "Sound chain" bar is taller (26
  points, 12-point text, a larger stomp box), and the faders still have room. Bus strips,
  which have no knobs of their own, use their whole top for a large "Edit…" button instead
  of a thin bar; the master keeps its pan and the chain bar. The drum part strips keep
  their pan and Room knobs and the same bar, aligned with the tracks. The mixer snapshots
  were regenerated.

## 2026-11-14 — The sound chain stomp box in the sends' row; grid zoom and a delete button

- **Mixer:** the full-width "Sound chain" bar is gone. The stomp box (no text) sits in the
  second send-knob row, beside the compressor send (and a kit's Room send): pan, reverb
  and chorus above; comp, room and the chain below. The send knobs are back to 20 points.
  A drum part's strip has pan, room and the stomp in its single row; the master has its pan
  and the stomp; a bus strip has no knobs, so its (slightly larger) stomp sits at the top
  center.
- **Note input:** the voice selector (1-4) moved to the top of the section, centered.
- **Grid zoom and delete:** the song grid's header gained a trash can (delete the shown
  track) and the score's magnifier buttons with the "100 %" reset. They scale only the
  measure columns (0.2-3.0, saved with the view), so a zoomed-out grid shows the whole song;
  the row heights and track controls stay legible. `ViewState::grid_zoom`,
  `GridAction::SetGridZoom`, `Icon::Delete`.
- **Settings gear:** drawn like the ⚙️ emoji: a thick body with a hole and eight filled
  teeth, instead of a thin circle with radial spokes.
- Tests: grid zoom out and the 100 % reset (a zoomed-out snapshot), the header's delete
  button, plus the existing voice and mixer tests; snapshots regenerated for the moved
  voice row, the new header buttons, the mixer and the gear.

## 2026-11-14 — The mixer's two columns: the sound chain on the left, the sends on the right

- A track strip's top is split in two: a narrow left column with the sound chain's stomp
  box, centered, and a right column with all the sends in two rows — pan, reverb and
  chorus above; comp and (for a kit) room below. A drum part's strip and the master use the
  same two columns with their one row of knobs; a bus (no sends) keeps its stomp centered
  in the top. This is what the earlier one-row bar and the icon-in-the-grid variants were
  trying to be. Mixer snapshots regenerated.

## 2026-11-14 — Back to one row of sends; the sound chain beside mute/solo

- The two-column top did not look right either. The send knobs are back in the one row they
  started in (pan, reverb, chorus and comp, plus a kit's room), and the sound chain's stomp
  box — no text — sits at the right of the mute/solo row, a 20-point target beside the
  buttons that are already there. Bus strips have their mute and the stomp there too, and
  the master's mute/solo-all row ends with it; part strips do the same. Mixer snapshots
  regenerated.

## 2026-11-14 — Review fixes on transpose-tools; gear and trash can icons

Fixed from a review of the branch:
- Moving notes fingers a beat's notes together: no two land on one string (notes that can
  keep their own string do; the others go around them), and a chord that cannot be spread
  fails the edit unchanged. A grace note's fret follows its main note to another string. A
  natural harmonic moves to the string whose open note it needs, else becomes an artificial
  harmonic with the same node.
- One transposition limit: a file storing more than an octave only steps back towards it,
  and undo restores the stored value (was a jump to ±12).
- A song saved transposed opens switched on; the on/off switch works when tracks differ
  (`Song::is_transposed`). Undo/redo no longer report the opposite transposition. Dragging
  the toolbar value is one edit when the drag ends; a failure shows in the status bar.
- Stems: distinct file names (`gscore_audio::stem_names`: duplicates and bus names get the
  track number); the CLI clears the file's mute and solo first, as the app does.

Icons: the gear is drawn like the ⚙️ emoji (solid body, small hole, broad teeth); the trash
can has a handle, a tapered body and visible ribs. 45 app snapshots changed by those icons
only (71–99 pixels each).

## 2026-11-14 — Design mode: bar widths and moved beat columns

Guitar Pro's design mode (its "Design mode", GP7's bar sizing and GP8's beat moving) is
live on a branch, `feature/design-mode`, in four steps:

- **Format.** GP7/8 keep a resized bar as opaque `<XProperty>` pairs on `<Bar>` and
  `<MasterBar>`; the reader dropped them and the writer never wrote them, so a save from
  GuitarScore reset every resized bar. `Measure` and `MeasureHeader` now keep every
  property verbatim (bounded to 64, unknown value types skipped) and write them back, and
  read the width scale (ids `1124139520` / `1124073984`) as `display_scale`, clamped to
  0.25-4. A moved beat has no id alphaTab's GPIF reader knows; it travels in GuitarScore's
  own `GuitarScoreSpacing` beat property (staff spaces, -4 to 4). Tests:
  `gpif_import/design_tests.rs` (read, save, hostile values, setting a scale in the model).
- **Model.** `Song::measure_scale(track, staff, measure)` resolves a bar's width (the
  staff's own bar, else the song's master bar, else 1);
  `set_measure_scale(ScaleScope::Song | Staff { .. })` and `set_beat_spacing(at, ..)` are
  checked, transactional and undoable (offsets rounded to 1/1000 of a staff space). The
  safe-save comparison now reports a lost bar width (settings) or beat offset (music).
- **Layout.** A bar's scale multiplies its columns' natural space (never below what the
  notes need), so a resized bar breaks lines and justifies like any other; a column's
  offset is added after justification (a dragged beat stays put) and takes the columns
  after it and the barline with it; offsets are fixed room, never squeezed, and cannot
  cross the previous column. The layout cache keys the scale, so a song-wide (header)
  scale is laid out again. New: `tests/test_design.rs` (6 tests). Goldens unchanged
  (scale 1, no offsets).
- **Commands and app.** `set_measure_scale` (`width=` in percent or `auto`, `track`
  omitted for the song's) and `set_beat_spacing` (`offset=` in hundredths), with
  round-trip, `panic_hunt` and undo tests. The palette's Staff row has a design tile
  (right after the line-break tile, a guide with its drag handle) that shows dashed guides
  and drag handles; a barline drag sets
  the bar's width, a column drag moves the beat, both merged into one undo step; a yellow
  guide snaps to a nearby bar line; `+` ends the line one bar earlier (its remaining bars
  stretch into the room), `-` gives the next line's first bar back (or, when no break holds
  it, narrows the line's bars by 10 % per press until one more fits), `x` clears the line's
  widths and offsets as one batch. The buttons stack vertically inside the page's margin;
  as a row they ran off the paper and out of egui's interaction area. Handles take the pointer, so no beat is selected while designing.
  Unit tests for the drag maths, the snap and the reset. 39 app snapshots changed by the
  new palette button only (checked by eye); `cargo xtask ci` green.

Open: what GP8 itself writes for a moved beat (needs a GP8-saved file), only horizontal
movement (as in Guitar Pro), the exact width step of `+`/`-` (ours is 10 %), and native
printing of the result.

## 2026-11-14 — GP8's own beat layout properties are kept

No Guitar Pro 8 licence is available here (the trial has expired), so the design mode's
own beat offset cannot be probed; the plan stays: GuitarScore's `GuitarScoreSpacing`
property until a GP8-saved file shows the format's field. What could be fixed blind is the
loss: GP8 writes `<XProperties>` on a `<Beat>` too (alphaTab reads three beaming ids), and
the reader dropped them. `Beat::x_properties` now keeps them verbatim and the GPIF writer
writes them back, like a bar's and a master bar's, so a GP8 file's design data survives a
save even where we cannot interpret it. Test: `gpif_import/design_tests.rs`
(`guitar_pros_own_beat_layout_properties_survive_saving`).

## 2026-11-14 — Review fixes on feature/design-mode

- CI: `mixer_stomp_track` takes the meter tolerance the other wide mixer snapshots have
  (the GitHub runner's software GPU anti-aliases thin lines differently: 11 pixels past 0.6).
- Several tracks: a column moved in one track moves every track's column at that time (and
  the barline after a track's last column, `tail_spacing`); a bar's width scale shrinks the
  aligned gaps too (the widest track's scale), so "-" and a barline drag narrow a bar.
- A squeezed bar never puts its columns below the room their notes need.
- Line breaking counts a moved column's room once, as fixed width (the larger of its room
  at a natural and a squeezed line), so a planned line never runs past the margin.
- Drags: the target is where the drag started plus the pointer's whole movement (a
  justified line no longer makes a held handle creep); a barline drag scales the bar's
  columns, not its signatures; each drag is one undo step of its own.
- "-" with several tracks starts from the song's width; reset clears the cursor staff's own
  width and moved beats (was staff 1's).
- `<XProperty>` values are read as text: an odd number no longer stops a file from opening,
  and every value is written back exactly as the file had it.

## 2026-11-14 — The starting input trim follows what plays a track

The -6 dB a track's input trim started at is only for the modelled strings (their plucks
are hot); a SoundFont or MIDI-out track, a drum kit among them, now starts at 0 dB, so it
is as loud as before the trim existed (`chain_settings::default_trim_db`). A trim the song
sets is kept as it is; switching the modelled strings on or off moves the starting trim
with it. Eight Sound chain snapshots show 0.00 dB on their MIDI-played track's trim knob.

Measured on the way (FluidR3 kit, the default reverb bus, 100 % send): the reverb meter
peaks about 9 dB under the drum track's, its energy 2-4 dB under. The send is full; a
reverb spreads a hit's peak over its tail, the block is voiced 4-6 dB under the dry
signal, and the bus's 150 Hz low cut takes the kick's body (about 3 dB of a kit).

## 2026-11-14 — Reverb bus return +6 dB; a compressor bus default that does not pump

- The reverb bus returns 6 dB louder (`mixer::REVERB_RETURN_DB`): the reverb block is
  voiced 4-6 dB under the dry signal when all wet, so a full send came back well under the
  track. A drum kit at 100 % send now comes back about 1.5 dB over its energy, its peaks
  about 3 dB under (a reverb spreads a hit over its tail).
- The compressor bus's default is 4:1, +9 dB in, -7 dB out, 0.8 ms attack, 400 ms release
  (was "All" at +18 dB, 0.2 / 150 ms). Measured on a FluidR3 kit groove peaking at
  -14 dBFS: about 7 dB of gain reduction swinging 6 dB between hits (was 16 dB swinging
  21 dB: the pumping). A Default button in the bus window brings it back; a bus saved in
  the settings or a song keeps its own knobs.

## 2026-11-14 — Quick chain blocks, in-place song texts, resizable panels, a richer start

- The track panel's **Sound** section now lists the chain's blocks ("Amp", "Cab", …) as
  rows: a click opens the Sound chain window with that block selected, the mute bypasses
  it, the trash can empties its place and a "+ Add a block" row adds one (a room opens its
  file dialog and then the chain window). Each is the same `set_track_tone` edit as in the
  window, so each is one undo step. The tone table moved to its own **Tone presets**
  section; the General MIDI programs stay in Sound. Drum kits and MIDI-out tracks show no
  block rows (their chains are the parts' and none).
- Clicking the **title, subtitle, artist, album or a credit** on the page edits that song
  text in place (Enter or a click elsewhere keeps it, Escape drops it). `gscore-layout`
  now reports each header text's box (`Layout::header_texts`), so the app places the field
  over the text it replaces; the text is one `SetSongText` undo step and the field takes
  the keyboard at once (keys do not reach the score meanwhile).
- A side panel could be shrunk by dragging its edge but never widened again: its
  remembered width was also its `max_size`. The remembered width is only the starting
  size now; the room left beside the score is the drag limit. Both the track panel and the
  edit palette.
- With no song open, the workspace now offers **New song…** and **Open song…**, lists the
  recent songs in a searchable table (song and folder, most recent first, double-click or
  "Open selected song"), and shows a print-style preview of the chosen song's first page.
  The preview is read, imported and laid out in a background task (`Tasks::preview`) and
  cached for the chosen row; the table stays usable while it prepares.
- Tests: the chain rows (open, mute, remove, add), the in-place title (typing, Escape,
  undo), both panels shrink-then-grow, and the empty workspace (buttons, search, preview,
  opening) with a snapshot. Snapshots that include the track panel were regenerated.

## 2026-11-14 — Section order, a segmented source switch, blue block rows, Escape

- **Sound** is the track panel's last section (after Tone presets): the block rows and the
  stomp box sit at the bottom. On a short window they need a scroll; the panel scrolls
  as before.
- The chain's block rows are ordinary buttons at rest and turn blue (the accent) under
  the pointer; a bypassed block's text stays weak until hovered.
- The source switch is one segmented control: **MIDI | PM | MIDI out**, touching, with only
  the outer corners rounded. The accessible names stay descriptive ("MIDI synth", "PM
  Synthesis").
- Escape closes the window the user is looking at (`style::escape_closes`): it is gated on
  the topmost floating window, and a popup, a question (modal) or a focused text field gets
  the key first. Sound chain, reverb/compressor/chorus bus and master chain windows now
  have stable Area ids and close on Escape; the other windows already did.
- Tests: Escape closes the Sound chain and the compressor bus window; the source-switch
  tests use the accessible names; snapshots regenerated for the moved section and the
  segmented switch.

## 2026-11-14 — A square bracket joins a staff's notation and TAB rows

A track written on one staff but shown as several rows (standard notation and TAB, with or
without slash notation) now gets the square bracket Guitar Pro draws at every system's
start, instead of only the plain joining line. `Part::row_count` counts the rows the staff
switches draw; the group logic uses it next to the stored extra staves (a piano keeps its
curly brace). Header names, join line and bracket span the whole group. Layout goldens
updated; a unit test checks the bracket on notation+TAB and its absence on a single row.

## 2026-11-14 — The source switch keeps its default color on hover

The three segments of MIDI / PM / MIDI out are one control: a hovered segment now keeps
the resting button color instead of lighting up on its own, so only the chosen source is
filled in the accent color. Tooltips still say what each source plays.

## 2026-11-14 — The empty workspace's preview placeholder wraps

"Choose a recent song to see its first page." is laid out with wrapping inside the preview
page now, instead of running past its edges. The two start-screen snapshots show it on two
lines.

## 2026-11-14 — Trackpad pinch zooms the score

A pinch over the page (winit's `PinchGesture`, which egui reports as `Event::Zoom`) scales
the score through `ViewState::zoom_by`, within the existing 25-400 % range; Ctrl+wheel over
the page does the same. The gesture is read only while the pointer is over the page, and
nonsense factors are ignored. Tested at the view level and through a `Event::Zoom` in the
app.

## 2026-11-14 — The source switch looks like the voice selector

MIDI / PM / MIDI out now uses the same segment row as the voice picker: a brighter
`control` frame around the segments, 2 px gaps, rounded segment corners, the chosen source
in the accent color, and a disabled segment in weak text (PM on a drum kit). The shared
helper (`tiles::segments_with_tips_enabled`) sizes each segment to its text and carries an
enabled flag; accessible names stay "MIDI synth" / "PM Synthesis" / "MIDI out". Snapshots
showing the track panel or the Sound chain were regenerated.

## 2026-11-14 — Pinch zoom reads the gesture anywhere in the page view

The zoom gesture no longer waits for the pointer to be inside the page's rectangle: a pinch
(or Ctrl+scroll) anywhere in the score view zooms the score. That matters because a pinch
reports no pointer position of its own, and on Linux the winit 0.30 stack does not deliver
trackpad pinch gestures at all (only winit's macOS/iOS backends emit `PinchGesture`); the
equivalent there is Ctrl + two-finger scroll, which the test now covers. The zoom
percentage tooltip mentions both gestures.

## 2026-11-14 — Tone presets stay while MIDI or MIDI out plays the track

The Tone presets section belongs to every string track, not only to one played by modelled
strings: switching the source to **MIDI** (or MIDI out) keeps the table, and choosing a
preset switches the track back to PM (a weak line above the table says so). Each table now
has its own picker state (`TrackPanelState::tone_picker` beside `sound_picker`), so the
program filter no longer hides or scrolls the tone table; the funnel and field ids include
the table's name too (the two tables had clashed on the same id, which egui flags with its
debug marker). Filter labels are now "Filter the tone presets" and "Filter the programs".

## 2026-11-14 — The Tone presets table follows the source; Sound follows its chain

Tone presets is the one preset table, and its contents follow the source: **PM** shows the
built-in and saved tones; **MIDI** and **MIDI out** show the General MIDI programs (the
percussion bank's kits for a drum track). The Sound section holds the source switch and,
for PM and MIDI, the chain rows (empty at first, with "+ Add a block") and the stomp box;
a drum kit's chain stays its parts. For **MIDI out** Sound holds only the port and channel:
no chain rows, no add row, no stomp box, since the hardware synth's sound never returns
through the chain. One picker state serves the table (its filter resets when the source
changes), labelled "Filter the tone presets" or "Filter the programs".

## 2026-11-14 — The segment selector reaches the sound chain and the grid

- The same brighter segment row as the note-input voices and the source switch now draws
  the Sound chain's tabs (Kind/Strike/String/Pickup/Output), the pickup kind and position,
  the amp's voices and the compressor's ratios (these last three stay in their original
  vertical columns, with a stacked segment variant), the delay's Sync/Free (vertical) and
  its two rows of note values (horizontal), and the EQ's Shelf/Bell choice (a compact
  variant that fits the band columns). The PM kind's icon tiles are kept as they were.
- The grid view's M and S buttons no longer overlap: their tight padding fits each 18 px
  slot, in the track rows and the master row.
- In the mixer view the header's delete-track trash can is gone (the row context menu still
  deletes); the grid view keeps it next to the zoom.

## 2026-11-14 — Mute and solo have the same width

The M and S toggle letters are drawn in the monospace font, so both buttons come out
exactly as wide in every place (the grid's rows and master row, the mixer strips and the
chain blocks' mutes). The selected fill and stroke do not change the layout. Snapshots
regenerated.

## 2026-11-14 — Review of the editor polish: bracket, grid toggles, zoom, chain rows

- The joining mark of a staff's notation and TAB rows is now an **engraved bracket**: a
  thick bar (SMuFL's `bracketThickness`, 0.5 spaces) left of the joining line with Bravura's
  `bracketTop` and `bracketBottom` wings at its ends, instead of a thin line with two
  hooks. Two glyphs were added (`Glyph::BracketTop`, `Glyph::BracketBottom`). Layout
  goldens and the app snapshots that show a page were regenerated.
- The grid view's **M and S buttons** have slots of their own again (24 by 18 px, 2 px
  apart) and fill them, like a mixer strip's; the row's controls moved 8 px to the left to
  make the room. The tight-padding helper that shrank them is gone.
- **Ctrl+wheel** (and a pinch) zooms the score only while the pointer is over the score
  view; over a panel or a window it no longer changes the score's zoom.
- A trackpad **pinch still does not arrive on Linux** (the zoom tooltip names it only on
  macOS now): winit 0.30 (which egui 0.37 pins)
  reports `PinchGesture` only on macOS and iOS, on neither Wayland nor X11. Reading
  Wayland's pointer-gestures protocol ourselves needs the window's `wl_display` pointer,
  which is `unsafe` (`Backend::from_foreign_display`); that is the maintainer's decision
  (AGENTS.md, no `unsafe`). Ctrl + two-finger scroll works.
- A block added, bypassed or removed in the track panel's **Sound rows** on a MIDI-synth
  track started from the program's default tone, so adding one block brought that tone's
  chain along (and replaced its first block). The rows, the Sound chain window and a block
  dropped on a strip now share `track_chain_tone`, which is empty until the song gives the
  track a tone.
- Tests: the bracket's bar and wings, Ctrl+wheel over a panel, a block added to a
  MIDI-synth track. `dismissing_an_open_error_shows_the_empty_workspace` fails when the
  checkout's path is very long (also on `main`); not changed here.

## 2026-11-14 — A click on a mark of the page opens its dialog

- Clicking a **tempo mark** (the header's, or a bar's), a **section name**, a **time
  signature** or a bar's **key signature** opens the staff dialog that edits it, on that
  bar: the cursor moves there first, since the dialogs edit the cursor's bar. Clicking a
  **tuning** in the header opens that track's tuning dialog (and shows the track). The
  pointer turns into a hand over these marks, with a tooltip.
- `gscore-layout` reports the marks with their boxes (`Layout::marks`, `ScoreMark`,
  `ScoreMarkKind`, `Layout::mark_at`), next to the header texts. Nothing is drawn
  differently, so no golden or snapshot changed.
- Not clickable: a tempo change inside a bar (it belongs to a beat, not the bar), the key
  signature repeated at a system's start, and the clef. Design mode keeps its own handles.
- Tests: the layout's marks and `mark_at`; in the app, the header's tempo, a time
  signature, a section name and a tuning each open their dialog.

## 2026-11-14 — Staff lines start exactly at the system's start line

Zoomed out, the staff lines could stick out a pixel to the left of the vertical line that
starts their system. egui snaps each horizontal or vertical line to the pixel grid by its
own middle, so two lines that share an edge in the layout could land a pixel apart. The
canvas now paints such lines as boxes whose edges are rounded from where the layout puts
them (`canvas::crisp_line`): the ends, and the side the thickness starts at. The thickness
is a whole number of pixels, and a line thinner than a pixel is drawn lighter, as before.
Slanted lines are unchanged. Snapshots that show a page were regenerated (line edges moved
by under a pixel); unit tests cover the shared edge at several zooms and pixel densities.

## 2026-11-14 — Note tools: fretboard, keyboard and drum map

- Three floating windows show the notes of the cursor's beat (`app/note_tools.rs`): a
  **fretboard** (the staff's strings, 24 frets spaced as on a neck, each note a circle
  with its name), a **piano keyboard** (C1 to C7, the beat's keys in the accent blue) and
  a **drum map** (General MIDI notes 35 to 81 with their names and the kit part each is
  mixed in; the beat's drums marked).
- A click enters a note, or takes out the note that is there: a fret on a string; a key,
  which goes to the lowest fret on a string the beat does not use; a drum (on a drum
  track), which goes on a free string of the kit. Each is one `SetFret` or `ClearNote`,
  so one undo step, heard like a typed note.
- They open and close from three toolbar buttons at the top right (new icons; left to the
  Tools menu when the toolbar is narrower than 1100 points, so the player keeps its room)
  and from Tools, and close on Escape. They do not take the keyboard: typing in the score
  goes on while they are open.
- `gscore-audio::drum_part` exposes the synthesizer fork's note-to-part map to the app.
- Tests: the board's and the keyboard's geometry, the drum names and parts, where a key
  goes; in the app, each tool opens, shows the beat and enters and removes a note, plus a
  snapshot. Snapshots of windows wide enough for the new buttons were regenerated.

## 2026-11-14 — A note entered with a note tool is heard

A click on the fretboard, the keyboard or the drum map applied its command without sounding
the note. It now auditions the entered note like a typed fret (`GuitarScoreApp::audition`,
under the "hear entered notes" setting); taking a note out stays silent. Tested with the
sine SoundFont, like the typed fret.

## 2026-11-14 — Drum tablature, per track

A drum track's tablature switch now shows a drum tab below its percussion staff: each
hit's MIDI drum note on the line of the kit it is stored on, as Guitar Pro's does, so the
notes behind the noteheads can be read and checked against the drum map. The switch is
the track's own (`TrackStaves::tablature`, stored in the file), in the track panel's
Appearance section beside "Percussion staff". A first version made it a View option for
all drum tracks, on the guess that most files have the switch on; of the 50 drum tracks in
the test and band files, 48 have it off, so the track's switch is the right place and the
View option is gone. `Song::set_track_drums` turns the tablature off (and notation on)
when a track becomes a kit, undone with it, so a new kit starts on its percussion staff
alone. A file whose kit has the switch on now opens with the drum tab. Tests: the layout
with the switch on and off, the model's switch on becoming a kit, the panel's tile with
undo and a snapshot.

## 2026-11-14 — A tile for the percussion staff

A drum track's Appearance section shows the percussion staff as a tile with the percussion
clef (on and fixed, since a kit always has it) beside the drum tab's tile, in place of the
"Percussion staff" text; its tooltip says why it cannot be switched off.

## 2026-11-14 — The note tools enter a note in a bar without a beat

A bar of a Guitar Pro 7 file can have no beat stored at all (a track that rests there). A
click in a note tool there failed with "invalid song: ... the measure has 0 voice(s)",
because `SetFret` needs its beat. The tools now do what a typed fret does: the beat is
made first (`InsertBeat` with the entry value, `TabEditor::new_beat_value`), in one batch
with the note, so it is one undo step. Tested on the fretboard and the drum map.

## 2026-11-14 — A flaky empty-workspace test waits for its open

`the_empty_workspace_offers_new_song_open_song_and_a_searchable_recent_list` failed in CI
(one of 97) at "the song opened": `Node::click` only queues pointer events, so the
`while is_busy()` wait after "Open selected song" never stepped and an open still running
was never awaited; 8 fixed frames were not always enough. It now uses `settle` (steps
first, then waits for background jobs), and a failure reports the notice.

## 2026-11-14 — The remaining mixer snapshots allow the runner's meter edges

CI failed `mixer_view`, `mixer_mute_solo` and `mixer_stomp_reverb_bus` with 12 pixels past
the 0.6 threshold each, none past 1.5: the same software-GPU anti-aliasing of the thin
meters that `meter_tolerance()` (threshold 2.0) was added for on the master and
drum-parts snapshots. Every mixer snapshot now uses it, `mixer_selected_track` included
(it had not failed yet); the grid's `grid_mute_solo` stays strict because it shows no
meters.

## 2026-11-14 — One wgpu device at a time in the app's snapshot tests

CI's `test_multitrack` died with SIGSEGV after 12 of its 20 tests (all passing, no panic)
on the runner image's software Vulkan (Ubuntu 26.04, lavapipe 26.0.8): four test threads
were building, rendering with and dropping a wgpu/Vulkan device each, at once. The app
itself has one. Every test in `gscore-app` that owns a renderer (35 snapshot or `.wgpu()`
tests across `test_app`, `test_multitrack`, `test_track_panel` and `test_note_tools`) now
holds a `GPU` mutex from `tests/common/mod.rs` for its whole life, the pattern
`test_midi_out` already uses for its ALSA port; each test file is its own process, so the
lock is per binary. The app's tests take 55 s here instead of 30 s. Not reproducible here
(190 runs of the crashing binary, including with the runner's exact lavapipe build, 4 test
threads on 4 cores), so this is a workaround for the runner's driver.

## 2026-11-15 — The gliding cursor in the player bar

The player bar has a button for the gliding cursor after the loop button (a cursor bar
with motion lines, `Icon::GlidingCursor`): it switches the same setting as Settings ›
"Cursor glides between the notes while playing", which stays. Snapshots that show the
player bar were regenerated.

## 2026-11-15 — Redrawn instrument symbols, filled from outlines

egui's painter fills convex polygons only, so the guitars were built from ellipses and
quadrilaterals and looked crude. `app/vector_icon.rs` rasterizes outlines (SVG-style `M`,
`L`, `C`, `Z` paths, holes by the even-odd rule, round-ended strokes) into a white
coverage mask, 4×4 samples per pixel, once per pixel size, kept as a texture and painted
in the ink's color. No new dependency. The electric and acoustic guitar, the bass, the
ukulele, the banjo, the drum and "other instrument" (two beamed eighth notes) are new
outlines (`instrument::outline`); the string instruments share one diagonal and their
widths are drawn to scale with one another, the ukulele the smallest. The other eight
symbols are drawn as before. Tests: the rasterizer's holes, curves, lines and broken
paths; the symbol snapshot and every snapshot that shows a symbol were regenerated.

## 2026-11-15 — The sound chain window, reworked

- The board stands on a dark ground. Each block shows a symbol of its own above its name
  (`app/block_icons.rs`: a clipped wave for Drive, the amplifier triangle, a speaker cone
  for Cab, faders for EQ, the transfer curve for Comp, two waves for Chorus, echoes for
  Delay, spreading arcs for Reverb, a room for Room).
- The input trim and the chain output are narrow blocks at the chain's two ends ("In",
  "Out", with their dB); a click shows the knob and meter below, where the other blocks'
  knobs are. The row of knobs under the board is gone.
- Under each block, a trash can beside its mute.
- The tone row is one line: the tone's dropdown ("Unsaved tone", or a saved tone's name
  with "(changed)"), a save icon that is active only when the tone changed (it saves over
  the saved tone being worked on, or asks for a name), "Save as…", a delete icon for a
  saved tone, and ⎌ (back to the built-in tone, greyed when it plays already; a drum
  part's reset uses it too). At the right end, copy and paste of the whole chain.
- An empty place's "+" menu no longer offers copying or pasting the chain (the header has
  them); a block's right-click menu still does.
- Tests follow the new names ("Built-in tone", "Save tone as", the Tone dropdown reports
  the tone's name as its value); snapshots regenerated.
- The first block (the source) of a MIDI-synth track showed only its "Played by" switch,
  so a click on it seemed to do nothing. It now also says what the SoundFont plays
  (program and name, or the drum kit) and that the instrument is chosen in the track
  panel. Test: `the_first_box_names_what_the_midi_synth_plays`.

## 2026-11-15 — "Back to start on stop" in the player bar

- The player bar's toggle after Loop is now "Back to start on stop" (the Settings
  window's "Go back to where playback started when it stops"), with an icon of a start
  bar and an arrow turning back to it. The gliding cursor stays in Settings only.
- A jump while playing (a click in the score or the track grid, a bar back or on) makes
  the place jumped to the one Stop goes back to (`move_play_origin_to_cursor`), instead
  of where playback first started. Test: `a_jump_while_playing_is_where_stop_goes_back_to`
  (it fails without the change); snapshots with the player bar regenerated.

## 2026-11-15 — A/B in the Sound chain window

An "A/B" button at the right of the tone row: held down, the track plays the tone as
the window found it when it opened; let go, the tone as it is now. Only what is heard
changes (`compare_tone`, laid over the song's tones in `sync_track_tones`), never the
song, so it is no edit and has no undo step. Greyed while there is nothing to compare;
not offered for a drum part. Closing the window or switching it to another track lets
go. Test: `holding_a_b_plays_the_tone_the_window_found`.

## 2026-11-15 — The instrument in the Sound chain window's first block

For a synth (the SoundFont or MIDI out) the first block shows what plays the track on the
left and, on the right, the list of instruments (General MIDI programs, or drum kits on a
drum track) that the track panel offers. A row sets the track's program
(`SetTrackProgram`, with undo), as the track panel's list does; the tone the window
edits then is the new program's. This replaces the line that only named the program.
Test: `the_first_box_chooses_the_instrument_the_midi_synth_plays`; the MIDI-out snapshot
regenerated.

## 2026-11-15 — The tone's name in the track panel, and what it was changed from

- The track panel's Sound section names a modelled track's tone above its blocks
  ("Tone  Lead"), as the Sound chain window's dropdown does.
- Both remember which built-in or saved tone a track's tone was dialed in from
  (`Tab::tone_basis`, noted in `set_track_tone_merged` whenever the tone it plays before
  the change has a name) and show a changed one as "Lead (changed)". Before, the window
  knew this only for a saved tone chosen while it was open, and showed "Unsaved tone"
  after a built-in tone was changed or after it was reopened. Kept while the song is
  open; deleting a saved tone forgets it as a basis. The naming rule is
  `tone_picker::tone_display_name`.
- Undo and redo already covered every change in the Sound chain window (one knob drag is
  one step); a test now checks Ctrl+Z and Ctrl+Y with the window in front.
- Tests: `the_track_panel_names_the_tone_and_marks_a_change`,
  `the_undo_keys_work_in_the_sound_chain_window`; snapshots with the Sound section
  regenerated.

## 2026-11-15 — Keys on the Sound chain board

A click on a box of the Sound chain window's board gives the board the keyboard until a
click outside the window: ← and → move between the boxes (source, In, the five places,
Out), Delete or Backspace empties the selected place and M mutes its block, the same
actions as the trash can and the mute button. `take_sound_chain_keys` runs before the
score's keys and takes those keys (and the character M types) out of the frame's input,
so they do not move the score's cursor or delete a note; Ctrl+Z, Space and the rest still
reach the app. Test: `the_board_takes_the_arrows_delete_and_m_after_a_click`.

## 2026-11-15 — Export and import a single tone

Two buttons in the Sound chain window's tone row: Export tone writes the track's tone into
a `.gstone` file (a save dialog), Import tone reads one (an open dialog), adds it to the
saved tones and plays it on the track at once.

- The file (`tone_file.rs`) is JSON: `"format": "guitarscore-tone"`, a version, and the
  tone as a saved tone keeps it (name, kind of string, string sound, chain, what plays
  it). The impulse responses its blocks load (a Room, a cab or body from a WAV) travel
  inside it in Base64, so the tone sounds the same on another machine; importing keeps
  them in an `impulses` folder beside the settings file, named by their content's
  checksum (the same file is kept once), and points the blocks there. The Base64 is the
  song state's own (moved from `song_state/codec.rs` into `base64.rs`, which both use).
- Another JSON file, a damaged one or one from a newer version is refused with a message.
  A WAV that cannot be read on export, or that a file did not bring, is named in a
  message; the tone is still exported or imported.
- The same tone imported twice is saved once; another tone with a saved tone's name gets
  a number ("Lead (2)"). A sound from before pickups existed gets its kind's on import,
  so the saved tone and the one playing are the same.
- The browser build says the dialogs are not available yet (as for impulse responses).
- Tests: Base64 round trips, a tone with its impulse response coming back on "another
  machine", missing files and refused files (`tone_file` unit tests), and
  `an_imported_tone_file_is_saved_and_plays_on_the_track`.

## 2026-11-15 — The tone and program list's filter

The magnifying glass over the tone presets' (and programs') table is drawn from outlines
(`vector_icon`: a ring and a round-ended handle) instead of a stroked circle and line,
so it is smooth at its 20-pixel size. Its text field now opens right beside it: the
field's right edge is placed next to the icon (a right-anchored area), where before its
left edge was placed a fixed width away and left a gap. Snapshots showing the icon
regenerated.

## 2026-11-15 — A/B as a switch, knobs in steps, symbols in the block menus

- A/B was a button to hold: a click only blipped, and the knobs kept showing the new
  values, so it looked broken. Now it is a switch: on, the track plays the tone as the
  window found it and the window shows it (the board, the knobs and the tone's name);
  the board, the knobs and the tone row's other buttons are greyed then, so that tone is
  not edited by mistake. Off, the tone as it is now. Still only what is heard changes.
- A knob in steps (Stiffness strength, 0 to 4) never left its step with a slow drag: each
  frame's small movement was added to the rounded value and rounded back. `round_knob`
  now keeps where the drag has got to apart from the value, so movements add up; it also
  follows the mouse up and down (up is more), as knobs usually do.
- The "+" menu of an empty place and the track panel's "Add a block" menu show each
  block's symbol beside its name (`block_menu_item`).
- Tests: `a_b_switches_to_the_tone_as_it_was_and_back` (a slow drag through every step of
  Stiffness strength, then A/B on and off; it replaces the hold test),
  `the_add_menu_shows_each_blocks_symbol` (snapshot).

## 2026-11-15 — The Room block's built-in room

A Room block without a file plays a built-in room, as a Cab block without one plays its
built-in cabinet; a WAV file is an option in its dropdown ("Built-in room" / "Load
file…"), and adding a Room no longer opens the file dialog (in the Sound chain window, the
track panel, the master's chain and the reverb bus).

- The built-in room is the kit room's computed room: `gscore_guitar::BUILT_IN_ROOM` holds
  its reverb knobs (the drum kit's room starts on them, `default_drum_room`), and
  `built_in_room()` renders that reverb, all wet, answering one impulse, into a 1.2 s
  stereo response at 48 kHz, made once and shared. Length, mix, gain, the cuts and width
  work on it as on a file's.
- The reverb bus's choice reads "Room" (built-in or a file) instead of "Room (impulse
  response)"; its file row is the same dropdown (`response_choice`, shared with the Cab).
- Tests: the built-in room rings in stereo and dies away; a room without a file plays it
  (chain spec); `a_room_block_starts_on_the_built_in_room` (snapshot); the reverb bus test
  chooses Room without a dialog.

## 2026-11-15 — A dark, high note keeps its sustain

The 80s Lead preset (long sustain, brilliance 0.31 s) died within about a second on high
solo bends: at fret 19 (988 Hz) the fundamental's 60 dB time was 1.1 s instead of the
6.1 s asked for, at 1.2-1.3 kHz about 0.2-0.6 s. Cause: a loss filter that damps the highs
at 2 kHz that quickly takes ~0.7 % off the fundamental per pass at 988 Hz, so the loop
would have to amplify by 1.006 to keep the asked-for sustain; the loop's gain is capped
just under 1 (its zero-frequency mode would otherwise grow), so the fundamental decayed
at the filter's rate instead. The Metal preset's exponent change only masked it (its
brilliance is long, so it never needed the cap).

The loop now checks the loss filter against the gain cap while it designs it
(`Loop::update`, the design is cached): when the filter takes too much off the
fundamental, the string is made less dark — the one-pole's pole solved directly for the
allowed gain (`one_pole_for_gain`), a palm shelf's zero moved up by bisection — so the
highs ring longer than asked and the fundamental keeps its sustain. That is the trade the
palm mute already made at its corner. Measured on the 80s Lead model after: 7.0 s at
110 Hz, 6.6 s at 494, 6.2 s at 988, 6.0 s at 1.18 kHz, 5.8 s at 1.32 kHz (asked 6.1-7.4).
All other presets and the built-in models were already under the cap and are unchanged
up to rounding. Regression test: `a_high_note_keeps_the_sustain_its_model_asks_for`.
Bench: the whole 15-track modelled engine still renders one second in 397 ms (budget
500 ms); no per-sample work was added (the fallback runs only when the design changes).

## 2026-11-15 — A/B levels, tone files as JSON, icons in the board's menus

- A/B traced during playback (a test playing the song on the built-in synth): the old
  tone reaches the synthesizer when A/B goes on and the new one when it goes off. One gap
  closed: a track that had no tone of its own when the window opened got its built-in
  tone back as a tone of its own, which skips playback's levelling of built-in tones; now
  A/B lets it fall back to the built-in tone as it was heard (`compare_tone` keeps `None`
  for that).
- Tone files are `.json` (was `.gstone`); the import still checks the file's format, so
  another JSON file is refused with a message.
- The board's menus: "Paste block" in an empty place's "+" menu has the paste icon in the
  column of the blocks' symbols; a block's right-click menu has the trash can on Remove,
  the copy icon on Copy block and the paste icon on Paste block, all rows aligned
  (`menu_row`).

## 2026-11-15 — The Sound chain window's copy menu and paste

The header's copy icon opens a menu: Copy block (the block selected on the board; greyed
when the selection is no block) or Copy chain. The paste icon puts in whatever was copied
last: a block into the selected place, or into the first free place when the selection is
no place (the source, In or Out); a chain over the whole board. It is greyed while the
clipboard is empty, and its tip says which it will do. The same for a drum part's board.
Tests: `the_header_copies_the_selected_block_and_pastes_what_was_copied`; the copy test
between tracks and a drum part uses the header's menu and paste.

## 2026-11-15 — Jumps and codas: drawn, edited, several per bar

- **Data.** A bar holds a list of navigation signs (`MeasureHeader::directions`, was one).
  GP7 reading kept one sign, the target winning, and a bar with two `<Target>`s failed to
  open (one field each in the serde struct); writing put codas, segnos and fine under
  `<Jump>`. Both fixed: targets and jumps each as a list, codas, segnos and fine written as
  `<Target>`. GP3-5 (a table of where each sign is) keeps several signs at one measure.
- **Playback.** `playback_order` applies the first sign of a bar that acts on this pass, a
  fine before any jump, so a bar may carry a segno and a "to coda", or a fine and a D.C. al
  fine.
- **Command.** `set_directions measure=N directions=segno,da_coda|none` with undo; ids as
  in `Direction::id`, kept in GPIF order whatever was typed.
- **Score.** A row over a system's top staff, between the ending brackets and the tempo:
  segno, segno segno (two segnos), coda and double coda (Bravura's `codaSquare`) at the
  bar's start; Fine, D.C./D.S./D.S.S. (al Fine, al Coda, al Double Coda) and "To Coda" with
  its sign bold and right-aligned at the bar's end. Both are click areas
  (`ScoreMarkKind::Directions`) that open the dialog.
- **Dialog.** Staff palette › Jumps and codas (coda tile, with the dialog triangle): return
  points (combinable), a 3 × 4 grid of jumps back (D.C., D.S., D.S.S. by plain, al Fine,
  al Coda, al Double Coda; one per bar) and the two "to coda" jumps (one per bar), each an
  engraved tile; a line explains the sign under the mouse, and a warning names what a
  chosen jump still misses in the song (a segno, a "To Coda", a coda...).
- Tests: GPIF and GP5 round trips with several signs per bar, playback order with two
  signs in a bar, undo, the parser, the layout (positions, one row, click areas), the
  dialog in the app (`staff_directions_dialog` snapshot). The Staff palette gained a tile,
  so every app snapshot showing the palette moved by one tile.

## 2026-11-15 — A system taller than a page goes on over the next pages

With many tracks (a band song with 21 tracks, notation and tab each) one system was taller
than an A4 page: `place_systems` moves a system that does not fit to the next page, but a
system taller than a whole page ran past the bottom margin and the page number on every
page. Now, when the layout has pages, such a system is split between tracks (never inside
a track: a keyboard's staves stay together) into pieces as tall as a page allows
(`score/split.rs`; the room comes from `PageRoom`, the same limits `place_systems` checks,
the first page less the title block). A split system starts a page and each further piece
the next one, so the reader turns the page to go on with the same bars; every piece has
bar numbers over its top staff and its own line joining its staves. The screen views are
unchanged (no pages, nothing to split). A track taller than a page on its own still runs
over.
Tests: no staff of sixteen guitars runs past its page's bottom margin, the first system's
tracks go over several pages in order and the next system starts after them; a system that
fits is not split; the split itself (between tracks only, first page shorter).

## 2026-11-15 — Hiding empty staves: no bars lost, bar repeats kept

- A system where every track rests (a general pause) was drawn with no track at all once
  empty staves were hidden: its bars vanished from the page and the PDF. Such a system now
  keeps its first track.
- A bar holding only a bar-repetition sign (%) counted as empty, so a track repeating its
  bars was hidden. It counts as music now (`MeasureLayout::has_notes`).
- With empty staves hidden, each line still holds one 6/4 bar of sixteenths, even for one drum track alone: our spacing,
  not the hiding (GP7's `ScoreSystemsDefaultLayout` asks for 4 bars per line; we read and
  keep it, the layout does not use it).
- GP7's `Content/LayoutConfiguration` (binary; u32, a flag byte 01/03, 0x00, one 0xFFFF
  per track, a u32 that looks like the selected track) is dropped when we save a GP7 file.
  The maintainer is checking what Guitar Pro keeps there (multitrack selection, hidden staves).
Tests: a repeating track stays and a resting one goes; an all-resting song keeps every
bar on the page.

## 2026-11-15 — Guitar Pro's staff size: as many bars per line as Guitar Pro prints

- The score was laid out with MuseScore's 1.75 mm staff space; Guitar Pro uses 1.5 mm
  (GP7 style sheets: `Global/spaceSizeMM` 1.5 in all 26 band songs, `pageScale` 1.0,
  `forceBarCountBySystem` false, so GP fits bars to the line rather than forcing a count).
  The layout now uses 1.5 mm at score size 100 % (`STAFF_SPACE_MM`, also the default).
- The screen draws 6 points per staff space instead of 7, so the page keeps its size on
  screen and shows the music as it prints; zoom is unchanged.
- Still open: a 6/4 bar of unbeamed drum sixteenths keeps its line, as each flag is kept
  clear of the next column at any height; Guitar Pro beams drum sixteenths per beat across
  rests, which packs them tighter. GP's per-track bar count (`SystemsLayout`) stays a
  maximum, not a target.
Tests: golden SVGs and app snapshots regenerated (the music is smaller; nothing else moved).

## 2026-11-15 — Guitar Pro's hidden tracks: read, kept and written

- GP7 keeps which tracks are shown in its multi-track view (the eye in the track list) in
  `Content/LayoutConfiguration`; we dropped that file on saving. Decoded from the maintainer's
  two saves of one song (all tracks shown, six guitars hidden): one byte per track, `ff`
  or `00`; the rest (a header, a second byte per track, the selected track) is kept as
  read. Our save of the maintainer's file writes it back byte for byte.
- GP5's track flags were read from the wrong bits: every GP5 track came in invisible and
  the banjo flag came from the 12-string bit (the writer was right).
- Not used yet: the score does not leave hidden tracks out. The maintainer wants our own views
  of the score (a dialog to build them, saved with the song) rather than only GP's eye.
Tests: GP5 flags round trip; Guitar Pro's bytes read and written back; wrong lengths
ignored; hidden tracks of `multi_staff.gp` survive a save.

## 2026-11-15 — Score views: named selections of tracks, saved with the song

The maintainer wanted more than Guitar Pro's one eye per track: views people build for their
part (strings only, percussion only, a rhythm section) and print.
- Model: `ScoreView` (name, tracks in order with their staves, hide empty staves) kept on
  the song; tracks are referred to by a per-session key, so a view follows moved tracks,
  loses a deleted one and gets it back on undo. `set_score_views`, `set_track_visible`
  (GP's eye; one track always stays shown), both undoable. Commands `set_score_view`,
  `delete_score_view`, `set_track_visible`.
- Layout: `LayoutOptions::track_staves` overrides a track's staves; each staff's cache key
  holds the staves it shows.
- App: the tab bar's right end chooses one track, all tracks (those Guitar Pro shows), or a
  view (the toolbar had no room at 1000 px). View › Score views… and "Edit score views…"
  open the dialog: the views on the left (new, duplicate, delete), the chosen one's tracks
  on the right (checkbox, instrument icon, staves, up/down), hide empty staves. "All
  tracks" is Guitar Pro's view: its checkboxes are GP's eyes, its staves each track's own.
  Every change is one undo step and shows at once; choosing a view moves the cursor into
  it. PDF export prints the view as built (no cursor track added). The ad-hoc "Tracks
  shown" ticks in the View menu are gone (replaced by views).
- Saving: views travel in GuitarScore's notes block, each track with its identity, so a
  view finds its tracks after a reorder in Guitar Pro; a view whose tracks are all gone is
  dropped.
- Save warnings: a hidden track is reported before saving to GP3/4/GP6, which cannot keep
  it.
Open: quick picks (only drums, only strings), an eye in the track grid, `gscore-cli render
--view`, the dialog covers the score (it can be dragged aside).

## 2026-11-16 — Track names upright before their staves

- With several tracks, each track's short name (GP7's "el.guit.", "el.bs.", "drm."; the
  name when there is none) stands before its staves in every system, turned 90°
  anticlockwise to read upwards, centered on the track's staves and clear of its brace
  or bracket. It is cut only when longer than the staves are tall, no longer to the
  margin's width (it read "el.gui…").
- New drawing op `DrawOp::VerticalText`, drawn by the app (egui `TextShape` angle), SVG
  (`rotate(-90)`) and PDF (text matrix).
Tests: names of `multi_staff.gp` upright, whole, beside their own staves; goldens and
one app snapshot regenerated.

## 2026-11-16 — Empty staves hidden by default; short names editable

- With all tracks shown, empty staves are now hidden unless switched off (View menu). The
  setting has a new key (`empty_staves_hidden`): the old one held the old default for
  everyone who never chose, so it is not read.
- The rename dialog (track panel's pencil, the grid's Rename…) has a second field for the
  short name written before the staves; name and short name changed together are one undo
  step. Model `set_track_short_name` (at most 40 characters), command
  `set_track_short_name`. GP6/GP7 keep it; saving to GP3-5 reports it as lost.
Tests: settings migration; command set and undone, too long refused; the dialog sets it.

## 2026-11-16 — Multi-bar rests; the view choice holds the score's switches

- A run of at least two bars where every shown staff rests is written as one bar: a
  thick bar across each staff's middle line with end strokes, and the number of bars
  above in time-signature digits. The run's first bar keeps its signatures, section,
  tempo and number; something written at a later bar's start (section, tempo, signature,
  repeat, ending, jump/coda, fermata, feel, beat text, chord) or a double barline or
  repeat inside ends the run; a page break does too, a line break does not (Guitar Pro
  stores its bars-per-line layout as a break every few bars). Folded bars take no room,
  share the rest's place (the cursor finds them there; typing a note unfolds the run)
  and never start a line or count towards bars per line.
- `LayoutOptions::multi_bar_rests`; `gscore-cli render --multi-bar-rests`; in the app on
  by default (screen and PDF).
- The tab bar's view choice shows an eye before the view's name; its list is indented to
  the name, then "Hide empty staves" and "Multi-bar rests" (they stay open while ticked),
  then "Edit score views…". New flat eye icon.
Tests: runs and their counts, marks and double bars ending a run, a line break not, every
track must rest, folded bars share the rest's place; glued bars in the line breaker; the
choice's switches.

## 2026-11-16 — The score view's eye in the toolbar and on every track

- The toolbar has an eye right after the panel toggles; its menu ticks the view shown
  (one track, all tracks, each score view), then "Hide empty staves" and "Multi-bar
  rests" (ticked rows; the menu stays open for them), then "Edit score views…". The
  tab bar's drop-down is gone.
- The score's zoom moved from the toolbar to the status bar, left of the audio load,
  which leaves the toolbar room.
- Every track row of the song grid has an eye left of mute and solo, acting on the
  current view: with all tracks it is Guitar Pro's eye (saved in GP5/GP7 files); in a
  score view it adds or removes the track (one undo step); with one track it shows that
  track.
Tests: the menu's switches and views, the grid's eyes in all tracks and one track.

## 2026-11-16 — A wider song grid track column, dragged at its edge

- The song grid's track column is 460 px by default (was 384) and its right edge can be
  dragged between 300 and 900 px (a resize cursor and a line show the handle); the mixer
  view's header follows it. The width is kept in the settings (`grid_track_column`).
Tests: dragging the edge widens the column and the settings keep it.
- Multi-bar rests and playback: every bar of a run had the whole rest as its place, so
  the playback cursor crossed the rest once per bar (four times for a repeated two-bar
  rest; the maintainer noticed). Each bar now has its own equal slice of the rest, its beats
  spread across it, so the cursor crosses the rest once over all its bars at the music's
  pace. Test: the cursor's positions rise bar by bar and beat by beat through a run.

## 2026-11-17 — Multi-bar rests close cleanly at a final barline or a repeat

- The thick bar now keeps its visible room from the barline that closes the run: the
  inset is measured from the barline's ink, not its nominal position, so a final
  (thin-thick) or double barline no longer crowds it (the maintainer saw it in the last bar
  of a score).
- The closing barline is drawn by the run's last bar alone. The leading bar and the
  bars folded into it drew their own plain thin barlines at the same position, so an
  end repeat there showed an extra line cutting through its dots (the maintainer saw it at
  the end of a run before a free-time bar). Plain runs look as before.
- `RestRun::Leads` now carries the closing barline's kind (`RunEnd`), decided where the
  runs are planned.
- Tests: the thick bar's visible gap is the same before a plain, a final and a double
  barline; an end repeat is the only barline stroke at the run's end.

## 2026-11-17 — A centered empty workspace with a wider, scrollable recent list

- The empty workspace's content is centered vertically when it fits: the height measured
  the frame before positions the block, so the first frame waits at the top and asks for
  the frame that centers it. A short window keeps the 12-point top gap.
- The recent songs table spans the room up to the preview (two equal columns, song and
  folder; a longer name or folder is cut, the full path is in the row's hover text).
- The recent songs list scrolls in its own pane with a solid scroll bar when it is longer
  than about the preview page; a short list has none and the page stays put while it
  scrolls.
- The preview's placeholder text is centered line by line, not just as a block (a centered
  galley's origin is its middle, so it is painted from the page's center).
- The app remembers 20 recent files (was 10); File › Open Recent lists them all.
- Tests: a taller window moves the block's top by half the extra room, and a long list
  scrolls under the wheel while the page above it stays. Snapshots regenerated:
  `empty_workspace`, the new `empty_workspace_placeholder`, and the empty workspace
  behind three dialogs (`update_question`, `desktop_menu_question`, `update_available`).

## 2026-11-17 — The trash can sits beside "+" in the grid and mixer bars

- The song grid's header has the trash can (delete the shown track) right after "+", in
  the grid and the mixer view alike; it used to sit at the header's right end and only in
  the grid view (the mixer offered it in a track strip's context menu). The move up/down
  arrows follow it, and it is still disabled when only one track is left.
- Deleting is safe: one command, one undo step; the new test deletes from the mixer and
  Ctrl+Z restores the track. The row and strip context menus keep their own Delete.
- Snapshots: the grid and mixer headers (grid zooms, grid eyes/selection/mute, mixer
  views and buses) show the new button row.

## 2026-11-17 — An empty chain place pastes from its right-click menu

- An empty place on the Sound chain board offers **Paste block** (and **Paste chain**
  when one was copied) on right-click, as a filled block's menu does; the left-click menu
  of effects is unchanged. The board is shared, so the master and bus chains get it too.
- The right-click menu and the box's left-click menu get ids of their own; sharing one
  made egui report a clash.
- Test: copy an EQ block, right-click the next empty place, paste it, and find it there.

## 2026-11-17 — Links work again: eframe's `links` feature was off

- Reported from Windows: the update window's **Download** did nothing. The app asked
  egui to open the release page, and eframe's native backend dropped the request: since
  M0 `gscore-app` builds eframe with `default-features = false`, and `links` (the
  `webbrowser` crate) was never turned back on. egui-winit only writes "Cannot open url -
  feature \"links\" not enabled" to the log, so every link was dead: Download, About's
  repository and third-party-license links. Every desktop platform (Windows, Linux,
  macOS) takes that same path.
- `links` added to the eframe features in `crates/gscore-app/Cargo.toml` (pulls
  `webbrowser` 1.2.7, MIT OR Apache-2.0, and through `url` the ICU stack: 28 new
  `Cargo.lock` entries). Native only: eframe's `egui-winit` is not built for wasm, so the
  browser build is unchanged.
- `clipboard` (the same omission, found while fixing this) is on too: text fields copy
  and paste with other programs again (`arboard` + `smithay-clipboard` on Linux; egui's
  in-app fallback only worked within GuitarScore).
- `cargo xtask layers` now checks the manifest for the eframe features the desktop app
  needs (`source_scan::check_gui_integrations`): a missing one fails silently at runtime
  and no test can see cargo features. Test: `notices_a_missing_eframe_integration`.
- New kittest: clicking **Download** in the update window puts the release page on
  egui's output (`the_download_button_asks_for_the_release_page`); it would pass without
  the fix too, so the manifest check is what catches that.

## 2026-11-17 — Ctrl+A selects every bar; Home/End take the bar, Ctrl+Home/End the tab

- **Ctrl+A** (`select_all`) selects every bar of every track as an editor
  `Selection::Measures { track: None }`; the app mirrors it in the grid's
  `MeasureSelection`, so the grid squares, copy, cut, delete, the palette and Loop all
  act on the whole song. One undo step restores everything Delete or Cut changed.
- **Home / End** now go to the first/last beat of the cursor's bar
  (`cursor_measure_start` / `cursor_measure_end`, `Cursor::start_of_measure` /
  `end_of_measure`; an empty bar's both are its start). **Ctrl+Home / Ctrl+End** keep
  the old track-wide moves (`cursor_home` / `cursor_end`); **Ctrl+Left / Ctrl+Right**
  step to the previous/next bar's first beat (`previous_measure` / `next_measure`)
  instead of the track's edges.
- Shift+Home/End keep extending the selection to the track's ends, so the grid's
  Shift+Home/End (every bar from the cursor's to the song's first/last) is unchanged.
- Tests: edit — bar-edge moves including an empty bar, Ctrl+A over two tracks with
  Delete and one-step undo, the default keymap's new bindings; app — Ctrl+A selects in
  both the score and the grid.

## 2026-11-17 — The song's end goes back to where playback started

- Playing to the song's end (Loop off) now always puts the cursor and the selection back
  where playback started, as Guitar Pro does; Settings' "Go back to where playback
  started when it stops" is only about Stop (and Space while playing).
  `Playback::at_song_end` tells the transport's own stop at the end from a Stop (which
  rewinds to 0); the app's `poll_song_end` then takes the tab's `play_origin`, once.
  `PlayOrigin::played` makes it wait until the new run was seen playing: right after
  Play the player still reports the last run's stop at the end until the audio thread
  takes the command, which used up the origin (found by the maintainer: a second Space from
  the same bar did not go back).
- Test: `the_song_end_goes_back_to_where_playback_started` (two runs in a row, the
  setting on, then off).

## 2026-11-17 — A tab without notation shows the rhythm under it

- A track shown as tab only (no notation, no slash staff) now writes the first voice's
  rhythm under the tab, as Guitar Pro does: a stem per beat hanging below the tab
  (shorter for a half note, none for a whole note), beams joining the eighths and
  shorter of one beat (partial beams as in notation), flags on the others and dots.
  Rests stay in the tab itself. User request: note lengths could not be read from a
  tab-only view.
- `notation::rhythm` draws it from the slash staff's items (`slash_column_items`, now
  also built when `Context::tab_rhythm`) with the notation's `beam_groups`/`draw_beams`
  and flag glyphs; a flagged stem grows to fit its flag. `MeasureLayout::rhythm_depth`
  (per measure, at least the plain stem's) moves the rows under the tab down below it:
  the tuplet brackets (already written there for a tab without notation), P.M., let ring
  and dynamics; the system's height takes it in (`Part::staves_height`), and the lyrics
  go under it through `below_tab_depth`.
- Test: `tab_only_shows_the_rhythm_under_the_tab`. Golden `multi_staff.all.svg` and
  snapshot `multi_staff_all_tracks` regenerated: the bass there is tab only.
- The tab's tuplet brackets (`draw_tab_tuplets`) are now one per run of columns with
  the same tuplet, as the notation staff draws them, instead of one per beat: quarter
  triplets cross beats, so six in a row were bracketed 2-1-2-1 (maintainer's report).
  `tab_only_shows_tuplet_numbers` now checks one bracket per run.
- The stems now reach up to just under their beat's lowest fret number, across the
  staff lines, as Guitar Pro draws them (`MeasureLayout::rhythm_plan` gives each stem
  its start); a half note keeps its short stem below the tab (maintainer's report). The
  test checks a quarter's stem starts under its fret number.

## 2026-11-17 — Shift-click in the grid always grows the bar selection

- Shift-clicking a bar in the song grid (a track's cells or the bar ruler) now grows an
  existing selection to take in that bar: before it, the start moves; after it, the end;
  inside it, nothing changes. Before, it went from the first pressed bar (the anchor), so
  bar 5, shift bar 10, shift bar 2 gave 2-5 instead of 2-10; the anchor is invisible, so
  that was surprising (maintainer's request). `MeasureSelection::extend_to` keeps the far end
  as the anchor and makes the clicked bar the focus, so Shift+arrows go on from there.
  Without a selection, shift-click still selects from the cursor's bar.
- Test: `a_shift_click_always_grows_the_measure_selection` (unit, `state.rs`).

## 2026-11-17 — Half-visible sections in the grid's master row

- A section lasts from its measure until the next one starts, but the master row only
  drew sections whose *start* measure was on screen: scrolling right hid the whole
  section, its colored line and its title, in the visible measures (found by the maintainer).
  The row now walks the sections whose measures overlap the view, so one that began left
  of the left edge keeps its line there and its title is drawn from the view's edge
  (`max(start x, the clip's left)`), so it stays readable.
- The visible left edge comes from the matrix's clip rect (`shown`), not from the
  widget's rect, which reaches left of the panel when scrolled.
- Test: `a_section_scrolled_off_the_left_edge_still_marks_the_master_row` (scrolls a
  60-bar grid to its end, checks the section's line and title pixels in the master row).

## 2026-11-18 — A speed other than the written tempo shows in blue

- The playback speed in the toolbar now turns blue while it is anything but 100 % (the
  maintainer's request): the number and the arrow beside it take the theme's accent color, so
  a slowed-down or sped-up song is visible at a glance and not only by reading the number.
  The knob is the number as shown (whole percent): 99.9 % still shows and reads as 100 %
  and stays plain, so the color always matches what the control says.
- `off_tempo` (unit test `a_speed_off_the_written_tempo_is_marked`); checked by hand on a
  snapshot at 50 % (toolbar screenshot) and at 100 %.

## 2026-11-18 — A flaky audio test skips when the output cannot be heard

- `a_jump_while_playing_is_where_stop_goes_back_to` failed in CI (one of 107) at "did not
  start": playback never reached Playing and the app never showed an error. The runner's
  output was in neither of the states the test skips on (playing, or a device error): it
  either never finished opening or opened and never ran its callbacks. The playback tests
  in `test_app` now share `wait_until_playing`, which skips with the output's state
  (opening, opened but not playing, or the error) instead of timing out; that was the
  same 10 s timeout in eleven of them.
- The synth thread's setup (`gscore-audio`'s `SynthPlayer::start_at`) is now contained
  with `catch_unwind`, as its audio callback already was: a panic while the SoundFont is
  read or the device opens becomes "the synthesizer failed unexpectedly" instead of a
  player that stays on "loading" with nothing to report. Test:
  `a_panic_in_the_synth_thread_becomes_an_error`.

## 2026-11-18 — The library's snapshot unit tests render one GPU device at a time

- CI's check job crashed with SIGSEGV in `cargo test -p gscore-app --lib`. The library's
  five snapshot unit tests (`instrument`, `tile_faces`, `block_icons`, `updates` twice,
  `desktop_menu`) each build a wgpu renderer, and with test threads they did so at the
  same time; the runner's driver is Mesa's software Vulkan (lavapipe), where several
  devices at once segfault the process. The integration tests fixed the same crash on
  2026-11-14 with `tests/common::lock_gpu`; the library's tests never took that lock.
- The new test-only `src/test_support.rs` has the same `lock_gpu`, and each of the six
  tests holds it for its life (the `Harness` and its device are dropped before the next
  test builds one).
- Reproduced in a `rust:1.99.1` container with lavapipe: without the lock one of three
  runs segfaulted, with it twelve of twelve passed. The crash surfaced on the
  `speed-accent` branch but is unrelated to its toolbar change.

## 2026-11-18 — Ctrl+W closes the active tab

- A new action `close_tab` (File menu, Ctrl+W) closes the active tab the way its close
  icon does: a tab with unsaved changes asks first (Save / Discard changes / Cancel), and
  closing the last tab leaves the empty workspace. It works without a song too, like the
  other file actions. The built-in keymap now carries `ctrl+w = close_tab`.
- Note: browsers reserve Ctrl+W for closing their own tab, so the web build never sees
  the key; the File menu entry works there.
- Test: `ctrl_w_closes_the_active_tab_after_asking_about_changes` in `test_editing`, plus
  the built-in-keymap check in `test_keymap`.

## 2026-11-18 — A file opens where its cursor and selection were left

- `Settings.file_positions` (newest first, at most 64) keeps each file's cursor (track,
  staff, measure, voice, beat, string), the shown track and its beat or measure selection.
  Opening a file applies it after the tab exists; parts that no longer exist in the song
  (a shorter file, an edited bar) are clamped or the selection is dropped. Restoring does
  not count as making a selection, so Loop does not switch on by itself.
- The place is written for every open tab whenever the settings are saved; a closed tab's
  place is kept before it goes, so reopening it later still returns there. The browser
  build keeps no paths and clears the list, like `open_files`.
- Tests: `file_positions_keep_the_newest_place_of_each_file` (dedupe, cap),
  `opening_a_file_returns_to_the_cursor_and_selection_it_was_left_at`,
  `a_measure_selection_comes_back_to_the_grid_too`,
  `a_stored_place_that_no_longer_exists_is_clamped_or_dropped`,
  `the_settings_remember_where_each_open_tab_is`,
  `closing_a_tab_keeps_its_place_for_the_next_open`, and the app-level
  `reopening_a_file_returns_to_the_cursor_and_selection_it_was_left_at`.

## 2026-11-18 — The track panel's Song tab and its section list

- The right panel now has the two tabs Guitar Pro's inspector has: **Song** and **Track**.
  Track keeps today's settings unchanged. Song shows the song's essentials (title,
  subtitle, artist, album, music by, lyrics by, copyright) as property rows, edited live
  (typing is one undo step per field, as the lyrics editor does), and under them a
  Sections category.
- The sections form a table like the track's tone presets: one dark surface, a row per
  section with its color strip and its name at the left and its bars at the right (from
  its start to the bar before the next section, or the song's last bar, as the grid's
  master row draws them). A click selects all those bars across every track (the grid's
  and the score's selection, so copy, delete and loop act on them) and puts the cursor on
  the first bar, so the score turns to it.
- The table's row and surface moved to `app/table.rs`, which the tone presets draw
  through too; their snapshots did not change (the pixels are the same).
- The fields are property rows (a label column, then the field) rather than label-above
  fields: that keeps the Sections category on screen in the default window; the panel
  scrolls for the rest. The tab strip costs the Track tab about 30 pixels of height; the
  mixer test now scrolls the Sound section into view before clicking it.
- Tests: `test_song_panel` (both tabs and the song's fields, a section row's selection and
  cursor in `Verse` and the last `Chorus`, the title typed and undone as one step); all
  app snapshots regenerated for the tab strip.

## 2026-11-18 — Double-click a track's name in the grid to rename it

- A double click on a track's name in the song grid's track column opens the rename
  window (the same one as the row menu's "Rename…"), as Guitar Pro's track headers do.
  A single click still shows the track and moves the cursor to its bar, and only the name
  area reacts: the eye, mute, solo, faders and knobs keep their own clicks.
- The row's tooltip says so.
- Tests: `a_single_click_on_a_track_name_in_the_grid_does_not_open_the_rename_window` and
  `a_double_click_on_a_track_name_in_the_grid_opens_the_rename_window` (renames through
  the window's field); no snapshot changes.

## 2026-11-18 — Sections: click to select, drag to swap, and bars copied across tracks

- A click on a section's name in the song grid's master row selects all its bars in every
  track and puts the cursor on the first, like the track panel's section rows do; a
  shift-click extends the selection to that section.
- Dragging a section's name onto another section swaps the two sections' bars, every track
  and staff, with their names and colors: the earlier block goes last, the later first,
  and sections between them stay in the middle. It is one undo step, and the dragged
  section is selected where it went. While dragging, both sections are marked in the
  master row.
- Shift+Up/Down after a section's selection (every track) narrows it to the cursor's
  track; the other direction takes in every track again. Before, both keys did nothing
  because there is nothing above or below every track.
- Ctrl+C then Ctrl+V with the selection still on the copied bars duplicates them right
  after it, adding bars at the song's end when needed, and selects the copy. A moved
  selection or cursor still pastes over the bars there.
- New `copy_all_tracks` (Ctrl+Shift+C) copies the selected bars from every track even when
  the selection is one track's (the score's bar selections are one track's).
  `paste_around` (Ctrl+Shift+V) asks in a small dialog whether the copied bars go before
  or after the selection, inserting them as bars; with notes or beats on the clipboard it
  pastes as before.
- Both are in the Edit menu, and the grid shows the editor's measure selection after a
  paste (the pasted bars stay selected).
- Tests: the master-row click and shift-click, the drag swap (editor and through the
  grid), Shift+Up/Down narrowing, duplicate-on-paste (editor and app, two tracks),
  copy-all-tracks and the paste dialog (editor and app, with a snapshot of the dialog),
  the key map's new bindings.

## 2026-11-18 — Section drags clear the selection, and work in the Song tab too

- Starting a drag of a section in the grid's master row drops the selection first, so the
  old selection is not marked alongside the section being dragged; the dragged section
  (and the one it is over) stay marked while it moves.
- The Song tab's section table takes the same drag: dragging a row onto another swaps the
  two sections' bars, exactly as in the grid, and clears any selection while dragging.
  The rows are click-and-drag now; the tone presets' rows keep their click-only sense.
- Tests: `starting_a_section_drag_in_the_master_row_drops_the_selection` and
  `dragging_a_section_row_in_the_song_tab_swaps_the_sections`.

## 2026-11-18 — The paste dialog takes a bar number and can overwrite

- Ctrl+Shift+V's dialog now asks *where* the copied bars go (before the selection, after
  it, or at a bar typed in) and *how*: add bars (the song moves right) or overwrite the
  bars at that place. Overwriting still adds the bars a paste past the song's end needs;
  every case is one undo step, and the pasted bars end up selected.
- Tests: `pasting_over_bars_replaces_them_and_only_grows_the_song_at_its_end` (editor) and
  `the_paste_dialog_pastes_at_a_typed_bar_and_can_overwrite` (the app types bar 6 and
  overwrites); the dialog's snapshot shows the choices.


## 2026-11-18 — Review fixes: swaps move whole bars, cut bars paste back, paste dialog and row drops

- Swapping two sections now moves whole bars with a new `move_measures` command (model
  `Song::move_measures`, text form `move_measures measure=5 count=3 to=1`): every staff's
  bar and the bar's header move together, so each bar keeps everything it holds (notes,
  section, tempo change, time and key signature, repeats, endings, directions, fermatas,
  clefs, line breaks). Before, the swap pasted copies over the span, which carried only
  the notes, signature, section and a tempo change that existed: a tempo change stayed
  behind where the moved section had started, and key changes and repeats stayed put. A
  swap is one or two moves in one undo step; undo moves the bars back.
- Bars that were cut no longer count as "still under the selection": Ctrl+V right after
  cutting bars pastes them at the selection instead of duplicating them after it (the
  selection then covers the bars that followed the cut ones).
- A paste from the "Paste bars" dialog now has an edit's usual effects (playback stops
  and is built again, stale layouts go), as a section swap already had.
- Dropping a dragged section row of the Song tab off the table, or back on itself, swaps
  nothing: the drop target is found again every frame instead of keeping the last row the
  pointer passed. A drag the table never saw end (the panel changed tab) is forgotten.
- Tests: `moving_measures_moves_them_in_every_track_and_undo_moves_them_back`,
  `swapping_sections_carries_every_bar_setting_with_the_bars`,
  `cut_bars_pasted_over_the_same_selection_go_there_and_are_not_duplicated`,
  `a_section_row_dropped_off_the_table_or_on_itself_swaps_nothing`,
  `a_paste_from_the_paste_dialog_stops_playback_like_any_edit` (skipped without ALSA's
  "Midi Through" port), and the parse round trips for `move_measures`.

## 2026-11-18 — Drag the grid's bar selection to move the bars

- Pressing on a selected bar in the song grid and dragging moves the selection's bars by
  as many bars as the pointer moves; dropping moves them there, in every track (bar
  settings are shared by all tracks, so a selection in one track's row moves the whole
  bars too), with everything each bar holds, through `move_measures`. The bars between
  close the gap. It is one undo step; the moved bars stay selected where they went and
  the cursor goes to the first.
- While dragging, an outline over every track and a line at its left edge show where the
  bars would land; over a selected bar the pointer is a grab hand, and the tooltip says
  what a drag does. A drag that starts outside the selection still selects bars, so a
  new selection that starts inside the old one takes a click first.
- Tests: `dragging_the_selected_bars_moves_them_by_as_many_bars` (notes, sections,
  selection, undo) and `a_drag_that_starts_outside_the_selection_still_selects`.

## 2026-11-18 — Pasting bars several times, and choosing what comes along

- The "Paste bars" dialog now takes a number of copies (1–64) and four "Include"
  switches: time signatures, tempo changes, section markers and beat texts. A switch that
  is off means that attribute is not taken from the copied bars: the target bars keep
  their own time signature, tempo and section, and the copied beats bring no texts (the
  target bars' beats are replaced, so their own texts go with them).
- The editor has `PasteOptions` and `paste_measures_inserting_with` /
  `paste_measures_overwriting_with`; the plain Ctrl+V and the other paste paths use the
  defaults (one copy, everything). Beat texts are part of `BeatClip` now, so beat
  copy/paste and bar paste carry them, and copies repeat per track and staff.
- Tests: `pasting_bars_repeats_them_and_takes_only_the_attributes_asked_for` (signature,
  tempo, section and text, then three copies) and
  `the_paste_dialog_repeats_copies_and_leaves_attributes_out` (two copies, sections off);
  the dialog's snapshot shows the new controls.

## 2026-11-18 — Ctrl+Shift+V: a second key, and paste events from the system

- Some desktops and clipboard managers take Ctrl+Shift+V before the app sees it (browsers
  keep it for "paste as plain text"), so `paste_around` is also bound to Ctrl+Shift+Insert.
  A platform that turns Ctrl+Shift+V into a paste event instead of a key event now opens
  the dialog too while Shift is held; plain Ctrl+V pastes as before.
- The Edit menu's "Paste before or after…" stays the way in if a desktop keeps both keys.
- Tests: `ctrl_shift_insert_opens_the_paste_dialog_too`,
  `a_paste_event_with_shift_opens_the_paste_dialog`, and the key map's second binding.


## 2026-11-18 — Ctrl+Shift+V after a selection in the score

- Reported: Ctrl+Shift+V showed nothing. The key reached the app (GNOME binds nothing to
  it and no clipboard manager runs); the cause was the clipboard. A selection made in the
  score (Shift+arrows, dragging) is a beat selection, and both Ctrl+C and Ctrl+Shift+C
  copied beats from it. The paste dialog only places bars, so Ctrl+Shift+V fell back to a
  plain paste, which wrote the beats back over themselves: nothing visible changed, but an
  undo step was added.
- `copy_all_tracks` (Ctrl+Shift+C) now always copies whole bars in every track: the
  selected bars, the bars a beat selection touches, or the cursor's bar when nothing is
  selected. Score selection, Ctrl+Shift+C, Ctrl+Shift+V now opens the dialog.
- With notes or beats on the clipboard, Ctrl+Shift+V no longer pastes; the status bar
  says that the dialog places bars and how to copy them.
- Tests: `ctrl_shift_c_on_a_score_selection_copies_its_bars_for_the_paste_dialog`,
  `the_paste_dialog_key_with_beats_copied_says_how_to_copy_bars_and_changes_nothing`,
  `copying_every_track_takes_the_whole_bars_a_beat_selection_touches`.

## 2026-11-18 — Ctrl+V on a one-track bar selection overwrites

- Copied bars pasted with their selection still on them are added after it only when the
  selection covers every track (the grid's ruler or master row, a Song-tab section). A
  bar selection of one track, which the score makes (or one row of the grid), is pasted
  over, as any moved selection is; adding copies there goes through the Paste bars
  dialog. Beats pasted in the score already overwrote from the cursor.
- Tests: `copied_bars_of_one_track_pasted_on_their_selection_overwrite_them`.

## 2026-11-18 — Beats paste as in Guitar Pro

- Checked against Guitar Pro by the maintainer: pasted beats take the selection's place,
  whatever its size. Pasted over as many beats as were copied, nothing changes; over
  fewer, the copied beats that do not fit are added (nothing after them is overwritten);
  over more, the selected beats beyond the copy are removed. A bar can so end up longer
  or shorter than its time signature, as in Guitar Pro.
- With only the cursor (no selection), Ctrl+C copies the cursor's whole beat and Ctrl+V
  inserts the copied beats after the cursor's beat; Ctrl+X copies the beat and makes it
  a rest. This replaces copying one note to paste it on another string (2026-11-07).
- Before, copied beats were written over the beats from the cursor on.
- `paste_beats` became `replace_beats` (the selected beats are deleted, the copy is
  inserted, each group into its own bar as before); `Clipboard::Note` is gone.
- Tests: `pasted_beats_replace_the_selection_whatever_its_size` (same size, smaller,
  larger, undo) and `copy_with_only_the_cursor_takes_its_beat_and_paste_inserts_it_after`;
  the copy/paste tests in `test_selection`, `test_tab_editor`, `test_staves` and
  `test_editing` now select the beats they paste over, or expect the copy after the cursor.

## 2026-11-18 — Song grid: Guitar Pro's tiles, sections on top, playback in blue

- Every bar of every track is a tile: a 1 px dark line (`grid_line`, `#2A2C31`) between
  every two bars and rows, drawn over the squares with notes too, as in Guitar Pro. The
  faint measure lines (stronger every fourth bar) are gone. The background is lighter
  (`#4A4D55`, stripes `#53565F`), and the row stripes are off by default (Settings ›
  Editor); a settings file that already stores `grid_stripes` keeps its value.
- The ruler shows the measure numbers and, below them, the sections (start marker, line,
  title; 30 px instead of 26). Clicking a section's title selects its bars in every
  track, shift-click grows the selection over the whole section, and a title dragged onto
  another section swaps their bars, all in the ruler now. A click on the numbers (or a
  bar before the first section) places the cursor as before. The master row shows the
  repeats instead: an ending's number at the top, `|:` and `:|` (and `×N`) at the bottom.
- The playing measure is tinted in the score's playing cursor color instead of amber.
  While playing the grid does not draw its selection, as the score hides its own; it
  stays selected (a loop plays it), and its bars cannot be dragged until playback pauses
  or stops (`GridView::shown_selection`).
- Shift-click in another track's row than a one-track selection's, or than the cursor's
  when nothing is selected, takes in every track, as Shift+Up/Down do; in that row it
  stays the one track.
- Tests: `shift_clicking_another_tracks_row_grows_the_selection_to_every_track`,
  `while_playing_the_hidden_grid_selection_cannot_be_dragged` (skipped without an audio
  device), `the_song_grid_stripes_can_be_switched_on_in_the_settings` (snapshot
  `grid_with_stripes` replaces `grid_without_stripes`); the section tests click and drag
  in the ruler (`section_band`), `a_section_scrolled_off_the_left_edge_still_marks_the_ruler`;
  snapshots updated.

## 2026-11-18 — Page Up and Page Down scroll the score

- Page Up and Page Down were bound to nothing in the score. They now scroll it by 90 % of
  the view (so the last line seen stays in view), sideways in the horizontal views
  (endless line, pages side by side); the cursor stays. New actions `scroll_page_up`
  ("Scroll a page back") and `scroll_page_down` ("Scroll a page on"), rebindable in the
  shortcut editor; the app handles them like the zoom actions, before the editor.
- Tests: `page_down_and_page_up_scroll_the_score_by_a_view_and_leave_the_cursor`.

## 2026-11-18 — Playback turns the view over before the next line runs out

- Found by the maintainer while practising: the view turned over only once the playing line
  left it, so the line coming next was never seen before it was played. As in Guitar
  Pro, the vertical views (pages, endless screen) now turn over as soon as the line after
  the playing one is not fully in view; the playing line goes to the top as before. The
  song's last line has none after it and turns as before. Side-by-side pages and the
  horizontal line are unchanged.
- `cursor_scroll` takes the next line's rectangle (`next_line_rect`: the next system of
  the cursor's staff).
- Tests: `playback_turns_the_view_over_once_the_next_line_is_not_in_view`.

## 2026-11-18 — Saved .gp files open in Guitar Pro 7 again

- Every `.gp` GuitarScore saved failed to open in Guitar Pro 7 ("Failed to open file"),
  even without a change, and a song with a drum kit (testdata/basic/multi_staff.gp)
  crashed it. Found by the maintainer swapping single parts between our files and Guitar Pro's
  own in Guitar Pro 7 (container entries, then the score's sections).
- The archive lacked the `VERSION` entry (`7.0`): without it Guitar Pro refuses the
  file whatever is inside. The `Content/` folder entry is written too, as Guitar Pro's
  own archives have it.
- The score lacked Guitar Pro 7's version header (`GPVersion` 7.6.0, `GPRevision`,
  `Encoding` GP7): without it Guitar Pro 7 reads it as an older score, which crashes it
  on a drum kit. `gp7_gpif` adds the header and the empty `AudioTracks` for `.gp` only;
  the `.gpx` (GP6) writer is unchanged.
- Files saved before keep failing in Guitar Pro until opened in GuitarScore and saved
  again.
- A crash can leave Guitar Pro unable to open anything until its dead process is ended,
  so such checks need one file per fresh start.
- Tests: `a_gp_archive_has_the_version_and_folder_entries_guitar_pro_needs` (the entries,
  the header's place and the audio tracks).

## 2026-11-20 — Browser build on GitHub Pages; compressed SoundFont; loading screen

- Release workflow: the browser build is also deployed to GitHub Pages
  (`https://gerrit91.github.io/guitarscore/`, linked from the README). Needs once: Pages
  source "GitHub Actions", and a `v*` tag rule on the `github-pages` environment.
- The page's loading screen stays up until the SoundFont is ready, with a progress bar in
  MB ("Start without waiting" leaves the download to the toolbar).
- The site's GeneralUser GS is compressed to SF3 (Ogg Vorbis q6, ffmpeg in `cargo xtask
  web`; Vorbis headers stored once in a `vhdr` chunk): 5.63 MiB instead of 30.8. The
  worklet decodes it back to SF2 (`gscore-audio/src/sf3.rs`, lewton), about 1 s. Every
  sample keeps its exact length and loops, levels within 4 %. `SoundBank` reads SF3 on
  the desktop too.
- First visit: about 12 MB (editor 6.2 MiB gzip, sounds 5.6 MiB), was about 37.

Open: whether GitHub Pages gzips `.wasm` (check after the first deploy).

## 2026-11-20 — Smaller editor download

- The browser's editor module is built with a new `web` profile (LTO, one codegen unit,
  `opt-level = "s"`): 12.8 MiB raw, 4.6 MiB gzip (was 15.9 and 6.2). "z" measured 4.3 MiB
  but was not worth a risk to layout speed. The worklet keeps `release`. First visit now
  about 10 MB.
- The bundled fonts were compiled in twice (PDF export and app, as constants copied into
  each crate): now one set of statics in `gscore-layout`, the app takes them from
  `PdfFonts::bundled()`. Desktop binary 50.3 → 47.8 MB. (The wasm had already been
  de-duplicated by LTO.)

Open: trimming the Bravura metadata (1.2 MiB of JSON) and subsetting Bravura to the `Glyph` set;
egui's unused Ubuntu-Light (360 KiB).

## 2026-11-20 — Browser updates without interrupting

- A new build's service worker waits after installing; the page lets it take over at once
  only while nobody has touched the page (key, click, drop). A page in use shows a bar
  ("A new version of GuitarScore is ready", Reload / Later) instead of reloading.
- Open tabs look for a new build every hour and when shown again (at most every 10 min).
- The SoundFont manifest is cached with each build, so an old app is never pointed at a
  newer font (seen: the cached app got the SF3 and said "not a usable SoundFont").
- Smoke test: a page in use gets the bar, and its Reload brings in the new build.
- M25 (practice on phones and tablets) written down in AGENTS.md.

## 2026-11-20 — M23: step entry, the fingering, MIDI input and monitoring

- **Step entry** (`gscore-edit/src/step_entry.rs`): a mode of `TabEditor` (toggle_step_entry,
  `N`, the maintainer's choice; a ♩› button right of the voices in the edit palette's Note input (maintainer's place), Tools › Step entry; Escape leaves it). Each
  note, chord or rest writes the cursor's beat at the entry length and moves on, adding
  beats and bars as Right does; each step, advance included, is one undo step (a chord
  note or correction undoes the step and writes it again).
  - Typed frets advance when the digit window ends (`TabEditor::tick`, the app calls it
    each frame) or with the next note; a second digit only joins the first if the neck has
    that fret (`3 5` quickly is 3 then 5 on a 24-fret neck, `1 2` is 12). Moving between
    strings ends the beat (riffs), unless it was held open with alt+digit (chords).
  - Letters a-g enter notes by name with the key signature's accidentals, at the octave
    nearest the note before; capitals A-G add to the chord; r a rest; alt+Up/Down a
    semitone, ctrl+Up/Down an octave, ctrl+shift+Up/Down the same pitch on the next
    string. These keys are a layer of the keymap that only answers in step entry
    (`ActionId::step_entry_only`), so `a` stays the accent otherwise.
  - The note tools in step entry: a click enters a step, Shift+click adds to the chord.
- **Fingering** (`gscore-edit/src/fingering.rs`, `Neck`): sounding pitch to string and fret
  on the staff's tuning, capo and transposition; near the hand (the fretted notes of the
  beats before), chords on different strings within a 4-fret span (open strings take no
  finger), open strings preferred only up to the 5th position. Unplayable pitches are an
  `EditError::Unplayable` with a message. The keyboard tool's `place_for` is gone.
- **MIDI input**: `gscore_play::MidiInput::parse` (fuzzed: every 1-2 byte message and random
  ones) and `ChordGatherer` (notes within 40 ms are one chord); `gscore_audio::MidiIn`
  (midir, bounded queue, wakes the UI). Settings › Audio I/O › Input: port, channel filter,
  MIDI guitar in mono mode (string 1 on a chosen channel, the next strings after it; the
  fingering is skipped), monitoring. Ports are listed again every 2 s: an unplugged input
  connects again when it is back. Desktop only.
- **Monitoring**: `Player::live_note` (`LiveNote`); the synth engine plays it on the
  modelled string of the track (a note-less `Sequence::track_excerpt` is loaded while
  stopped) or as a note on channel 15 with the track's SoundFont sound.
- Tests: `gscore-edit/tests/test_step_entry.rs` (18, including every action and adversarial
  pitches on every test song with step entry on, journal replay), fingering, keymap layer,
  MIDI parsing, live notes in the engine, MIDI guitar mapping, alt+digit keys.

- **Typed frets heard once complete** (maintainer, 2026-11-20): a first digit that a second may
  still extend (1 and 2 on a 24-fret neck: `TabEditor::fret_complete_at`) is played when
  its window ends or the next key comes, so `1 2` sounds only 12; a step-entry chord held
  open with alt+digit sounds when it closes. On by default, Settings › Editor › "Wait for a
  second digit (frets 1 and 2)". Outside step entry too, two digits now join only up to the
  neck's last fret (was 99): `3 5` gives 5.

Open: palette effects in step entry act on the cursor's (next) beat, not on
the one just entered; Web MIDI in the browser; monitoring a MIDI-out track; real-time
recording (later, not M23).

## 2026-11-21 — M25 steps 2 and 3: practice view, wake lock, recent songs in the browser

Branch `m25-practice-view`. Step 1 (what breaks) was looked at with headless Chromium only,
not on real devices: at 390 × 844 the full interface leaves no room for the score (panels
overlap, menus run into the title); at 820 × 1180 a strip of score is left between the
palette and the inspector; 1180 × 820 still works with the full interface.

Landed:
- Practice view (`app/practice.rs`): a header (song, bar, loop, track chip when there are
  several tracks, a menu: open a song, keep the screen on, full interface, choose by width),
  the score as the vertical screen view fitted to the width at its own zoom
  (`practice_zoom`), and touch-sized controls (44 pt; play 58 pt): loop, bar back, play,
  bar forward, stop, speed −/+ in 5 % steps, speed trainer (its settings with −/+ buttons
  instead of drag values), count-in, metronome. One row from 640 pt, two below.
- Chosen by `practice_view` (`auto`/`on`/`off`): `auto` shows it in the browser below 900
  pt (phones, tablets upright); View › Practice view turns it on anywhere, also on the
  desktop.
- On the page in the practice view a drag scrolls (the page senses taps only), header
  texts, marks and the context menu are left out, and a tap on a bar plays from there; a
  second tap loops the bars between the two (`select_measures`, shared with the song grid).
  The loop stays marked while it plays, lighter, with a firm line at both ends.
- Screen Wake Lock while playing or counting in (`app/wake_lock.rs`, `keep_screen_on`, on by
  default); asked for again after the page was hidden; browsers without it are left alone.
- Recent songs in the browser (`song_store.rs`): opened, dropped and saved songs are copied
  to `localStorage` (up to 768 KiB each, 8 songs, 3 MiB together; the oldest go first);
  the recent list keeps the entries with a copy, and they open without the file picker.
  The practice view's start screen lists them as large rows.
- Tests: the width rule, the tap rule, the storage budget (also with a tampered index).

Open:
- Real devices (iOS Safari, Android Chrome): touch scrolling, pinch zoom, audio after the
  first tap, memory while the SoundFont decodes, the file picker, installing. Headless
  Chromium with a device pixel ratio of 2 drew everything twice as large (the canvas
  buffer stayed at CSS size): check on a real phone whether that is the emulation or
  eframe.
- Touch gestures in the smoke test, snapshots of the practice view at phone and tablet
  sizes.
- `localStorage` is small; IndexedDB would hold more songs (and the recovery journal).

Second round (maintainer's look, same day): the controls follow the mockups. Each control is
drawn in a rectangle of its own, so a row shares one centre line (the play button had
pushed the buttons after it down; it is now as large as the others). Four arrangements
by screen (`controls::Shape`): phone upright (header; speed pill and captioned switches,
then the transport spread with the time), phone on its side (no header, one row with the
menu), tablet upright (header, one row), 1000 pt and wider (all in the header). The track
chip shows the track's colour, ⋯ opens the menu, a hint explains the taps until the first
one, − and + are drawn as lines. New icons everywhere: the speed trainer is a rising arrow,
the count-in a square key with 1 2 / 3 4 (hard to read at toolbar size). New action
`toggle_practice_view` on F2 (`docs/usage.md`). The toolbar snapshots changed for the two
icons only.

Third round: a preview on GitHub Pages for real devices (`.github/workflows/preview.yml`,
run by hand from the default branch with the branch to preview): the latest release at the
root, the branch under `preview/`, named "GuitarScore Preview" when installed. The service
worker keeps to its scope (cache names carry it, it deletes only its own old caches, the
root's worker leaves `preview/` alone, navigation serves only its own page); checked with
both builds on one origin in headless Chromium, and `cargo xtask web --smoke` passes. The
practice view's two checkboxes (speed trainer, keep the screen on) are switches on a
finger-sized row.

Fourth round, after the maintainer's iPhone check (preview deploy):
- No sound on iOS: Safari starts Web Audio only inside a tap, and the app handles a tap in
  its next frame. The page now resumes the player's AudioContext (`guitarscoreAudio`, set
  by `WebPlayer::start`) in its own `touchend`/`click`/`keydown` handler, plays one silent
  sample the first time, and asks for `navigator.audioSession.type = "playback"` so the
  ringer switch does not mute it. Not yet confirmed on the phone.
- The browser's bottom bar covered the player: the canvas was `100vh`, which on iOS reaches
  under Safari's bar. It is now fixed to the visible area, inside the safe-area insets.
- The full interface on a phone: the toolbar's groups go to rows of their own when they do
  not fit side by side (`ToolbarRows`), the player leaves out to start/end below 420 pt,
  the title is drawn only where it clears the menus, the status bar keeps the zoom (and
  the cursor from 600 pt), and below 900 pt only one side panel shows (the one opened
  last; the palette at the start).
- The practice view's bottom bar has a handle: a tap or a swipe up
  shows the shown track's mute and solo, the transposition, the count-in's length, the
  score size, and the tuner, settings, saving (a download in the browser) and opening; two
  columns from 640 pt. The practice files are split by part (controls, header, drawer,
  widgets).

## 2026-11-21: M22, the electric strings fitted to the maintainer's recordings

2026-11-22: the playback cursor follows what is heard. The maintainer saw the web version's
cursor on an iPhone start far too late or run ahead, and the desktop's a little ahead.
Desktop: the clock now carries the position from when each buffer will be heard (the
callback's latency later; 231 ms measured through ALSA/PipeWire here), holding at a start or
seek until it is heard. Web: the worklet reports about forty times a second, at once after
a play, seek or stop, with the context time of its position, ticks a second and where the
stretch began; the page carries the cursor on to the context time being heard
(`getOutputTimestamp`, else the output latency) and takes a Play as playing at once instead
of a report later (the app only kept repainting once it saw playing).

## 2026-11-22: Alternative endings over several bars play their bars on one pass

Guitar Pro marks only the first bar of an alternative ending; the bars after it belong to
the same pass ("the alternate endings are implicitly extended", GP's manual). Playback
treated every unmarked bar as common, so the first ending of a song (bar 105, a
bracket through the repeat close at 117) replayed bars 106-116 on the second pass and never
reached the second ending at 118. `gscore-play`'s repeat order now extends an ending over
the following bars, through its repeat group's last repeat close (`Repeats` in `order.rs`,
following the model alphaTab uses). A repeat close inside skipped ending bars is passed
over, except the group's last close: its passes still count, or a third pass would be
lost. Repeat groups with endings share one pass counter; bars after the last close (the
second ending) play on every pass, which is the final pass in practice since earlier ones
jumped back at the close. Tests: multi-bar ending, three passes, and the next repeat
section. `staff.gp5`'s golden gained the second-pass bar 2, as its `.gp` and `.gpx`
already played it (the GP5 ending byte reads as a wider mask).

The score now shows the same span: the ending bracket runs from the bar that carries the
number through its repeat group's last close (the closing hook sits on that bar), one
piece of line per bar with no gaps where bars meet. `Song::repeat_groups()` (the model,
also used by the playback order) gives each group's first and last bar, so layout and
playback cannot disagree about where a group ends. The last ending, after the group's
close, keeps a bracket of its own and now closes with a hook too (`multi_staff.*.svg`
goldens updated for that one line).

The maintainer's first reference recordings (DI and hardware-modeller reamps, outside the repo) were
analysed: the DI is clean (-88 dBFS floor, no gate, dynamics apart); the clean reamp clips
and the preset has a gate; 04 and 05 stopped early (a playback stop on the maintainer's Windows
machine, not reproduced here: the headless app played 04 through bar 18, and offline
renders at every rate and buffer size play through). A preview (the DI through
GuitarScore's own amp and cab, and the same with an EQ matched to the modeller) showed
the amp and cab are good enough; the strings were the gap.

The string model was then fitted to the DI (see `docs/milestones/m22-design-guitar-modelling.md`, "Fitted to the
reference recordings"): inharmonicity per string and fret (new knob), shorter fretted notes
(new knob), a palm mute that keeps the pick's attack, and the electric preset's knobs
fitted. `render_notes` (a `gscore-guitar` example) renders single notes for such fits. The
Sound chain window's String tab has the two new knobs; the browser's wire format carries
them. Three palm-mute tests asked for the old, too short and dark mute and now ask for the
measured one.

2026-11-22: the maintainer heard the mids still off. The DI's losses stop rising above about
1.5 kHz, the model's kept rising (its top died 2-3 times too fast). New knob `treble_corner`
(a one-section shelf as the ringing string's loss filter; 0 the old lowpass, which the other
guitars keep), fitted at 1120 Hz with the brilliance at 2.7 s; the decay per band is now
within about 1 dB/s of the DI's. Three tests were loosened to the measured ranges (the
palm mute's highs against an open note, the palm-mute knob's darkness steps).


2026-11-22: the chugs. Against a hardware modeller on the same DI, GuitarScore's
high-gain chain was 6-7 dB short at 60-100 Hz on palm mutes and right on chords: the amp's
Lead voice cut its input at 160 Hz, which left a palm-muted low E little to drive. Now 90 Hz
(see `docs/milestones/m22-design-guitar-modelling.md`, "The chugs"). The modelled palm mute's highs still ring too
long; that needs a steeper loss filter (constants alone were tried and dropped).

2026-11-22: the steep palm shelf. The palm mute's loss filter is a second-order shelf
(`SteepShelf`), fitted to the maintainer's single palm-muted notes. A fit to the chugs (softer,
stronger strike) matched the dry DI better but was further from the modeller through the
amp, and was dropped. Most of the chugs' missing bass was the level: the DI came in 8 dB
hotter than the preset's level (the amps' calibration, kept); the comparison tones set the
string level to 0.88. Still missing: the DI's other strings ringing along and the thump
below the note.

2026-11-22: the palm mute fitted to how the chugs fade. On the maintainer's DI a chug's
fundamental holds and its harmonics fade one after the other; the model's fundamental fell
three times too fast and its harmonics vanished at once. Fitted to the band envelopes the
palm's shelf is first order again (the steep one fitted much worse), keeps about 6
harmonics, its fundamental rings 3.5 s, and the palm-muted strike is darker. Through the
amp the chugs' shape is closer to the DI's but 2-3 dB lighter in the bass; the maintainer found
it better by ear (see `docs/milestones/m22-design-guitar-modelling.md`).

2026-11-22: the palm-muted hit's thud. The single-note chugs lacked "oomph" (maintainer): the
DI's hit is a low-mid thud, some 8 dB over the note's body at 100-600 Hz for about 15 ms,
the model's was thin and bright. A palm-muted pick on an electric now adds a 1.7 ms push
to what the pickup hears and strikes darker; through the high-gain amp the chugs come
closer to the DI's (bars 27-28 2.6 dB rms against 3.2, the bass -1.9 dB against -2.5).

## 2026-11-22: a track's pan after solo and unsolo

Maintainer report: a guitar panned right came back hard left after it was soloed and unsoloed.
Solo rebuilds the sequence with only the soloed tracks, and a track's MIDI channel is its
*position* in that sequence (the soloed guitar moves from channel 2 to 0), while the
mixer's strips are keyed by song track and do not exist yet for the new sequence when the
rebuild is loaded. The transport replaced the sequence, then a seek sent the new
sequence's setup (program, volume, pan) before the next render block followed the
sequence: the guitar's pan landed on the strip of the track now on channel 0 (the first
track, panned left), and the follow that matched the guitar's strip to its own track then
kept that left pan.

The `Sink` trait now has `follow` (a no-op for MIDI output), and `Transport` calls it on
`Load`, `Replace` and before a seek's setup, so the synth's mixer and modelled strings are
keyed to a sequence before any of its events is sent. Regression test:
`a_rebuilt_sequence_puts_its_setup_on_its_own_tracks` (track 0 left, track 2 right, solo,
unsolo: both keep their pan; without the fix the guitar reads 0). `cargo xtask ci` passes.

## 2026-11-22: the practice view's opening hint and its corner menu

Maintainer's look: the "Tap a bar to start there · tap another to loop" pill was unnecessary,
the "⋯" menu in the header's corner should not be needed, and the drawer's icons can be
smaller.

- The pill is gone (with the `tapped` flag that only fed it); the header no longer adds
  "tap a bar to loop from N" over "Bar N of M" either.
- The menu is gone from the header and from the sideways phone's player. Its entries are
  drawer tiles: "Full interface" (a window with its title bar and side panel, all builds),
  and in the browser "Keep the screen on" and "Choose by screen width" (the last only while
  the view is not chosen by width). The start screen, which has no drawer or player, now
  offers "Full interface (editing)" under "Open a song…".
- Drawer rows are laid out per row now: each row is only as wide as the tiles it shows and
  centred, so the browser's extra tiles and a lone "Full interface" sit in the middle.
  Tiles are a little lower (52 instead of 56 pt, 8 pt apart) and their icons 20 instead of
  24 pt.
- Checked at phone (390 × 844, open and shut), sideways phone (844 × 390) and tablet
  (1180 × 820) sizes with temporary `egui_kittest` snapshots (not committed; practice
  snapshots still await the maintainer's approval). `cargo xtask ci` and
  `cargo xtask web --smoke` pass.

2026-11-22, maintainer's second look at the drawer: the first tile row (loop, speed, trainer)
sat a little right of the five-tile rows under it, because its row width counted one gap
between its three *tiles* instead of the four inside its speed tile's three columns. A
row's width now counts every column and the gaps inside spans, so the columns line up
again. Added a printer tile to the last row: it asks for a file and writes the PDF
(printed score), as File › Export › PDF does. Checked at a phone's width with a temporary
snapshot (not committed); `cargo xtask ci` and `cargo xtask web --smoke` pass.

2026-11-22: the clicked tone is the marked one. Maintainer report: a saved tone clicked in the
track panel often was not highlighted. Two causes: a saved tone from before the newer string
knobs (inharmonicity, fretted sustain, treble corner) plays with its kind's values for them,
but the picker compared the file's empty ones, so it matched nothing ("Unsaved tone"); and
many built-in tones were imported from saved ones, so a saved tone lit up its built-in twin.
The picker now compares a saved tone as it plays, and remembers per track the row last
clicked (track panel or Sound chain window) while the track still plays it.

2026-11-22: old saved tones get the newer knobs. A saved tone without inharmonicity,
fretted sustain, treble corner or a pickup gets its kind's values when the settings load
(what it already played with), and the settings file holds them from the next save, so
the tone keeps its sound when the kind's defaults are fitted again. (`cargo xtask tones
programs` already showed every imported tone's saved tone as changed before this.)

2026-11-22: the chords refit. With H the chugs convinced the maintainer, the chords had "too
many highs". H's chords are G's, its ring matches the DI through the same chain; its
strike did not: thin (6-9 dB short in the bass in the first 50 ms) and fizzy (2-9 dB
bright above 500 Hz, 15-30 through the clean amp), and its ring died too soon. Only the
bridge mix moved that (pick, click, shape, losses and tone at most 2 dB each). Fitted
through the clean, high-gain and lead chains: bridge 0.3, brilliance 4 s, level 0.23
(error 12.7 to 5.1). Palm-muted and dead notes on a pickup keep their mix through a new
knob, `palm_bridge` (0.93, levelled to the ringing mix at 500 Hz, "Palm bridge" in the
Strings editor), so the chugs are unchanged; older sounds use their own bridge for it.
Two tests now say what they measure (the palm's damping through one mix, the click above
1 kHz); two new ones guard the palm mix and the fitted chugs. Listening set
preview-fitted/ I and tone files "Refit X" outside the repo (see `docs/milestones/m22-design-guitar-modelling.md`).

2026-11-23: bass reference tabs. `docs/reference-recordings/bass/` holds five tabs for a
4-string bass in E standard on the electric's grid (60 BPM, two silent bars, a note on
beat 1 of every other bar, damped on beat 3 of the next): single notes with the fingers
(p, mf, ff), pick and palm mute, lines (8ths, 16ths, a scale, dead notes; fingers and
pick), techniques (slides, hammer-on and pull-off, vibrato, natural harmonics, slap and
pop) and coupling; plus a riff of the maintainer's. `docs/reference-recordings.md` says how to record them (DI only).

2026-11-23: tapping, slap and pop in GP7 files. The GP7 reader ignored them and the
writer never wrote them, so a song with them could not be saved as .gp without losing
them (the save asked first, the CLI refused), and opening a .gp file lost them without
a word. Guitar Pro marks them as beat properties (`Tapped`, `Slapped`, `Popped`); they
are read and written there (a first version put them on the notes, where Guitar Pro does
not look: found by comparing the maintainer's files before and after a save).

2026-11-23: a Guitar Pro sound picks its tone by its instrument. Maintainer report: in a song
from Guitar Pro (a band song) every guitar started on the same tone. The
file keeps program 27 (clean electric) on all seven guitars, whatever sound each was
given (Distortion, Lead, Fuzz, Clean Strat, Steel Guitar...), and the tone library maps
no Guitar Pro sound yet, so each fell back to program 27's tone. Now a sound the library
does not map starts on the tone of the program its instrument stands for (Distortion
Guitar 30, its Lead sounds 31, Overdrive 29, Clean 27, Steel 25, Clean Bass 33, a pick
bass 34, Crunch Bass 38, Slap Bass 36, ...); a mapping still wins, `tones rse` shows
which. Still open: the kind of string follows the program, so a Steel Guitar sound on
program 27 plays electric strings.

2026-11-23: a dark score tile in the practice view's drawer (maintainer's wish): a crescent
moon, lit while the score page is dark; a tap switches the page between light and dark,
as the View menu does. It sits in the last row, beside the browser's own tiles.

2026-11-23: a compact mixer for the practice view on a small screen (maintainer's wish).
Below the width where the drawer floats, the strips are 96 points wide instead of 140:
the fader has no meter scale, and the top row holds only the pan knob and a Sends button
whose popup shows the whole row (pan, reverb, chorus, comp, a kit's room). The full
interface's mixer is unchanged.

2026-11-24: Petaluma and Leland as music fonts, chosen in Settings › Editor with a card
per font and a strip of its own glyphs. Bravura stays the UI's font; the score, the page
preview, the recent-file preview and PDF export follow the choice, and layout and the
measure cache are dropped when it changes. Leland lacks seven marks (its text-sized notes,
the white diamond harmonic head, `fermataVeryShortAbove`); those are measured from Bravura
and drawn with it, in the app and in SVG and PDF (the PDF embeds a Bravura subset only when
one is used). Petaluma and Leland ship with the desktop builds only (`extra-music-fonts`),
so the browser download stays small and the browser offers Bravura. `gscore-cli render
--music-font petaluma|leland`. Tests: fallbacks match what each font actually lacks, SVG
names the right family, a Leland PDF embeds both subsets, the settings choice is kept.
Still open: a font's glyphs in the palette tiles stay Bravura; no per-document font (it is
an app setting).

2026-11-24: the music font moved to Settings › Page layout (maintainer's wish), under the page
fields and beside the preview, which shows the chosen font at once. It stays the app's
setting: it applies at once and to every song (Apply and Revert leave it alone), as the tab
says. The Editor tab's copy and its wrong note ("the older parts of a score always keep their
layout") are gone.

## 2026-11-24 — Notation clashes: high notes, ties after a line break, accidentals, section frames

On the music-fonts branch, four layout fixes the maintainer found in their scores:
- The rows of marks above a system (section names, endings, tempo, beat text, beat
  effects) move up when the notes reach higher than the room the rows always kept
  (`Rows::lifted`): only the excess, with half a space of clearance. A system without rows
  keeps its height.
- A tie arriving at the first bar of a line gets 1.5 spaces of room before the bar
  (`TIE_IN_ROOM`). Its incoming arcs end before the notehead and before the tab's
  parenthesized fret, instead of crossing them.
- Accidentals stand left of the whole chord, including the head a down-stem moves to the
  left of a second. Accidentals closer than a sixth stand in further columns
  (`Chord::accidental_columns`); spacing (`extent`) reserves that room and counts a
  second's extra head on the side it is drawn.
- Section frames are measured with Noto Sans Bold's own advances
  (`pdf::bold_text_width`) instead of an average letter width, so the frame fits the name.

The music font cards no longer have a description (the maintainer found "lighter" for Leland
misleading); they show the name and a glyph sample.

Goldens and app snapshots were regenerated: they move because systems with high notes are
taller and chords with seconds or accidentals space differently.

Later the same day: a vibrato over a note bent up (or right after one, where the bend's
label stands) goes 1.4 spaces higher, above the arrow and its label, and the gap between
notation and tab (or the rows over a tab-only staff) makes room for it. Vibrato strokes are
bolder (0.22 spaces, as thick as the SMuFL wiggles; other lines stay 0.15).

Tuplets (a band song's solo, bars 78 and 80): a tuplet group ends at a note
outside it (the notation staff skipped such notes and joined two triplets across a quarter)
and once it is whole: its written lengths make `enters` of one of its notes
(`notation::tuplet_groups`, shared by notation and tab), so twelve sixteenth triplets are
four brackets. A bracket also clears the up-stems under it. The edit palette's length
tiles follow the cursor's beat (value, dots, tuplet), as in Guitar Pro, so a triplet beat
lights the triplet tile; an empty placeholder beat keeps the chosen length for entry.

2026-11-23: the save audit. The save's own check compares songs, so it cannot see what the
reader never picked up (the slap and pop marks were such a loss). `gscore-cli audit`
saves GP7 files again in memory and compares their `score.gpif`, element by element and
property by property, keyed by where each sits (`gscore_gp::gpif_fingerprint`); every
key a save loses has a verdict in `gscore-io/src/audit.rs`: rebuilt by Guitar Pro (a
note's pitch copies, stem directions, default pickup values, a drum kit's notation table,
empty lyrics lines, tuning and capo written on the track as Guitar Pro 6 does) or a known
loss still to fix. `cargo xtask corpus` runs it over `testdata/` and `corpus/` and fails on
a loss without a verdict; a test does the same for the test files. Over the maintainer's 69
files: 85 known losses, among them dead notes (written as `Dead`, Guitar Pro reads
`Muted`), tapping (a note property in Guitar Pro), the flags of bends and harmonics, the
note a hammer-on goes to, dynamics (Guitar Pro writes one on every beat), hairpins, wah,
section letters, some lyrics and tempo changes, a track's sound changes, chord diagram
libraries, fret counts and Guitar Pro's own playback settings.

2026-11-23: the first losses the audit found, fixed in the GP7 writer: a dead note is
written as `Muted` (as Guitar Pro writes and reads it; it was `Dead`), the note a
hammer-on or pull-off goes to is marked (`HopoDestination`), bends and harmonics carry
the flags Guitar Pro sets (`Bended`, `Harmonic`), and every beat has its dynamic (it was
written only where it changed). Their verdicts are gone, so the test over the test files
(which hold all four) fails if one comes back.

2026-11-24: more losses the save audit found, fixed in the GP7 reader and writer: tapping
on the notes (as Guitar Pro writes it), a section's letter, hairpins, wah, wah variations, a
held or flat whammy and a rasgueado's pattern (kept on the beat as written, `GpifBeatKept`),
tempo changes inside a bar (on the beat that starts there, as GP3-5 keep them; playback
already plays them; one at a bar's very end becomes the next bar's tempo), a rest's dynamic,
and the typed lyrics of every track, not only the lyric track's. Over the maintainer's 69 files 64
kinds of loss are left; the save-audit handover listed them with an approach for each,
for whoever continues.

2026-11-24: the save audit's kept-verbatim losses. A track's sound changing during the song
is kept on its bar (bar 0's automation too, as Guitar Pro writes it) and written again, so
inserting or deleting bars carries it along. Guitar Pro's per-track playback settings (icon,
palm-mute strength, playing style, ...), its master effect chain (bypass, parameters,
bypassed automations and automation points, so a master volume change mid-song and the
bar-0 value both survive), GP8's audio tracks, its score views, the page header and footer
templates, the words-and-music credit, each track's systems layout (an empty one included),
the channel strip's bypassed automations and the tempo's name are kept or written back.
Over the maintainer's 59 band files the audit now reports 36 known losses (from 52) and the
test files 28 (from 46), with no unexplained loss. `docs/guitarpro.md` change 52 has the
code; the save-audit handover marked what was done.

2026-11-24: the save audit reaches zero. The staff block is written for every track (tuning,
capo and fret count from the model; a partial capo, a tuning's flats, instrument, label
visibility, name and the whole chord and diagram libraries kept as written), notes keep
their own Guitar Pro properties and the file's tie origin, a zero `Bended` marker stays a
zero bend that plays and draws as none, a fermata keeps its length, a tempo automation at a
bar's very end is kept, and a grace beat carrying a variation is no longer folded into the
next note. Over the maintainer's 59 band files and the 6 test files the audit now reports no
loss at all: 0 unexplained, 0 known (from 64 kinds). `docs/guitarpro.md` change 53 has the
code. What a save writes that Guitar Pro should be checked against: the staff block for a
one-staff track, the staff-level chord library beside the track-level collection beats use,
and the end-of-bar tempo. `docs/gaps.md` lists the few items still worth a
look.

2026-11-24 (review): two save details that could go wrong after an edit, fixed.
- Chord diagrams: the beats used to be numbered 0.. by first use while the staff's kept
  library (which Guitar Pro 7 reads, and our reader prefers) kept the file's ids, so a beat
  could name another chord, and a chord added in GuitarScore was missing from the staff's
  collection. The file's ids are now kept (`Track::gpif_diagram_ids`): beats and the
  track-level collection use them, a new diagram gets the next id, and only then is the
  staff's `DiagramCollection` written anew (the other kept libraries refer to the same ids).
- A tempo kept at a bar's very end falls on the next bar's start; setting that bar's tempo
  now replaces it (undo restores it), so a save does not write both.
Looked at and left as is: the file's own tie origins are written back as read, also after a
tie is taken off. Guitar Pro itself leaves such dangling origins (two archived band files
have them), so they are harmless, and dropping them would lose what the file had. Audit over
the 59 band files and the test files: 0 unexplained, 0 known.

## 2026-11-04 — No sound from the AppImage on Arch: libasound no longer bundled

- The maintainer's `v0.1.0-rc.0` AppImage printed `Cannot open shared library
  libasound_module_pcm_pipewire.so (/usr/lib/x86_64-linux-gnu/alsa-lib/...)` at start.
  The release workflow copied the build runner's (Ubuntu's) `libasound.so.2` into the
  AppImage, and that library looks for ALSA plugins in Ubuntu's folder. On Arch the
  PipeWire plugin is in `/usr/lib/alsa-lib/`, so ALSA's default device (routed to
  PipeWire by the host's `/etc/alsa/conf.d/50-pipewire.conf`) could not be opened.
  Reproduced with `aplay` and the AppImage's library preloaded: "audio open error";
  with the host's own library it plays.
- The workflow no longer bundles it (it is on the AppImage exclude list for this reason;
  every desktop Linux has `libasound.so.2`), and the build fails if it ends up in the
  AppImage again. It was the only bundled library.
- The SoundFont in Settings was `/usr/share/soundfonts/FluidR3_GM.sf2` because the
  maintainer's settings name it; the bundled `FluidR3_GM.sf2` is in the AppImage beside the
  program.
- Open: a new pre-release to confirm sound from the AppImage on Arch (and Ubuntu, Fedora).

## 2026-11-24 — Section names clear vibratos and tuplet brackets

The rows above a system (section names, endings, tempo, beat text) are lifted by what reaches
above the top staff; that reach now counts two more things. Over a tab without notation, the
marks in the tab's lanes: a vibrato, trill or whammy line, a bend's arrow and label, and a
vibrato over a bend (`MeasureLayout::tab_lane_reach`); a band song's solo
bar 77, had its vibrato through the "Solo" frame. With notation, a tuplet's bracket and
number above the notes (`MeasureLayout::tuplet_reach`, which mirrors how tuplets are drawn:
a group beamed on its own with its stems down has its number under the beam and needs no
room above). Over a tab with beat effects, the rows already start above the beat lane, so
only marks reaching beyond that lift them.

Branches checked on the maintainer's question: `fix/recovery-scan-race` and `fix/windows-exe-icon`
are in main (cherry-picked). `fix-appimage-alsa` (stop bundling Ubuntu's libasound, which
leaves the AppImage silent on Arch) and `fix/old-gp-signatures` (GP3-5 measures keep their
time and key signature; main still shows a 6/8 GP5 file as 4/4, its test fails on main) are
not in main and still needed.

Dotted chords: a chord's augmentation dots stand in one column right of the whole chord
(also of a second's head moved right of an up-stem), one dot per space
(`Chord::dot_positions`): a note in a space keeps its space, a note on a line takes the space
above, or below when the note above took it. A second's two notes used to put their dots
into the same space, and the other notes' dots ran into the moved head.

## 2026-11-25 — User issues: tuning, sections, shift-click, count-in wording

- Tuning: the common tunings offered are the ones for as many strings as the dialog has.
  The list used to offer every tuning, and most are 6-string guitar ones with plain names
  ("Drop D", "Open G"): picking one on a 4-string bass made it a 6-string tuned like a
  guitar. A new "All strings" step tunes every string a semitone down or up at once (a
  step that would take a string out of range is not taken). A string's note list opens
  scrolled to its note.
- Sections: a section chosen in the Song tab's list scrolls the song grid to its first bar
  when that is out of sight. Shift-click in the list grows the selection to take in that
  section and every one between; every section the selection covers whole is marked.
- Shift-click on the page grows the selection to the side clicked, as the song grid does:
  before the selection its start moves there, after it its end, inside it nothing changes,
  and a bar selection (from the grid or the section list) grows by whole bars. It used to
  keep the beat the selection started at as the pivot, so a shift-click before a selection
  made from its left end shrank it the other way, and a bar selection was dropped.
- The count-in switch reads "Every time a loop starts" (the full sentence is its tooltip).
- The song grid follows the cursor: when it goes to another bar (a click in the score, the
  arrow keys, a shift-click), the grid scrolls that bar into sight if it is out of it
  (`Tab::grid_followed`). It does not hold the view: the grid scrolls freely while the
  cursor stays in its bar. Only sideways; the track rows do not follow yet.
- Several sections selected in the Song tab's list (shift-click) are dragged together: a
  drag that starts on one of them carries the whole run, which swaps with the section it is
  dropped on (the run takes its place and it the run's; the sections between keep their
  order), as one undo step, the run selected where it went (`TabEditor::swap_section_run`).
  The selection stays marked during the drag, and the run's own rows are no drop target. A
  drag on a row outside the selection drags that one section, as before. The grid ruler's
  section drag still moves one section.

## 2026-11-25 — No more "cannot be kept" alerts saving old files as GP7

The maintainer's users saw the save check's alert ("Some of the song cannot be kept") when saving
a tab. Over every GP3, GP4 and GP5 file on a test machine a GP7 save now reports no difference; before, four things showed up:
- Notes ending in an empty line lost it: the GP7 reader split the notices with `lines()`,
  which drops a last empty line. It splits on `\n` now. The check ignores empty lines at
  the very end (a single empty line is stored as no notes in GP7).
- A note louder or softer than its beat's dynamic (GP3-5 give every note one, GP6+ one
  per beat) took the beat's dynamic: 311 notes in one file. Such a note keeps its velocity
  in a `gsVelocity` attribute on the GPIF note, which Guitar Pro ignores (it plays the
  beat's dynamic, as it would anyway).
- GP3-5 section titles began with their length as a character ("\u{5}Intro", shown in the
  score too): a marker's title is an int-byte-size string, read and written as an int-size
  string. Both fixed; a GP5 file written before by GuitarScore had titles Guitar Pro read
  with a stray first letter.
- A section's color is kept in a `gsColor` attribute on the GPIF section (GP7 has none).
- A track without an instrument name (GP3-5) gets one in GP7 ("Drums"): the check no longer
  counts a name gained as a change.
Save audit over the band files and test files: still 0 unexplained, 0 known.

Later: the "All strings" step moved out of its own row into the tuning dialog's empty right
side: a thin bracket over the string rows (a tick at each string) with an up chevron above
and a down chevron below, "All strings / a semitone" between them (maintainer's wish: more
visual, less like the per-string steppers).

## 2026-11-25 — Drum notation: heads on one place, typed sound numbers, no naturals

From the maintainer's drum tabs:
- Typing a drum's number: a second digit only made a two-digit number up to the staff's
  fret count, 24 on a drum kit too, so only numbers starting with 1 or 2 could be typed.
  On a drum staff the limit is 99 (the number is the sound, not a fret).
- Two drum sounds on one place with different heads (55 splash and 57 crash 2 above the
  staff, snare and side stick, ride and hi-mid tom) were drawn on top of each other. They
  now stand either side of the stem, as a second does. A third head on the same place
  still overlaps; heads a step apart in two voices still meet.
- The song's key signature reached the percussion staff: with sharps or flats, every drum
  on a letter the key alters got a natural sign. A drum staff takes no accidentals now.

## 2026-11-25 — Browser: unsaved songs survive a closed tab, a reload or a crash

The browser had no recovery journal: the rescue copies the editor hands the page (a GP7
copy of every song with unsaved edits, after a second's pause) lived only in the page's
memory, for the crash screen. Now `web/recovery.js` stores them in IndexedDB as well, keyed
by a per-page session id and the tab, and the next visit asks about the copies of pages
that are gone (Restore, Discard, Later, as on the desktop). A Web Lock per live session
keeps a second tab of the site from offering a page that is still open. A restored copy
opens unsaved without its undo history and becomes the new tab's copy in one IndexedDB
transaction. Chosen over porting the command journal: the copies already existed and are
exactly what Save writes, so nothing new has to be replayed; the cost is no undo history
and up to a second of edits.

The smoke test goes on from the crash screen: the next visit must ask
(`data-guitarscore-recovery="asking"`), Enter restores, and the restored tab's copy must be
the page's own.
## 2026-11-25 — Browser: File › Export downloads PDF, MIDI and Guitar Pro files

Every export in the browser said "not available yet". The export helpers now build the
file's bytes first (`gscore_session::export_bytes` for the Guitar Pro formats, with the same
read-back loss report as `export`) and then write them: on the desktop next to the target
and renamed into place (MIDI used to be written directly), in the browser as a download
under the suggested name, as Save does. WAV and stems are left out of the browser's Export
menu: the SoundFont and the engine live in the audio worklet.

Checked in headless Chromium through the real menus: PDF (48 KB, `%PDF-`), MIDI (`MThd`)
and GP5 downloads of `steel_guitar_dadgad.gp`. Not in the smoke test: egui's menus have no
keyboard route to click through reliably.
## 2026-11-25 — Browser smoke test: Space plays the song

The smoke test now plays the dropped song. `Browser::before_each_page` injects a probe
before the page's scripts: it wraps `MessagePort.postMessage` to record what reaches the
worklet (and listens to the worklet's status replies on that port), and tees the worklet
node into an `AnalyserNode` when it is connected to the speakers. Seen on the first run:
eight `sound` messages and the SoundFont before Play; the song itself is only sent on the
first Play (`sequence`, `seek`, `tempo`, `play`); four playing reports with a moving
position; loudest RMS 0.015; Space again sends `stop`. Choosing a tone is not driven:
egui draws the tone list on the canvas, and clicking fixed coordinates would break with
any layout change.

## 2026-11-26 — Settings › Audio I/O: choose the output device

The synthesizer and the tuner always played through the system's default output. Settings
› Audio I/O now has "Output device": "System default" or one of the machine's outputs,
listed on a background thread (`gscore_audio::output_devices`), kept in the settings as
cpal's `DeviceId` text plus the name to show while it is unplugged. A device that is gone
at the next play falls back to the default with a notice. Changing it stops the running
synthesizer, as changing the sample rate does.

On Linux, cpal's ALSA host listed 31 entries on a test machine (resampler and mixing
plugins, each card as `hw`, `plughw`, `sysdefault`...). With the maintainer's approval cpal's
`pulseaudio` feature is on (Linux only; the `pulseaudio` crate, MIT, pure Rust): the list
then has the real outputs (speakers, HDMI, Bluetooth), by name. Without a
PulseAudio or PipeWire server the ALSA list is filtered (no plugins, no raw `hw` names).
The default output deliberately stays on ALSA: with the feature built in, cpal's own
`default_host()` would switch everyone to PulseAudio. Checked here: every listed device
reopens by its id, and a synthesizer stream runs on the PulseAudio speaker (48 kHz, no
error). Not heard: the maintainer's ear is the check.
## 2026-11-26 — The page layout tab no longer grows the settings window

Maintainer: the Page layout tab made the settings window taller instead of scrolling. It was
the one tab outside a scroll area (its fields, preview, music fonts and buttons), and a
resizable egui window grows to fit what it holds. Its contents now scroll in the room
above the buttons (Apply, Revert, Guitar Pro defaults, Done), as the Song tab's do. A test
compares the Done button on both tabs: 44 points lower on the page tab before the fix.
## 2026-11-26 — The page layout preview shows the score as it prints

Maintainer: multi-rest bars were missing from the print preview (the Page layout tab's
preview), which should look exactly like the score in the app. The preview laid out the
shown track alone with the base options, so the view's choices were lost: multi-bar
rests, the chosen score view's tracks and staves, hidden empty staves. The PDF export
built those options in its own copy of the page view's code. Both now use one helper
(`print_options`), and the preview caches on the tracks and options it was laid out
with. On a 12-track band song the preview said "Page 1 of 6" with every empty bar
drawn; it now shows the multi-bar rests and "Page 1 of 3", as the status bar does.

## 2026-11-26 — Undo back to the saved state counts as saved

A song stayed "changed" after undoing back to what was opened or saved, so closing it
asked about changes that did not exist. "Unsaved" compared editor revisions, which every
undo increases. The editor now gives each state a content mark (`Editor::content_mark`):
each history entry carries one, kept through undo and redo; a merged drag step takes a new
one; undoing the whole history ends at the mark of the opened song, or of the last entry
trimmed off. A document is unsaved when its mark differs from the one taken when the save
started (`Document::save_started`), so edits made during a background save stay unsaved.

## 2026-11-26 — Recovery: back to the cursor; layout and drawing panic-tested

A recovered document opened at the start of the song. The recovery folder now holds a
`place` file: the app's `FilePosition` (cursor, shown track, selection) as JSON, the same
the settings remember per file. It is not a journal line (moving the cursor is not an
edit, and lines count as edits); the journal's writer replaces it atomically at most once a
second, writes a resting place without further calls (an idle app draws no frames), and
writes the last one before it ends. Restore applies it like reopening a file does, clamped
to the song. A playing or paused position is not kept: a restarted app plays from the
cursor.

Layout and drawing were contained (`catch_unwind` in `Document::layout` and around the page
view) but never tested with an injected panic. `gscore_layout::testing` has a checkpoint for
each (no-op unless the `test-support` feature is on): a panicking layout shows its message,
the edit that caused it stands and is journaled, and the next edit lays out again; a
panicking drawing shows its notice and the next frame draws.

## 2026-11-26 — M24 step 1: hosting a CLAP effect, headless

M24 is the current milestone (maintainer). The maintainer approved `unsafe` for plugin hosting in
one isolated crate, and the clack crates (now on crates.io). Plugin editors are in again,
as floating windows of the host process (X11 through XWayland on Linux). Design note:
`docs/milestones/m24-design-plugin-hosting.md`.

New crate `gscore-plugin` (layer 2, native only): `default_dirs`/`bundles_in` find `.clap`
libraries (CLAP's folders, `CLAP_PATH` first, depth and count capped), `Library` opens one
and lists its `PluginInfo`s, `Effect` makes a plugin with stereo or mono ports (parameters,
value texts, settings blob capped at 64 MiB, latency, the plugin's requests and log), and
`Processor` runs sound through it in place: split into blocks, parameter changes as
events, mono plugins given the mix, side-chain ports silence, a failure bypasses it from
then on. The only `unsafe` is the `PluginEntry::load` block in `src/library.rs` (and the
test plugin's exported entry). The crate copies the workspace lints with `unsafe_code =
"deny"`; `cargo xtask layers` (`unsafe_check.rs`) fails if the copy drifts or another file
allows `unsafe_code`.

Tests use our own test plugin (`examples/test_plugin.rs`, a gain effect with a parameter,
settings and 64 frames of latency, built as a cdylib by `cargo test`): listing, sound and
parameter, settings round trip, restarts at three rates, missing and junk libraries.
`gscore-cli plugins [--check] [PATHS]` lists the installed plugins and runs every effect.
By hand on 2026-11-26: all 4 Dragonfly reverbs and the 179 LSP effects (198 plugins in one
library) start, process a second of sound, and save and load their settings (1.4 s for
all of LSP).

Open: step 2, the plugin block in a sound chain (plugin thread, choosing a plugin, egui
parameter view, the blob with the tone, latency made up, offline WAV export).

## 2026-11-26 — M24 step 2a-2c: plugins in a track's sound chain

- **2a, the chain:** `gscore-guitar` gets `ExternalSource`/`ExternalBlock` and
  `BlockKind::External`. The chain's processing moved to `chain_run.rs` and runs in
  stretches around external blocks (whole buffers, stereo after them, NaN never fed in).
  Output of chains without one is bit-identical (hashed over every block kind, mono and
  stereo, before and after). Engine bench: 328 ms per second of audio (336 before; budget
  500).
- **2b, the plumbing:** `gscore_plugin::PluginThread` (one thread owns every plugin;
  start, stop, describe with values, scan; panics in a request caught) and, native only,
  `gscore_audio::{PluginSource, PluginControl}`. Tests with the test plugin: a chain
  playing it, its gain changed while it plays, two chains sharing a control, saved
  settings loaded, a missing library reported and the sound passed.
- **2c, the app:** Settings › Audio I/O "CLAP plugins (experimental)" (off by default).
  The Sound chain board's "+" menu offers "Plugin" in a track's chain; the block lists the
  installed effects, then the chosen one's parameters (`app/plugin_view.rs`; plugin state in
  `plugins.rs`, a stand-in for the browser). The tone saves `PluginBlock` (library, id,
  name, maker, settings blob in base64, parameters set). A slider sends the value to the
  playing plugin through its control; another plugin rebuilds the chain. New plug symbol
  in `block_symbols.png`. Looked at offscreen with Dragonfly Room Reverb: list of the four
  Dragonfly reverbs, then 17 parameters.
- Open: latency compensation, WAV export, the master, buses and drum parts, the plugin's
  own value texts, and the maintainer's look and listen.

## 2026-11-27 — M24: plugin latency made up; box names fit

- **Box names** (maintainer: the text did not fit the box): titles and details on the Sound
  chain board are cut to the box's drawn width instead of a character count, and a
  plugin's box leaves out a leading brand word its id names ("Room Reverb"). Snapshots
  changed only in the first box's second line.
- **Latency compensation:** `ExternalBlock::latency`, `Chain::latency` (blocks that play),
  a delay line per strip after its chain and one for the click (`compensation.rs`, up to
  8192 frames), `Meters::compensation`, added to `SynthPlayer::latency` for MIDI-out
  tracks. Test (`test_compensation.rs`): two tracks, one through a block 300 frames late:
  both notes start on the same frame, 300 frames after the plain mix; bypassed, nothing is
  held back. Engine bench unchanged by it (408 ms with and without on today's machine;
  yesterday's 328 was a cooler run).
- **Flaky test fixed:** `stop_goes_back_to_where_playback_started_when_asked` failed about
  one run in three, with or without these changes: `harness.run()` after Space gave up
  while the toolbar repainted for the playing position. Now a step.

## 2026-11-27 — M24 step 3: every plugin in a process of its own

- `gscore_plugin::remote` (app side) and `serve` (host side), messages in `wire.rs`. The
  app binary serves as the host with `--plugin-host`; `guitarscore-plugin-host` is the same
  as a program of its own (tests). Pipes only, no new `unsafe`.
- The audio thread hands 64-frame blocks over bounded channels and takes them back 8
  blocks later (512 frames, added to the plugin's latency and made up); a late block is
  silence. Offline (WAV export) each block is waited for. Found while testing: the reader
  reused the audio side's returned packets for its answers, so nothing went back to the
  free pool and every block after the 24th was dropped; answers now get new packets.
- A watchdog thread (its first place, the writer, blocked on the full pipe of a hung host)
  stops a host silent for 2 s; a crash, a hang or nonsense bypasses the plugin with the
  reason, and the block offers Restart. Describe and scan run in hosts of their own.
- The in-app plugin thread (`thread.rs`) is gone: nothing used it any more.
- Tests (`test_remote.rs`): sound back at the stated latency, offline, a crash (the test
  plugin's Crash switch aborts its process) and a hang (Hang switch) each noticed and
  bypassed, describe, scan, errors. `cargo test --test x` alone does not rebuild the test
  plugin (an example): run the package's tests.

## 2026-11-27 — M24 step 4: a plugin's own editor in a floating window

Maintainer: plugin editors are needed before testing, and VST3. Dragonfly and LSP both offer a
floating X11 editor of their own, so GuitarScore draws none: the host asks for it and keeps
it alive with the timers and file descriptors the plugin registers (`editor.rs`; host
handlers in `host.rs`). The host process now has a reader, a main and an audio thread
(`serve.rs`). Messages `OpenEditor`, `CloseEditor`, `EditorOpened`, `EditorClosed`,
`State`. The editor's settings come back once a second when they changed, and on closing;
the app writes them into the tone (one undo step) without making the chain again
(`Playback::accept_plugin_state`). The Plugin block has Open/Close editor. Tested: a plugin
without an editor answers why; the rest needs a display (maintainer).
VST3 decided: `vst3` bindings + own host code, its unsafe in the VST3 module.

## 2026-11-28 — M22: the bass strings fitted to the maintainer's bass

The maintainer's bass reference recordings (a five-string bass, DI and clean reamps, outside the
repo) were checked: all five tabs complete and on the click, the low B's passes added,
floor -88 dBFS, no gate, no clipping, tuning within about ±12 cents. The bass preset was
fitted to the 45 single notes (see `docs/milestones/m22-design-guitar-modelling.md`, "The bass fitted"): the old
preset's highs died 5-10 times too fast above 400 Hz; now each band decays within a few
dB/s of the DI's. New knobs: a second pickup and its blend (both on, as the maintainer plays),
and fixed spots (the pick and the pickups stay put as frets shorten the string). Two fixes
for every string: the strike now covers the loop's whole period (it was squeezed into the
delay line's part, which filled in the pick position's nodes), and the stiffness search
reaches far enough for a low B. `render_notes` takes `model=bass`. Known gaps: the low
overtones' balance, picked palm mutes on the bass, the stretch above the 16th overtone.

## 2026-11-28 — A bass track plays the tone chosen for it

A bass track always played its program's built-in tone, whatever tone the song carried
(a rule from when Guitar Pro's sounds came in as the track's own tone; they are mapped to
built-in tones by name now). It also caught the tones picked on the track: a saved or
imported bass tone could be clicked, but the track went on playing its built-in tone, so
the row was never marked current and every bass tone sounded the same in the preview. A
bass now plays the tone its song carries like any other track (`Playback::tone`, the
chain sent to playback, the export and the track panel's current tone); a bass track
without a tone of its own still plays its program's. Tested by picking two saved bass
tones on a bass track: each is marked and plays its own chain.


## 2026-11-28 — The bass refitted to its spectrum, a Bass amp voice, a picked bass tone

The maintainer found the fitted bass thin and artificial. Measured against the DI (third-octave
levels over the lines and single-note tabs): the strings were 4-13 dB short from 80 to
315 Hz and 6-12 dB too hot from 1.6 to 10 kHz (the first fit weighted the decays). Refitted
on the levels with the decays kept: tone 1495 Hz without a peak, low cut 70 Hz, pick 0.134,
pickups 0.077 and 0.299, hardness 0.58, softness 0.64; the lines tab's error per band 5.4 to
2.3 dB. The pick spot no longer matches the measured 0.197: it shapes the spectrum.

New amp voice **Bass** (one stage, no tight cut to speak of, a little push at 90 Hz, gain
0 to 30 dB, its drive mostly taken back at the output). A hardware modeller's bass amp preset
was measured with the sweeps: linear over the DI's whole range (soft and hard notes get the
same gain), clipping from about -20 dBFS peak in; the Bass voice at half gain starts near
-15 dBFS from the strings, which come in about 5 dB hotter than the DI. The maintainer's clean
bass tone is now this amp plus a cab response worked out so that the two together equal the
measured amp and cab: against the real reamps within about 1 dB in every band.

A picked tone fitted to the picked notes and palm mutes of tab 02 (outside the repo, as a
saved tone): hardness 0.97, softness 0.35, pick 0.115, palm mute 0.36, palm bridge 0.31;
error per band ringing 3.2 to 2.5 dB (attacks 3.2 to 1.9), palm mutes 3.6 to 2.1. The
amp editor's snapshot (a fourth voice) waits for the maintainer's look.

## 2026-11-28 — Recorded plucks (commuted synthesis), engine side

The maintainer's verdict on the modelled strings: the pluck sounds like noise exciting a string,
not like a pick or a finger; a real note has a build-up, a metallic pick attack and a
non-metallic decay. Prototype, offline first: a real DI note divided by the string's own
response (measured with a strong click) leaves the pluck that set the real string going;
the model is then struck with it instead of the computed shape and noise. Split in two:
the part the string rings with (below about 1.2 kHz, where the model's overtones sit where
the real ones do) goes into the loop; the rest of the real attack (the pick's own sound,
the transient, 40 ms of build-up before the note) is heard once beside the string. The
maintainer found both a note's own pluck and a pluck carried from the open string to frets 5
and 12 convincing (listening files outside the repo).

Engine: `StringVoice::pluck_recorded(frequency, amplitude, excitation, direct)`. Two fixes
found on the way, which also limited every strike: a strike was cut to one period of the
note at the next retune (now only a computed one is), and a strike starting quietly could
make the voice switch itself off as silent (now never while a strike or a direct part is
still going in). The strike's room is four periods of the lowest pitch (a pluck with its
build-up is about 115 ms). Tested: the whole pluck goes in, the string is one fixed filter
of it, plucks add up, the direct part is heard once and never rings in the string, and a
computed pluck stops it. Not yet in playback: the plucks themselves, chosen per note.

## 2026-11-28 — Recorded plucks in playback

The prototype was found convincing on the bass and the electric, through an amp above all,
and the plucks were approved for shipping. Now in playback
(`docs/milestones/m22-design-guitar-modelling.md`, "Recorded plucks"): three sets made from the recordings by
the `plucks` example, embedded (1.2 MB); a string model's pluck style (recorded fingers,
recorded pick or computed; the bass preset plucks with the fingers, the electric with a
pick, older saved sounds get their kind's style); the Strike tab's choice; picked notes
take the nearest pluck, carried by the pitch ratio, started 40 ms early by a look-ahead.
The sets load with the engine in about 15 ms (polyphase resampling; 0.4-0.6 s with the
first resampler, which made two playback tests' steps fall behind) and are shared by
engines at one rate. Calibrated on the tone tool's reference note so tones keep their
levels. Tested: the sets read back, a note takes the nearest string, fret and strength,
the string is one fixed filter of a pluck, a faster pluck goes in sooner, a recorded
pluck starts before its note in playback, palm mutes and computed tones start on it, old
saved sounds get their kind's style.

## 2026-11-28 — Practice view fills a phone; the grid's stomp box; smoother swipes and playback

- The practice view's score margins shrink for a phone: 32 pt around the page becomes 4 pt,
  the score's side margins 2 staff spaces become 0.75, its top and bottom 8 become 3. Fret
  numbers are set 20 % larger and bold (`LayoutOptions::fret_bold`; bold advances from the
  bundled Noto Sans Bold size their columns, grace notes included).
- Touch scrolling: the practice view's `ScrollArea` no longer drag-scrolls on its own. The
  page already moves a finger's swipe (and glides after it) while a long press selects
  bars; both at once scrolled twice and started before the long press had decided. In the
  browser, playback now asks for the next display frame instead of a fixed 16 ms timer,
  which beat against a 60 Hz refresh and dropped the odd frame.
- The song grid's track rows carry the sound chain's stomp box left of mute and solo (the
  mixer strips and the track panel already had one); the eye moves left of it and the
  column's minimum width grows from 300 to 330 pt.
- Tests: bold fret numbers are drawn bold (`test_layout`), every grid row has its stomp
  box inside the row (`test_song_grid`). Practice, layout and the workspace pass
  `cargo xtask ci`. Snapshots regenerated: the grid's stomp box in every window, and the
  amp's fourth voice from the earlier M22 commit, which had gone stale on 2026-11-24.

## 2026-11-28 — Saving destroys nothing: alphaTab's 226 files open and save unchanged

- Checked the save against alphaTab's test corpus
  (`~/git/github.com/CoderLine/alphaTab/packages/alphatab/test-data`, not committed):
  18 GP3, 23 GP4, 49 GP5, 36 GPX, 50 GP7 and 50 GP8 files. Every one opens and saves as
  GP7 with no song difference (`gscore-cli convert`); the GP7 and GP8 files also match
  their original `score.gpif` element for element (`gscore-cli audit`: 0 new losses, 0
  known losses). The maintainer's `testdata/basic` files round trip in their own formats too.
- Files that could not open before: GP8's empty `<PrimaryChannel />` (two files), GP8's
  `<Name>` between a staff's properties (the whole file failed as a duplicate `Property`
  field), a fractional note string in a damaged GP8 file, GP3's old-format chords (wrong
  length), and a GP5 whose alternate-ending byte was read before the marker instead of
  after the beams (every following header byte shifted; its section and key signature came
  out wrong).
- Kept and written back: a bar's octave sign, placeholder beats, unresolved chord
  references, stem directions, timers, GP7 `MIDISettings`, the pickup-bar flag,
  `PartialCapoStringFlags` in both GP7 (`Flags`) and GP8 (`Bitset`) form, tempo changes at
  their exact in-bar positions (including ones a damaged file points past the last bar),
  the first bar's own tempo, GP8 sync points with their musical position, and GP8's
  `<Assets>`/`<BackingTrack>` and embedded audio file (written back to the path its
  `<Assets>` names; a hostile path is refused).
- GPIF's three-point bend and whammy cannot hold a GP3-5 many-point shape or the GP3-5
  bend kind; both go in `GuitarScoreBend`/`GuitarScoreWhammy` properties, so our own save
  keeps them and Guitar Pro gets the three-point approximation. The three points now use
  the peak nearest the middle as the middle, so a prebend held and released reads back as
  one.
- Rest notes in GP3-5 (a rest stored as a note, alone or beside real notes) are read as
  rests, and a note-less "normal" beat becomes a rest, so neither sounds on the way out.
  Grace beats still fold: stem directions (layout only) no longer block the fold.
- Numbers: `cargo xtask ci` passes; `gscore-cli audit` on GP7 and GP8 shows 0 losses;
  all 226 alphaTab files convert to GP7 without a song difference; `gscore-gp` has 134
  tests, including the new `fidelity_tests`. The tuxguitar and PowerTab formats were not
  added (no local checkout or sample files; a separate format reader is its own task).

## 2026-11-28 — Review of the save fidelity work

- Checked the GP5 measure-header change against files saved in two formats: the corpus's
  GP5/GP7 pairs agree bar for bar, and `testdata/basic/staff.gp5` now matches `staff.gp`
  (its third bar was read with a garbage alternate ending, 252, and the wrong key).
- Fixed: our own bend and whammy shape properties overrode a bend or whammy changed in
  Guitar Pro later (if Guitar Pro keeps properties it does not know); they now carry the
  three values Guitar Pro was given and count only while the file still has them. An
  in-bar tempo change was kept twice (on its beat and verbatim), and the verbatim copy
  won over an edit; only what no beat can take is kept verbatim now. An unknown element
  inside `<Properties>` no longer makes a file unreadable. Tests for all three, and for
  the shape properties themselves (they had none).
- Rechecked after the fixes: `gscore-cli audit` on the corpus's GP7/GP8 files, the maintainer's
  testdata and the band files (165 files): 0 losses; all 243 corpus and testdata files
  convert to GP7 without a song difference.

## 2026-11-28 — M22: the acoustic fitted to the maintainer's recordings

- Recordings `acoustic1` (outside the repo) checked: all eight tabs, pickup and microphone
  sample-aligned, no clipping or gate; pickup floor -73 dBFS; one note missing (01, high E
  fret 5 soft).
- Steel preset loop fitted to the pickup (per-partial decay and inharmonicity, then band
  decay): sustain 20 s, exponent 0.095, brilliance 4.7 s, treble corner 1440 Hz, fretted
  sustain 0.67, second 0.75, detune 0.89, inharmonicity 1e-4; plays recorded picked plucks.
- Pluck sets `steel-pick` (53) and `steel-finger` (6). Pluck file version 2 keeps each set's
  loop top (acoustic 6 kHz; v1 files read as 1.2 kHz); `RecordedPluck::loop_top`,
  `StringVoice::pluck_recorded_onset` takes the pluck. Single notes through the engine:
  every band within about 2 dB of the pickup (were 15-23 dB dark above 2.4 kHz at 1.2 kHz).
- Cab block built-in "Miked acoustic": the body measured as microphone over pickup, a
  table of gains made into a minimum-phase response (`measured_body_response`); the
  pickup through it within about 3 dB of the microphone from 100 Hz to 2.5 kHz.
- Fixed: the `plucks` example's measuring click was silenced by the pluck fade-in, so
  regenerated sets came out near silent; committed sets unaffected.
- Open: chords' highs die 10-20 dB early after 2 s (string coupling); the air-borne pick
  noise above 4 kHz; the maintainer's ear on `preview-acoustic`. Details in
  `docs/milestones/m22-design-guitar-modelling.md`.

## 2026-11-28 — M22: acoustic plucks brighter, strums lifted

- Maintainer: C (recorded plucks + fitted strings + measured body) far better than before;
  single notes good, chords and strums too dull. Measured: carried plucks (frets 1-3) and
  dynamics are not the cause; string coupling is worth 2-3 dB late; the model's strums had
  the real top but 5-7 dB more body. Recorded plucks get a `lift` (high shelf at 2 kHz):
  acoustic +3 dB, strummed notes +9 dB. Dry strums and chords now within about 5 dB of
  the pickup per third octave.
- Open: the air-borne stroke burst (above 5 kHz, 84-96 % of the microphone's energy on
  strums, not in the pickup); listening set `preview-acoustic/v2`.

## 2026-11-28 — M22: the acoustic's stroke air

- Each brush stroke on a steel track whose chain plays "Miked acoustic" brings recorded
  air: what the maintainer's microphone heard of a strum beyond what the pickup explains, above
  1.5 kHz, 16 clips (8 down, 8 up), kept divided by the measured body so the Cab block
  restores it. `StrokeAir` (file "GSAR"), `StringVoice::add_air`, `Chain::hears_air`,
  `SynthEngine::set_chain` tells the strings. Strumming through the engine within about
  3 dB of the microphone per third octave (was 8-16 dB short above 2.5 kHz).
- `PlayedNote::brushed` (wire flag bit 32): only brush strokes count as strums, for the
  air and the strum lift (a pick stroke's direction on a single note set `stroke` too).
- Open: single picked notes have no air (the microphone hears their pick through the air
  too: 30-60 % of its top); hard strums through the measured body without a compressor
  run about 6 dB hot (a track clips above full scale before its pan).

## 2026-11-28 — M22: acoustic single-note air, evened strums, brighter plucks

- Air for single picked notes (24 clips from 01), all air pitch-free, a stroke's air
  scaled by its size; air file now `steel-air.gsar` (kinds down/up/single, open string).
- Strummed notes (brush stroke, or 3+ notes at once without a stroke) take the strong
  plucks by turns, evened to the set's median loudness (`PluckBank::choose_strong`,
  `RecordedPluck::loudness`). The D chord's 7-12 dB excess came from one odd recorded take
  on every stroke; the recording's D was also a D/A.
- `PluckColour` replaces the lift: shelf at 5 kHz (+6, strums +8) and -6 dB at 4.2 kHz.
  Against the microphone, referenced to the mids: within a few dB up to 14 kHz.

## 2026-11-28 — M22: acoustic strumming without rattling takes

- Maintainer: notes and chords great, strumming like paper between the strings, rustling.
  Strums leave out takes whose attack is more than 8 dB brighter than the set's median
  (`RecordedPluck::attack_top`); the stroke air is the recorded residual with its phase,
  only its pitched lines flattened (noise synthesis had made the clicks hiss).
- Listening set `preview-acoustic/v5` (with a no-air variant to tell the two apart).

## 2026-11-28 — M22: the acoustic's built-in tone

- Program 25 (Steel String Guitar, built-in tone "Steel Fingerpicked") now starts on the
  fitted acoustic: the fitted steel strings with recorded picked plucks; Cab "Miked
  acoustic" with its low cut at 60 Hz (the string block's low cut does not act on
  recorded plucks); EQ -3.5 dB at 220 Hz, -2.8 dB at 1020 Hz, +2.5 dB high shelf at
  4 kHz (the maintainer's); Compressor attack 0.05 ms, release 300 ms, mix 0.9, ratio 4,
  input -12 dB. Levelled with `cargo xtask tones normalize --tone` (string level 0.6,
  output +1.4 dB); the other tones' levels untouched (the import writes their newer
  fields as nulls, which read as before).

## 2026-11-28 — TuxGuitar files open; CI's plugin-host lint fixed

- **TuxGuitar 2.x (`.tg`) reading** (`crates/gscore-gp/src/io/tg/`, new; `docs/tuxguitar.md`):
  a `.tg` is a zip with `version.txt` and `content.xml`. The reader checks the version
  (major 2; a newer 2.x minor is read), requires exactly those two entries (TuxGuitar
  rejects extras too), and maps the song, channels, measure headers (time signature,
  tempo with `base`/`dotted`, repeats, alternate endings, section markers and colors,
  triplet feel, line breaks), tracks (name, tuning, capo, color, fret count, solo/mute,
  lyrics) and measures/beats/notes with their effects (ties, dead notes, slides, hammers,
  ghost notes, accents, palm mute, staccato, let ring, vibrato, fade-in, bends, whammy,
  harmonics, grace notes, trills, tremolo picking, tapping/slapping/popping, chords,
  strokes) into the Guitar Pro song model. It is read only: Save writes GP7. Of TuxGuitar's
  18 sample files, the 12 valid ones convert to GP7 with no song difference and the 6
  intentionally invalid ones are refused with an actionable error.
- Trill speed has no Guitar Pro 7 field; it is now kept in a `GuitarScoreTrill` property, so
  a TuxGuitar or GP3-5 trill keeps its speed through a GP7 save (and the GP7 round trip is
  unchanged).
- PowerTab (`.ptb`) is recognized (`ptab-4` header) and reported as not supported yet; the
  user is told to save it as `.tg` from TuxGuitar. A PowerTab reader needs its own binary
  layout work and tests, and no sample files were available here.
- Integration: `FileFormat::Tg` in `gscore-io` (detection from the zip entry names or the
  raw `<TuxGuitarFile>` XML), `Song::read_tg`, the CLI's help and the app's open dialog
  (`.tg`); `convert` from `.tg` to `.gp`, `dump`, `info`, `midi` and the app's open/save
  path all work through the same model.
- Tests: `io/tg/tests.rs` (synthetic `.tg` archives: song text, channels, headers, tunings,
  lyrics, chords, every mapped effect, percussion, raw XML, bad versions, extra entries,
  wrong root and garbage), plus `gscore-io` tests for detection/import and PowerTab's
  message. `cargo xtask ci` passes.
- **CI:** the `unused_crate_dependencies` lint failed on the thin
  `guitarscore-plugin-host` binary (it sees the package's dependencies and dev-dependencies
  but uses only `gscore_plugin`). It now names them as used (`use clack_host as _;` etc.),
  the same remedy as the test-plugin commit.

## 2026-11-28 — Edit fixes: the cursor's rest bar, multiple-bar delete and paste, ties into a new bar

- **An empty bar the cursor is in is no longer folded into a multi-bar rest.** `LayoutOptions`
  gained `editing_measure` (the app passes the cursor's empty bar; printing and the CLI pass
  `None`); `rests::rest_runs` splits a run there, so a new empty bar created by the arrows is
  visible and editable. It joins a run again once the cursor leaves it and it is still empty.
  Only an empty cursor bar is passed, so moving through bars with notes does not invalidate
  the layout (measure layouts stay cached; `for_measures` drops the field).
- **Ctrl+Delete deletes every selected bar.** The action used only the cursor's bar; it now
  deletes the bars a measure selection (or the bars a beat selection spans) covers, in every
  track, as one undo step, leaving at least one bar.
- **Pasting several copied bars at the end grows the song.** The beat clipboard's paste used
  to refuse when the copy needed bars past the end; it now inserts them. A two-bar beat copy
  pasted at the last bar adds the missing bar instead of "insert measures first".
- **Pasting several bars into empty bars no longer doubles a bar.** With no selection the
  paste appended the copied beats after the empty bar's rest, leaving 8/4 of music in a 4/4
  bar; a multi-bar copy now replaces the target bars. (One bar's beats still go in after the
  cursor, as Guitar Pro does.)
- **Time signatures and tempo travel with copied bars.** A beat copy of several bars now
  carries each bar's effective time signature and tempo (also one inherited from an earlier
  bar, not only a change written on that bar); a new `set_time_signature_here` command sets
  exactly the pasted bar, so the signature does not run on into the bar after the paste. The
  measure paste uses the same exact command. Tempo changes are written only where the pasted
  tempo differs from the bar's current one.
- **Ties work from an empty new bar.** The tie tile was disabled when the cursor's beat had no
  note; `Song::note_tie_state` now allows a tie when the previous beat plays that string, and
  `set_note_tie` creates the note from the previous note's fret and ties it. `set_beat_tie`
  does the same for every note of the previous chord, so both "Tie" and "Tie beat" extend the
  previous bar's notes; undo removes the created notes (`Change::batch`).
- **A new notice is not expired at once.** A notice set during a frame's event handling had
  not updated `notice_since` yet, so the notice bar could clear it the same frame (the
  reported flicker); it now starts its lifetime when first drawn.
- Tests: `test_rests::the_cursor_bar_is_not_folded_into_a_multi_bar_rest`,
  `test_selection::{deleting_a_bar_selection_removes_every_selected_bar,
  a_bar_selection_covering_the_song_leaves_one_bar,
  pasting_several_bars_into_empty_bars_keeps_one_bars_worth,
  pasting_bars_with_an_inherited_signature_and_tempo_brings_them_along,
  pasting_a_bar_with_an_inherited_tempo_brings_it_along}`,
  model tie tests in `header_tests` (note and chord ties into an empty bar, exact time
  signature), and app tests that click Tie and Tie beat in an empty bar. `cargo xtask ci`
  passes; the `mixer_selected_track` snapshot was regenerated for the cursor's rest bar being
  visible.

## 2026-11-29 — CI's gscore-plugin lib-test lint fixed

- `cargo clippy --workspace --all-targets -D warnings` failed on main with
  `unused_crate_dependencies` for `clack_plugin` in `gscore-plugin (lib test)`. The pinned
  1.99.1 checks dev dependencies on the lib test target; `clack-plugin` is only used by
  `examples/test_plugin.rs`. The bin target got the same workaround in the TuxGuitar commit;
  `src/lib.rs` now has `#[cfg(test)] use clack_plugin as _;`.
- A local Rust 1.100 build does not fire the lint there (behavior changed after 1.99.1), so
  the failure only shows in CI. The `use ... as _;` form was verified in a scratch crate not
  to introduce an `unused_imports` warning.

## 2026-11-29 — Mix balance: built-in tones, dynamics and drum bus levelled for 0 dB

- Maintainer: with every track at 0 dB, gain guitars were far too loud, the drums too quiet, the
  whole mix too quiet, and the bass's mf/f steps too big. New `cargo xtask tones mix
  SONG...`: renders each track alone as a fresh machine plays it (built-in tones, drum
  parts, room, buses; every track at 0 dB), then the whole mix, and prints the integrated
  loudness (ITU-R BS.1770, LUFS) and peak. On the maintainer's band songs before: distorted
  guitars -20 to -21 LUFS, bass -24 to -26, drums -28 to -38 (peaking at -9 dBFS), mix
  -19 to -22.
- The built-in electric and bass tones were still the maintainer's old saved presets' string
  sounds (only their pluck fell back to the recordings; the basses had no pickup and a
  4.1 kHz tone). They now play the fitted kind sounds (recorded plucks); Clean Single Coil
  keeps a single coil (middle), Warm Jazz a neck humbucker, Muted Overdriven Guitar its
  short dark sustain, the Pick bass the recorded bass pick set. Their links to the saved
  presets are gone, so `tones update` no longer copies the old presets back. Nylon stays
  computed (no recorded nylon plucks). Every bass tone starts with a compressor (ratio 4,
  input +12 dB, slowest attack, 150 ms release).
- `tones normalize` measures a reference phrase per kind (four bars at forte: power
  chords, an open chord, single notes; a root line for a bass) through the engine with the
  recorded plucks and the tone's chain, and sets the output knob for -20 LUFS (was one
  synthetic note at -24 dBFS RMS, which made the gain tones about 6 dB louder than the
  clean ones in songs).
- Recorded plucks: a take's level follows its measured loudness on one velocity curve per
  set (the set's medium takes at their strength, scaled by the velocity), not its label.
  The labels lied: the electric's hard takes were 4 dB softer than its medium ones (f
  under mf), the acoustic and the bass jumped up to 10 dB between neighbouring dynamics.
  Now each dynamic is about 1.5-2 dB above the one below on every string (test
  `every_dynamic_is_a_little_louder_than_the_one_below`); evening out is held within
  12 dB of the label scaling.
- Drum bus default: a compressor (ratio 4, input +14 dB, slowest attack, 120 ms release)
  and +3 dB output, so a kit sits a little above the string tones. Audio export now runs
  the drum bus on a kit without a tone of its own, as playback always did.
- After, whole songs: guitars -19.7 to -22 LUFS whatever their gain, bass -20, drums
  about -18 to -20, mix -12 to -14. Snapshots regenerated (drum strip's stomp box shows
  the compressor; the strings window of Clean Single Coil shows its pickup).
- Next (maintainer): an opto-style compressor (LA-3A kind) for bass and drum glue, and an
  SSL-style bus compressor on the master, so the mix can be loud without the safety
  limiter.

## 2026-11-29 — Compressor types: OC-3 (opto) and GB-4 (bus)

- The compressor block has a type: CA-76 (the FET, as before; a setting saved before
  types existed loads as one), OC-3 (an optical leveller after the LA-3A family: Peak
  Reduction, Gain, Compress/Limit; about 10 ms attack and a two-stage release, half back
  in 60 ms, the rest over a second or more, longer after a long squeeze; a trace of
  color) and GB-4 (a console bus compressor after the G Master Buss family: threshold,
  ratio 2/4/10, attack 0.1-30 ms and release 0.1-1.2 s in steps or Auto, make-up; clean).
  Mix works on every type. The type is a column of its own in front of the knobs, in
  every chain, the compressor bus and the master; the box shows it ("GB-4 · 2").
- Settings: `comp_model`, `comp_limit`, `comp_threshold_db`, `bus_ratio`, `bus_attack`,
  `bus_release` on a block. Sound wire format GSS2 (the compressor's new knobs).
- Defaults: the drum bus is a GB-4 (4:1, threshold -24 dBFS, 10 ms, Auto, +3 dB make-up,
  +3 dB output; kits measure -18.3 to -21 LUFS in the maintainer's songs, was -19.5 to -22
  with the CA-76). The master has a GB-4 at 2:1, threshold -14 dBFS, 30 ms, Auto, +2 dB
  (was empty). Round Acoustic, Clean Finger, Smooth Fretless, Driven and Deep Round run an
  OC-3 (Peak Reduction +10 dB) instead of the CA-76, levelled again to -20 LUFS; Pick,
  Slap and Bright Slap keep the CA-76. Whole mixes: -11.3 to -13.4 LUFS.
- `tones mix --drums-only`: only the drum tracks alone and the whole mix (3 minutes for
  three songs instead of 10).
- Found: the eight built-in bass tones are one and the same sound (the same strings, no
  amp on Driven, no slap or fretless character); they differ only by their compressor
  now. Voicing them is open.

## 2026-11-29 — Each bass tone its own sound

- The eight built-in basses were one placeholder under eight names. Each now has its own
  strings and chain, after its description: Round Acoustic (no magnetic pickup, short
  woody sustain, the acoustic body, boxiness cut), Clean Finger (the fitted bass, opto,
  boom eased, attack lifted), Pick (the recorded pick takes on the bridge pickup, CA-76,
  clank and top), Smooth Fretless (neck pickup, fretted notes ring nearly as long as open
  ones, singing highs, a mid "mwah", light chorus), Slap and Bright Slap (the computed
  strike, hard with its click, near the neck; scooped EQ then a CA-76 at 12:1; the bright
  one on the bridge pickup with less low end), Driven (opto into the Bass amp pushed,
  upper-mid grind, high cut), Deep Round (neck pickup, fast-dying highs as flatwounds,
  low shelf, high cut). Levelled again to -20 LUFS on the reference phrase.
- A recorded pluck brings its own output filters: the strings' tone, resonance and low
  cut only shape the computed strike, so the recorded tones take their top end from the
  chain's EQ.
- Test `no_two_built_in_tones_sound_the_same`. New `tones render --out DIR [--tone NAME]
  [--kind KIND]`: built-in tones playing the reference phrase into WAV files, to listen
  side by side.
- Flaky `an_entered_fret_is_heard_and_undo_is_not` (and two tests like it): the first
  note starts the SoundFont loading, whose progress bar repaints until it is done; under
  CI load that outlasted `Harness::run`'s 64 frames. That keystroke now runs one frame and
  the tests' own wait for the loading does the rest.

## 2026-11-29 — Multi-bar rests stay whole under the cursor

- An empty bar under the cursor used to step out of its multi-bar rest, wherever the
  cursor went: while playing (the cursor follows the playback) the rest split bar by bar
  as it passed, and a click into a rest cut it at a place hard to explain. Now only a bar
  just added (the bar count grew and the cursor is on an empty bar) stays out of a rest,
  until the cursor leaves it; while playing and in the practice view no bar does. A bar
  in a rest is a slice of it, so the cursor and playback still cross it bar by bar.
  Tests: `only_a_bar_just_added_is_kept_out_of_a_rest_and_only_while_editing`,
  `only_a_bar_just_added_steps_out_of_a_multi_bar_rest`; snapshot `mixer_selected_track`
  (the rest the cursor sits in stays whole).

## 2026-11-29 — Built-in chains for SoundFont tracks

- With the guitars, bass and drums levelled (and the master's GB-4), the tracks the
  SoundFont plays were hard to hear: a vocal line ("Voice Oohs") measured as loud as one
  distorted guitar, and is masked at that level in the same range; in the maintainer's songs
  the vocals came out at -22 to -25 LUFS beside guitars at -20.
- A SoundFont track (not a drum kit) without a tone of its own now runs its program's
  built-in chain (`default_soundfont_chain`): an OC-3 that evens out its written dynamics,
  and a level by what the program plays (`SoundFontFamily`): voices (52-54, 85) Peak
  Reduction +8, output +4; brass, reeds, pipes and synth leads +6 / -1; keys and organs
  +4 / 0; strings, ensembles, pads and synth effects +4 / -3; the rest +4 / 0. Playback,
  audio export and the chain window all use it.
- Measured with every track at 0 dB (`tones mix`): vocals -12.6 to -14.7 LUFS against
  guitars about -18 (4-5 dB over them), a melodic line 1.5 dB over, piano and pads with
  the band; whole mixes -11 to -12.7 LUFS.
- Tests `a_soundfont_voice_carries_over_the_band_and_pads_sit_under_it`,
  `an_export_runs_a_soundfont_tracks_built_in_chain_as_playback_does`; the chain window
  tests take the OC-3 out first or expect it; snapshot `sound_chain_eq` shows it.

## 2026-11-29 — Acoustic: no pick noise on single notes, no 4 kHz shelf

- On a fingerpicked acoustic song at mp and p: a rattling "shh shh" and
  very loud harmonics. Measured on the track rendered alone: the single notes' recorded
  pick-noise clips (`air.rs`'s single-note residuals) were most of the band above 4 kHz
  (without them it fell 12 dB); partials 13-16 (4.3-5.6 kHz) stood 8-9 dB over the ones
  below and rang about 5 s, two of them beating (a B-string F every 1.2 s).
- A single note no longer plays a pick-noise clip (a strum keeps its stroke's);
  "Steel Fingerpicked" (program 25) has no +2.5 dB shelf at 4 kHz any more, levelled again
  (output +4.7 dB). The maintainer chose this from a listening set (variant F). The maintainer's
  "air" means the strings' natural overtones, which are kept.
- Tone tool: `tones render --notes STRING:FRET,... --dynamic D` plays single notes,
  `tones mix --track N --out DIR` renders one track of a song and writes the WAVs.

## 2026-11-29 — Acoustic: pinches are no strums, quieter harmonics

- The previous fix missed the maintainer's ear: the song opens with three-note pinches,
  and three notes struck together counted as a strum, which plays the stroke's recorded
  pick-noise clip and the strum lift: a "shh" on every pinch (5-12 kHz 20 dB up). Without
  a written brush stroke a strum now needs four notes (`STRUM_NOTES`); written brush
  strokes and full chords keep their pick noise.
- Natural harmonics play the computed strike (no recorded takes): they were struck as
  hard as a plucked note with the pick's full click, within 9 dB of the loudest chords and
  their top only 6 dB under their body. A harmonic's strike is now -9 dB with a quarter of
  the click (`HARMONIC_LEVEL`, `HARMONIC_CLICK`).
- The first fix had been checked on a passage at 120-160 s; the maintainer listened from the
  start. Intro before and after: `preview-acoustic/truecolors/intro-*.wav`.
- Tone tool: `tones mix --machine` renders with this machine's settings (sounds, tones,
  buses, master chain).

## 2026-11-29 — Acoustic tones louder

- The acoustic in that song far too quiet. Measured -25 to -27 LUFS against
  guitars at -18 to -20 in the maintainer's songs: the reference phrase is chords at forte, a
  fingerpicked part at mp is 5-7 dB softer, and the tone's compressor (input -12 dB)
  hardly touched it.
- Steel Fingerpicked's compressor input is +12 dB (soft and hard playing come out more
  even), and `tones normalize` levels acoustic tones (steel, nylon) 3.5 dB above the target
  (`ACOUSTIC_TARGET_LIFT_DB`). Steel Fingerpicked output +3.0 dB, Nylon Classical -2.1 dB.
  That acoustic now measures -19.2 LUFS at 0 dB.

## 2026-11-29 — Acoustic: the second vibration's highs fade sooner (open issue left)

- A rattling resonance as acoustic notes ring out. Rendered long notes with
  the computed strike showed each partial above the 4th dipping and swelling by 8-17 dB:
  the string's second vibration (share 0.75 on the steel strings) has its own decay, so
  its loss filter delays each partial a little differently and the two beat; on the
  acoustic's long, bright top that lasted the whole note. Electric (second 0.05) and bass
  (dark top) showed nothing audible.
- On strings heard at the bridge (no magnetic pickup: steel, nylon) the second
  vibration's highs now decay at 0.15 of the first's (was 0.6, kept for the others):
  rendered, every partial decays smoothly. The maintainer heard it a bit better.
- Open: on two natural harmonics let ring (bars 11-12 of that song) the maintainer still hears
  a high rattle. Tried without effect to the ear: string detune off, half inharmonicity,
  top dying faster, a softer and darker harmonic (the harmonic's partials 6-8 down from
  -12 to -30 dB, measured). Left for later at the maintainer's word.
- `tones render --notes` plays each note for a whole bar, so it rings out.

## 2026-11-29 — Plugins: settings and folders, the entry always listed, editors one click away, tones cleaned up, export offset

- Settings › Audio I/O has one "Plugins (CLAP, VST3)" switch and a list of plugin folders
  (Add folder… with the system dialog, Remove). `Settings::plugin_folders` (serde default;
  the old `plugins` key still loads) is searched before the standard folders, and a change
  looks again. Tests: `plugin_folders_round_trip_and_are_cleaned`,
  `the_users_folders_come_before_the_standard_ones`.
- "Plugin" is always in the add-block menu of a track's board and of the track panel's
  "+ Add a block", greyed while plugins are off or nothing is installed, the tooltip
  saying which and naming every folder searched (`PluginOffer`). The existing snapshot is
  unchanged.
- The plugin's editor opens in one click from the board's block menu (or "Bring editor to
  front" when open) and from a floating-window button on the track panel's block row;
  opening an open editor calls `gui.show` again, which raises it.
- Saved tones: a right-click on a saved row in the tone table offers delete (confirmed);
  Settings › Audio I/O lists them with Rename… and Delete. A renamed tone follows in the
  tracks' basis and remembered choice. Tests:
  `a_saved_tone_is_deleted_from_the_tone_table_after_confirming`,
  `a_saved_tone_can_be_renamed_in_the_settings`.
- WAV export starts with the song again: the frames the mix is held back (the largest
  track chain's plugin latency, plus the master chain's) are dropped at the front and
  rendered at the end instead. Test `a_late_plugin_does_not_shift_the_rendered_song` (a
  300-frame late stand-in). The playing cursor still runs ahead of the compensation (maintainer
  decision), and bus/drum-part plugins are not in the offset.
- Still open from the handover: VST3 (P3), a plugin as a track's instrument (P4), scaling
  and release-package checks (P6), the mixer stomp box's editor entry (P5 remainder).

## 2026-11-29 — Plugins list, saved tones where they belong, file dialogs, silent tests

- Settings › Audio I/O gained "Found plugins…": a window with every plugin found in a
  table (eye to hide/show it in the chooser, name, maker, version, kind, where and id),
  "Rescan folders", and a link to the folder list. `Settings::hidden_plugins` keeps the
  hidden ones as `library#id`; the chooser and the add-block menu leave them out, a block
  already holding one keeps playing. The plugin scan now lists instruments as well as
  effects (the chooser filters effects). Test:
  `the_found_plugins_window_opens_from_the_settings`.
- Saved tones left Settings: rename and delete now live in the Sound chain window's Tone
  menu (pencil and trash can per saved tone, both confirmed), and every saved row in the
  track panel's tone table has a trash can too. Tests:
  `a_saved_tone_can_be_renamed_in_the_sound_chain_menu`,
  `a_saved_tone_is_deleted_from_the_sound_chain_menu_after_confirming`.
- File and folder dialogs start in the folder the last one ended in
  (`Settings::last_dialog_dir`, per session and across runs; a folder that is gone is
  ignored), and only one dialog can be open: a second request leaves the first one up.
  While a dialog is open the app takes no keys and a sheet over it takes clicks, so
  nothing behind it changes. Tests: `a_dialog_remembers_where_the_last_one_ended`,
  `only_one_dialog_is_open_at_a_time`.
- Test runs no longer play through the speakers. The internal synthesizer and the tuner
  detect a test binary (its path under `target/.../deps` or `.../build/.../out`) and write
  silence to the device *after* rendering the whole callback: the engine, clock, meters,
  timing and every assertion work as before, only the samples are dropped. Test:
  `tests::a_cargo_test_binary_is_silent`.

## 2026-11-29 — Plugins: sound through an open editor, repeated stops; dialogs and silent tests

- Opening a plugin's editor during playback silenced the track: the host's main thread
  fetched blocks from the app and handed them to the audio thread, so whatever kept it
  busy in the editor also starved the sound. The host's reader now hands `Process` and
  `Reset` straight to the audio thread; only starting, describing, scanning and the
  editor itself go through the main thread. The app's `RemoteEffect` also returns a block
  packet to the free pool when its audio side is not taking it, instead of dropping it
  (the pool shrank with every stop/stall and the plugin fell silent after a few).
  Regression test: `sound_comes_back_after_repeated_resets` (test plugin).
- File and folder dialogs start where the last one ended (`Settings::last_dialog_dir`,
  kept across runs; a folder that is gone is ignored), and only one dialog is open at a
  time. While it is open the app ignores keys and a full-size sheet takes clicks behind
  it. Tests: `a_dialog_remembers_where_the_last_one_ended`,
  `only_one_dialog_is_open_at_a_time`.
- Test runs are silent: the internal synthesizer and the tuner notice a test binary
  (`target/.../deps` or `.../build/.../out`) and write silence to the device after
  rendering the whole callback. The engine, clock, meters, timing and the tests' checks
  are unchanged; MIDI output tests still send their bytes. Test:
  `tests::a_cargo_test_binary_is_silent`.
- The app-side pipeline also resynchronizes: a block more than the pipeline ahead means the
  expected ones were lost, and waiting for them would keep playback behind for good (each
  block of silence advances the expectation by exactly one block, the same rate the host
  sends). It jumps to the block that is current; `seq_turn` is unit-tested.

## 2026-11-29 (plugins, session 4): the maintainer's approved UX list

- Shortcuts window: the table spans the window (header cells set the column widths).
- Sound chain: a track played by modelled strings gets a taller knob area (320, every
  Variants row of a bass shows); the knob area asks for its full height at once.
- Strings: with recorded plucks the strike knobs (pick position, spots, hardness,
  roundness, pick noise, attack pitch) and the output's low cut, tone and resonance are
  greyed in their own row with a note; palm mute, palm bridge, bridge and level stay.
- File dialogs: a note on the lock sheet says a dialog is open; every dialog has the app
  window as its rfd parent (portal + xdg-foreign on Wayland), so the desktop keeps it in
  front. Plugin editors become the app window's transient (CLAP `gui.set_transient`) when
  the app has an X11 window or an HWND; a second unsafe block in
  `gscore-plugin/src/editor.rs` (xtask allows the file). Native Wayland: no id, editors
  float as before.
- Plugin blocks: a Mix knob (default 1). Below 1 the chain blends the plugin with a dry
  copy delayed by the plugin's latency (ring of 8192 + 256 frames made with the chain).
- Saved tones: rename and delete beside the save buttons show for the saved tone the
  track plays or was dialed in from, not only one chosen in the window.
- Found plugins: the side panels' table style, folding groups by CLAP features.
- Open: VST3 (P3) not started; P4, P6, mixer stomp box editor, plugins on drum parts,
  buses and the master.

## 2026-11-29: automatic song loudness (plugins-settings, session 5)

- Settings › Audio I/O "Even out song loudness" (on by default, desktop only): each open
  song's integrated loudness (BS.1770, the tone tool's meter moved to
  `gscore-audio/src/loudness.rs` as a streaming `LoudnessMeter`, `measure_loudness`) is
  measured in a background thread when its tab is first shown and 1.5 s after the last
  edit or tone change. Mix rendered without the master chain, all tracks sounding, master
  volume at unity. Gain = -14 LUFS − measured, clamped to ±12 dB, applied in the mixer
  before the master chain, gliding (0.4 s). WAV export and stems use it. Until measured,
  the last gain plays. Test binaries skip measuring unless a test asks.
- `cargo xtask tones mix --mix-only` (new flag) also prints the mix as levelled:
  The acoustic song (own volumes) -22.1 → -13.3 LUFS (+10.0 dB); three band songs
  -16.7 → -13.8, -15.0 → -13.0 and -13.0 → -13.2. A full-song render takes ~20 s in release.
- Open: items 2-4 of the maintainer's 2026-11-29 list (plugin editors on top on Wayland,
  plugin chooser as a table, sortable/filterable Found plugins table).

## 2026-11-29 — A live spectrum behind the compressor

- The mixer now has an analysis path: `SpectrumAnalyzer` (`gscore-audio/src/spectrum.rs`)
  takes the signal of the one track the interface asks for, a Hann-windowed 2048-point FFT
  every 1024 samples (~47 graphs a second at 48 kHz), and gathers it into 64 log-spaced
  bands (20 Hz to 20 kHz, or the Nyquist frequency) in dBFS. The bands are published in
  atomics through `Meters`, like the levels, so the audio callback never waits for the
  interface; a new track or `None` clears the picture at once. `Meters::moving` includes
  the spectrum, so the window keeps redrawing while it moves.
- The Sound chain's compressor editor draws it above the knobs (20 Hz to 20 kHz, 0 to
  -100 dBFS, frequency and level grid) and says "Play to see the track's frequencies" while
  nothing plays. The graph shows the track after its chain; only the track chain's
  compressor has it for now (the compressor bus, master and EQ can follow the same path
  later). Snapshot `sound_chain_compressor` updated; a track-panel test checks the graph is
  there for the compressor and not for the source's editor. `cargo test -p gscore-audio
  --lib` covers the FFT (a 1.125 kHz sine lands in its band at -6 dBFS), the fall to the
  floor, hostile samples, and the mixer analysing only the asked-for track.

## 2026-11-29 — A Spectrum block in the sound chain

- **A new Spectrum block** (`BlockChoice::Spectrum`, `BlockKind::Spectrum`): a display that
  passes the sound unchanged, so it can sit anywhere in a chain. Its editor shows the same
  live spectrum as the compressor's, but of the signal **reaching that place**, not the
  chain's output: the blocks before it shape the picture, those after it do not.
- **The capture path:** `Chain` can probe a place (`set_probe`; two preallocated buffers of
  256 frames, only allocated when the chain has a Spectrum block). `process_in_place`
  copies the signal just before the probed block, without allocating; `Meters` now carries
  the asked-for track, drum part and place, and the mixer sets the probe on the right
  chain and feeds `SpectrumAnalyzer` from it. A compressor's graph still asks for no place
  and shows the chain's output (changed later the same day: every graph probes its own
  place, see the entry below); a drum part's compressor now shows that part's output.
- The add menu gets a Spectrum entry (its symbol is the bars in `block_symbols`) and the
  block's box says "Spec / live". Tests: the probe is the input at its place and the block
  changes nothing (`gscore-guitar`), an EQ after a Spectrum block is not in its graph
  (`gscore-audio`), the block crosses the sound wire, and the app adds it and draws the
  graph. Snapshots `block_symbols` and `sound_chain_add_menu` updated.
- Still open: the **master** chain and the buses have no analyzer path (a Spectrum block on
  the master passes sound but has no graph), and the browser build has no meters, so the
  graph stays empty there.

## 2026-11-29 — The EQ's live spectrum, and every graph at its own place

- **The EQ draws the live spectrum behind its curve** (`eq_editor::draw_spectrum`): one bar
  per band and their outline on the analyser's own 0 to -100 dBFS scale, under the grid and
  the response, so what the bands act on is seen while they act. The editor reads the same
  `Meters::spectrum` as the compressor and the Spectrum block; it has an accessible "Live
  spectrum" node, and `the_eq_shows_the_live_spectrum_behind_its_curve` checks it.
- **Every graph now shows the input at its own place in the chain.** The Sound chain window
  asks the mixer to probe the selected graph block's place for the compressor too (it used
  to show the chain's output, so blocks after it coloured its picture). The EQ and the
  Spectrum block already did this. The probe is captured before the block, never after it.
- **Two routing bugs behind the phantom signals:**
  - A mono source (the modelled strings) filled only the left side of the mixer's shared
    work buffer, so a **silent modelled track** fed the **previous (stereo) strip's right
    channel** into its input meter and its live spectrum: a steady picture on a track with
    no notes. Both sides are now the same for a mono source
    (`a_silent_modelled_track_does_not_show_another_strips_right_channel`).
  - A track that leaves the sequence (muted, or not soloed while another is) has no strip
    any more, so nothing could feed its graph and the last picture stayed. When the
    asked-for track fed no strip this block, the analyser is now cleared at once
    (`a_track_that_leaves_the_sequence_goes_dark_in_the_spectrum`). A probe place that a
    run does not reach feeds silence instead of the chain's output (the wrong point), and
    a probed **plugin** place is captured before the plugin from the whole buffer
    (`Chain::process_in_place`).
- Tests: `cargo test -p gscore-audio --lib`, `cargo test -p gscore-guitar --test
  test_chain`, the sound-chain app tests. Still open: the master chain and the buses have
  no analyser path, and the browser build has no meters.
## 2026-11-29 — VST3 hosting (M24 step 6)

- **The VST 3 SDK license was checked again** (2026-11-29): MIT since 3.8 (2025-10-20). The
  step held; nothing from the SDK is in the repository.
- **`gscore-plugin` hosts VST3**: the CLAP code moved to `src/clap/`; `library.rs`,
  `effect.rs` and `editor.rs` choose the format, so the host process, the wire and the app
  still speak only of plugins. `PluginInfo` now says its format (wire and Found plugins
  table); `PluginInfo::id` for VST3 is the class id in hex, and keys stay
  `library#id`, so old CLAP settings and hidden lists are unchanged.
- **Scanning**: `.vst3` bundles in the user's and the standard folders (`~/.vst3`,
  `/usr/lib/vst3`, `/usr/local/lib/vst3`, the Windows/macOS ones), the bundle's binary per
  OS, `ModuleEntry`/`ModuleExit` or `InitDll`/`ExitDll`, `GetPluginFactory`, and the
  "Audio Module Class" classes with their sub-categories as the feature words.
- **Effects**: IComponent + IAudioProcessor + IEditController (separate controllers
  connected and given the component state), main bus active with stereo or mono, silent
  buffers for side chains, `setupProcessing` at 64-frame blocks, in-place processing,
  latency after activation, `kOffline` for exports. Parameters are normalized 0–1 with the
  plugin's value texts, delivered as `IParameterChanges` (plus the output changes object
  DPF requires). State is component + controller, tagged `GV3\0`.
- **Host objects**: host application with `IMessage`/`IAttributeList` (DPF editors need
  them), component handler 1 + 2, plug frame, and Linux `IRunLoop` for the editor's fds and
  timers.
- **Editor**: a top-level X11 window created by the host process (`x11rb`), embedded
  `IPlugView`, `IPlugFrame::resizeView`, EWMH "above", `WM_TRANSIENT_FOR` the app's window
  when it has an X11 id, closed through `WM_DELETE_WINDOW`; it runs from the host's 10 ms
  tick. Windows/macOS editors are not built yet (the egui parameter view is the fallback).
- **Test plugin**: `examples/test_vst3.rs`, a single-component gain with one parameter,
  settings, 64 frames of latency and no editor, bundled in a temp `.vst3` by the tests.
  New tests cover scanning, the host process, parameter changes, state (and that a CLAP
  blob is refused), offline rendering and the missing platform binary.
- **By hand**: `gscore-cli plugins --check` ran all 4 Dragonfly VST3 reverbs and all 198
  LSP VST3 effects without a failure. Two crashes found on the way: LSP read the side-chain
  buses it reported even though they were deactivated (all buses now get silent buffers),
  and DPF asserted on a null `outputParameterChanges` (now a real object). The gated editor
  test opened Dragonfly Hall's editor in the host's X11 window and closed it.
- Found plugins table: a **Format** column (snapshot `plugin_list_table` updated).
- Open: Windows/macOS editors, VST3 instruments (with P4), a live restart when a plugin
  changes its latency, a blocklist for bundles that crash while scanned, and the maintainer's
  ear on a song through KVR VST3 effects.

## 2026-11-29 — The app and the CLI host plugins themselves

- The plugin list came up empty with "the plugin did not answer in time" and old CLAP
  errors for `.vst3` bundles: the app had found a `guitarscore-plugin-host` binary from an
  earlier build (the VST3 wire added a plugin-format field), and the old host answered in a
  layout the new app could not read. A stale dedicated host is invisible until the wire
  changes, so the app now **always starts itself** with `--plugin-host`; `gscore-cli`
  handles the flag too and does the same. Only `GSCORE_PLUGIN_HOST` (tests, a deliberate
  choice) or a non-app program uses the dedicated binary. No more silent mismatch.
- Rebuilt the host in the checkout for the session; the listing works again.
## 2026-11-29 — A blocklist for plugin libraries that crash while scanned

- A library that crashes or stops answering while a host scans it is no longer opened at
  every scan: `remote::scan` tells that apart from an ordinary open failure
  (`PluginError::Crashed`), and the app keeps the path in
  `Settings::blocked_plugin_libraries` (one list for CLAP and VST3, `MAX_BLOCKED_PLUGINS`
  512). A plain "cannot open" stays a problem that is retried.
- `Plugins` takes the blocked list from the settings, leaves those libraries out of the
  scan, and reports a new crash once (`take_newly_blocked`) so the app writes it and starts
  the next scan without it. The Found plugins window has a "Blocked after crashing while
  scanning" section with an **Allow** button; the effect chooser says how many are blocked
  when nothing usable is left.
- Tests: `examples/test_crash_plugin.rs` (a CLAP library whose descriptor ends the
  process) proves `remote::scan` reports `Crashed`; `a_crashed_library_is_blocked_once...`,
  `a_scan_crash_reaches_the_blocklist_once`, `the_blocklist_change_looks_for_plugins_again`,
  the settings round trip and cleaning, and the window's blocked row with its Allow button.
- Open: a plugin that crashes while *playing* is still only bypassed for that run (Restart
  remakes it); the blocklist is about scanning.

## 2026-11-29 — The plugin's own value texts in the parameter view

- The parameter view shows what the plugin calls a value ("250 Hz", "-6.0 dB", "1.00x")
  instead of the bare number, for CLAP and VST3 alike. The describe answer now carries one
  text per parameter (`FromHost::Described` and the host's `describe`), and the slider uses
  it through egui's custom formatter.
- The text belongs to the value the plugin was described at (the block's saved settings).
  While a slider is moved it shows the number, and it comes back when the value returns to
  the described one or the view is described again. Test:
  `a_slider_shows_the_plugins_text_until_it_is_moved`; the host-side test checks the test
  plugin's "1.50x".
- Still open: a text for a value picked while dragging would need a round trip to the
  plugin (the block saves it with the next describe); not worth a host start per step.

## 2026-11-29 — Plugin blocks on the master and on drum parts

- A plugin now plays in the master chain and in each drum part's chain, not only on a
  track. `Owner` (the key of a plugin's control, parameters and editor) is an enum:
  `Track`, `DrumPart`, `Bus`, `Master`, so a slider or an editor reaches the right playing
  instance; `ChainOwner` maps a chain's place to its maintainer when the chain is prepared.
- The master window offers Plugin on its board, shows the same parameter view and editor,
  keeps the state with the song's master chain (one undo step), restarts a stopped plugin,
  and the export renders master plugins offline (the master's latency is already added to
  the held-back frames). A drum part's board offers Plugin too; its state is saved in the
  song's part chain and Restart rebuilds that part's chain.
- Tests: `every_chain_has_its_own_plugin_control` (four controls for four chains),
  `a_master_or_part_chain_runs_its_plugin_block` (the chain spec holds an external block),
  and the existing app/audio tests.
- Open: the mixer buses (reverb, compressor, chorus) still offer no plugin; their
  sanitisers keep only their own effect. A bus plugin's latency is not in the export
  offset yet (the same open item as before for buses).

## 2026-11-29 — Plugins on the mixer buses, and the end of step 2

- The reverb, compressor and chorus buses offer a Plugin block now. Each bus window has a
  Plugin choice beside its own effects, shows the parameter view and editor, keeps the
  state in the song's bus (one undo step), and Restart makes that bus's chain again; an
  export prepares bus plugins with controls of its own (not the live ones).
- With the master and drum parts from the entry above, every chain of the sound plan (a
  track, a drum part, a bus and the master) can hold a plugin. Tests:
  `a_master_or_part_chain_runs_its_plugin_block` also prepares a bus block.
- Open from step 2: a bus or master plugin's latency in the export offset (the master's is
  added; a bus's is not), plugins on a drum part in the export offset, and the maintainer's ear.

## 2026-11-29 — Plugin instruments (M24 step 5, P4)

- A plugin can now play a track: the Sound chain window's source switch has **Plugin**
  beside MIDI, PM and MIDI out; its first box lists the installed instruments (CLAP and
  VST3), then shows the same parameter view, editor and Restart as a Plugin block. The
  instrument is kept with the song (`TrackSound::instrument`, the plugin's own blob, never
  in the GP file); the track panel names it. Without one, with plugins off, or in the
  browser, the SoundFont plays the track.
- `gscore-plugin`: `Note`/`NoteKind` (on, off, tuning in semitones), `Effect::new_instrument`
  (output only; an audio input gets silence) and `Processor::process_notes`. CLAP gets
  `NoteOnEvent`/`NoteOffEvent` with note ids and the tuning note expression; VST3 an
  `IEventList` of note-on/off and `kTuningTypeID` note expressions, its event input bus
  activated and no audio input bus set up when it has none. The wire carries the notes
  with each block (`ToHost::Process`, at most `MAX_NOTES`) and `Start { instrument }`;
  `RemoteEffect::start_instrument` and `RemoteEffect::note` queue notes at their frame
  (preallocated; a lost block keeps its note-offs for the next one).
- `gscore-audio`: `Instrument`/`InstrumentSource` (wasm-clean traits; `PluginSource`
  implements both) and `Instruments` in the synth engine, beside the modelled strings:
  notes from the `Performance` start and end at their tick, bends, slides and vibrato go
  as tuning moves, stop/seek ends every note, live MIDI-input notes reach it. Its stereo
  sound feeds the track's strip (`Strings::stereo`) and its latency joins the strip's
  for the compensation (`Strings::latency`). `SynthPlayer::set_instrument` starts it on the
  synth thread (an equal key keeps it); the WAV export renders it offline and adds its
  latency to the held-back frames (`BusChoices::instruments`, stems too).
- `gscore-play`: `TrackEngine::Plugin` (unit variant; the plugin is the app's data).
- `gscore-cli plugins --check` plays a note on every instrument. Surge XT 1.3.4 passed as
  CLAP (775 parameters) and VST3 (it lists 0 parameters through its controller: open).
- Tests: a test CLAP synthesizer (`examples/test_synth.rs`: a sine per note, no audio
  input, tuning expression); `test_instrument` (pitch, frame, tuning, note-off, in process
  and in a host process; `GSCORE_TEST_INSTRUMENT=<library>` for an installed one);
  `test_instruments` in `gscore-audio` (notes from the song, bends, stop, latency made up,
  the SoundFont without an instrument, the test synth offline in tune); the song state
  round trip; the export only while plugins are on; the `sound_chain_plugin_instrument`
  snapshot.
- Snapshots changed by the fourth source segment: `sound_chain_window`, `_amp`, `_drive`,
  `_reverb`, `_compressor`, `_midi_out` (the maintainer's look).
- Open: Surge XT's VST3 parameter list, a VST3 test instrument of our own, tempo and
  transport for plugins (VST3 still says 120 BPM), MIDI pitch bend for instruments without
  note expressions, Windows/macOS editors, the maintainer's ear.

## 2026-11-29 — The plugin table: sort, filter, resize, copy; the chooser is the table

- Items 3 and 4 of the maintainer's 2026-11-29 list. `plugin_list::plugin_table` serves the
  Found plugins window (`TableMode::Manage`, with the eye) and the plugin chooser of an
  effect block and of a track's instrument (`TableMode::Choose`, effects or instruments
  only, hidden ones left out, a click chooses).
- A click on a column header sorts the rows by it (an arrow shows the way), again the
  other way, a third time back to the category groups. Dragging the edge between two
  headers resizes those two columns (kept while the app runs). The Found plugins window
  has a filter field (every word, in any column, the file's path and the feature words
  too); the chooser keeps its own. A right-click on a row copies the plugin's location or
  its id.
- Tests: ordering both ways, the filter, resizing, the chooser's kind, hiding and click;
  snapshots `plugin_list_table` (unchanged look), `plugin_chooser_table`,
  `plugin_chooser_sorted` (new, for the maintainer's look).
- Still open from that list: CLAP editors kept on top on Wayland (VST3's X11 window keeps
  itself above already).

## 2026-11-29 — The bass's low B plays its own recorded plucks

- Maintainer: the 5th string (low B) sounded artificial. Its passes were recorded (bass1 01
  after the tab from 298.49 s, 9 notes; 02 from 123.71 s, open and fret 5) but never put
  in `data/plucks/manifest.txt`, so a B note took the E string's pluck played 25 % slower
  (a smeared attack, its click a fourth down). Now `bass-finger` has the B at 0, 5, 12 x
  p/mf/ff and `bass-pick` open and fret 5 (labelled ff: about 5 dB harder than the tab's
  mf beyond the string's own level). Pitches measured -8 to +9 cents.
- The other strings' plucks in the rebuilt sets differ from the committed ones by about
  -48 dB (rounding); the guitar sets were not rebuilt.
- `render_notes` takes `recorded=<set>` to strike with recorded plucks as playback does.
- Measured ring (50 ms - 0.95 s, harmonics 2-10 against the DI): the B string is as close
  as the E string (both a few dB weak in places): the string model is unchanged.
- Tests: `a_five_string_bass_low_b_plays_its_own_recorded_plucks`, the B string in
  `every_recorded_pluck_has_its_attack_on_its_note`. Preview for the maintainer:
  a preview folder outside the repo (DI, now, before).

## 2026-11-29 — VST3: controllers connected both ways; a VST3 test instrument; live notes recorded

- Surge XT as VST3 listed no parameters: the host connected the component to its separate
  controller but not the controller back (VST3 asks for both). A JUCE controller sets its
  parameters up when it is connected itself. Now both ways, and both are disconnected
  before they terminate. Surge XT lists 2855 parameters (775 and JUCE's MIDI controller
  ones); Dragonfly and all 198 LSP VST3 plugins still check.
- The VST3 feature words keep each word once ("Instrument|Synth" gave "instrument" twice).
- `examples/test_vst3.rs` has a second plugin, "GuitarScore Test VST3 Synth": a sine per
  note from its `IEventList` (on, off, tuning expression), no audio input, an event bus,
  and a separate controller that lists its "Level" parameter only once connected (as
  JUCE's). Its factory is an `IPluginFactory2` with sub-categories. Tests in
  `test_instrument.rs`: instrument, not effect; the controller's parameter; pitch, tuning
  and note-off in process; in a host process.
- The test plugins mark the host side's dependencies used (CI's 1.99.1 reported them).
- A note played live (MIDI input, monitoring) on a recorded variant is struck with its
  recorded pluck too, as the song's notes are (maintainer: a variant sounds the same
  throughout); it starts 3 ms before its attack (`StringVoice::pluck_recorded_live`), not
  the 40 ms a look-ahead gives a song's note. Strings beyond the recordings (a 7-string's
  low B, a 6-string bass's high C) take the nearest recorded string's pluck, retuned:
  tested over every set to fret 24.

## 2026-11-29 — Plugins follow the song's tempo; bends for instruments without expressions

- Every plugin (chain blocks, buses, master, instruments) gets the song's transport with
  each block: tempo as played, playing or not, the position and the bar's start in quarter
  notes, the bar number and its time signature (`gscore_guitar::Transport`, set by the
  synth engine from the sequence's measure spans; `gscore_plugin::Transport` on the wire).
  CLAP gets a `TransportEvent` (tempo, beat timeline, time signature, playing); VST3 its
  `ProcessContext` (no longer a fixed 120 BPM 4/4). Synced delays and arpeggiators in
  plugins now follow the song. Test: `an_instrument_follows_the_songs_tempo_position_and_bar`.
- Instruments without per-note tuning: a CLAP instrument whose note port takes only MIDI
  gets its notes as MIDI (note on/off, pitch bend; before, it got CLAP notes it ignored);
  a VST3 instrument without the tuning note expression gets its bends on the parameter its
  `IMidiMapping` gives the pitch wheel. Both assume MIDI's ±2 semitones; the wheel is the
  channel's, so a bend moves the notes sounding with it; a note after a bend starts with
  the wheel centred. The host now offers CLAP's note-ports extension (CLAP and MIDI).
  Tests: `a_midi_only_instrument_gets_notes_and_bends_as_midi`,
  `a_bend_without_the_tuning_expression_moves_the_pitch_wheel`.

## 2026-11-29 — Latency made up on buses and drum parts; a plugin restarted with a new latency

- A drum part's plugin: the kit's parts wait for their latest part (a delay per part for
  up to four kits, `KIT_SLOTS`, made with the mixer), and the kit's strip counts that
  latency like a track chain's, so the other tracks wait for it. A bus's plugin: the dry
  mix and the other buses wait for the latest bus's return. `Mixer::latency` (the click,
  the meters' compensation) is the strips' and the buses' together.
- The WAV export drops as many frames at the front as playback holds back: track chains,
  instruments, the kits' latest parts, the latest bus and the master. Test: a late plugin
  on the compressor bus does not shift the rendered song.
- A plugin that asks to be restarted (or reports a new latency) is deactivated and
  activated again in its host between two blocks (blocks wait in the queue meanwhile); the
  host tells the app its new latency (`FromHost::Latency`), which `RemoteEffect::latency`
  reports and the mixer makes up from then on. The CLAP test plugin has a hidden "Long"
  switch for it. Tests: `a_plugin_asking_for_a_restart_is_seen_and_reports_its_new_latency`,
  `a_plugin_that_changes_its_latency_is_restarted_and_its_new_latency_made_up`.
- Note for tests: `cargo test --test <one>` does not rebuild the test plugins (examples);
  `cargo build -p gscore-plugin --examples` first, or run the whole package.

## 2026-11-29 — CLAP editors kept above the app on Wayland

- A CLAP editor floats in a window the plugin makes; the app hands its window as the
  parent, but a native Wayland app has none, and the editor (X11 through XWayland) fell
  behind the app. Without a parent, the host process now looks for its own top-level
  windows (`_NET_CLIENT_LIST`; `_NET_WM_PID`, else the X-Resource extension's client pid)
  every 200 ms for 2 s after `show` and asks the window manager to keep them above
  (`_NET_WM_STATE_ABOVE`), as the VST3 editor's own window is kept (`src/above.rs`, plain
  x11rb, no unsafe). Checked with Dragonfly Hall Reverb on GNOME/Wayland (no window above
  before, one after). Test: the gated `a_real_plugins_editor_does_not_stop_its_sound`
  counts windows kept above when a display is there.
- Still open: VST3 editors on Windows and macOS (need those machines).

## 2026-11-30 — Recorded plucks and air coded losslessly

- The embedded pluck sets and the acoustic's air kept their snippets as plain 16-bit
  samples, which gzip hardly shrinks: the browser worklet had grown from 0.63 to 3.77 MB
  since the plucks came (3.07 MB gzip). Now each snippet is coded as FLAC's fixed
  predictors do (`gscore-guitar` `sample_code`): every sample predicted from up to four
  before it (the order that codes the snippet smallest), the difference Rice coded with
  a parameter per 256 samples. Lossless: the values come back exactly.
- Plucks 2.23 -> 1.33 MB (-40 %), air 0.81 -> 0.64 MB (-21 %: it is noise-like). The
  worklet: 2.70 MB raw, 2.22 MB gzip, 2.15 MB brotli. Decoding the five sets takes about
  10 ms (0.3 ms before), beside about 350 ms to load them.
- Pluck files are version 3, air version 2; older versions still read. The
  `recode_samples` example rewrites the files in the current format without the
  recordings and checks that every sample reads back unchanged (the electric set, still
  version 1, is now version 3 like the others).
- Tests: `sample_code` round trips (silence, full scale, sine, noise), damaged codes
  refused; the pluck and air tests read the new files.

## 2026-11-30 — Windows and macOS build again; plugin tests know an old host

- The release builds for Windows and macOS failed: the format-neutral `Effect` called
  the VST3 editor's methods, which exist only with the X11 editor (Linux). Elsewhere a
  VST3 plugin now has no editor (`vst3/no_editor.rs`): `has_editor` is false, so the app
  offers the parameter view, and opening one is refused as unsupported. Checked by
  building with the editor's platform switched off (no Windows or macOS toolchain here).
- `cargo test -p gscore-audio --release` failed in `the_test_synth_plays_a_song_offline_in_tune_and_on_time`:
  the plugin tests there play through `guitarscore-plugin-host`, which only a build of
  `gscore-plugin` makes, and an older host left in `target/release` could not read
  today's messages (the synth seemed to crash). The host now answers `--wire-id` with a
  fingerprint of the message code (`remote::wire_id`); the tests needing it skip with
  "run `cargo test --workspace`" when it is missing or from another build.

## 2026-11-30 — Plugin editors on Windows and macOS; CI builds both

- v0.4.0's Windows and macOS builds failed because its tag is on a commit before the morning's
  fix, and that fix had been checked only on Linux, with the editor's platform switched off.
  Now checked for real: the workspace is linted with clippy for `x86_64-pc-windows-msvc`,
  `aarch64-apple-darwin` and `x86_64-apple-darwin` (`docs/development.md`, "Windows and
  macOS"). That also found older platform-only lint failures, fixed: redundant casts of the
  VST3 bindings' enums on Windows, needless `return`s on macOS, entry-point types and a file
  descriptor list unused outside Linux, the file association's methods unused on macOS, and
  a test that makes a folder read-only through Unix permissions (now Unix only).
- CI gained `windows` and `macos` jobs: clippy on every target, then the release's own build
  commands (both macOS architectures). A release is published only from a commit where they
  are green.
- VST3 editors on Windows and macOS (M24 step 6, the last open part): the view is embedded
  in a window the host process owns, as on Linux. Windows: a Win32 window owned by the app's
  `HWND` (kept above it), the view told the display's scale, the process per-monitor DPI
  aware, the view resized live while the frame is dragged. macOS: a Cocoa window at the
  floating level (no window of another process can own it), sizes in points.
  `vst3/native.rs` is the editor both share (plug frame, sizes, close button);
  `vst3/win32.rs` and `vst3/cocoa.rs` the windows.
- The host process had no event loop on Windows and macOS, so any editor there, CLAP's
  floating ones too, would have frozen: `src/pump.rs` now takes the Win32 messages, or makes
  the process an `NSApplication` (no Dock icon) and sends its events on, each time the host
  looks after an open editor (every 10 ms), inside an autorelease pool on macOS.
- Not tried on those machines yet (none here): only compiled and linted. To try: open a
  VST3 effect's editor and a CLAP one, resize, minimize and restore, close with the window's
  button, and reopen.
- File › Open picks several files at once (native and browser); each opens in its own tab,
  one after the other. A browser file that cannot be read is reported, the others still open.
- The toolbar's metronome and count-in switches are kept in the settings and are on again at
  the next start if they were left on.
- The note tools (fretboard, keyboard, drum map) open again at the next start where they were
  left (kept in the settings; a place off the now smaller window is pulled back on screen).

## 2026-11-30 — Low strings fretted high stay in tune

- The bass in a band song (a drop A at its 12th fret, under a guitar's open A)
  sounded out of tune. The pitch was right; the overtones were not: a fretted note's
  stiffness grows with the square of how much shorter the string is, and on a string below
  the E that stretched the 4th partial 22 cents and the 8th 70 cents sharp (the E string
  fretted to the same A: 4 and 16), beating against the guitar and roughened by the drive.
- A fretted note is now no stiffer than a bass's low E at its 12th fret, the stiffest
  fretted note fitted on recordings (`FRETTED_INHARMONICITY_CAP`, in multiples of the
  Inharmonicity knob). The drop A's 12th fret now measures 12 and 38 cents, as the E's
  12th fret and the maintainer's bass do. Open strings and every note up to that point keep
  their stiffness; a guitar's low E reaches the cap near its 20th fret.
- Test: `a_drop_a_fretted_high_is_no_stiffer_than_the_low_e_at_its_12th_fret`.

## 2026-12-01 — Amp kinds with their channels; drive pedal kinds, a modern bass drive

- Maintainer: an amp kind to choose instead of Clean / Crunch / Lead / Bass, guitar amps with up
  to three channels kept apart from bass amps (one channel each), drive pedals grouped the
  same way, and a modern bass drive. No real names.
- `AmpKind` (gscore-guitar): guitar amps Modern High Gain (the amp so far, channels Clean,
  Crunch and Lead), British Classic and American Clean (one channel each); bass amps
  Solid-State Bass (the Bass voice so far) and Tube Bass. `AmpVoice` is a channel; the new
  voices are British, American and TubeBass. A voice's tone stack is voiced now (where Mid
  works, and its mids and treble at noon: the American scooped at 450 Hz and bright, the
  British forward at 900 Hz, the tube bass softer on top). A voice that keeps the lows
  couples its stages at 10 Hz instead of 30 Hz, so a low B passes the tube bass's second
  stage. The saved names `clean`, `crunch`, `lead` and `bass` mean what they did.
- `DriveKind`: guitar pedals Overdrive (the pedal so far, unchanged) and Distortion (hard
  clipping, nothing clean past it, Tone a lowpass after it); the bass pedal Modern Bass
  Drive: the clean bass blended (equal power, the new Blend knob) with a hard, lopsided
  clip of what lies above Tight, made brighter first at 1.8 kHz. Its Tight is a low shelf,
  not a highpass: the highpass turned a low note's fundamental round and the blend
  cancelled it (9 dB on a low A at full Drive). Every kind at its default knobs is about
  as loud as without it. Settings keep `drive_kind` and `drive_blend` (older ones: the
  overdrive, Blend at noon); the sound wire carries both.
- The Sound chain window: an amp block lists Guitar amps above Bass amps, then the chosen
  amp's channels when it has several; a drive block Guitar pedals above Bass pedals, Blend
  only on the bass drive, the tips per kind. Snapshots `sound_chain_amp`,
  `sound_chain_drive` and `sound_chain_dragging` updated.
- The copied block on the clipboard (`SoundClip::Block`) is boxed: the settings grew past
  clippy's variant-size limit on Windows.
- Tests: `every_channel_belongs_to_one_amp_and_bass_amps_have_one`,
  `the_american_stays_clean_longer_than_the_british`, the tube bass in the low-end and
  level tests, `every_kind_about_as_loud_as_without_it_and_silent_in_silence`,
  `the_distortion_clips_harder_than_the_overdrive`,
  `the_bass_drive_blends_a_growl_with_the_clean_low_end`, the settings' old names and
  defaults, the new codes on the sound wire.

## 2026-12-01 — M22: the nylon-string classical guitar fitted to the maintainer's recordings

- Recordings `nylon1` (outside the repo) checked: all eight tabs, pickup and microphone
  together, no clipping or gate, pickup floor about -80 dBFS, all 54 single notes there;
  `01` played with the fingers (its attacks measure as `05`'s finger notes, not its pick
  ones), the guitar 5-17 cents flat throughout.
- Nylon preset loop refitted on each overtone's level in three windows, struck with its own
  recorded plucks: sustain 8.26 s (exponent 0.266), brilliance 2.4 s, no treble corner,
  fretted sustain 0.68, second 0.47 (detune 0.39), inharmonicity 1.5e-5; plays the
  recorded finger plucks. Medium and soft notes within about 2-5 dB of the pickup per
  octave (the old preset died two to ten times too fast).
- Pluck sets `nylon-finger` (54) and `nylon-pick` (6), `PluckSet::NylonFinger` /
  `NylonPick`, loop top 6 kHz.
- Cab built-in "Miked classical" (`CabinetSetting::MikedClassical`,
  `gscore_guitar::measured_nylon_body_response`): the body measured as microphone over
  pickup; through it the pickup within about 3 dB of the microphone from 80 Hz to 8 kHz.
- Tone "Nylon Classical" (program 24): the fitted strings and finger plucks through
  "Miked classical" (low cut 60 Hz), levelled (output -2.1 -> +1.2 dB); no longer tied to
  the saved "Classical Guitar 1".
- Open: hard notes' top rings 7-13 dB long after 0.3 s; no stroke air for nylon. Details in
  `docs/milestones/m22-design-guitar-modelling.md`.

## 2026-12-01 — The acoustics' low strings without the rough noise at the start of the ring

- Maintainer: on the steel acoustic (and maybe the nylon) a high, almost distorted noise like a
  fret noise when a low note begins to ring, not changed by any string knob. Measured
  through the engine against the pickup, 0.06-0.5 s after the pluck: the steel's low E
  10-17 dB too strong at 3-12 kHz, the nylon's 12-17 dB between its overtones at 3-6 kHz.
  Cause: the loop part's division by the model's response (up to 6 kHz on the acoustics)
  raised the recording by up to 60 dB in the response's valleys, high up on a low string
  where a real overtone lies off the model's; the cut burst rang on after the direct part.
- The `plucks` example holds the acoustics' division to the response's local power from
  the 16th overtone on, fully from the 32nd (`local_hold`, `HOLD_FROM`; above 1.2 kHz
  only). steel-pick, steel-finger, nylon-finger and nylon-pick made again (the electric's
  and the bass's sets untouched). The steel's low E now within about 5 dB of the pickup,
  its A string's 1-3 kHz ringing kept; the nylon's noise 6-12 dB lower.
- The tones' levels moved by 0.4 dB (steel) and 0.1 dB (nylon): not levelled again.
- Tests: the strum's clean-take check is per string and fret, as the strum chooses; the
  modelled A3 "loud enough" floor 0.008 (0.0097 now, the excess ringing gone).
- The 12th fret on the low strings, measured: within about 10 cents of the real guitars'
  overtones up to the 12th; nothing changed there (see `docs/milestones/m22-design-guitar-modelling.md`).

## 2026-12-01 — The acoustics' plucks tuned to their notes

- Maintainer: on the steel sound, 01-single-notes bar 15 (the soft low E at fret 12) is out of
  tune. That note plays its own recorded take, which was 16 cents sharp (the hard one 15,
  the A string's fret 12 takes 11-13: the guitar's own intonation). A pluck is played as if
  at its string's nominal pitch, so its recorded attack sounded that far off the string it
  starts. The `plucks` example now tunes every take of the acoustics' sets to its nominal
  pitch (`retunes`: both parts resampled by the measured over the nominal pitch, after the
  division by a string at the take's own pitch). The electric's and the bass's sets are
  unchanged (their takes lie within about ±15 cents too).
- The four acoustic sets made again; Nylon Classical levelled again (output +1.2 -> +0.1
  dB: the nylon was recorded about 10 cents flat, so its reference take moved); Steel
  Fingerpicked 0.2 dB off, left as the maintainer set it.

## 2026-12-01 — The plucks' pitch read from the fundamental

- Maintainer: bar 15 still a little sharp after the retune. Measured through the app: the
  retune had moved the take the wrong way. The `plucks` example read a take's pitch from
  the period of the whole wave (autocorrelation), which the stretched, bright upper
  overtones pull short: the steel's low E at fret 12 read +16, +4 and +15 cents, its
  fundamental lies at -4, -5 and -5. `pitch` now takes the fundamental's spectral peak
  (0.2-1.2 s, to a tenth of a cent). The division and the retune use it; the acoustics' four
  sets made again. Bar 15 through the steel tone: its attack's overtones now where the
  ringing's are (they lay 6-10 cents below). Tones' levels within 0.1 dB.
- Left: the model's ringing itself, its stretch (overtones 6-8 of the steel's low E at
  fret 12: +27, +35, +43 cents against the real +23, +29, +35 from its fundamental), and
  the maintainer's guitar tuned about 5 cents flat against the model's exact pitch.
- The electric's and the bass's takes checked the same way (maintainer: fix them too if they have
  it): they lie up to 18 cents off (one picked bass note 27), but their loop part ends at
  1.2 kHz and the string in tune carries their attack: the attack's overtones already
  within about 5 cents of the ringing, a re-cut moved them by at most 3 and made the clean
  electric tones 2.4 dB quieter. Their sets were kept; the doc of `retunes` says why.

## 2026-12-02 — Acoustic palm mutes without the full-scale clicks

- A test riff sounds good until bar 7, then crackles and breaks up. Bar 6 is a
  whole-bar rest; bar 7 has the first palm-muted low-E notes. They alone fell back to the
  steel model's full computed strike, whose spike hit the limiter on every note.
- Strings heard at the bridge now play a palm mute with their recorded pluck and the palm's
  damping (`StringVoice::pluck_recorded_onset_palm`), including a pluck waiting to restrike
  a ringing string. Magnetic-pickup palm mutes keep their fitted computed strike; dead
  notes and harmonics are unchanged. The Strike tab's recorded-pluck notes say so.
- Regression test before: no recorded build-up, peak 0.938, one-sample jump 0.813; after:
  passes. The maintainer's whole riff: the palm-muted bars' peaks 0.938 -> 0.127-0.145 and
  largest jumps 0.906-0.966 -> 0.012-0.014; everything before bar 7 and every later bar
  without palm mutes is sample-for-sample unchanged. Details:
  `docs/milestones/m22-handoff-acoustic-clicks.md`.
- Checks: `cargo xtask ci` passes. `cargo xtask bench` keeps every open/edit/layout budget
  and the whole engine passes at 352.4 ms of 500; the computed-electric string benchmark
  misses its 250 ms budget at 264.0-266.6 ms, but the unmodified branch HEAD misses it too
  at 260.5 ms (a pre-existing machine-level miss, not from this change).

## 2026-12-02 — Block chords without recorded sweep air

- Maintainer: the palm mutes are fixed, but the riff's chords still sound broken. In
  the app's Steel Fingerpicked tone chain a chord attack jumped by 0.182 in one sample
  (peak 0.334); without the measured acoustic body's air it jumped by 0.017.
- Cause: a four-note chord with no brush written was treated as a strum for the stroke
  air, although the modelling notes say only a written brush brings it. The air clips'
  sparse one-sample synthesis spikes became clicks through the body and compressor.
- Air now keys on `PlayedNote::brushed` alone; block chords keep their strong recorded
  plucks and strum brightness but no sweep air. Through the tone chain the chord attacks
  now peak at 0.328-0.347 with largest jumps 0.0045-0.0183 (were 0.061-0.182). Regression
  test `repeated_four_note_chords_do_not_click` (0.094 with air, 0.017 without, before).
- Still open: the air clips' own spikes for real written brush strokes; a load-time
  de-click changed their low-band balance and was undone.

## 2026-12-02 — Acoustic dead notes without the computed strike's spike

- Found after the palm-mute fix: a steel dead note still took the computed strike. Through
  the engine one dead note peaked at 0.243 with a one-sample jump of 0.249 (a recorded
  plain note: 0.088, 0.030); a muted strum of six dead strings hit the limiter (0.938,
  jump 0.424).
- Dead notes on strings heard at the bridge now take the recorded pluck with the dead
  note's damping (`StringVoice::pluck_recorded_onset_dead`; `Pending` carries a `Damping`
  instead of a palm flag). Muted strum: peak 0.080, jump 0.018. Regression test
  `an_acoustic_muted_strum_uses_recorded_plucks_without_a_spike` failed before. Nylon dead
  notes take recorded plucks too; electric and bass unchanged. Strike tab texts say so.
- Still open: steel harmonics (jump 0.15-0.17) and tracks set to the computed strike. The
  spike is the bridge force reading a sharp edge going round the loop; the strike's
  rounding is not the cause (measurements in `docs/milestones/m22-handoff-acoustic-clicks.md`).
- The stroke air's "one-sample spikes" are a few milliseconds of broadband pick burst at
  each stroke's onset (clip 2: 0.15, -0.13, -0.27, +0.35, ... from 41 ms), recorded, not
  lone synthesis samples; no change made to the air.

## 2026-12-02 — Raised takes keep their pick sound; slide-ins a whole step

- In the riff's bar 3 the second note (high E fret 3, let ring over the A
  string's fret 7) sounds harsh as it starts, on every guitar model. Measured against the
  maintainer's pickup recording of the same riff (`acoustic1/08 - DI Track.wav`), referenced to
  500 Hz: 45 ms after the note the model's 4-8 kHz stood 12-18 dB too high. Fret 3 takes
  the high E's fret-5 take; at mf that take plays quiet and is raised to the set's curve by
  the full 12 dB (steel; electric 9 dB), and the raise lifted its direct part (the pick's
  own sound) with the string. Without the direct part the electric's 2-8 kHz fell by 20-30
  dB, the steel's 6-12 kHz by 10-37 dB.
- A take raised to the set's curve now raises only its string: its direct part is lowered
  by the raise once as the set loads (`PluckBank::quiet_direct`; the raise does not depend
  on the velocity). A take lowered keeps its direct part. The steel's fret-3 note now has
  a little less top than the recording at its attack (was 7-15 dB more). Regression test
  `a_take_raised_to_the_set_keeps_its_pick_sound_at_its_strength` (failed before: a raised
  take's direct 2.1 times its label's).
- Still open there: 45 ms in, the steel's fret-5 high E take's string part still rings
  about 11 dB too strong at 3-4 kHz against the recording (its own excitation; every
  high-E steel take was played quiet, so its recording noise weighs more).
- Maintainer: the slide in from below in measure 15 is too aggressive and loud, on every
  model. A slide into a note started from the string's previous note, however far: the
  chord's strings swept 4, 7 and 8 semitones (and 7, 8, 9 on the repeat), each a different
  distance, over an eighth note. Its level was not higher (3 dB under the same chord
  unslid). Slides in from below or above now start a whole step away
  (`sounding::SLIDE_IN_SEMITONES`); goldens of `ornaments` regenerated (their slide-in
  started 5 semitones away, now 2). Test `a_slide_in_starts_a_whole_step_away_whatever_came_before`.

## 2026-12-02 — Recorded plucks evened along the whole fretboard

- Maintainer: the guitar must sound right on every fret, not only bar 3's fret 3. Every string,
  frets 0-15, mf and f, steel, nylon and electric, through the engine: the levels run
  evenly (within 1-3 dB a string), but the attack's brightness (3-8 kHz against 0.2-1.5
  kHz, first 80 ms) jumped where one recorded take hands over to the next (takes at
  frets 0, 5, 12 only): up to 19 dB between frets 8 and 9 (steel B), 18 dB (nylon A),
  and rose about 1 dB a fret within a take's reach (a borrowed take is sped up, its
  spectrum moves up).
- Each take's brightness is measured as the set loads, at its own fret and sped up and
  slowed down by 3 semitones, and how much of a tone the measure shows
  (`PluckBank::measure_tone`). A note's brightness is wanted on the straight line between
  the takes on either side of its fret (the note's strength), and its take is brought there
  by a high shelf at 3 kHz (`PluckBank::tone`, `PluckColour::tone`, within 12 dB). Recorded
  frets keep their own sound. Steel B frets 5-12 now -21, -23, -24, -24, -25, -28, -31,
  -32 dB (were -21 rising to -16, then -35). Loading a set takes up to 0.26 s (release).
- Bar 3's fret 3 against the maintainer's DI, 45 ms in: 3 kHz +3 dB (was +9), 4 kHz +8 (+12),
  6 kHz +5 (+16); 20 ms later within 2 dB.
- Test `the_brightness_moves_evenly_along_every_string` (steel pick, nylon finger, electric
  pick; every string, frets 0-15, mf: neighbours within 6 dB; failed before with 7.7 dB).
- Seen, open: 40-100 ms after the attack a few single frets still ring 6-8 dB brighter
  than their neighbours; the open B and the high E's fret 2 in `08` are 15-20 dB darker
  at 3-6 kHz than the DI (overall brightness, not the borrowed takes).

## 2026-12-02 — The rough fret-5 take; the fretboard evening measured properly

- Maintainer, in the app: bar 3's fret 3 is still harsh (chords are fine). Rendered as the
  maintainer's machine plays it (`cargo xtask tones mix --machine`): the note's own harmonics
  10 and 11 (3926, 4324 Hz) stood at -10 and -17 dB against the fundamental, and a tone at
  11.4 times the note (4471 Hz) beat with harmonic 11. It came from the string part of
  the steel's high E fret-5 soft take (the mf notes take it too: the mf take at that fret
  was never recorded), played for frets 3-7. The ff take there has no such tone.
- Every take is now measured for what it rings with between its harmonics (1.5-7 kHz,
  30-110 ms after the attack, `roughness`); a take more than 15 dB rougher than its
  string's median is rough and not played while a clean one is there: first the note's
  own strength at the nearest fret within 7 (another strength rings as bright as it was
  played), then any clean take. Found rough: the steel's and the electric's high E fret
  5 soft, the nylon's open high E medium (0, -15, -7 dB against -37 to -60 on their
  strings). Fret 3 in the riff: harmonics 10 and 11 now below -32 dB, no tone between.
- The fretboard evening measured the ring wrongly: band filters started cold inside the
  window and leaked the mids (up to 60 dB above the top). It now measures from a Hann-
  windowed spectrum, 3-6 kHz against 0.2-1.5 kHz, 30-100 ms after the attack, at the
  take's own speed and 5, 3 and 1 semitones either way (a take one semitone off its own
  speed rang up to 10 dB apart), each take's own shelf reach. Largest step between
  neighbouring frets at mf, frets 0-15 (without the evening / now): steel 11.7-23.7 /
  5.3-9.2 dB (high E 5.3), nylon 6.4-17.7 / 2.3-8.1.
- Tests: `a_rough_take_is_not_played`, `the_ring_moves_evenly_along_the_acoustics_strings`
  (steel high E within 6 dB a fret, other steel and nylon strings within 10); both fail
  without the rough-take rule. `every_recorded_pluck_has_its_attack_on_its_note` holds a
  stand-in take to 12 ms (the steel's high E fret 5 soft now plays the open string's take
  sped up five semitones, its build-up 9.9 ms early).
- Still open: the electric's ring along its B and high E strings (steps up to 11 and
  18 dB at frets 9 and 15, its ring there 50-75 dB under its mids, where the measure is
  not reliable); a few single frets on the steel around fret 9 and 13 (7-9 dB).

## 2026-12-02 — Rough takes found on the low strings too

- Maintainer on the fret-3 fix: "It sounds really good now. How it's supposed to be." Asked to
  apply it to other frets where needed.
- The roughness measure could not see the low strings: 80 ms did not resolve their
  harmonics, and a stiff string's high partials sit several harmonics above n times the
  note (the low E's 40th about 3 higher), so every low-string take read rough alike. It
  now measures over 30 periods of the note (80 ms to 0.4 s) at the stretched partials
  (`StringModel::inharmonicity_at`). Low E and A takes now read -14 to -60 dB like the
  others. Newly found rough and skipped: the steel's open low E soft, the electric's open
  low E soft and open B ff, the nylon's D at fret 5 soft (besides the three found
  before). The riff's fret 3 renders exactly as the maintainer approved.
- Fretboard evenness at p, mf and ff (frets 0-15, ring 3-6 kHz against 0.2-1.5 kHz):
  nylon within 8 dB everywhere (mostly under 5); steel within 9 at mf and ff, and at p
  three single frets step 10-21 dB (D fret 9, low E fret 13, G fret 1). There the takes
  read 17-25 dB brighter one semitone off their own speed but not three, an erratic
  reading in a band 30-50 dB under the mids; the evening was not tuned further on it.
  The electric's low and B strings ring 50-87 dB under their mids, where the measure
  says nothing. Places for the maintainer's ear: steel soft notes at D fret 9, low E fret 13,
  G fret 1; electric high E frets 14-15.

## 2026-12-02 — M26: craft-libs evaluated; an automation channel and an MCP server

- `docs/milestones/m26-evaluation-craft-libs.md` (step 1, no code moved): crate by crate against ours. No
  craft-libs dependency was added. `craft-automation`'s wire shape, token handshake,
  connection file and frames-between-work model were adopted as ideas; its UI needs
  egui 0.36 and a `WindowHost` we do not have. `craft-dialogs`' "blocking dialogs crash on
  macOS" section confirms our `docs/gaps.md` item: moving our dialogs to its
  queue-behind-a-wake model is a follow-up. `craft-print` is the one to evaluate for the
  M21 printing backlog; `craft-keymap`'s layout matrix is a test checklist for ours.
- Step 2, the channel (`docs/automation.md`): `gscore-automation` (L2, native only) with
  JSON-lines requests/replies, bounded lines (8 MiB), loopback-only listener, 16-128
  character token compared in constant time, a 0600 connection file next to the settings
  (removed on exit), one thread per connection (max 8, 2 s handshake, 600 s per request),
  a client, a PNG writer (stored deflate blocks; no codec dependency), a 16-bit PCM WAV
  slicer and base64. `gscore-app` gets `--control [ADDR]`, `--control-token`,
  `--control-file`, refused in release builds; `app/control.rs` is the method table
  (app.info, app.state, app.issues, song.open, cursor.set, play, stop, screenshot,
  audio.render), drained at the top of the frame, with pending entries for opens,
  screenshots (the renderer's callback) and audio (a worker thread with the app's
  `AudioExport`, sliced to the bars plus 0.25 s), and a waker that asks eframe for a
  frame while the window is idle.
  `tasks::render_wav_to` is the WAV export refactored so the export streams to its file
  and the channel renders into memory to slice the bars.
- Step 3: `gscore-cli control METHOD --params JSON` and `gscore-cli mcp` (MCP 2024-11-05
  over stdio: initialize, tools/list, tools/call, ping; nine `guitarscore_*` tools; app
  errors are `isError`; reconnect on the next call).
- `gscore-session::default_control_path()` (`control.json` next to `settings.json`).
- Tests: the automation crate's protocol/token/connection/PNG/WAV/server-client suite (33),
  the MCP handler and tool list (6), CLI `control`/`mcp` against a real channel (6), flag
  parsing in `main.rs` (6), and `tests/test_automation.rs` driving the headless app over
  loopback: open a song, move the cursor, reject an out-of-range bar, play a looped range,
  poll until stop, reject an unknown method (2).
- Open: no device-loopback recording (the audio is the offline render), no synthetic
  clicks/keys, no recorded actions, no browser channel. Not committed to a release: the
  release build refuses `--control`.

## 2026-12-02 — M26 review: the channel on macOS/Windows, real screenshots, idle wakes

- Accepted control sockets are set blocking: on macOS, the BSDs and Windows they inherit
  the listener's non-blocking mode, so every handshake read would have failed at once.
- Screenshots are deflated (`miniz_oxide`, already in the app's tree) instead of stored
  blocks: a 1600x1000 window was 6.4 MB and always too large to send inline. They are
  encoded on a worker, not in the renderer's callback on the UI thread.
- The screenshot and audio completions wake the app: egui's screenshot callback and the
  worker thread did not repaint, so on an idle window their replies waited for input.
- `audio.render` stops the offline render after the last requested bar and its tail
  instead of rendering the whole song into memory and slicing it.
- `gscore-cli control`/`mcp` send a relative `path` as an absolute one (the app's working
  folder is not the caller's). The MCP screenshot tool returns the PNG as an image block.
- The automation crate's server test ends with its client (10 s to 0.3 s).
- Live check (debug build, `--control`, one of the maintainer's songs, through `gscore-cli mcp`):
  open, play bars 11-12, state with meters, screenshot (2880x1747, 570 KB, also inline as
  an MCP image), WAV of bars 11-12 (4.5 s) and stop all answered. It found two bugs:
  `play` set only the grid's selection, so the page dropped it on the next frame and
  playback ran on past bar 12; and Stop with the loop on could start the loop again
  (the player acknowledges Stop on its own thread, and the stale position past the
  loop's end read as "the song ended there"). `play` now sets the editor's measure
  selection too; `Playback` remembers a Stop until the next start. Recorded from the
  speaker monitor, live playback and the offline render of bars 11-12 agree within
  3 cents.

## 2026-12-02 — Low partials stretched as far as asked

A band song's bar 10 was heard out of tune (drop A: F on the 6th string's 8th fret, C on the 5th's, open
A) out of tune with the modelled guitars under distortion; with MIDI guitars, or only the
modelled bass, it was in tune. The fundamentals were exact; the overtones were stretched
further than the inharmonicity asked: the stiffness allpasses' coefficient was fitted evenly
over 16 partials, which one coefficient cannot follow, so partials 2-8 came out up to 1.5
times as stretched (drop A fret 8: 4th partial +15 cents for +9, 8th +48 for +36). The fit
now weights partial `n` by `1 / n⁴`: partials 2-8 lie within 2 cents of their target on the
low A, E and A strings open and at fret 8 (new test); the high ones stretch less than asked.
The palm mute's highs above 3 kHz moved by about 2 dB (its test's window 6 to 7 dB). Maintainer:
"definitely better".

## 2026-12-02 — Tuning audit; drop strings take the take nearest their pitch

`cargo run --release -p gscore-guitar --example tuning_audit [-- SET ...]` renders every
pluck set (and the computed strike) on its standard strings and the lower strings of drop
tunings, frets 0-15, two strengths, struck as playback strikes it, and measures in cents the
attack's first 120 ms against the same note ringing (partial by partial, by power) and the
ringing note's fundamental and heard pitch (partials 1-6 by power against `n` times the
nominal pitch); `AUDIT_ALL=1` lists every note. Every fundamental is within 0.4 cents.

A note on a string the set does not have (a drop A or B, a bass's low A) took the take at
its fret number on the nearest string: a drop A's 10th fret (G2) took the low E's 12th-fret
take (E3) slowed down 9 semitones. It now takes the fret of the same pitch on that string;
the attacks on the drop strings against their string: steel pick mean 9.9 to 4.7 cents (max
28 to 17), nylon fingers 5.4 to 2.3, electric 3.9 to 2.8.

Open, from the audit: the electric's drop strings ring with a heard pitch more than 5 cents
sharp on 49 of 73 notes (up to 28 at fret 15; the fretted stiffness cap is the bass's E at
its 12th fret, 2.6 times the guitar's); hard takes slowed down (open notes below the set's
lowest string) start up to 15 cents sharp, their pick's pitch glide stretched in time; a few
bass takes lie 10-20 cents off at borrowed frets. A constant retune of each take measured at
its own fret changed nothing (the takes are in tune there) and was dropped.

## 2026-12-02 — Every note in tune: stiffness cap per instrument, stretch tuning, tuning test

- The fretted stiffness cap was the bass's low E at its 12th fret on every instrument, 2.6
  times the guitar's own. `StringModel::lowest_string` (the instrument's lowest standard
  string: E2 on the guitars, E1 on the bass; not a knob, a saved sound takes its kind's)
  sets it now. The electric's drop strings: heard pitch at most 28 to 8.5 cents sharp.
- Stretch tuning: a stiff note is tuned down by its partials' stretch at the 3rd partial
  (`StringModel::stretch_tuning`), so its strong partials, which the ear follows, lie on
  the note, the way a piano is stretch-tuned. A stiff note's fundamental lies up to about 4
  cents flat. Every note of every set (standard and drop strings, frets 0-15, soft and
  hard) rings within 4 cents of its note, heard by partials 1-6 by power.
- `gscore_guitar::tuning` measures a note (attack against its ringing string, ringing
  fundamental, heard pitch); the attack over at least 6 periods (a low bass note's partials
  lie 27-55 Hz apart: in 120 ms the computed bass read 5 cents off, now 2.4).
  `tests/test_tuning.rs` holds every note: heard within 5 cents, fundamental within 6,
  attack within 20 (computed strike within 4). It fails with 22 notes without the stretch
  tuning.
- The takes' brightness is measured at every whole semitone of speed (it was every second
  one): between -3 and -1 the straight line missed a steel take by 10 dB, and its fret 10
  rang that much brighter than its neighbours once the stretch tuning moved the note 2
  cents. Load time unchanged (3.7 s for all sets).
- Two palm-mute brightness windows widened a little (the 1-cent retune moved the highs
  above 3 kHz by under 1 dB): light against heavy 7 to 8 dB, the high E's highs to -62 dB.

Attacks stay up to 13-18 cents sharp on low and drop strings (bass, steel pick, electric's
drop A open): a hard-plucked low string starts sharp and settles as its swing dies, in the
recordings too (a bass take at its own fret, not sped up, 10 cents). Retuning the takes by a
measured table was tried and dropped: shifting a take's speed moved its attack by a quarter
of the shift on the guitars and not at all on the bass.

## 2026-12-02 — The rough check measures where the partials ring

- Heard after the stretch fixes (a power chord, frets 8-8, on the drop A and E
  strings, and bar 16): an unfamiliar fifth, a chord with one high note too many. The rough
  check looked for each partial at `n f sqrt(1 + B n^2)` up to 7 kHz, but the model's
  stiffness is fitted up to the 16th partial: an open low E's 40th sat about three spacings
  away, so on low notes the check measured at arbitrary places. The new stiffness fit
  tipped the electric's and the steel pick's open low E takes (medium and hard) over its
  limit, and a fret-5 take slowed down 5 semitones played the open E and the drop strings.
  That take's overtones at 1-1.4 kHz came out 25 dB louder than in the DI and 40-60 cents
  sharp; the tuning test, measuring partials 1-6 of single notes, passed.
- Now each string and fret's partials are found on the computed pluck (clean, the same
  loop), and a take is measured at those places (FFT, Hann window). The clean takes lie at
  most 17 dB above their string's median, the three heard rough 23-47 dB: `ROUGH_DB` 20
  (was 15). Only those three are passed over (on main also the electric's soft open E and
  hard open B, and a nylon take); `only_the_takes_heard_rough_are_passed_over` holds the
  list. The open E's spectrum is the DI's again (the pickup's dip at the 6th partial,
  partials 12-14 at -16 to -29 dB).

Open: `test_tuning` fails on one note, the electric's drop A at fret 8 played hard (its own
open-E take again): heard +6.8 cents. Against the electric's DI, the model's overtones
above about 800 Hz decay 3-5 times too slowly in the first second, fretted notes most
(the two-stage decay noted on 2026-11-22), so a stiff note's sharp upper partials keep
ringing; a faster fretted top is being tried on its own branch.

## 2026-12-02 — A vibrato on a bend waits for the bend to arrive

- The maintainer heard bent notes with vibrato (a solo's first note of a bar) shake while still
  bending: "sounds really funny"; a guitarist bends, then shakes the held note. The vibrato's
  sine was added from the note's first tick. Now `PitchShape` leaves it out while a bend or
  slide ramp, a bend curve or a whammy curve moves the pitch; from where the pitch comes to
  rest the swing starts from the middle and grows to its depth over half a period
  (`VIBRATO_SWELL`). The modelled strings (`cents_at`) and the MIDI pitch bends
  (`sampled_events`) share it. A vibrato on a note that does not move swings from its start,
  as before.

## 2026-12-02 — v0.4.1

- Released from main with the tuning fixes (stiffness cap per instrument, stretch tuning,
  the rough check at the ring's partials) and the vibrato that waits for a bend. The crates'
  Cargo versions stay as they are: a release's version is its tag (maintainer: the software is
  one thing; `docs/development.md`, "Versions").
- `test_tuning` holds every note within 5 cents but one, named with its limit: the
  electric's drop A at fret 8 played hard (+6.8 cents, its own open-E take strong in
  partials 2-5 on a string this stiff). Its chord was heard in tune. The
  faster fretted top that brought it under 5 (branch `fretted-highs`) drained a held lead
  note's fizz under gain (a held lead note: 2-6 kHz from -8 to -50 dB against its
  lows within 1.5 s) and is not merged.

## 2026-12-02 — M27 headless sync and media-state groundwork

- `gscore-play`: reversible `MediaSync` maps with piecewise-scaled written tempo/holds; notes
  and cursor can share one recording-warped sequence. GP8 nested bar indices, repeat
  occurrences, 44.1 kHz frame offsets and `FramePadding` are handled.
- `gscore-gp`/`gscore-model`: read backing-track enabled/padding and expose embedded audio and
  sync points through the model boundary. `gscore-edit`: undoable `set_song_media`; app song
  state carries the opaque media JSON in the existing checksummed notes block.
- Tests: sync map and malformed inputs, GP8 settings, command parse/apply/undo and app-state
  round trips. `cargo xtask ci` green; `cargo xtask corpus` re-saved 6 GP7 files with 0 new
  and 0 known losses. No media decoder, playback backend,
  sync strip, browser bridge or YouTube player yet; continuation and maintainer decisions are in
  `docs/milestones/m27-handoff.md`.

## 2026-12-03 — A tie from far back fills the beats in between, as Guitar Pro does

- Review of the tie change: the editor tied a note to the last one on its string across
  rests, but playback struck it again (it joins only a note that ends where the tie
  starts) and the GP7 writer ended a tie's search at a rest. The maintainer: Guitar Pro
  puts ties on every beat in between instead. `set_note_tie` and `set_beat_tie` now fill
  the beats between the earlier note (or chord) and the tied one with ties on its strings
  (`Song::fill_tie_gap`, one undo step; a failure halfway takes everything back), so a tie
  never crosses a rest and playback, the tab and the writer need no special case. A held
  note with nothing before it can still be tied. Tests: the model's three reach-back tests
  check the filled beats; `a_note_tied_from_far_back_is_held_through_the_filled_beats`.

## 2026-12-03 — Ties across rests, looping a beat selection, the browser's update check

- Ties (model, palette, tab): `set_note_tie`/`set_beat_tie` now reach back to the last note
  or chord in the voice, across rests and barlines, as Guitar Pro does. The Tie and Tie-beat
  tiles stay available wherever such a note exists, and an empty beat gets the last note's
  fret. Untying removes every tie of the beat, wherever it reaches. In tablature a tie
  continuation now writes its fret in parentheses when its curve cannot reach it (a note
  from an earlier bar, or the measure's first column), so the note stays visible; a tie
  joined by the tab's own curve across rests stays hidden as before. Tests:
  `a_tie_reaches_back_across_rests_and_bars`, `a_beat_tie_reaches_back_across_rests_and_bars`,
  `a_tie_in_a_later_beat_of_a_bar_reaches_the_note_before_a_rest`,
  `a_tie_at_an_impossible_position_fails_at_once` (a huge measure index must not walk down
  to zero: the first version did and made `panic_hunt` crawl; the search now stops at the
  first missing measure), the app test `a_tie_tile_reaches_back_across_rests_and_bars` and
  the layout tests
  `a_tie_from_an_earlier_bar_writes_its_fret_without_a_curve` and
  `a_tie_across_a_rest_in_a_bar_stays_hidden_under_its_curve`. Still open: a tie curve is
  not drawn across intervening bars (the parenthesized fret shows instead), because the
  barline ties still pair adjacent measures.
- Loop: a beat selection that does not cover whole bars now loops just those beats, from its
  first selected beat (also where a count-in leads); whole bars keep the measure range
  (repeats included). `Tab::loop_range`/`loop_first`, used by `poll_loop`, `loop_start` and
  `goto_measure`. Test `a_looped_beat_selection_loops_just_those_beats`; the count-in test
  now expects the selected note rather than the bar's start.
- Browser: Help › Check for updates is available in the wasm build too. `update::fetch_latest_web`
  uses the page's `fetch` (GitHub's API allows it), awaited on the event loop, with the same
  answer checks as the desktop's thread. The browser still does not check automatically (it
  always serves the latest build). The `updates` module and field are no longer desktop-only;
  `midi_input` and the M27 media sync are gated out of the wasm build, which compiles again.

## 2026-12-02 — M27: the linked media's sync points drive playback

- Rebased `m27-play-along` onto main (M26 is merged there).
- `app/media.rs`: typed `MediaState` (local file or YouTube video, enabled, muted, volume,
  sync points), read tolerantly from the song's media payload and sanitized. Sync points
  carry the measure's played pass (`occurrence`), so a point can sit in a repeat's second
  pass.
- `playback/media.rs`: the points retime the sequence before it is split between the main
  output and MIDI-out ports; points that no longer fit play the score at its own tempo and
  are reported once. No count-in while media is linked. A media edit, undo or redo
  retimes in place instead of stopping playback (`EditEffect::MediaState`).
- Tests: repeat-pass resolution, payload round trip/tolerance/clamping, retimed main
  sequence and count-in, misfit points reported once, a media edit with undo/redo reaching
  playback.
- craft-audio's README read for the decoder question (`docs/milestones/m27-handoff.md`, maintainer
  decisions); no dependency added.

## 2026-12-02 — craft-audio: recordings decoded, audio exported in five formats

- Maintainer decision: use craft-libs' craft-audio for decoding (and its encoders for the
  export); its symphonia fallback (MPL-2.0) is accepted. Pinned to commit `092a2c6b`.
- `gscore_audio::decode_recording`: streams craft-audio's decoder into 16-bit stereo with a
  min/max overview per 512 frames; size, length and rate checked while decoding; malformed
  input is an error. A 7.8-minute MP3 decodes in 0.9 s in a debug build once craft-audio
  and craft-media are optimized there (34 s before); M4A, Ogg and WAV checked as well.
- `AudioFileFormat` and `write_audio_file`: File › Export › Audio is a submenu (WAV, FLAC
  24-bit, MP3, Ogg Vorbis, M4A/AAC, the lossy ones at 256 kbit/s); `gscore-cli wav` takes
  the format from the output's extension. WAV keeps its streaming writer; the others
  render into memory and encode as a whole. Stems stay WAV.
- Tests: decoder (WAV stereo/mono/5.1, Ogg, broken input, limits, cancel), every export
  format decoding back to the song, an MP3 export from the app's task, a FLAC from the CLI.

## 2026-12-02 — M27: a linked recording plays along

- `recording_voice.rs`: the recording is a voice of the synth engine. It reads the
  scheduler's piece time every block (the recording's time once the sequence is
  synchronized), so seeks, loops and holds need no seek of their own; more than 40 ms off
  it jumps with a 5 ms fade, and it fades out on pause and stop. Mixed after the tracks,
  before meter and limiter, held back by the plugins' latency. Practice speed keeps the
  pitch with a two-grain overlap-add whose new grain is lined up within 10 ms (WSOLA);
  plain overlap-add made a 440 Hz sine 453 Hz at half speed. Nothing allocates or frees on
  the audio thread.
- App: File › Link a Recording… / Unlink the Recording (undoable). The linked file is
  decoded on a worker, a stale decode is dropped, and volume and mute reach the engine. A
  MIDI output cannot play it: said once.
- Tests: pitch and level at 50/75/125 %, seek, fade, resampling, mute; the engine plays
  pulses where the synchronized piece puts them at 100 % and 75 %; the app decodes a linked
  file once and drops a stale result.

## 2026-12-03 — M27: the sync strip

- `app/media_strip.rs`: while a song links a recording, a strip above the song grid shows
  its waveform, the score's bars where they play now, the sync points as flags and the
  playhead, with Play along, mute, volume, tap-along, Clear Sync Points and zoom. Flags
  drag (one undo step, between their neighbours); click seeks; right-click pins the
  cursor's bar or removes a point. Tap pins the next bar after the last point heard.
- `gscore_play::resolve_point` shares the tick resolution of `MediaSync::new`.
- No count-in while a recording plays along, with or without sync points.
- Tests: point placement keeps the map valid, taps walk repeated passes, drag bounds,
  nearest pass, labels; the strip in the app (Clear and its undo) and its snapshot.

## 2026-12-03 — M27: automatic sync

- The maintainer found placing bars by hand too hard. `gscore_audio::align_recording`
  matches the score with the recording: chroma (pitch classes) and onsets of both, a
  subsequence DTW (score whole, recording from anywhere; coarse, then banded at 50 ms),
  then each bar lined up with a 5 ms onset curve at the local tempo on each side. Bars
  where no note starts are left to the sync's interpolation. Synthetic recordings (an
  intro, tempo changes, 48 bars) land within 5 ms; a rendered song in the app within 40 ms.
- The app syncs a newly linked recording by itself once decoded (one undo step);
  **Sync Automatically** in the strip runs it again. Tap-along is gone.

## 2026-12-03 — M27: automatic sync on real mixes

- The maintainer could not sync a song: markers on every bar covered each other at the
  whole-recording zoom (bars 1–4 hidden under 5) and a dragged marker could land on its
  neighbour. Flags are now labelled only where there is room (others are handles), the
  marker nearest the pointer is taken, a drag keeps 8 points from the neighbours, and
  Ctrl + wheel zooms around the pointer.
- On a real band mix (distorted guitars, 16-track score) the warping path raced and lagged
  (bar-to-bar tempo ×0.5–×1.4). Two passes now: a free path gives the overall tempo, the
  score is stretched to it, and every change of speed against it costs 0.4. Result on that
  mix: bar 1 within 40 ms of where the music starts, tempo ×1.00 ±1 %, a ritardando at the
  end kept. A drum stem of another song: ×1.00, its first hit placed within 10 ms.
- `gscore-cli sync SONG RECORDING` prints the bars found (for checking real recordings).

## 2026-12-03 — M27: bars placed by hand guide the sync

- Muted tracks were left out of the sync (it used the player's sequence): a song whose intro
  is played by a track muted in the file lost its first bars. `gscore_play::sync_sequence`
  takes every track.
- The overall tempo now comes from the ends of the free first pass, not the median of its
  bar tempos: on a dense mix the median can be well off, which squeezed the whole song.
- Sync points carry `auto` when the sync placed them. Dragging or pinning clears it; a new
  automatic sync keeps those points, passes through them, searches within 2 s of the path
  they give and is drawn toward it (fading with distance), and snaps them onto the onsets.
  Earlier the maintainer's corrections were thrown away by the next sync.
- A marker is grabbed where the button went down, not where the drag was recognised (it
  took several tries to catch one).
- `gscore-cli sync --pin BAR=SECONDS` for checking with hand-placed bars.
- Note for later checks: separate stems of one song need not start in step, so one stem
  is no reference for another.

## 2026-12-03 — M27: bars between placed ones follow the music

- The maintainer saw the bars between hand-placed ones spaced evenly; with a band that plays
  without a click they are off. The pull toward the straight line between placed bars now
  fades within about 2 s of them (it was 30 s, so it held all the way between bars placed
  a few bars apart), and with placed bars a change of speed costs 0.2 instead of 0.4: they
  hold the overall tempo, the music decides in between. The search also widens away from
  them. Test: 48 bars, each at its own tempo (±15 %, drifting), under loud noise, a placed
  bar every 8: all bars within 30 ms (were up to 0.6 s off).
- The overall tempo is now the median of tempos over spans of 30 s or more (a third of a
  short song): the free path's ends were wrong on a mix with a quiet intro, which put bar 1
  in the intro.
- A wider note search (a share of a beat) was tried and dropped: on a drum stem recorded to
  a click it moved single bars onto fills.
- Bars may start before the recording (pickup bars): signed sync times, a lead the piece's
  clock runs ahead of the recording, two seconds before the recording in the strip.
- Steady tempo (maintainer's idea): a per-song setting for bands that played to a click. With
  it, the bars between placed ones are interpolated by the written tempo after the match
  (the placed ones still snap to their onsets), and the match keeps the long pull and the
  higher speed-change cost outside them. Test: a click band with seven bars played
  otherwise than written; steady puts them within 5 ms, following the music does not.
  `gscore-cli sync --steady`.

## 2026-12-03 — M27: the recording in the grid; the band's tempo heard section by section

- The grid's Master row draws the linked recording per bar (each bar's first pass in its
  column), the sync points as lines, the position as a white line, faint bar lines; the
  repeat signs and endings moved to the measure ruler for every song (small notation-style
  signs on the bar edges; an ending wins over the bar number when both do not fit).
- A click on the waveform keeps its exact place: the line stays there, the cursor goes to
  the nearest beat, Play starts from the place (Playback::set_exact_start) and Stop
  returns to it. A click on a stopped waveform also works before the song was first played
  (the strip's own synchronized sequence, not playback's).
- Drift after every hand-placed bar (maintainer, on a dense metal mix): the band's tempo
  against the tab changed from section to section (about 4 % faster in the first half, up
  to 3 % slower near the end), and the free path's overall tempo was itself 3 % off; the
  search then drifted a beat within about nine bars after each placed bar. Now the tempo
  is heard: in 20 s windows along the free path, the onset curve's self-similarity at a
  bar's lag gives the bar as played (median of three windows), and the score is stretched
  to it section by section before matching. Measured against a ground truth fitted from a
  render of the tab (all tracks; the file mutes the intro guitar): with two bars placed
  at the start, the median error went from 5.8 s to 0.5 s; without, from 4.2 s to 1.9 s.
  Still not good enough on that mix: matching against the tab rendered as audio (instead
  of the symbolic chroma) halved the free path's error in a test; next step.
- Tried and dropped for now: a score-informed beat tracker (dynamic programme over the
  onsets): it locked dense riffs onto off-beats unless kept near the path, and then did not
  beat the path.
- A drum-stem passage (bars 79-93 of a test song recorded to a click) can now land half a
  beat early in the free sync; Steady tempo keeps it.

## 2026-12-03 — M27: landmarks (entries and stops) before the search

- The maintainer's check of the windowed "ground truth" showed it a beat late from bar 49
  on: its 20 s windows jumped by a beat where a riff repeats every beat. The numbers of
  the section-by-section tempo (the previous entry) were measured against it; dropped as a
  measure.
- The maintainer's question: why is a moment as clear as the band crashing in (bar 80 of a
  dense metal song, visible in the waveform) not found? The matcher weighs every frame
  alike; on a riff that repeats, the path drifted 1.2 s past it. Now **landmarks** come
  first (`align_landmarks.rs`): in the score, where more parts sound at once after a
  stretch with fewer (a part count, not loudness: in a render one guitar's held chord in
  the bar before is as loud as the band), or everything plays on after a gap of 0.25 s;
  in the recording, where the level rises 5 dB or more against the 1.5 s before, or after
  a dip of 20 dB. They are paired by a chain (dynamic programme) through the bars placed
  by hand, each pair near where the first path expects it, the tempo between pairs
  within 10 % of the overall one (estimated again from a long first chain: the first
  path's was 4 % off). A run of four like entries near the end of that song is thereby
  matched as a whole, not shifted by one. Each pair settles on the onsets (±0.25 s, the
  notes around it weighted by nearness): a drum stem rises a beat before the score's part
  count does.
- Where the search on its own already places every landmark's bar within 40 ms, it
  stands (a slowing last few bars of another song were straightened by a search bound to
  a single landmark); else the landmarks guide a second search like bars placed by hand,
  at the unguided step penalty.
- Stops (everything ends) as landmarks were tried and dropped: endings ring out, fade, or
  the recording goes on past the tab (an unfinished mix by 6 s).
- The section-by-section tempo stretch is gone again: it put 15 bars of a click-based
  drum stem half a beat early; with the landmarks the two reference songs match their
  references exactly, and the metal song keeps bar 80 on the crash with or without bars
  placed by hand.
- Maintainer: correcting one marker and syncing again moved good bars far ahead, off the
  landmarks. With a bar placed by hand, the whole song was searched again, near the line
  through all guides, with a looser step penalty; one bar placed at the start moved bars
  90 bars later by 0.24 s. Now a placed bar corrects its neighbourhood only: the sync runs
  without the placed bars as well, and takes the guided bars only between each placed bar
  and the anchors (landmarks, other placed bars) next to it; the anchors and everything
  beyond keep the result without them. The landmarks are looked for along the first path
  either way, so they are paired the same.

## 2026-12-03 — M26: craft-libs evaluated again, from the source

`docs/milestones/m26-evaluation-craft-libs.md` rewritten from craft-libs `main` (`dd63284`, 250 crates): READMEs,
manifests and code of the crates that touch us, dependency trees with `cargo tree`, and
`craft-platform` + `craft-dialogs` compile-checked with Rust 1.100 (17 s; no egui in their
tree). Findings: the UI crates are on egui 0.37 now, but on the fork `storytold/egui` (28
patches, one pinned revision an app must patch in too). Toolkit-free crates work next to our
crates.io egui; `craft-dialogs` + `craft-platform` cost about 25 new crates (ICU through
`craft-i18n`). Proposal: those two (main-thread dialogs for macOS, a changed-on-disk check
before Save, owner-only token file on Windows), synthetic input and named controls in our
own channel, `craft-print` once printing is scheduled. Not tried: GuitarScore on the fork.
No dependency added.

## 2026-12-03 — M26: settings in `config.toml` through craft-settings

The settings file is `config.toml`, kept by `craft-settings` (`settings_file.rs`). Before,
one value that did not fit (or a typo) loaded all defaults, and the next save wrote them over
the user's file; an older build dropped the keys a newer one had written. Now a bad value is
reset alone and reported, a damaged file is moved aside (`config.broken-<time>.toml`) and
`config.toml.bak` keeps the previous version, a file from a newer build opens read-only,
unknown keys and comments survive, two instances merge (recent files as a recent list, saved
tones and shapes by name, the window and open tabs whole), saves are debounced and retried.
`GUITARSCORE_CONFIG_DIR` moves the whole settings folder (keymap and connection file too);
empty keeps everything in memory. The browser keeps `config.toml` in `localStorage`.

The old `settings.json` is imported on the first start, value by value (turned into a TOML
document so the same repair applies), and left in place. Checked on a copy of a real
206 KB settings file: imported with no value reset, read back equal, 123 KB of TOML;
`tones list` reads either file. Lockfile: ICU 2.4 → 2.3 (`craft-i18n` pins `~2.3`; `idna`
accepts it). Not checked here: the browser build of the app (it fails on `main` for reasons
fixed on `m27-marker-keys`); `gscore-session` builds for wasm.

## 2026-12-03 — M26: the keymap on craft-keymap

`gscore-edit`'s keymap is now `craft-keymap` (without its egui feature; it builds for wasm
and passes the layers check). The built-in keymap is written in its chord form (`Cmd+Z`,
`Shift+G`, `+`, `IntlBackslash`); `Cmd` is ⌘ on macOS and Ctrl elsewhere, and menus and
tooltips show the platform's labels (`⇧⌘Z` on macOS, `Ctrl+Shift+Z` elsewhere). Step entry is
a context; fret digits and note letters are one command per value (`enter_fret
{"digit":5}`). The system's chords (Alt+F4, ⌘Tab) cannot be bound.

Key presses come from egui's `Key` events now, with the text they typed, through
`craft-keymap`'s `Layout` and `Matcher`. Letters and punctuation keep the typed-character
rule; digits also go by the key's position, so AZERTY's unshifted digit row enters frets
(maintainer, 2026-12-03). Shift+digit enters the fret too, as AZERTY users typed it before.
On AZERTY the 6 key types `-`, which stays "duration longer". `<` (fade in) is bound as the
ISO key and as Shift+, for US keyboards. We do not call `Layout::adjust`: it takes the keys
at the US bracket positions as brackets until one is typed, and German `+` is one of them.

The user's shortcuts are `craft-keymap` overrides in `config.toml` (`shortcuts`). The old
`shortcut_overrides`, and a `keymap.txt` (or the file the settings named; a whole keymap,
so what it left out stays unbound), are imported once with `settings.json`. `gscore-cli
keymap --check` is gone (no keymap file is read any more); `gscore-cli keymap` lists the
keys as this platform writes them. Tests that typed a fret as a bare text event now send the
key press and its text, as a keyboard does.

## 2026-12-03 — M26: file dialogs through craft-dialogs

The thirteen native file and folder dialogs no longer run a blocking rfd dialog on a worker
thread. `Tasks::ask` queues a `craft_dialogs::FileDialog` with a continuation that turns the
chosen paths into the `Event` the job used to send; `show_dialogs` at the end of `ui` shows
it on the main thread with the window as parent, and `poll` takes the answers. On macOS this
is what Open… needed (rfd's dialogs must run on the main thread; a modal loop inside winit's
handler can abort the app). A dialog that cannot be shown is reported as an error instead of
looking like a Cancel. The tone file read and write after a pick now run on the main thread
(they are capped at a few hundred KB). `spawn_dialog` and `Event::DialogFailed` are gone.
rfd comes only through craft-dialogs (XDG portal backend, no GTK fallback). Checked with
craft-dialogs' override in a unit test; not yet tried on Windows or macOS.

## 2026-12-03 — M26: ask before saving over a file changed on disk

A tab now keeps its file's `craft_platform::watch::FileStamp`, taken before the open reads
the file and after every save. Save compares it with the file on disk; if another program
(Guitar Pro, a sync folder) wrote the file meanwhile, an in-app question offers Replace,
Save as… or Cancel instead of overwriting it silently. Only content changes count (length,
modification time, inode; not a Unix ctime-only change), and a deleted file is saved again
without asking. Desktop only. Test: `saving_over_a_file_another_program_changed_asks_first`.

## 2026-12-03 — M26: a score page like the system

`ThemeChoice` has a third value, `System` ("Like the system" in the settings, "Score like the
system" in the View menu): the page is dark when the desktop asks for a dark appearance. On
Linux and the BSDs `craft_platform::appearance::Watcher` reads the XDG Settings portal
(winit reports no theme on X11 and Wayland) and wakes a frame when it changes; it starts
only once the choice is made. Windows, macOS and the browser use egui's `system_theme()`.
The practice drawer's "Dark score" tile shows the page as drawn and sets Light or Dark.
Default stays Light. Checked: the portal on the dev desktop answers "prefer dark".

## 2026-12-03 — M26: a private control token file on Windows

The control channel's connection file (address and token) was mode 0600 on Unix but on
Windows inherited its folder's access list. `gscore-automation` now writes it through
`craft_platform::owner_only::create_private_file` (owner and SYSTEM only from the moment it
exists; Windows-only dependency) and refuses to read one another account could read
(`read_with_sddl` + `foreign_access`). This runs Windows' own tools (PowerShell, whoami), so
writing and reading the file takes a moment longer there. Compile- and lint-checked for
Windows; not run on Windows yet.

## 2026-12-03 — M26: an app log

No logger was installed, so what eframe, winit and wgpu log (a GPU fallback, a lost device)
went nowhere. `main` now installs `craft_platform::logs` (stderr plus a file, `RUST_LOG`
directives, default `warn,gscore*=info`) and, after the arguments are read, attaches
`gscore.log` in `gscore_session::default_log_dir()`: `logs` beside the crash reports, or
inside `GUITARSCORE_CONFIG_DIR` when that is set (empty: no file). Each start keeps the
two runs before as `gscore.1.log` and `gscore.2.log`. The first line names the version and
the file; a failed start ("cannot start GuitarScore") is logged too. Checked by starting the
binary without a display: the log holds both lines, and a second start rotated the first.

## 2026-12-03 — M26: quitting through craft-quit; the close check in `logic`

On macOS an eframe app that leaves by closing its window can crash at exit (AppKit's Touch
Bar observer of the dropped view raises an Objective-C exception). `close_window` now runs
the exit work and calls `craft_quit::quit()` there (`NSApplication terminate:`); other
platforms send `ViewportCommand::Close` as before. `finish_exit` runs once (`exited`), since
`on_exit` may still follow and would otherwise save "no open files".

The close check (`handle_close_request`) moved from `ui` to `eframe::App::logic`, which also
runs while the window is minimized or hidden. Before, a close then (logging out, the
taskbar's Close) was not held, and `on_exit` removed the recovery folders of unsaved songs.
When the check holds a close, it also unminimizes, shows and focuses the window so the
question is seen. Tests: `a_close_with_unsaved_changes_is_held_and_shows_the_window`,
`the_exit_work_runs_once_and_keeps_the_open_files`. macOS lint-checked only.

## 2026-12-03 — M26: the safe save, settings and exports through craft-atomic

`gscore-session::save`, `save_json` and `export`, and the app's `write_export` (PDF, MIDI
and GP files) now write through `craft_atomic::atomic_write` instead of their own
temp-file-and-rename. The read-back and the loss check of a save stay ours, and the `.bak`
of the first overwrite is still taken by us (before the write; a failed write then only
leaves a backup equal to the file). What the switch adds: on Windows a rename that an
antivirus or indexer holds is retried with backoff (the app's exports and `save_json` gave
up, and `save_json` even deleted the old file before a second rename); `F_FULLFSYNC` on
macOS; a symlinked song is written through instead of being replaced by a plain file; the
file's permissions and (macOS) extended attributes are kept; the directory flush is theirs.
The connection file (`gscore-automation::connection::write`) uses it too on Unix, with the
private 0600 mode restored after replacing a file a person or an older version left
readable; on Windows its owner-only stage stays ours (`owner_only`) and only the rename is
retried. Not done: sweeping stale `.craft_tmp` files at startup — we have no folder of our
own that saves always land in (the recovery journal has its own checksummed writer), and
sweeping the user's song folders is not ours to do.

Tests: `an_overwrite_keeps_the_files_permissions` and
`a_save_through_a_symbolic_link_keeps_the_link` (both failed on the old code),
`a_rewrite_makes_a_readable_file_private_again` (gscore-automation);
`gscore-session` wasm build checked. Windows and macOS clippy still to run for this step.

## 2026-12-03 — M26: GP7 and TuxGuitar containers through craft-zip

`gscore-gp` reads and writes ZIP containers through `craft-zip` now: GP7 `.gp` (score,
`PartConfiguration`, `LayoutConfiguration`, `BinaryStylesheet`, the embedded backing track),
TuxGuitar `.tg`, and the GP7 fingerprint. One new `io/archive.rs` holds the limits
(`craft-zip`'s preflight of the end records and central directory, at most 4096 entries,
8 MiB of central directory, 1024-byte names), the duplicate-name refusal and the read
wrapper; every entry read is also charged to one 128 MiB total per file, the cap the BCFZ
side already had (before, `score.gpif` and the audio each had their own 128 MiB). A GP7
file with two entries of one name is refused rather than read as whichever one `zip` kept.
Writes use `craft-zip`'s deterministic writer (1980-01-01 on every entry, deflate 6), so a
song still saves to the same bytes; it also refuses duplicate names, so a hostile backing
track path cannot shadow `Content/score.gpif`. `zip` stays a dependency of the tests only.
Reads are still capped at 64 MiB of input in `gscore-io`. `cargo xtask corpus`: 6 GP7 files
saved and compared, 0 new losses, 0 known losses left. Tests:
`an_archive_with_two_entries_of_one_name_is_refused`, plus the existing 145 of
`gscore-gp`, `gscore-io`'s hostile files and the CLI goldens.

## 2026-12-03 — M26: craft-testkit for the hostile-input sweep, craft-xtask's SHA-256

`gscore-io`'s `truncated_and_mutated_files_never_panic` now makes its damaged files with
`craft_testkit::hostile::hammer`: every truncation of each DADGAD export (GP7, GPX, GP5),
then 400 rounds per file of bit flips, random bytes, extreme values in either byte order and
deletions, each case on a worker thread with a time limit, so a reader that hangs fails the
test instead of stalling it; a failure names the edits and the length, and the seed makes it
repeatable. The check for a panic caught inside `gscore-io` stays (it is still a bug, not a
pass). The full sweep takes about 58 s, so `cargo xtask ci`'s runner sets
`CRAFT_HOSTILE_DIVISOR=10` (craft-testkit's own knob) and the test runs 5.7 s; GitHub's
`cargo test --workspace` keeps sweeping everything, and `CRAFT_HOSTILE_DIVISOR=1 cargo test
-p gscore-io --test test_testdata` does so locally. `craft-testkit` is a dev-dependency only.

`xtask`'s hand-written SHA-256 (173 lines, `xtask/src/sha256.rs`) is gone: the SoundFont
check, the manifest and the hashed file name use `craft_xtask::fetch::sha256_hex`. `xtask`
is no longer dependency-free: the `fetch` feature brings craft-atomic, flate2, sha2, tar and
unicode-normalization, which is a build tool's cost, not the app's. `cargo test -p xtask`
(15 tests) passes. Not taken: craft-xtask's layer check, which has no policy table for our
extra rules (restricted crates, `std::fs` in the core crates, wasm).

## 2026-12-03 — the browser build compiles and passes its smoke test again

`cargo xtask web --smoke` failed on `main` and on this branch: the M27 work left three
desktop-only pieces used by code that compiles for wasm. `tasks.rs` re-exported
`recording::HandPlaced` ungated; `editing.rs` called `clicked_tick()` (the sync strip's
clicked place); the grid called `master_wave()`. The strip and its recording do not exist in
the browser (M27 is desktop only), so: the re-export is native-only, the clicked place is
`None` there, and the grid has an empty `MasterWave` type and draws no wave (`master_wave`
delegates to `master_wave_desktop`). `app/media.rs` allows dead code on wasm (the song keeps
its media state as the opaque string it is saved as; the parsing helpers are never called).
The stripe panel and `sync_recording` were already gated. Verified end to end: wasm 14.23 MiB
raw (5.05 MiB gzip, 3.55 MiB brotli), the SoundFont loads, Space plays and stops, the crash
screen and the next visit's restore work, a new build takes over, and the worklet sounds.
Five older wasm-only dead-code warnings remain (plugin list, update question, export
followers, plugin folders) and are left for now.

## 2026-12-03 — M26: a real save dialog in the browser (File System Access API)

Saving a song in Chrome or Edge now opens the browser's save dialog and writes the file where
the person puts it; a second Save writes that same file without asking. The dialog must open
during the person's gesture, so `Tasks::pick_save_file` opens it at once and keeps the chosen
`FileSystemFileHandle` by name (`src/browser_save.rs`, wasm only); the background save writes
the bytes through it when they are ready (`createWritable`/`write`/`close`, so a failed save
leaves no half file). A browser without the API (Firefox, Safari), or one that refuses the
dialog, downloads as before; a dialog the person cancels saves nothing. Exports still
download. Not tried in a real browser yet (headless Chromium has no picker; the smoke test
covers only the download path).

`craft-platform`'s `browser_files` is **not** used, after measuring it: force-linking its
picker and save grew the wasm by 17 KB (14.23 → 14.24 MiB raw; the ICU code is in the tree
but not linked), so size was not the reason. Its `Files::save` needs the bytes when the
picker opens, which a background save cannot give it (the same reason it must be called in
the gesture), so the pick-now/write-later flow had to be written anyway; and its picker reads
files through rfd's web `read`, which panics on a failed read — the panic our `read_web_file`
was written to avoid, and a panic aborts the wasm instance.

## 2026-12-03 — M26: synthetic clicks, keys and drags on the control channel

`ui.click`, `ui.key` and `ui.drag` are new methods (docs/automation.md): the app turns the
parameters into egui's own events (`PointerMoved`, `PointerButton`, `ModifiersChanged`,
`Key` and `Text`) and hands them to the next frame in `eframe::App::raw_input_hook`, as a
person's input arrives. The request is answered after that frame has drawn, so the reply is
the state the click or key produced. Positions are egui points; the key names are egui's
(`A`, `0`, `Enter`, `Left`, `F5`, with `Esc`/`Return` too), and a key sends its text like a
keyboard does unless the key is named. One input in flight; hostile parameters (wrong types,
an unknown key or button, a non-finite point, counts over 3 or steps over 200) are
`bad-params` with the field named. Tests: the parameter and event tests in
`app/control/input.rs`, and `an_injected_click_reaches_a_widget` (the events go through a
real `egui::Context` and click a button). Not here: `ui.find` by accessible name — egui
0.37 lets only the platform adapter read its access tree, which is one of craft-libs'
fork patches; and `egui_kittest` 0.37 does not run `raw_input_hook`, so the app's frame
cannot be driven by these in a test (only against a running app over the channel).

## 2026-12-03 — M26: MIDI import with craft-midi

A Standard MIDI File (`.mid`, `.midi`) now opens as a song (craft-midi reads it; the mapping
is ours, `gscore-gp/src/io/smf.rs`): one track per MIDI track with notes (a track's channel-10
notes become a separate percussion track), the first tempo and every time signature into the
measure headers, and the notes on a standard-tuned six-string guitar — each note on the
free string with the lowest fret, a chord's notes on different strings, an octave shifted into
the guitar's range where none fits (counted, not reported yet) — or, on the drum channel, on
the kit's strings with the MIDI note as the articulation. Starts and ends snap to a 16th-note
grid; a beat takes the longest standard duration that fits (dots included), and notes
crossing a beat or a barline are tied on. `FileFormat::Midi` is read-only (save as GP7); the
open dialog offers `.mid`/`.midi`. Checked by importing Guitar Pro's own MIDI exports of the
test songs (`testdata/basic/*.mid`: 1 to 18 measures, up to 6 tracks with a drum kit) and by
unit tests with hand-built files (chords, whole notes, ties over the barline, 3/4, drums, a
file without notes). Not yet: choosing the tuning or the quantization, pitch bends and
controllers, lyrics, markers, and a notice for octave-shifted notes.

## 2026-12-03 — M26: the browser save dialog, synthetic input, MIDI import; chain blocks looked at

Three items of the accepted plan landed today after `craft-atomic` and `craft-zip` (each has
its own entry above): the browser's real save dialog (`src/browser_save.rs`), `ui.click` /
`ui.key` / `ui.drag` on the control channel, and MIDI import (`gscore-gp/src/io/smf.rs`).
`craft-platform`'s browser files and `craft-audio-dsp`'s chain blocks were examined and not
used as offered: the first wants the bytes at picker time and reads through rfd's panicking
`read`; the second is block-based where our chain is per sample. Both reasons, and what to do
instead, are in `docs/milestones/m26-evaluation-craft-libs.md` and `docs/milestones/m26-handoff-craft-libs.md`.

## 2026-12-03 — MIDI import: the right instrument, 24 frets, and no silent transposition

The first MIDI import put every melodic track on a standard guitar with 22 frets, so a bass
part was moved up an octave and a keyboard's high notes down, silently. Now a bass program
(General MIDI 32-39) gets a five-string bass (string 1 = G2 down to B0), the guitar keeps 24
frets (the model's default track), and any note outside the instrument's range is counted and
said in the song's notices ("N note(s) … moved by an octave"), as is a keyboard or synth part
being put on strings at all (GuitarScore has no pitched tracks without strings yet — the
backlog item). Tests: `a_bass_keeps_its_low_notes`,
`a_note_beyond_the_frets_is_moved_and_said_in_the_notice`.

## 2026-12-03 — MIDI import: keyboard and synth parts become pitched tracks

A MIDI track whose program is not a guitar or a bass is now a pitched track, as Guitar Pro
keeps a voice's or piano's notes: on the stand-in guitar tuning, each note at the string
whose open pitch is nearest below it (the smallest fret of 0 or more) and with a negative
fret below the lowest string, so every pitch is exact — C7 stays 96 and C2 is fret −4 on the
low E. The track carries GP7's `voice` instrument type and the program's name, with standard
notation on and tablature off (`TrackSettings`), so it draws no tab and no "?" frets; layout
and playback already compute a negative fret's pitch (`written_pitch`, since 2026-11-06; see
`docs/gaps.md` item 2). Checked: the model's `written_pitch` on a hand-built MIDI file gives
96 and the track is `InstrumentKind::Other` with no tablature; a GP7 write-and-read keeps
both pitches and the type; `gscore-cli info`/`dump`/`render` on a C7 file show "Piano",
"no tablature" and a treble staff. Guitar and bass programs are unchanged (octave shifts,
now said in the notices). A MIDI track whose notes span several channels (a format-0 file keeps
a whole arrangement in one track) becomes one GuitarScore track per channel, each with its own
program, name and placement — so a format-0 file's piano, bass and kit come out as three
tracks rather than one with the loudest channel's instrument. Test:
`a_file_that_keeps_its_channels_together_gets_a_track_each`.

## 2026-12-03 — a drum track's kit choice is heard

Choosing another drum kit (the percussion bank's programs, "0 Standard", "8 Room", "25
TR-808", ...) changed nothing: `gscore_play::sound_events` deliberately skipped the program
change for percussion tracks, so the synthesizer stayed on the SoundFont's standard kit
(bank 128, program 0) and MIDI devices never saw the kit either. A kit is exactly a program
change on the percussion channel — RustySynth's `set_patch` picks the percussion bank's
preset by it — so the program is now sent for drums too. Second fix: the Sound chain
window's tone showed a drum track's chain as the drum bus even when the song gave the track a
tone of its own, so a chain chosen for the kit looked like it had not taken; the bus is now
the fallback only when the track has no chain. `gscore-play`'s golden event lists gained the
one `program ch9 0` line per excerpt (the standard kit, what the synth played anyway), and a
new test `a_drum_tracks_kit_is_a_program_change` holds it.

## 2026-12-03 — MIDI import keeps the file's mix

Opening a MIDI file set every channel to Guitar Pro's defaults (volume 104, centre pan,
no sends), dropping the file's own mix. The first volume (controller 7), pan (10), reverb
send (91) and chorus send (93) of each channel are now kept in its `MidiChannel`, so the
mixer strips start where the file put them; a file that changes its mix during the song
keeps the first value (a song holds one value per channel). Test:
`the_files_volume_and_pan_are_kept`.

## 2026-12-03 — room above a system for very high notes

A very high note (a MIDI-imported keyboard's C7, a high fret) could run into the title, a
section name or the system above: the system's room above its **top** staff was taken from
its rows of marks only, and a system without marks (the common case) reserved none, so the
note's ledger lines climbed past the system's top. The room is now the rows or the notes'
reach, whichever is more, plus half a staff space for the beam over a beamed high note, for
every staff including the top one. Verified on `note_lengths.gp` with a fret-48 note: it
stood in the title before, and sits below the header now. Test:
`a_high_note_above_the_top_staff_takes_its_room` (the system grows by the reach); the SVG
goldens were regenerated (only y positions and the height change — 96.42 → 99.42 mm on
`steel_guitar_dadgad`, every glyph the same).

## 2026-12-03 — a drum track's kit in the sound chain window

The chain window's first box named a drum track's source "MIDI 0: Piano": its program is a
kit, not a melodic program. It now says "Drum kit / 0: Standard" (or the kit the track
chose), and the tone combo's hover names the kit too (`tone_picker::drum_kit_name`). The
percussion bank's presets themselves (Tone presets → "Drum kits": Standard, Room, Power,
Electronic, TR-808, Jazz, Brush, Orchestra, Sound effects) were and are in the track panel;
the snapshot `sound_chain_drum_kick` holds the new label. Noted for later (asked
2026-12-03): the *sounds* of the kit — woodblock, steel drum, and the other General MIDI
percussion notes — are not in that list; a percussion note is chosen on the track (the drum
tab, the drum map window), not as a track program, so a list of them belongs in the note
tools rather than the tone presets.

## 2026-12-03 — M27: markers by keyboard and double-click; the web build compiles again

Landed (`app/media_marks.rs`), after alphaTab's sync editor: every played bar's start on the
strip is a marker (each pass of a repeated bar its own). A click chooses one and gives the
strip the keyboard (a press elsewhere or Escape gives it back). ← / → step through markers,
Shift + ← / → through sync points, Alt + ← / → move the chosen one 10 ms (with Shift 100 ms;
a bar without a point becomes one; one undo step for a row of moves), Enter or a double-click
pins or unpins it, Delete unpins it. App test drives all of it through egui events.

Fixed: the Preview workflow failed on main since the Master row (`693aafd3`): the browser
build referenced the native-only strip and recording task. `app/media_strip_web.rs` stands in.

Open: GP8 sync points into the app, step 4 (browser, YouTube), `cargo xtask ci`, corpus.

## 2026-12-03 — M27: Guitar Pro 8 backing tracks

Landed (`app/media_gp8.rs`): a GP8 file that embeds a backing track opens linked to it, with
its sync points (padding taken off, frames at 44,100 Hz, a point inside a beat moved to the
beat's start, a different tempo after the last point as one more point at the last bar). It
is part of the file as opened: not an edit, nothing to save. Save writes our points back as
GP8 `SyncPoint` automations; a map built from them equals ours within 0.1 ms (unit test), and
an app test opens such a file, moves a point, saves and reads the moved point back.

Open: embedding a separately linked recording in a GP file; a check in Guitar Pro 8 itself.

## 2026-12-03 — M27: a linked recording is saved into the file

Landed: Save embeds a recording linked from its own file as the `.gp` file's Guitar Pro 8
backing track (`gscore-gp` `set_backing_track`: `<BackingTrack>` after the master track,
`<Assets>`, `Content/Assets/backing-track.<ext>`), with our sync points counted from where
bar 1 is pinned. The save worker reads the recording; over 48 MiB it is left out and the
save says so. The link stays in the notes; a missing linked file plays the copy in the song.
The GP7 writer now puts `<AudioTracks>` after a backing track, as Guitar Pro 8 does.
`cargo xtask ci` and corpus green.

Open: opening such a file in Guitar Pro 8 (the file keeps the GP7 version header).

## 2026-12-03 — M26 closed: ui.find, browser exports, four chain blocks

Landed on `m26-craft-libs`:
- Ties: a tie entered far from the last note fills every beat between with tied notes, as
  Guitar Pro does (`gscore-model` `edit/beat_flags.rs`, one undo step); the earlier "hold
  across a rest" change was reverted. Playback and the GP7 writer need no special case.
- `ui.find` and `ui.click` by name, on crates.io egui (`app/control/access.rs`): the pass's
  AccessKit nodes, matched by name (case, spaces and a trailing ':' ignored), role,
  `within` an ancestor and `index`; covered controls refuse a click. MCP tools
  `guitarscore_find_control`, `guitarscore_click`, `guitarscore_press_key`. A copy during
  synthetic input stays off the system clipboard.
- Browser exports ask where to save (Chrome, Edge), as Save does; a download otherwise.
- Chain blocks: gate (linked, hold, hysteresis), tremolo, phaser (4 all-pass stages, stereo),
  flanger (swept 0.3–5.3 ms, stereo). Wire format `GSS3`. Not on a bus.

Decided: stay on crates.io egui; ⌘Q on macOS left as a known gap.

Open: the maintainer listens to the blocks and tries the list in `docs/milestones/m26-handoff-craft-libs.md`
("M26 closed").

## 2026-12-03 — M27 step 4: a linked recording in the browser

Landed (branch `m27-browser-recording`): File › Link a Recording… in the browser build. The
picked file goes into the site's Origin Private File System (`recording_store.rs`, keyed
by size and name, six recordings / 1.5 GB, index in `localStorage`; a browser without the
storage keeps it for the page). `decodeAudioData` decodes it at 48 kHz into a
`Recording` (`gscore_audio::recording_from_channels`); the 16-bit samples move to the
worklet (`recording`, `recording-mix` messages), which plays them with the desktop's code.
The sync strip, markers and master-row waveform now build for the web too
(`media_strip_web.rs` is gone). A GP8 file's embedded backing track decodes the same way.

Checked in headless Chromium (a scratch DevTools probe, not in the smoke test): link a WAV
through the menu, the worklet gets 576,000 bytes for 3 s of 48 kHz stereo; after a reload
the song finds its copy and plays it again.

Open: automatic sync holds the page while it runs (no threads); the probe as a smoke check;
Safari/Firefox by hand; YouTube (step 4b, placement to agree with the maintainer).

## 2026-12-03 — Messages behind a bell; the sync strip in icons

The red notice bar over the score (it faded after 15 s, and the status bar repeated it) is
gone. Every `notice` now goes into a list of messages behind a bell left of the settings
(`app/messages.rs`): an alert opens the list, information (`inform`, `inform_with`) only
counts on the bell (red with an alert among the new ones). The daily update check tells
there instead of opening its window; the message's Show button opens it, a check asked
for still opens it at once. The practice view has no bell: its list hangs from the
window's corner when an alert opens it.

The sync strip's controls are icon buttons with tooltips (new icons: link, waveform,
note, auto sync), it has more room on top, and its top edge drags it taller (the height is
kept as `sync_strip_height_chosen`). The grid bar's icons are drawn at the toolbar's size.

## 2026-12-04 — M27 step 4b: a YouTube video in the browser; new builds in the notifications

File › Link a YouTube Video… (browser) keeps the video's id in the song's media state
(`MediaSource::YouTube`, there since M27's start). `web/youtube.js` owns YouTube's IFrame
Player in an iframe laid over the canvas where the floating Video window (`app/media_video.rs`)
has its picture; the app drives it once a frame through `globalThis.guitarscoreVideo`. The
score follows the video's clock: an app jump (loop, click) seeks the video, a drift over
120 ms seeks the score, a video that does not play (ad, buffering, its own pause) pauses the
score until it plays (logged in the console, for counting ads). The tracks are silent
while the video is heard: the synthesizer now silences them whenever asked, and
`Playback::tracks_silent` asks only with a recording or a video. No count-in with a video.
Checked headless: link by the menu, the iframe sits in the window, Play starts the video,
the song's end pauses it. Not checked: ads, a real song's sync by hand, Safari/Firefox.

A new build waiting in the browser is offered in the notifications (Reload), the page's
bar is only the fallback; returning to the window looks for one too.

## 2026-12-04 — More records in the app log, a log window, and chord ties per string

- Logging: `gscore-io`, `gscore-session`, `gscore-audio` and `gscore-edit` now write through
  the `log` facade the app installs. `info` names every lookup that a report needs: version,
  executable, settings and recovery folders, log file, SoundFont candidates and the chosen
  one, audio output, every file opened (format, bytes, tracks, bars), saved (format, bytes,
  backup, read-back) and recovered (entries replayed and lost). `debug` adds each imported
  format and every edit command with its arguments (`RUST_LOG=debug`). Notices are logged
  once when the app shows them, so the lines just before a failure reach `gscore.log`.
- Help › Show app logs… opens a window with the newest 256 KiB of `gscore.log` (or an older
  rotation / another instance's file), with Refresh and Copy; the browser build says it has
  no log file. Menu titles (File, Edit, …) use 12 px horizontal button padding, so the hover
  background has room around the text. Each log file is capped at 4 MiB (the framework's
  default is 16 MiB); with its two earlier runs the folder stays around 12 MiB. The writer
  in `gscore-app/src/logging.rs` reuses craft-platform's filter, line format and rotation,
  but rotates mid-run; releasing the old file first matters because craft-platform's owner
  lock would otherwise look like another running instance.
- Ties: a whole-beat tie now gives each string its own origin, as Guitar Pro does: a chord
  whose strings last sounded on different beats gets ties of different lengths, and the
  rests between are filled per string. Tie actions mark the notes they made
  (`Note::tie_filled`/`tie_chain`, never written to a file); clicking Tie or Tie beat again
  removes exactly that action's filled notes and the note it created, so the rests and an
  earlier tie chain come back unchanged. Tests: `a_chord_tie_reaches_each_string_back_to_its_own_last_note`,
  `untying_a_note_from_far_back_gives_the_rests_back`, `untying_one_chain_leaves_a_tie_made_before_it`,
  and two app tests that click the tie tiles twice.

## 2026-12-04 — File › Import, ASCII export, and plugin discovery records

- File › Import › MIDI… and TuxGuitar… open those formats on their own; File › Open now
  lists only the Guitar Pro family. File › Export › PDF is just “PDF”, and ASCII tab
  (`.txt`) joins the export menu. The ASCII tablature code moved from `gscore-cli`'s `dump`
  to `gscore-layout::ascii_tab`, so the CLI and the app write the same text from one
  renderer (the CLI keeps its thin `dump` wrapper and `legend`).
- The app log records plugin discovery and loading: the folders searched, every found
  plugin with format, name, vendor and id, libraries that failed, and each plugin loaded
  into a chain or instrument with its latency (or why it could not load).

## 2026-12-04 — M27: share a song by link (way 1)

- `gscore-io` gained `share_bytes`/`import_shared_bytes`: a GP7 save's `score.gpif` with
  identical Rhythms, Notes, Beats, Voices and Bars written once (bottom-up id remapping,
  as `docs/experiments/gpif_share.py` measured), Brotli-compressed and prefixed with a
  format byte. `Song::write_gpif`/`read_gpif_xml` expose the GPIF text, and the reader
  runs inside `catch_unwind` like every other parser. Reading refuses a fragment over
  2 MB and XML over 64 MB.
- The sharing pass is a small XML tree (`quick-xml`) and serializer in `share.rs`.
  Round-trip tests cover every test song, including `multi_staff.gp`; the six test songs
  come to 1.7–4.3 KB payloads, 2.3–5.7 K link characters.
- Browser: File › Share Link… puts the open song, its YouTube link and sync points (never
  a recording) into the page's `#s=` fragment and copies the link, warning over 32,000
  characters; starting the page with such a fragment opens it as a new unsaved tab.
  Base64url helpers live in `app/base64.rs`; the page side is `app/share_link.rs`.
- Still open: a manual copy dialog when the Clipboard API is refused (an insecure page),
  the public-address check, and the handoff's `t=`/video-span ideas.

## 2026-12-04 — A linked recording is saved as its link only

Reverts the embedding of 2026-12-03 (b9e21c43): a recording is never copied into a saved
song, nor into a share link. Save keeps the link in the notes block; where the file is
missing, a notification says so and the strip offers Find the File…. Gone: the save's
embedding step, the fallback that played the embedded copy, `Song::with_new_backing_track`
and gscore-gp's writer of a new backing track. A Guitar Pro 8 file's own backing track is
still read, played and written back as it was.

## 2026-12-05 — M27 phase 1/2: recording sync with an optional video layer; eframe decoupled

- **Media model.** `MediaState` keeps a recording source (local or GP8 backing track) and an
  optional `VideoLink { video, offset_micros }`; `video_time = recording_time + offset`, set by
  Pin the Video Here. `AudioSource` (`Auto`/`Recording`/`Video`/`Song`) chooses what is heard;
  `Auto` prefers the video, then the recording, then the song. A missing or unready source
  falls back, never to silence. The old `muted` flag is still read as `Song`.
- **No video-only sync.** The strip is recording-only: the video spot, frame stepping, the
  video timeline and `synced_at` are gone. The video window has Show/Pin controls; when no
  strip shows (a video-only share) it has its own Recording/Video/Song row and volume slider.
- **Share links.** The link keeps the video, offset, `hear` and points in the notes block,
  never the recording; it also writes the points as GP8 `SyncPoint` automations in the GP XML
  (`Song::with_share_sync_points`), tested round-trip. `files::without_video` is gone: a
  desktop without a player keeps the video, says a web view is needed, and plays the recording
  or the song.
- **Playback.** The recording drives the video one way (play/pause/seek/rate); ads or a paused
  video never pause the score. `MediaLink` carries `Heard`; the recording gain and video volume
  come from it.
- **Phase 2.** The app no longer depends on `eframe::Frame` in its UI: inherent `logic`,
  `frame(ui, host)`, `raw_input_hook` and `shutdown`; a public `DesktopHost`/`EframeHost`;
  startup, command line, logging and shutdown extracted into `startup.rs`/`logging.rs` for the
  future GTK runner. `Tasks::show_dialogs` and `Tasks` are public. No behavior change.
- Tests: `cargo test -p gscore-app --lib` 401 passed; only the two pre-existing snapshot
  mismatches (`desktop_menu_question`, `update_available`) remain. `test_media_strip`'s
  snapshot changed with the new controls and waits for the owner; clippy, wasm check and
  `cargo xtask layers` are green. Phase 3 (`gscore-gtk`) is next.

## 2026-12-05 — `cargo xtask` parses its command line with clap

- `xtask/src/main.rs` no longer has the hand-written `USAGE` and dispatch: `Cli`/`Task`
  (clap derive) define every task and its options, so `cargo xtask --help`,
  `cargo xtask <task> --help` and `cargo xtask help <task>` document them. `clap 4.6.7`
  (derive, the version `gscore-cli` uses) added to `xtask/Cargo.toml`; the crate stays
  otherwise dependency-light.
- Typed: `layers --skip-wasm`, `ci --skip-wasm --no-sandbox`, `bench FILE...`,
  `corpus PATH...`, and `mac-app OUT --version V --soundfont FILE` (the typed fields build
  the argument vector `mac_app::run` still parses). `web` is fully clap too
  (`web::Options`, `--soundfont` conflicts with `--no-soundfont`); `tones` stays a
  pass-through (`trailing_var_arg`, hyphen values allowed), so `cargo xtask tones help`
  still reaches the example's help. Task logic is unchanged.
- Usage errors now exit 2 with clap's message (before: 1 with the usage text); `--version`
  prints the workspace version. Tests: 22 (+5: flags reach their task, web defaults/options/
  SoundFont choice, tones forwarding). `cargo fmt`, clippy `-D warnings`, `cargo test -p
  xtask` and `cargo xtask layers` pass; `cargo xtask --help`, `ci --help`, `web --help` and
  `tones help` were checked by hand.
## 2026-12-05 — The tone tool and the snapshot example use clap

- `cargo xtask tones` (`gscore_app::tone_tool`) is a clap `Parser` with a `Subcommand` enum
  for list, programs, import, update, rse, normalize, check, mix and render;
  `run(&[String])` stays the entry point `xtask/src/tones.rs` calls. Options, defaults
  (`--ir keep`, `--target -20`, render kinds and notes, mix/render flags) and the checks
  after parsing are unchanged. Help, an unknown command and a missing or bad option now
  come from clap, and `--help`/`help` exit 0. `parse_import` and `parse_render` stay as
  test-only wrappers over the same clap definitions.
- `examples/snapshot.rs` is a clap `Parser` with the same `<FILE> <OUT.png>` positionals
  and flags (a repeated `--click` included); `--help` prints without opening or rendering.
- Tests: `cargo test -p gscore-app --lib tone_tool` 16 passed (one new clap test for the
  defaults, `--ir`, the negative `--target` and `--dynamic`/`--notes`); `cargo check`
  and `cargo clippy -p gscore-app --all-targets` green.

## 2026-12-05 — Sync strip UI and an alternative sync mode

- The grid header got a waveform toggle for the sync strip, left of the grid zoom; the strip's
  own close button is gone, the header icon line is centered in its full height, and the View
  menu now puts Mixer under Practice view.
- Markers are red when hand-set and blue when automatic (dimmed when they no longer fit).
  Dragging a hand-set marker pushes the automatic markers it crosses, stopping instead of
  crossing another hand-set point; the marker keys keep the old bounded behaviour. Changing
  or creating a hand-set point turns Sync Automatically's icon yellow until it runs.
- The strip's top grip resizes it and the height is kept (exact panel size + settings); its
  time readout uses the player's `MM:SS` format.
- Alternative sync mode (Sync mode button): the recording has its own cursor and transport
  (arrows 1 s / Shift 5 s, waveform click, Play/Pause/Stop); the score does not play or follow.
  Grid/score clicks move only the score cursor. Add Sync Point (plus icon) adds a hand-set
  point at the audio cursor for the score cursor, and the waveform's right-click menu has Add
  Sync Marker Here. Leaving the mode restores play-along.
- Tests: 401 lib tests pass (only the two known snapshot mismatches); the strip and grid
  snapshots change and wait for the owner. Clippy and the wasm check are green.
## 2026-12-05 — M27 phase 3: the app runs in a GTK 4 window (eframe fallback kept)

- **Crates.** `gscore-gtk` (cdylib, Linux-only `gtk4`/`gdk4`/`gdk4-x11` 0.11 + `egui_glow`
  0.37 + `libloading`) and `gscore-gtk-loader` (safe wrapper over `libloading`). Registered
  in `xtask/src/layers.rs` (layers 6 and 0), in the restricted-dependency table, and in the
  approved unsafe exception (`unsafe_code = "deny"`, `undocumented_unsafe_blocks = "deny"`;
  files: the loader, `gscore-gtk`'s `lib.rs`/`egl.rs`/`host.rs`).
- **Startup/fallback.** `main.rs` asks the loader first on Linux; `gscore_gtk_run` returns 0
  (done), 78 (GTK cannot open a display; eframe) or 1 (failure), never unwinds. The loader
  looks at `GSCORE_GTK_LIB`, else `libgscore_gtk.so` beside the executable; `GSCORE_NO_GTK=1`
  skips it. The eframe log names why the GTK host was not used. Panics in the library are
  caught at the C ABI and logged to the same log file.
- **Host.** Borderless `GtkApplicationWindow` (own title bar, 1100x800, min 400x300,
  maximized/fullscreen from settings, `guitarscore` icon/prgname), one `GtkGLArea` with
  `egui_glow` (EGL via `eglGetProcAddress`, painter created on realize and destroyed on
  unrealize), `RawInput` with monitor scale, time and `ViewportInfo`, `app.raw_input_hook` →
  `app.logic` → `app.frame(ui, host)`, tessellation and painting, repaint through
  `set_request_repaint_callback` plus the output's `repaint_delay`. Input: keyval→logical and
  keycode→US-physical tables (numpad, F1–F24), text with AltGr, repeat, `GtkIMContext`
  preedit/commit, pointer/click/wheel/pinch, `ModifiersChanged`, clipboard Copy/Cut/Paste,
  OpenUrl, cursor icons, file drops and focus. Window commands: Close/CancelClose (the app's
  close flow runs even while hidden), Title, Fullscreen, Minimized, Maximized, Visible,
  Focus, StartDrag and BeginResize. `DesktopHost` gives the X11 XID (Wayland: none) and
  parents dialogs to the GTK window. Shutdown runs `GuitarScoreApp::shutdown` and
  `startup::shutdown` (plugin hosts, automation connection).
- **Checks.** New unit tests: 5 input-table tests and 4 loader tests. `cargo fmt`, clippy
  (`-D warnings`) for the two crates, `cargo test -p gscore-gtk -p gscore-gtk-loader`,
  `cargo test -p gscore-app --lib` (397 passed; only `desktop_menu_question` and
  `update_available` snapshots differ, as before), the wasm `gscore-app` check and
  `cargo xtask layers` are green. A headless render (private `dbus-run-session` +
  `mutter --headless --virtual-monitor 1280x800`, `GDK_BACKEND=wayland`,
  `cargo xtask gtk --headless --shot out.png:2`) saved a 1280x800 PNG of the real empty
  workspace and exited 0. Fallback: `GSCORE_NO_GTK=1` and a wrong `GSCORE_GTK_LIB` both
  logged the reason and started eframe. The headless checks opened no window on any
  desktop; two earlier exploratory runs before the owner asked for isolated displays did
  briefly use the session display.
- **Open.** The owner's live feel/input check (QWERTZ/AZERTY, numpad, IME, clipboard,
  drag/resize, file dialogs) and an X11 run; GTK 4 exposes no toplevel position, so
  `outer_rect` stays `None` (size/mode still remembered); Wayland plugin editors float as
  before; WebKit video is phase 4.

## 2026-12-05 — GTK input wakeup, space/Stop, media links (M27)

- **Keys in the GTK window.** Input events were queued between frames but never asked the
  GL area for one, so a key press waited for egui's next scheduled repaint (or nothing
  happened while idle): Space did not play and digits did not enter frets. Every event now
  goes through `Input::push`/`push_dropped`, which calls a weak `GLArea::queue_render`;
  IME commit and preedit do the same. Regression test `an_event_asks_for_a_frame`. The GTK
  headless render still works (`cargo xtask gtk --headless --shot …`).
- **Logging.** The `[?]` thread field was the fallback for every unnamed thread. The
  installer's thread is `main`, named threads keep their names, other threads show
  `ThreadId(n)`. The GTK startup line names `GTK 4.24.2 (wayland-0), egui_glow`; the video
  line says no WebKit player is built in yet, so H.264/GStreamer support is not queried.
- **Transport.** Space always pauses in place; the player's Stop is what returns to the
  play origin (when "Back to start on stop" is on, and never in the alternative sync mode).
  Tooltips and the `stop_goes_back…` test say so.
- **Media links.** Opening a song with a YouTube link adds an informational notification
  ("… links a YouTube video … It can be shown beside the score.") whose Show button turns
  play along on if needed and un-hides the Video window. A linked recording that is not on
  disk shows `File not found` and its saved path in the strip; a click anywhere there (or
  Find the File…) opens the recording picker. New tests:
  `opening_a_song_with_a_video_link_offers_to_show_it`,
  `a_recording_path_and_video_link_survive_a_save_and_open` (state block in the GP notices,
  no audio bytes), and the widened missing-recording strip test. The recording check runs
  once per revision (`RecordingLink::missing`), not per frame.
- **Checks.** `cargo test -p gscore-app --lib` 406 passed (the two known snapshot
  mismatches); `test_editing` 55 passed; `test_media_strip` 10 passed, its `media_strip`
  snapshot still awaits the owner; clippy `-D warnings` for app, GTK and CLI; GTK unit
  tests 6 passed; headless GTK shot exited 0. Open: owner's live GTK key/IME check and the
  pending window snapshots.

## 2026-12-05 — Sync strip controls, resize and hidden-by-default (M27)

- **Hidden at first, remembered.** `show_sync_strip` defaults to false in `Settings` and
  `ViewState`; the grid header's waveform icon (enabled for any open song, recording or not)
  and View › Sync strip toggle it, and both write the settings at once. Tests updated to show
  the strip explicitly; `the_grid_icon_opens_the_strip_without_a_recording` covers the icon.
- **Resizing.** The strip is an exact-size bottom panel again, but its top border is a 6 px
  drag handle drawn by `sync_strip_border` (resize cursor, no line). The old grip updated the
  height from inside the content, after the panel had chosen its size, and the post-show
  height write put the old value back, so it never moved. The handle now runs before the
  content; a height the window clamps is stored when the border is not being dragged.
  `the_strip_border_drags_its_height_like_the_grid_panel` drags the border from 104 to 144.
- **Controls.** Enable (power icon) is the first control; the old link icon now switches Sync
  mode; an Unlink icon unlinks the recording while keeping sync points and a linked video.
  The media volume is the grid rows' fader (`mixer::volume_slider`, 0–127, dB tooltip) with a
  mute button backed by `MediaState::muted` (saved with the song; video volume and recording
  gain both honour it). The strip's `MM:SS` uses the player's bold 12 pt readout.
- **Marker dragging.** The GTK wakeup fix also restores pointer drags (markers, sliders, panel
  borders): motion events were queued without a frame. Eframe's marker drag tests still pass.
- **Checks.** `test_media_strip` 12 passed, only its known `media_strip` snapshot mismatch;
  `test_editing` 55 passed; `test_app` 107 passed with the same 17 snapshot mismatches as
  before; app lib 404 passed with the two known mismatches; clippy green for app, GTK and CLI.
  Open: owner's live GTK check and the snapshot approval.

## 2026-12-05 — WebKitGTK video (M27 phase 4)

- **The trait first.** `crates/gscore-app/src/app/video_player.rs` defines the public
  `VideoPlayer` (`available`, `show(id, rect, zoom)`, `hide`, `remove`, `seek`, `call`,
  `status`) and `VideoStatus` (ready, state, time, duration, error, rate). `VideoView` holds
  `Option<Box<dyn VideoPlayer>>`; the browser installs its `web/youtube.js` player by
  default, a desktop host installs one with `GuitarScoreApp::set_video_player`, and the
  eframe fallback installs none (the Video window says so and the recording or tracks play).
  The desktop menu's "With a YouTube Video…" is now shown whenever a player exists, and the
  wasm player's status reader also fills duration and rate.
- **GTK host.** `crates/gscore-gtk/src/video.rs` puts a hidden `WebKitWebView` in the
  window's new `GtkOverlay` above the `GLArea` (`app.rs`). The page is YouTube's official
  IFrame API with `playsinline`, `rel=0` and `base http://localhost/`; it draws
  "Loading the video…" and YouTube's error reason, and exposes `report/play/pause/seek/
  rate/volume`. `show` loads a page only for a new id and places the widget at the egui
  picture rect times egui's zoom (GTK logical pixels); `hide` stops the 100 ms status poll,
  `remove` unloads; volume/rate come from the one-way driver, so the muted/`heard` rules are
  unchanged. A JS error becomes one notice. Clicking the picture focuses the WebView;
  clicking the score returns focus to the GLArea.
- **Checks.** `cargo test -p gscore-gtk --lib` 9 passed (three new: placement, report
  parsing, page/id); `cargo clippy -p gscore-app -p gscore-gtk --all-targets -- -D warnings`
  green; the wasm app check (`--no-default-features --features web`) green; `gscore-app --lib`
  407 passed with only the two known snapshot mismatches (`desktop_menu_question`,
  `update_available`); the headless GTK shot started with the WebKit view hidden.
- **Tooling.** `cargo xtask gtk` now reads `CARGO_TARGET_DIR`, so a parallel agent's
  `target/agent-…` build also finds the binary and `libgscore_gtk.so` beside it.
- **Open.** The owner's live YouTube check on Wayland/X11 (a song with a recording and a
  video, pin, 75 % speed, seek/loop, save/reopen, a share link), and a headless screenshot
  with a local page. The hidden WebView deliberately stops polling; audio keeps playing for
  a page that is hidden but heard. Wayland/X11 focus details and IME inside the web view are
  the owner's to try.

## 2026-12-05 — GTK keys and the stale host library

- **Keys.** `GtkEventControllerKey` filters every key through its IM context *before* it
  emits `key-pressed`, and returns without the signal when the IM handles the key. Space,
  letters and digits were therefore swallowed (arrows passed). The IM is now fed by a
  capture-phase `EventControllerLegacy`; the key controller has no IM context, so it reports
  every key, and the IM's committed text is carried to the key handler and pushed directly
  after the `Key` event (the keymap reads the pair). IME preedit/commit still work.
  `cargo xtask gtk --headless --keys -- FILE` emits the same `key-pressed` signal a real
  Space produces, reads the run log, and fails if the handler never saw it. The headless run
  with `note_lengths.gp` reached `play_pause` (ALSA then reported no device).
- **Stale host.** The debug `libgscore_gtk.so` was from 14:58 while the binary was 15:43: a
  cdylib embeds its own copy of `gscore-app`, so every recent fix disappeared. The host now
  exports its build version and the loader refuses a library from another commit (or one
  too old to report it), logs why and falls back to eframe. `cargo gui` builds both; the
  debug and release pairs were rebuilt.
- **Phase 4** (WebKitGTK video) is merged from its worktree: `VideoPlayer`/`VideoStatus`, the
  WebKit view over the egui Video window, the desktop link menu, `webkit6` and the docs.
  Checks: app lib 407 passed (the two known snapshots), `test_media_strip` 13 passed (its
  snapshot awaiting approval), GTK/loader tests, clippy, `cargo xtask layers`, the wasm app
  check, and the headless key check are green.

## 2026-12-05 — GTK pointer drags

`GtkGestureClick` handles motion itself and returns TRUE while the sequence is claimed, so
the bubble-phase `EventControllerMotion` never received motion during a button press: sync
markers, sliders and panel borders only reacted to clicks. The motion controller is now in
the capture phase, before the gesture can stop the event. Release still comes from the click
gesture. `xtask gtk --headless --keys` and the headless shot remain green.

## 2026-12-05 — Why sync markers would not drag

The drag hit test took only a pointer within 6 points of a marker's **line**, but the
visible target is the flag label that extends to its right. Clicking the number was always
more than 6 points from the line, so nothing happened, while panel borders and buttons
(large targets) worked. The top 20 points now accept the whole flag (`line - 6` to
`flag + 44`); below that the thin line keeps its 6-point grab. Regression test:
`a_marker_drags_in_a_tall_strip_with_the_owner_layout` (164-point strip, 1280x800, press on
the flag's label). The GTK motion and key fixes from earlier remain; the pointer controller
refactor was dropped in favour of the smaller capture-phase fix.

## 2026-12-06 — Sync panel menu, level knob, Both, video offset

- **Menu.** File › Play Along is now **Sync Audio…**: Link Audio…, Unlink Audio (greyed
  with a reason when nothing is linked) and Link YouTube Video… (greyed until audio is
  linked; the tooltip says which), then the video window and unlink actions.
- **Trash.** The unlink action moved to the right of Enable and is the trash icon; it asks
  before removing the recording and its sync points (one undo step, a linked video stays).
  Clear Sync Points is now an ordinary text button.
- **Layout.** Sync mode (the link icon) sits before Sync Automatically. The wide volume
  slider is gone: a small knob at the waveform's bottom-left sets the level, with the mute
  button beside it.
- **Both.** `AudioSource::Both`/`Heard::Both` hears the recording and the song's tracks
  together; the recording's gain applies and the tracks stay audible.
- **Video.** Link YouTube Video and Pin Here icons sit beside the recording name. The Video
  window has frame-back/forward buttons (30 fps), and right-clicking the waveform offers
  Sync YouTube Video Here, which pins the current video frame at that recording place.
- **Checks.** App lib 411 passed (the two known snapshots); `test_media_strip` 14 passed with
  its changed snapshot still awaiting the owner. The headless GTK shot shows the new strip
  and knob. Open: owner's feel check and the snapshot update.

## 2026-12-06 — Sync strip volume box

The level knob and mute now float on a solid rounded panel at the waveform's bottom-left,
with a shield interaction registered after the waveform so marker lines and the playhead
cannot cover them or take their clicks. The panel shows the level in dB
(`mixer::db_text`), and the headless GTK shot confirms it is readable. Release artifacts
rebuilt.

## 2026-12-06 — Vertical knobs, pinch zoom

- Every round knob (pan, sends, amp and effect knobs, the sync panel's volume) now turns by
  dragging **up and down** (up is more), as in Cubase. `mixer::knob` and
  `string_sound::round_knob` use `-pointer.delta().y`; hints and comments say so.
- GTK pinch sent `GtkGestureZoom`'s **cumulative** scale as egui's per-frame `Zoom` factor,
  so a pinch multiplied the zoom on every update and left the score stuck in zoom mode.
  Send the ratio to the previous update and reset it at gesture begin/end. Release rebuilt.

## 2026-12-06 — Pinch zoom, again

`GtkGestureZoom` updates after the gesture ended are now ignored (`is_active`), and scroll
events use the event's own modifier state instead of the last key state, so a leftover Ctrl
cannot turn later scrolling into zoom. `GSCORE_DEBUG_POINTER=1` logs pinch begin/end,
scale/delta, and scroll modifiers. Release rebuilt.

## 2026-12-06 — Sync strip tidying

The recording's full path (light grey, elided, full path in the tooltip) moved from the
controls row to the waveform's bottom-left. A speaker beside it shows or hides a smaller
volume/mute panel (92×40; off by default), so the waveform stays clear while syncing. The
YouTube link/pin/show controls moved to the right end of the icon row, and the strip's top
margin and border grip were trimmed. The name is a real label, so the GP8 backing-track test
still finds it; `test_media_strip` 14 passed with the changed snapshot awaiting the owner.

## 2026-12-06 — Sync strip groups, source icons, video shortcuts

- The strip's row is now three groups: Enable, trash, speaker, the source toggles and the
  video's link/pin/show at the left; the sync tools (Decouple audio, Add sync point, Sync
  Automatically, Steady tempo, Clear Sync Points) centered; the time and waveform zoom at the
  right. Every control stays in place and is greyed out while its media or state is missing.
- The text switch became three icon toggles: a CD (recording), a camera (video) and beamed
  notes (the song's own tracks). Recording and video replace each other, the song adds to
  either, and clicking the only heard source leaves nothing heard. `AudioSource` gained
  `VideoSong` and `Silent`, `Heard` the same, and playback silences the right parts.
- The speaker moved to the icon row (right of the trash); the level knob and mute still float
  at the waveform's bottom-left. The recording's full path is there too, light grey over a
  translucent dark strip (elided, full path in the tooltip).
- The Video window's frame buttons moved into its title bar. While the window has the keyboard
  (a click inside it), `.` and `,` step one frame, `j` and `l` jump ten seconds, the left and
  right arrows seek five seconds, and the up and down arrows change the volume (written to the
  song when released). Clicking the picture keeps YouTube's own keys.
- Fixed the Unlink audio dialog's text (stray runs of spaces) and a log message. Disabled
  toggles no longer paint their active background, so a greyed-out control cannot look on.
- `Clear Sync Points` now has the same height as the icon buttons. The media unit test covers
  the three toggles; `test_media_strip` 14 passed with the changed snapshot awaiting the owner.

## 2026-12-06 — Strip polish, video window controls, resizing

- The CD / camera / song source toggles share one rounded background like the toolbar's
  undo/redo group; the speaker sits beside them and its level/mute box opens directly under
  it. The disc, film camera and speaker icons were redrawn. The strip's margin is 4 points on
  every side, and the bar numbers and the recording path get a translucent dark backing. The
  path is a left-aligned label now (`ui.put` centered it over the bar numbers); the numbers
  under it are skipped, and on a strip too narrow for both the name is left out.
- The Video window always shows Play/Pause, a level slider and Mute, beside the frame buttons
  in its title bar; a click inside it still gives it the YouTube shortcuts (., comma, J/L,
  the arrows; up/down changes the level, written on release). Ctrl+, and the other keymap
  shortcuts pass through; verified through the GTK key path.
- The Video window's native picture now hides while any of the app's windows or dialogs is
  open (Settings, a question, the Sound chain, …), so it no longer covers them; it returns
  when the dialog closes. This was why Ctrl+, looked broken with a video open.
- The sync strip keeps its own top grip (a built-in resizable panel did not take the drag
  with the audio strip), but it now draws the grid's separator line and uses the same resize
  cursor. The grip sets the height while dragging and the height is kept after release;
  regression test `the_strip_border_drags_its_height_with_audio_linked` also runs two frames
  after the drop. The owner-layout marker test moved down 5 points for the taller control row.
- Checks: `test_media_strip` 14 passed with the changed snapshot awaiting the owner; app lib
  411 passed with the two known snapshots.

## 2026-12-06 — A video can be searched on its own, then pinned

- The video is no longer fought by the stopped score: with the score stopped the app leaves
  the video alone (YouTube's own controls, the window's Play/Pause, frame steps, arrows and
  `j`/`l` search it), so a frame can be found before pinning. The Video window gained a
  **Decouple video** toggle (pauses the score if it was playing) and a **Sync Video Here**
  button. A decoupled video is never paused or seeked by the score.
- Pinning now uses the score's place (playback time or, while stopped, the cursor/clicked
  tick), pauses and re-couples the video **without seeking away from the chosen frame** (the
  offset read in that frame is still the old one), and records `offset = video_time -
  recording_time`; the next score play drives the video from that frame. Starting the video
  in its own player while the score is stopped enters search mode automatically. Stop
  re-couples and pauses; the main Play/Space re-couples and starts the score.
- Tests with a fake player: `a_decoupled_video_is_not_paused_or_seeked_by_the_stopped_score`
  and `syncing_the_video_from_a_bar_uses_the_score_place` (bar 5 of the fixture is 8.5 s in
  the recording; a 5 s video frame must pin to −3.5 s).

## 2026-12-06 — Handoff closed: snapshots, CI, browser smoke

- Regenerated the 68 pending snapshots (menu bar padding, strip hide button, disabled-toggle
  look) and the new grouped-source sync strip; `cargo xtask ci` is green. The strip snapshot
  now closes the audio-error notification and links a fixed recording path, so its file label
  no longer changes with the process id between runs.
- `cargo xtask web --smoke` is green (the browser build and worklet).
- `docs/milestones/m27-handoff-gtk-video.md` is closed out: the Linux host, input, WebKit player, fallback,
  window commands and the manual video search/pin are done; the owner's ear/eye checks, the
  Windows cross clippy (no Windows target on this machine) and Windows/macOS web views remain
  owner/handover items.

## 2026-12-06 — Phase 5 CI/release and phase 6 cleanup

- **CI.** Ubuntu installs `libgtk-4-dev` and `libwebkitgtk-6.0-dev` (the GTK host is a
  workspace member, so clippy and the tests compile it); a separate step builds
  `gscore-gtk`/`gscore-gtk-loader` so the cdylib link is checked. `cargo xtask ci` got the
  same build step; Windows/macOS stay GTK-free (the crate builds empty there).
- **Release.** The Linux job builds the host in `--release` and ships `libgscore_gtk.so`
  beside `guitarscore` in the tarball and AppImage. The AppImage excludes the GTK/WebKit
  stack (`libgtk-4`, `libgdk-4`, `libgsk-4`, `libglib`/`libgio`/`libgobject`/`libgmodule`,
  `libwebkitgtk-6.0`, `libjavascriptcoregtk-6.0`, `libsoup-3.0`) and fails if one slips in,
  as it already does for ALSA.
- **Cleanup.** `prototypes/gtk-video` and its `GSCORE_PROTO_SHOT` switch are gone (`GSCORE_NO_GTK`
  stays). `AGENTS.md` names both new crates, the layer table and the second unsafe
  exception; `docs/architecture.md` lists them and the dependency rules;
  `docs/milestones/m27-handoff-gtk-video.md` gained the remaining owner-only/postponed list and says the
  prototype was removed.
- **Checks.** `cargo xtask ci` is green (fmt, clippy, the host build, the workspace tests in
  the CI sandbox, layers and both wasm checks; 124 test binaries OK), as are
  `cargo test -p gscore-gtk -p gscore-gtk-loader` (10 + 5 passed) and `panic_hunt`
  (2 passed). Open: `cargo xtask bench`/corpus on the owner's side (no hot path or GP
  media changed), the owner's AppImage/video check, and the Windows/macOS web views
  (postponed).

## 2026-12-06 — Windows and macOS video (wry over the system web views)

- **Player.** `crates/gscore-app/src/app/webview_video.rs` (Windows/macOS only) hosts
  WebView2/WKWebView as a child of eframe's window through `wry` 0.58 (MIT OR Apache-2.0),
  target-gated so Linux never builds it. It implements the same `VideoPlayer` trait, places
  the view at the Video window's picture in physical pixels (`set_pixels_per_point` was
  added to the trait; the GTK and browser hosts ignore it), hides it with the window, and
  reads the page's pushed report over wry's IPC. A custom `guitarscore://localhost/`
  protocol serves the page (wry maps it to `http://guitarscore.localhost` on Windows), so
  it has a real origin instead of `about:blank`, which YouTube refuses. A failed creation
  (an old Windows without WebView2) installs no player, so the Video window's notice stays
  and the recording or the song is heard.
- **Shared page.** The YouTube page and its report parser moved to
  `crates/gscore-app/src/app/video_page.rs`; `gscore-gtk` and the new host both use them, so
  the page cannot drift between platforms. The page now also posts its report through
  `window.ipc` every 100 ms while polling is on; the GTK host keeps its GLib timeout and
  asks for `report()`.
- **Dependency/layers.** `wry` is a `cfg(windows/macos)` dependency of `gscore-app`; the
  layers check allows it only there and counts it as a GUI crate. It is not used on Linux
  because its backend is WebKitGTK 4.1/GTK 3, not the GTK 4 + WebKitGTK 6.0 host.
- **Checks.** `cargo xtask ci` is green (fmt, clippy, the host build, the workspace tests in
  the CI sandbox, layers and both wasm checks; 124 test binaries OK), as is a
  `--target wasm32-unknown-unknown` check of `gscore-app` with the `web` feature. Cross
  clippy is green
  for `x86_64-pc-windows-msvc` (cargo-xwin), `aarch64-apple-darwin` and
  `x86_64-apple-darwin` (`--workspace --all-targets -D warnings`), using the toolchain and
  SDK stubs in `~/.cache/gscore-cross`. A debug `cargo xwin build` of the Windows binary
  links too (WebView2's loader included); macOS linking is the CI job's. Open: real
  Windows/macOS runs (feel, WebView2 missing, pin/75 %, save/reopen) and the macOS
  custom-scheme origin if YouTube refuses it.

## 2026-12-06 — A paused score no longer stops the video

- Fixes the owner's report that starting the video stopped it at once: a **Paused** score
  (which still shows Play, so it reads as stopped) paused every playing video in
  `follow_video`. Starting the video in its own player while the score is paused now enters
  search mode, like a stopped score; a pause the app itself requested (`pause_requested`,
  set on Stop, main Play/Pause and pinning) is not mistaken for the user's start.
- The Video window's Play searches the video whenever the score is not playing (stopped or
  paused) instead of starting the score when it was paused; the main Play (or Space) still
  starts/resumes the score and the video follows.
- Regression tests with the sine SoundFont and the fake video player, skipped without an
  audio device: (1) play, pause, start the video in its own player, then frame-step — no
  pause, the score stays paused, the frame moves; (2) with the same paused score, the Video
  window's Play starts the video and leaves the score paused. `test_media_strip` (19) green,
  `gscore-app` clippy green; `docs/play-along.md` says paused counts as "not playing".

## 2026-12-06 — Sync strip: Coupled audio, marker icons, a path that gets out of the way

- The link toggle is now **Coupled audio**, on when the score and the recording run
  together; turning it off is the old decouple. Its disabled tooltip (play along off,
  recording still reading) stays.
- Add sync point uses its own single-marker icon (`Icon::SyncMarker`, a flag on a stem,
  no waveform line). The video sync moved from the left group next to it and uses
  `Icon::VideoSync`: the same marker with a video screen and play triangle as its flag;
  the old pushpin read as a magnifying glass. The Video window's Sync Video Here uses the
  same icon.
- Every greyed strip control now says why: both zoom ends, Fit, the context menu's Add Sync
  Marker Here and Pin Bar Here, plus the add-point/decouple wording. Sync Automatically,
  Whole recording, Unlink, source toggles and Clear Sync Points already had theirs.
- The recording's path at the waveform's bottom-left hides while the pointer is over the
  waveform (its room goes back to the bar numbers); it stays when the pointer is on the
  path itself, so the full-path tooltip still works.
- `test_media_strip` 20 passed (new: the path hides and comes back; the snapshot was
  regenerated and looked at), `gscore-app` clippy green. Docs: `docs/play-along.md`.

## 2026-12-06 — Video docked beside the grid, one clear sync action

- **Dock.** The video now sits at the right of the grid panel (about a third of its width)
  instead of floating over the score: the picture above, one row below with previous/next
  frame, Play/Pause, **Sync Video Here**, and the offset. The strip keeps audio for itself;
  its video pin and the waveform's "Sync YouTube Video Here" are gone. A grid-hidden song
  falls back to the floating window.
- **One rule.** If the score is not playing (stopped or paused) the video is the user's:
  YouTube, the frame buttons and the pane's Play/Pause search it freely. When the score
  plays, the video follows the recording plus the offset; pausing the score pauses the video
  once, and starting it seeks/plays the video. The **Decouple video** toggle is gone.
- **Pin fix.** The jump after pinning was real: `show_video` drove the video later in the
  same frame with the media state read before the click, so the old offset pulled the frame
  back. It now re-reads the state after the controls run, and pinning resets the follow
  clock instead of pausing/seeking. While the score is not playing the follow loop does not
  seek or pause the video at all.
- **Tooltips.** The control row is below the picture, so its tooltips open outside the
  native video instead of behind it; the volume slider in the floating window has one too.
- **Tests.** `test_media_strip` 22 passed: the dock's position and hide/show, a paused pin
  that neither pauses nor seeks the video, and a new `video_dock` snapshot (stable recording
  path). The strip snapshot was regenerated after removing the video pin and looked at.
  `gscore-app` lib 417 passed; clippy green. Open: the owner's live feel check.

## 2026-12-06 — Video pane: float, splitter, ten-second jumps, stop at the end

- The docked video can be undocked again with **Float the video**; the floating window has
  **Dock the video** and returns it to the grid (showing the grid if it was hidden).
- The split between the grid and the video is a vertical drag handle (resize cursor): drag
  it to change the pane's width; the width is kept for the session.
- The video controls now follow the score transport's order: back ten seconds, previous
  frame, Play/Pause, next frame, forward ten seconds, Sync Video Here, the offset. Two new
  `Back10`/`Forward10` icons draw the circular arrow with "10".
- The picture is a centered 16:9 rectangle, so the native view fills exactly the rectangle
  it is given instead of being letterboxed inside a differently shaped one.
- When the song reaches its end and stops, `poll_song_end` now pauses the video too (via
  `recouple_video`); it no longer plays on alone.
- The sync strip's waveform zoom now reads minus, Fit, plus from left to right; the
  right-to-left layout had mirrored it. Its snapshot was regenerated and looked at.
- `test_media_strip` 22 passed, including float/dock and a splitter drag; the `video_dock`
  snapshot was regenerated and looked at. App lib 417 passed; clippy green.


## 2026-12-06 — Short names for the sync controls

- The playback setting is now **Return on Stop** in the Settings window and the transport
  bar (tooltips keep the long explanation). The strip's link toggle is **Coupled** /
  **Decoupled** and the alternative mode is **Sync mode**; the waveform line is the **Audio
  cursor**. The docs use the same names, so they can be mentioned without the whole tooltip.
- Behaviour unchanged and clarified: the audio cursor in Sync mode follows the playback
  cursor. With Return on Stop on, Stop returns it to where playback started; off, it stays
  at the stop. Space pauses in place. (The earlier attempt to reset it to the score cursor
  was wrong and is removed.)
- Fixed: in Sync mode (decoupled), the score cursor still glided along the beat because
  the page's `flowing_cursor` animation ignored the decoupling. The glide now stays off
  while Sync mode is active; the score cursor only moves when the user clicks the score or
  the grid, not with the audio.
- In Sync mode nothing in the score follows the audio now: the page's cursor glide,
  selection hiding, page turning/scroll, string box, and the grid's playing-measure
  highlight and click-to-seek all check the decoupling. Only the audio cursor in the
  waveform (and the master row's position) moves.

## 2026-12-06 — Sync mode: Stop resets the audio cursor to the play start

- In Sync mode the audio cursor now follows Return on Stop properly. A fresh Play records
  where it starts (`sync_start_micros`); a waveform click or arrow while playing moves that
  start. Stop (or Stop after Pause) puts the audio cursor back there when Return on Stop is
  on; off, it stays at the stop. Stop while already stopped does not move it.
- Adding a sync point while stopped leaves the audio cursor where it is; the marker only
  changes the score-to-recording map for the next playback.
- Restored main's Return on Stop exactly: with it on, Space stops too (it does not pause),
  and Stop/Space puts the score cursor back where playback started. Sync mode's audio
  cursor uses the same rule: a fresh Play records the start, a click or arrow while playing
  moves it, and Stop returns it. The settings and transport tooltips are short again (no
  Space or Sync-mode explanations).

## 2026-12-06 — Tooltip review: top bar and sync strip

- Went through every tooltip in the toolbar and the sync strip with the maintainer and cut
  the ones that explained the obvious: New song, Open a file…, Save, Edit palette, Song
  grid, Track panel, Score view: <choice>, Tuner, Fretboard/Keyboard/Drum map, Metronome,
  Count-in, Count-in options, Loop, Time, Measure, Bar fill, Tempo, Speed trainer,
  Playback speed, Speed steps; sync strip: Enable audio, Unlink audio, Volume, Hear the
  audio/video/score, Link a YouTube video, Show video, Zoom in, Fit, Audio cursor, Clear
  sync points, Listening….
- A greyed-out control now shows the same tooltip as when enabled, with the reason
  appended on a second line; no control replaces its tooltip when disabled.
- The Coupled/Decoupled tooltip is the maintainer's wording, verbatim: "Audio-only
  playback: Decouple audio from score playback to search the audio on its own and add sync
  points; the score waits in the meanwhile".

## 2026-12-06 — Video pane always fits its window

- The floating Video window's picture never grows past the room its control row leaves, so
  a window shrunk to its smallest size keeps the row (frame steps, Play, Sync Video Here,
  Float, volume, mute) visible instead of letting the picture cover it. The window's
  minimum and default sizes now count the title bar and frame, so the first picture is the
  intended 16:9 size and the smallest is exactly `MIN_SIZE` above the row.
- The docked pane's picture likewise declines to zero height rather than pushing the row
  out of a short pane. Unit test: `the_picture_never_takes_the_room_of_the_controls`.

## 2026-12-06 — Sync mode's transport navigates the audio

- In Sync mode (Decoupled) the player's navigation now drives the audio cursor: Top of
  score seeks the recording's start, End of the score its end, and Previous/Next bar (the
  toolbar buttons and the measure keys) move one played bar back or on where the sync
  points place the bars. Before the first bar Previous goes to the recording's start; past
  the last, Next goes to its end. The score cursor stays where the user left it, as with a
  click on the waveform (`seek_audio_bars` in `media_strip.rs`).
- Seeks made while playing remain the place Return on Stop comes back to.
- Test: `in_sync_mode_the_transport_moves_the_audio_not_the_score` (Top/End, two bars on, one
  back, and the score cursor unchanged).

## 2026-12-06 — The floating Video window shrinks; tooltips stay above the video

- The floating Video window's body is laid out bottom-up: the control rows take their real
  height first and the picture takes exactly the room left. Before, the picture was sized
  from the room measured *before* the rows, so the content was always a row taller than the
  window: the window could not shrink, and the picture covered the icons and the border.
  The docked pane keeps the same clamp (`window_picture_size`).
- A tooltip that would disappear behind the native video (egui draws it in the GL area, and
  the WebKit view / webview lies over that area) now makes the native view step aside while
  it overlaps the picture, so the tooltip is readable over the black picture. Menus and
  dialogs still go through `video_covered`.
- Tests: `the_picture_never_takes_the_room_of_the_controls` (pure),
  `a_tooltip_over_the_picture_hides_the_native_view`, and
  `the_floating_video_window_keeps_its_controls_inside_when_shrunk`, which floats the
  window, drags its bottom-right corner inward, and checks the picture shrank, ends above
  the control row and stays inside the window (it fails against the previous layout).
  `test_media_strip` 24 passed.

## 2026-12-07 — Next-work plan refined

- Rewrote `docs/milestones/round-2026-12-07.md` from the scratch list into a priced work plan: the
  decisions for the maintainer (add-marker dialogue, automatic-point push rule, media rows
  and mixing, alternative videos, tab "New", video controls), workstreams A (media sync and
  video), B (recovery/save first, then app fixes), C (self-updating releases, design note),
  D (M28 audio-input planning document), an order of work, and a GP8 shortcut proposal
  (nothing bound). Every original note is mapped in the appendix.
- Recorded what is already in `main` so the plan verifies instead of rebuilding: hand-point
  dragging (`move_point`), the first-sync-only notice (`auto_synced`), the mixer's dB
  editing, and the SoundFont loading bar.
- Decisions settled the same day: a new pin that would cross a hand marker is refused (hand
  markers never move); the recording and the video may sound together; the marker dialogue
  defaults to the cursor's bar; the empty tab strip's "New" is New Song…; "Link YouTube
  video" stays in the sync strip while only show/hide moves to the grid header; the
  waveform entry is "Sync Video Here".

## 2026-12-07 — First plan batch: recovery, media markers, tabs, updates, browser

- **Recovery and saving.** Closing with the window's X asks about every changed tab; an exit
  that bypassed the questions keeps the journals and writes a snapshot, so the next start
  offers the work, and a recovered session is never opened twice (the startup reopen is
  dropped for its path, or the recovery replaces the already-open tab). The GP7 save
  message "pan 64 became 105" was a real bug: an inserted/duplicated track kept its
  neighbour's MIDI port while taking the next channel slot, and a 10th non-drum track could
  land on channel 9. `place_on_channel` sets both, appended channels skip 9, and
  `test_track_sound` saves and rereads every field plus 20-track multi-port songs. The save
  dialogs now separate "Guitar Pro 7 cannot keep these details" from "The saved file would
  differ" (a defect), and show plain values. `test_recovery` 10, `test_save` 8,
  `gscore-io` all, `gscore-model` 230, screenshot of both dialogs.
- **Media sync (A1–A3, A5–A8).** A hand-set marker now drags like an automatic one (a
  shared place prefers the hand point; autos it crosses move, hand points stop it). Add sync
  point is a dialogue in both modes: bar (cursor's, editable), beat, time (playhead or audio
  cursor), summary and push preview; the waveform menu opens it at the click. A new pin
  walks played order: crossed automatic points move to one gap past it and keep their
  spacing, hand points never move, and a crossing pin is refused naming the marker. A
  recording's path can be stored relative to the song (song folder first, absolute
  fallback). Only the first automatic sync after linking notifies; a manual one is quiet.
  The video's show/hide eye moved to the grid header; "Sync Video Here" joined the waveform
  menu. With audio off the waveform, bars, markers and playhead stay, dimmed and inert.
  `test_media_strip` 39; snapshots `media_strip`, `media_strip_off`, `video_dock` looked at.
- **Page, selection and sections.** A Shift press on the score grows the selection from the
  press origin and never starts a free drag (`test_editing` shift test; GTK mouse delivery
  still manual). The vertical screen view ignores a track's bars-per-line limit and fills the
  width (`test_layout`, A4 vs wide). The bar menu has New/Edit/Remove section, using the
  existing section dialog; no key was bound. `test_editing` 57, `gscore-layout` all.
- **Tabs.** Right-click a tab for Save, Save As, Save All, Close, Close Others, Close to the
  Right, Close All; the empty strip offers New song, Open, Save All, Close All; tabs drag
  into another order and the active tab follows its id. Save All walks the dirty tabs one at
  a time and stops at the first question. `test_app` 125, tab unit tests for moves, slots and
  close sets.
- **Updates, web, transpose.** A manual update check answers in the inbox for both "latest"
  and "newer"; the menu says it is checking. The web build fetches `sw.js` past the HTTP
  cache, calls `registration.update()` on load/visibility, offers a waiting worker's bar at
  once, adds Help/About "Clear cached app files" and a build stamp; the smoke test serves
  `sw.js` with Pages' 10-minute cache and proves an old worker updates. `+` is above `−` in
  the step pairs. `updates` 10, `xtask` 22, `cargo xtask web --smoke` passed.
- **Startup and the browser.** Play pressed while the SoundFont loads is queued and starts
  when ready (real keep-up messages at most every 5 s); the loading bar moved to the left of
  the file name. The browser tuner is an `OscillatorNode` reference tone (no microphone); the
  Settings page preview got a wasm-safe guard and a smoke check (1 page, 71 draw ops). Smoke
  also checks A4 at 440 Hz and stops it; `gscore-audio` all, wasm check passed.
- **Snapshots** were regenerated for the combined UI (toolbar, grid eye, +/−, dialogs) and
  looked at.
- **Audio and video rows (A4/A9).** `MediaState` gained per-source `Level` (volume,
  muted, soloed) for the recording and the video, reading the old top-level `volume`/`mute`
  into the recording; `heard()` is now a set, and `Auto` still prefers the video. Audio and
  Video rows sit between the last track and Master, each with mute, solo, volume, dB field
  and a mixer strip; the recording's waveform moved out of Master, which controls only the
  song. Actions are undoable `SetSongMedia` commands. A song can list several YouTube links,
  each with its own offset, one active; the link dialogue chooses/removes them and a share
  link carries all. `test_media_strip` 46, `test_app` 125, `test_song_grid` 9; the six new
  `media_rows_*` snapshots and the media/video snapshots were looked at.
- **Video under a window (B6).** A native WebKit/web view is parked off the window instead
  of being unmapped, so the page keeps playing while a dialog covers the picture; it returns
  without a reload and is seeked only if the score moved more than a frame. The
  notifications list does not cover a docked video. A fake-player test asserts no seek,
  pause or remove while covered; `test_media_strip` 46, `gscore-gtk` 9.
- **Still open** (manual): Windows/Edge web update; iOS tuner; the parked-view visibility on a
  real GTK display; the full `cargo xtask corpus` run. (The GTK Shift check for B3 was
  confirmed on a real window 2026-12-08; the app's close button and Quit ask as well.)

## 2026-12-07 — Media rows feedback: the rows drive playback

- The Audio and Video rows are now the playback controls; the strip's disc/camera/notes
  toggles mirror them (a click adds or removes that source and ends a media solo). A soloed
  media row is heard alone and silences the score; the score's own notes toggle mutes it;
  while the score is silent its track mute/solo/volume/pan are greyed and inert. Linking a
  video (or a recording) hears only the new source, so the same take never doubles.
- The grid panel's opening height and maximum include the media rows; a height the user
  dragged is still kept per track count (media rows may scroll). The volume slider moved
  left and the dB text right so 0 dB never sits under the handle.
- The grid track column names the video row only "Video"; its matrix row shows the YouTube
  title (once the player reports it) and the offset. Double-clicking the row opens the link
  dialogue. The grid header uses the camera icon for show/hide, and the strip's link is a
  **Link a video…** text button.
- Tests: `test_media_strip` 49 (source-toggle mirror, both-media mixing, video title state,
  media-row snapshots looked at); `test_app` 125; app clippy clean.

## 2026-12-07 — Master row is the score's source; silent tracks look muted

- The Master row is now the score's own source row, beside Audio and Video: its mute sets the
  global score mute (no more batch track mutes, so each track keeps its own state), and its
  solo silences both media rows. The mixer's master strip does the same. The strip's notes
  toggle still mirrors the mute.
- While the score is silent (Master muted, or Audio/Video soloed) its track rows look exactly
  like muted tracks and stay fully editable instead of taking a dark overlay. Hovering a row
  gives the reason: "Master is muted", "Audio is soloed", "Video is soloed" or both. The mixer
  strips dim their names the same way and give the same hover reason.
- A muted source no longer keeps a stale solo: muting a row ends its solo, soloing a row
  unmutes it, and `heard()` ignores a solo on a muted source. Muting both media rows now
  brings the score back instead of leaving everything silent. The new `song_soloed` field is
  saved with the media state (skipped when false, so old payloads read unchanged).
- A Master-muted score is left out of the built sequence itself, not only the synthesizer's
  mix, so the mute reaches MIDI output too; a change rebuilds at the same position.
- Tests: `test_media_strip` 51 (both-media mute brings the score back; Master mute/solo),
  `test_app` 125, `test_track_panel` 52, media unit tests 26; media snapshots regenerated and
  looked at (track rows now dim like muted rows).

## 2026-12-07 — Hand-set sync markers drag past automatic points

- A hand-set marker could be refused entirely by `move_point` when the automatic point it
  pushed would overtake the next automatic point: with an automatic sync at every bar the
  marker looked stuck. It now drags the whole automatic tail after it (or before it, to the
  left) along, keeping their spacing, and stops only at the next hand-set point.
- Grabbing a marker by its flag label no longer jumps the line to the pointer: the drag keeps
  the grab offset, so the flag's number can be dragged directly.
- Tests: `test_media_strip` 53 (a hand marker past two automatic points; a flag-label drag),
  `move_point`'s unit test covers the dense tail and its stop at the next hand point; app
  clippy clean.

## 2026-12-07 — Sync flags in repeats: points stay in the order they are heard

- A song with a repeat lost the first pass's flags between the repeat and the bars before
  it: the media state sorted its points by score position (measure, pass), which puts the
  repeat's second pass of an early bar before the first pass of the next bar, and the flag
  labels are placed left to right. Points are now sorted by recording time, and the flags are
  drawn in recording order too; a repeated section shows its first-pass bar numbers and then
  the same bars with `(2×)`, `(3×)`.
- Tests: media unit test for the repeat order; `test_media_strip` 53; app clippy clean.

## 2026-12-07 — The app's own close button and Quit ask about unsaved changes

- Closing with the title bar's X (the only one visible on Linux: the GTK window is
  undecorated) or with Quit ended the app without the unsaved-changes question. Both sent
  `ViewportCommand::Close`, and the GTK host takes that as the app's answer after the
  question (`allow_close`) and destroys the window at once; only the window manager's own
  close request went through the guard. The guard is now `request_close`, reached by the
  window manager's request (`handle_close_request`) and by the close button, the File menu
  and Ctrl+Q alike; `ViewportCommand::Close` is sent only by `close_window`, after the
  questions. The work was in the journal, but the question the user expects was missing.
- Tests: `the_apps_own_quit_and_close_ask_before_closing` (a dirty tab asks and the window
  stays; a clean app closes at once); `a_close_with_unsaved_changes_is_held_and_shows_the_window`;
  app lib tests 461, clippy clean.

## 2026-12-07 — GTK delivers the pointer's own modifiers (Shift+click on the score)

- Shift+click on the score selected the beat and then dragged a free selection on the GTK
  build: the page checks `input.modifiers.shift`, and the GTK host filled the pointer events
  from the *last key event's* state. On X11 a Shift press carries the state from before the
  Shift (its release carries it afterwards), and a Wayland key can arrive before the
  `wl_keyboard.modifiers` update, so the stored state was still empty when the click came;
  only the next key event fixed it. Pointer events carry the state as it is now.
- The press and release now take their modifiers from the GDK event the gesture handles
  (`gtk_gesture_get_last_event` → `gdk_event_get_modifier_state`) and push a
  `ModifiersChanged` before the button, and a capture-phase legacy controller keeps the
  tracked state current from every key, pointer, scroll and touch event — so a released
  Shift no longer stays held until the next key either. The pointer debug log
  (`GSCORE_DEBUG_POINTER`) now names the modifiers the press carried.
- Tests: `gscore-gtk` 9, `test_editing`'s shift tests, app clippy clean. The manual GTK
  check (Shift+click on the score and on the grid at a real window) is still open.

## 2026-12-08 — The GTK Shift fix confirmed

- Shift+click on the score grows the selection on the GTK build at a real window, as the
  other backends do; the modifiers now come from the pointer event (`c8a07d3c`). B3 is done.

## 2026-12-08 — The vertical screen view uses every visible point

- The screen view already took its line width from the window (and ignored the file's
  bars-per-line limit), but it kept the page view's 32-point desk margin on each side, so
  about 64 points of every window were unused. The vertical screen view now has no canvas
  margin: the layout's line is exactly the visible width, with the same note size and
  justification as a page (the layout keeps its own two-space side margins).
- Measured on `basic/staff.gp5` at 100 % (the page's 6 bars a line): 1100-wide window 6 vs 4,
  1366 6 vs 7, 1536 6 vs 8, 1920 6 vs 12, 2560 6 vs 16. A small window shows fewer bars than
  the page (its score area is narrower than A4), which is what the practice view wants; a
  laptop is about A4-wide, so it gains one or two bars; a desktop gains about twice.
- Tests: `the_screen_view_uses_the_whole_window_and_shows_more_bars_when_it_is_wide` (1920:
  more bars than the page and the line fills the visible width; 1366: nothing scrolls
  sideways); `test_editing` 58, `test_app` 125, `test_practice` 14, `gscore-layout` all,
  clippy clean. Looked at both views rendered at 1600×900.

## 2026-12-08 — Shift+Insert opens the section editor; the GP8 shortcut list is complete

- `Shift+Insert` (Guitar Pro's Edit Section) was the one B13 piece left unbound. It is a new
  palette action, `edit_section`: the section dialog opens on the cursor's bar, prefilled with
  the bar's own title and colour or blank when the bar starts none, so one key both creates
  and edits a section (one undo step, as from the bar menu). The shortcut sheet picks it up
  from `ACTIONS`; `docs/usage.md` lists it.
- `docs/milestones/round-2026-12-07.md` section 7 is now the full carry-over list from Guitar Pro's
  official shortcut page (read 2026-12-08): 14 proposals with free keys (signatures, fermata,
  section/track/tab navigation, play from the beginning, fade out, semitones, arpeggios,
  design mode, add track, Save All, close all), then what has no feature to bind yet and why,
  then what we deliberately keep different. Nothing beyond Shift+Insert is bound until the
  maintainer picks.
- Tests: `shift_insert_opens_the_section_editor_on_the_cursors_bar` (bar 2, not the first;
  creates, then edits the same section), the keymap's `Shift+Insert` binding, `test_editing`
  59, `test_app` 125, `gscore-edit` all, clippy clean.

## 2026-12-08 — Guitar Pro's shortcut list carried over

- The maintainer approved thirteen shortcuts from GP8's official list. Bound: `Shift+Insert`
  (Edit Section, already), `Ctrl+K` / `Ctrl+T` (the bar's key and time signature dialogs),
  `F` (fermata, outside step entry), `Ctrl+Alt+Left` / `Ctrl+Alt+Right` (previous/next
  section), `Ctrl+Up` / `Ctrl+Down` (previous/next track), `Ctrl+Tab` / `Ctrl+Shift+Tab`
  (tabs, wrapping), `Shift+Space` (play from the beginning), `Alt+Shift+Up` / `Alt+Shift+Down`
  (a semitone), `Ctrl+Alt+D` (design mode), `Ctrl+Alt+N` (add track), `Ctrl+Alt+S` (Save All),
  `Ctrl+Shift+W` (close all tabs). Add Track uses GP's other chord: GP's `Ctrl+Shift+Insert`
  is our Paste Around (AGENTS.md section 7).
- New actions: `KeySignature`, `TimeSignature`, `Fermata` (palette staff dialogs, like
  `EditSection`), `PreviousSection` / `NextSection` (`Cursor::to_section`: from inside a
  section back to its own first bar first), `PreviousTrack` / `NextTrack` (the tracks on
  screen, else the song's order, at the same bar), `NextTab` / `PreviousTab`, `PlayFromStart`
  (stops, cursor to the start, then starts there whatever a loop or selection says),
  `ToggleDesignMode`, `AddTrack` (the new-track dialog below the cursor's track), `SaveAll`,
  `CloseAll`.
- Tests: the keymap's new chords; `previous_and_next_section_stop_at_section_starts`; app
  tests for the four dialogs/design/track navigation and for tabs, play from the start, add
  track, Save All and Close All. The shortcut-editor test now changes Copy to `Cmd+Alt+K`,
  since `Cmd+K` is taken. `gscore-edit` all, `test_editing` 61, `test_app` 125, clippy clean.
- Known platform caveat: many Linux desktops keep `Ctrl+Alt+arrows` for workspaces and
  `Ctrl+Alt+D` for the desktop; the same commands are in the menus. `docs/usage.md` lists the
  keys; the plan's section 7 marks them bound.

## 2026-12-08 — Every shortcut shown in the app comes from the keymap

- The File menu's Save All had no key (it was a plain button), and the new Close All was only
  in the tab menus. Both are menu entries now, with their keys. The tab strip's context menu
  and the empty strip's menu show Save, Save As, Save All, Close and Close All; the empty
  workspace's "New song…"/"Open song…" show Ctrl+N/Ctrl+O; the bar menu's New/Edit section
  show Shift+Insert; Tools › Step entry shows Shift+N (a selectable entry now, not a
  checkbox); the grid's New track button, its "Add track below" menu and the mixer switch's
  tooltip show their keys.
- All of them read one helper, `toolbar::menu_shortcut` (the first key a keymap binds) or
  `key_hint` for tooltips, from the live keymap: a custom binding shows at once. Tested by
  rebinding Save All in the shortcut editor and reading the File menu again (Ctrl+Alt+J).
- The grid takes the keymap as a parameter now (`grid::draw`, `body`, `bar::header`,
  `rows::body`/`track_header`) instead of hard-coded text; `tab_widget` does too.
- Tests: `menus_show_every_key_from_the_keymap_and_follow_a_rebind`; the empty-workspace and
  update-question snapshots regenerated and looked at (two buttons gained their keys);
  `test_app` 126, `test_editing` 61, `test_track_panel` 52, `test_song_grid` 9,
  `test_media_strip` 53, `gscore-edit` all, clippy clean.

## 2026-12-08 — Rule: shortcuts shown in the UI come from the keymap

- Added to `AGENTS.md` (section 5, decision 7, and the definition of done) and `CLAUDE.md`:
  every place that shows a key — menus, tab and empty-strip menus, tooltips, dialogs, the
  empty workspace, in-app help — looks it up from the keymap when it is drawn, never as typed
  text, so a user's override shows at once. Menus use `action_button`/`menu_shortcut`,
  tooltips `key_hint`; only the interface zoom (read by the app itself) is fixed text, with a
  comment. `docs/usage.md` lists the defaults and is documentation.

## 2026-12-08 — The grid faders' double click reset, and the fader beside the solo button

- Double-clicking a track's (or the master's) volume fader did nothing: egui 0.37's `Slider`
  senses only dragging, so `Response::double_clicked()` never fires — the master row's reset
  had never worked either, and the track rows' own press counter reset on the frame after
  the press, where the slider's release put the clicked value back.
- `mixer::volume_fader` (used by the track rows, the media rows' neighbours and the master
  row) now counts presses on the fader's slot and applies the reset to 0 dB on the release,
  after the slider's own value for it. The whole double click is one undo step:
  `GridAction::JoinPrevious` / `Editor::join_previous` let the reset continue the undo entry
  of the click's first press (a press otherwise breaks the merge).
- The fader's slot starts 2 points right of the solo button (`volume_rect` is built from
  `solo_rect`); it had overlapped the solo button by 4 points.
- Tests: `double_clicking_a_tracks_volume_handle_resets_it_to_0_db` and
  `double_clicking_the_master_volume_handle_resets_it_to_0_db` (short frames, the reset, one
  undo step back, and a single click still setting the value), plus the mixer geometry test
  `the_fader_starts_after_the_solo_button`; app snapshots regenerated and looked at
  (the faders moved 6 points right).

## 2026-12-08 — The double click reset on the mixer strips' faders

- Every strip fader in the mixer (tracks, the audio and video rows, the master, the drum
  parts and the reverb, compressor and chorus buses, the metronome) now resets to its 0 dB
  on a double click, as the grid's rows already did; the strip's tooltip says so. A third
  click counts too: egui calls a fast click before the pair a triple click, and the reset is
  the right answer for that gesture as well.
- One undo step for the whole double click. The strip faders' changes arrive with no merge
  flag (`sound_merge` needs the pointer down, so the release frame's reset would have
  started its own entry), so `GridAction::JoinPrevious` lets a reset continue the entry the
  click began: `Editor::last_undo_id`, the app's `press_entry_before`/`press_time` and
  `join_next` (a sound change counts as continuing for that action). It joins only when the
  double click's own first press changed something, so it never swallows an older edit.
- Tests: `a_double_click_on_a_mixer_fader_resets_it_to_0_db` (track and master strips, one
  undo step), `double_clicking_a_media_strips_fader_resets_it_to_0_db` (the Audio strip) and
  `a_double_click_on_a_drum_parts_fader_resets_it_to_0_db` (the Kick, which has no level of
  its own until it is edited).

## 2026-12-08 — CI on the merged branch: one platform bug, two stale tests, the snapshots

- Windows and macOS failed to compile: `webview_video.rs::park` called
  `video_placement::parked(...)`, but the module is imported for its items
  (`use super::video_placement::{Placement, parked, physical}`), so both jobs stopped at
  `E0433` plus an unused import. Linux never compiles that file, so `cargo xtask layers`
  stayed green. It calls the imported `parked(...)` now.
- `only_changed_shortcuts_are_stored_and_bad_ones_are_skipped` bound Copy to `Cmd+K`, which
  is the key signature's default now: taking it over stores an empty override for
  `key_signature` too (correct, so the default does not come back), so the test saw two
  entries. It binds `Cmd+Alt+K` (a free chord).
- `guitar_pros_keys_save_and_close_every_tab` closed the New track dialog by clicking its
  title bar's ×; kittest sends the press and the release in one frame, which that button (a
  `click_and_drag` title bar with a nested click) does not register. It closes with Escape
  now and asserts the dialog is gone.
- 18 snapshots were stale: four dialogs over the empty workspace (its buttons gained
  `Ctrl+N`/`Ctrl+O`), thirteen grid and score views (the volume faders moved 6 points right,
  clear of the solo button) and `screen_view` (the vertical screen view fills the width).
  Regenerated with `UPDATE_SNAPSHOTS=1` and every changed image looked at: the pixel diffs
  lie only at those places.
- Checks: the five failed targets green on the machine and in `bwrap`, `cargo test
  --workspace` green, cross clippy green for `x86_64-pc-windows-msvc` (cargo-xwin) and
  `aarch64-apple-darwin` with the `~/.cache/gscore-cross` toolchain.

## 2026-12-08 — A pre-release published from a draft did not build

- The v0.5.1 release was saved as a draft (created 00:48 UTC) and published as a pre-release
  later (06:37); no Release run started. Nothing in `.github/workflows/` had changed since
  v0.5.0 (the trigger was the same): GitHub fires no `prereleased` event for a pre-release
  published from a draft, only `published` — its documented exception, so a release created
  directly and one saved as a draft first behaved differently.
- The Release workflow now triggers on `published`, and its first job runs only for a
  pre-release (`if: github.event_name == 'workflow_dispatch' ||
  github.event.release.prerelease == true`), so a pre-release builds whether it was a draft
  or not, and a full release — or promoting a pre-release — still builds nothing (every job
  needs that first one).
- The existing v0.5.1 release: "Run workflow" with tag `v0.5.1` (the workflow's existing
  `workflow_dispatch` input) builds its current commit and attaches the assets.

## 2026-12-08 — Slides and hammer-ons across a barline are drawn

- A shift or legato slide, hammer-on or pick slide whose target is the first note on the
  same string in the next measure played correctly but was not drawn: the links pass looked
  only inside one measure, and the barline pass handled ties alone. Maintainer report:
  "Shift slide between a note over two bars does not seem to work".
- `measure::draw_barline_ties` is now `draw_barline_links`: after the ties it draws the
  tab's slide line / hammer slur / pick-slide wiggle and the notation staff's slur or slide
  line from the last note on each string of one bar to the first on that string in the next
  (`draw_tab_barline_links`, `draw_notation_barline_links`; the notation geometry lives in
  `notation::marks::draw_barline_link`, reusing `draw_links`' spacing). At a system break
  each side gets a fragment, as ties already do. A tie's destination is left to the tie.
- Tests: `a_shift_slide_crosses_the_barline` (tab only, notation only, both: 1/1/2 lines
  crossing), `a_hammer_on_crosses_the_barline`, and
  `a_shift_slide_across_a_system_break_is_split_into_fragments` (two ticks, nothing drawn
  between the systems). Checked the SVGs by eye. Existing tie tests and goldens unchanged.
- Open: a slide whose next note on the string is two or more bars away is played but not
  drawn (no barline link for it); the ASCII tab keeps its `S`/`s` fallback; notation pick
  slides across a barline are not drawn yet (the tab's are). Playback already handled all
  of these (`apply_slide_targets` spans the whole performance).

## 2026-12-08 — Transpose: a real "Change the tunings" (retune the whole band)

- Maintainer report: a band song that moves from E standard to Eb should have every
  instrument's tuning changed by a semitone; the Transpose window could only move the
  tuning fork's listening offset or change the fingerings. "I guess this should only be an
  option to choose from, but by default this should really transpose something?"
- `Song::transpose_tunings(scope, semitones)` (`gscore-model/edit/transpose.rs`,
  `Command::TransposeTunings`, CLI `transpose_tunings`/`retune`): shifts every open string of
  every string track by the semitones, keeping the fret numbers, the tablature and all note
  effects, so the same fingerings sound lower or higher. Tracks without a real tuning
  (voice, piano, synth) have their notes moved instead; drum kits stay. The whole-song
  scope also moves each key change point by the same interval (E major to Eb major, E minor
  to Eb minor; the spelling with the fewest accidentals), so the notation reads in the key
  it sounds in; a single-track retune leaves the key alone. Any listening transposition on
  the touched tracks is reset to 0 (the fork's A/B switch goes off when nothing is left), so
  it does not add up. One undo step; a retune that would leave MIDI's range is refused with
  the song unchanged.
- The Transpose window now asks "What to transpose": **Change the tunings** (the default),
  **Change the fingerings**, or **Only the sound (like the tuning fork)**; the scope radios
  are unchanged. Status: "Changed the song's tunings down a semitone".
- Fixed while here: `Song::transpose_notes` rebuilt the song and dropped the linked
  recording/video state (`media_state`); it is carried over now (`notes_transposed_keep_the_views`).
- Tests: model (`retuning_keeps_the_frets_and_moves_what_sounds`,
  `retuning_moves_a_voice_or_keyboards_notes_instead`,
  `every_key_change_point_follows_the_tunings`, `a_retune_that_would_leave_midi_is_refused_whole`,
  `a_real_retune_folds_away_the_listening_transposition`, key spelling unit tests),
  `panic_hunt` over the new command, and the app test
  `the_transpose_window_changes_the_tunings_by_default` (the window's picture was checked
  with the snapshot example).
- Open: chord diagrams (their names) and the capo are not changed by a retune; a string
  track whose file stored no tuning is left alone; `cargo xtask corpus`/`bench` not yet run
  for this change.

## 2026-12-08 — One slide per pair, visible line-break fragments, Ctrl+Shift+Z undo

- A link effect (shift slide, legato slide, hammer-on, pick slide) toggled over a selection
  now joins each pair of selected notes on a string once: the last note of a run is the
  target and starts no second link (`link_origins` in `edit_effects.rs`). The palette tile
  reads "on" from the origins, so a second press takes the link off again; a single note
  still links on to the note after the selection. Tests:
  `a_slide_over_a_run_of_selected_notes_links_each_pair_once` (two and three notes, on and
  off, and the single-note case).
- A slide across a system break is drawn as a short **slanted** tick on each side; before,
  the tab's ticks were flat on the string line and so invisible. New
  `ornaments::draw_slide_fragment` (tab) and `SLIDE_FRAGMENT_RISE` (notation); the layout
  test now requires the ticks to be slanted.
- `Ctrl+Shift+Z` is a second undo key (`Ctrl` is physically Control on macOS, so
  Command+Shift+Z stays free; on Windows and Linux `Ctrl` is the primary modifier). The
  keymap tests expect both keys for undo.
- The Transpose window's third choice is labelled "Only the sound" (no tuning-fork
  reference, which not every user knows); the prose in `docs/usage.md` still says what it
  does.

## 2026-12-08 — The dB field selects its text and shows half-decibel steps

- Clicking a track's, bus's or the master's decibel readout now selects the whole number
  (`TextEditState` + `CCursorRange::select_all_str`), so typing replaces it instead of
  having to select it by hand first (`the_grid_switches_to_a_mixer_view` types without
  Ctrl+A now).
- The readout and a typed level use Guitar Pro 7's half-decibel steps, and below −36 dB the
  readout is −∞ (typing below it sets silence). Entering −11 now shows −11.0 instead of
  −11.1; −36.0 shows −36.0, −36.5 is silence. The high end stays the fader's own top (0 dB
  for a track, +4.7 dB for the master, shown +4.5): the gain is still the synthesizer's
  channel-volume curve, so it has no +10 dB headroom. Tests: the mixer's dB unit tests and
  the regenerated grid/bus snapshots (their pixel diffs are only the readout glyphs).

## 2026-12-08 — Missing media is a normal notification, and the score takes over

- Opening a song whose linked recording is not on this machine (another computer, or the
  file moved) no longer starts a doomed decode that raised an error *alert* and opened the
  notifications window. The file is recognized as missing before decoding, the bell gets a
  normal notification ("take.wav is not here: the song plays its own sound…"), and the sync
  strip keeps saying File not found with Find the File… (`sync_recording`).
- A chosen source that cannot play now falls back to the score, in the sound and in the
  grid: a recording that is not read (missing, or still decoding) and a video this build
  cannot show drop out of `Heard`, so the score's tracks are no longer greyed as if muted
  while they actually play. `heard_playable` in `media.rs`; the grid and the mixer use it
  through `GridView::media_heard`. A Master mute is the user's own choice and stays.
  Tests: `a_source_that_cannot_play_gives_the_score_its_sound_back` and the updated
  missing-recording test (the list stays closed); grid and mixer media snapshots regenerated
  (their diffs are only the idle Audio/Video rows and strips).
- The Audio and Video rows no longer paint a black `from_black_alpha(110)` box over their
  controls while the audio is switched off; the widgets' own disabled dimming greys them as
  ordinary controls (`media_strip_off` snapshot regenerated).

## 2026-12-08 — Windows video: the WebView2 workaround URL, and a page that says it never started

- Fixes the Windows desktop video showing a black pane with no sound. `webview_video` loaded
  the page with `guitarscore://localhost/` through `wry::WebView::load_url`, but wry only
  rewrites a custom scheme to its WebView2 workaround (`http://guitarscore.localhost`) for a
  URL given to the builder; `load_url` hands the URL to WebView2 unchanged. WebView2 cannot
  navigate that scheme, so the view stayed on the initial black blank page. Windows now
  asks for the workaround address itself (`PAGE_URL` is per platform); macOS keeps
  `guitarscore://localhost/`.
- The system web view now logs when it is created, each page-load start/finish, and the page
  URL (target `gscore_app::video`), and a page that sends no report within 10 s becomes an
  error (`status`), so the Video window parks the native view and shows the message and the
  app falls back to the recording or the score instead of a silent black picture. The lines
  are in `Help › Show app logs…`.
- Confirmed on Windows by the maintainer (2026-12-08): the video now shows and plays
  with the WebView2 workaround URL. The test build was cross-compiled with cargo-xwin.

## 2026-12-09 — GP7 saves from GP3-5 now carry a complete RSE sound

- Maintainer report: `tout.gp` (created from an existing tab with GuitarScore) opens in
  Guitar Pro 7 with every note in place but plays no instrument, only the drums, and those
  not normally. Our generated `<Sounds>` had the path, name, program and soundbank patch
  but not the `<Pickups>` and `<EffectChain>` that every Guitar Pro 7 save writes. GP7
  accepts the file visually and its RSE engine starts nothing for those tracks.
- `gm_sounds_rse.rs` (new, generated from `guitar-pro-reference/probes/guitar-pro-saved`)
  holds the pickup choice and effect chain Guitar Pro writes for all 128 programs and the
  drum kit. The writer now builds the whole preset; a bare sound an older build wrote is
  completed on the next save when its path and patch match the program (so `tout.gp`
  repairs itself when opened and saved). Tracks also get `<ForcedSound>-1</ForcedSound>`,
  the channel-strip pan/level automations and, for stringed tracks,
  `<UseOneChannelPerString/>`.
- The reference probes' GP7 saves vs ours showed the whole difference: full sound, forced
  sound, channel-strip automations, transpose (left out: playback uses the note's Midi
  value), and Guitar Pro normalizing MIDI ports to 0. Test files:
  `~/Dropbox/guitarscore-gp-check/tout-sound-test/` (`tout-6-repaired-by-guitarscore.gp`
  is the fixed save).
- Tests: the GP5 save test now expects the pickups, chain, forced sound, automations and
  per-string element; a bare sound is completed; `cargo xtask corpus` found no new loss.
- The reference notes showed a second missing piece: Guitar Pro 7 writes
  `<Property name="Midi"><Number>…</Number></Property>` on every note, and ours had none.
  `build_note_xml` now writes the sounding MIDI note (the concert pitch for a pitched note,
  the drum's own note for a drum), and `gpif_check` requires it. The repaired `tout.gp`
  test file now has both the full sounds and the MIDI note on all 299 notes.
- Reference check: saving GP7 files again showed the whole `<Sounds>` chain survived, but
  our writer reset the other 14 RSE `<ChannelStrip>` parameters to 0.5 and replaced its
  automations, even though they differ per track and carry level/EQ. `Track` now keeps
  `gpif_channel_strip`; the writer writes the whole strip back (volume/pan and their bar-0
  automations only when edited). `09-band-gp5.gp`, `08-band-gp4.gp`, `16-...` and
  `31-drums-only.gp` now round-trip with identical channel-strip strings and identical
  `<Sounds>`. Tests: `channel_strip_tests` and the `sounds_tests` round trip.
- The program mapping now covers the **whole** default preset: `gm_sounds_rse.rs` also
  holds the 16 channel-strip values Guitar Pro writes for each of the 128 programs (and
  the drum kit), and `rse_parameters` uses them, replacing only volume and pan. A GP5
  converted to GP7 now matches Guitar Pro's own conversion of the same file in every
  channel-strip value except the app's volume/pan (verified on
  `megadeth-a_tout_le_monde_5.gp5`: the first five tracks' 0-8 values are identical).
  Tests: `a_generated_strip_uses_guitar_pros_defaults_for_the_program`.
- An acoustic modelled tone now also sets the track's General MIDI program: nylon 24 and
  steel 25, both when a tone is chosen (`choose_track_tone`) and when the engine is switched
  to those kinds (`set_track_engine`). A GP7 save then writes Guitar Pro's nylon/steel RSE
  preset, pickups, effect chain and channel strip instead of the distortion program the
  track may have carried from its source. Electric and bass kinds name several programs, so
  they are left as chosen. Test:
  `choosing_an_acoustic_engine_sets_the_general_midi_program`; demo file
  `tout-13-acoustic-track.gp` (third track set to program 24). This was found because
  `tout-10` still played the renamed acoustic track as Distortion: the mix test had not
  touched the stored program.
- Why a derived "Marty Friedman" track showed a different G-EQ than its Guitar 2 source:
  Guitar 2 in GP7's conversion of the original GP5 has two sound presets (Clean and
  Distortion) and three Sound automations (Clean at bar 0, Distortion later, Clean again).
  A GuitarScore save keeps only the first sound and one automation, so the derived track
  stays on Distortion while the original can be on Clean (+3.1 dB) at some bars. Recorded
  in `docs/gaps.md` as a GP5 RSE sound-change loss; not caused by the G-EQ mapping, which
  is right for the active preset.

## 2026-12-09 — The vertical screen view drops the file's stored line breaks too

- B5's "as many bars as fit" only removed each track's bars-per-line *count*. GP7 also
  stores the file's lines as a line break (`SystemsLayout`) on each line's first bar, which
  the importer reads into `Measure.line_break`, so a single track still broke after three
  bars at any window width and zoom (seen with `~/Desktop/holywars synced.gp`: 3 bars at
  1800 px). `ignore_bars_per_system` now also drops `SystemBreak::Line`; a page break still
  starts a page. Page view, PDF and `gscore-cli render` keep the file's layout.
- Measured with that file, track 1, ignoring the stored breaks: 124 spaces (A4) 5-6 bars a
  line, 300 spaces (an 1800-space line, about 1800 px without panels) 11, 600 spaces 22-29.
  The 1800 px window with both panels (about 1250 px of score) shows 8 bars on the first
  line. The same song's all-tracks view was already unaffected by its per-track
  `SystemsLayout` (it uses `ScoreSystemsLayout`).
- Tests: `the_screen_view_drops_the_stored_line_breaks_that_make_up_the_file_layout`
  (`gscore-layout`); `gscore-layout` all, `test_editing`'s screen-view test, clippy. The
  `screen_view` snapshot was regenerated and looked at (all tracks: 8 bars on the first
  line at 1400 px, the last line's rest left at its natural width). `test_practice`'s swipe
  test now opens `basic/staff.gp`: the ten-bar `multi_staff.gp` fits a 390 px phone at 100 %
  once its lines pack more bars, so it no longer scrolled; the drag now goes across the line
  instead of down through a wide first bar.

## 2026-12-09 — The last two reference files save as GP7 again (27 lyrics, 29 tremolo picking)

Found with the Guitar Pro check's new sound check: `ours/27` and `ours/29` were still the
4 Dec saves, since today's writer refused both as read-back defects.
- 27: the GP4 lyrics hold Windows line breaks ("\r\n"); an XML reader hands a GP7 file's
  "\r\n" back as "\n" (Guitar Pro's own save has the raw "\r\n" too). A line break is a
  syllable break either way: `differences` no longer compares the kind of line break.
- 29: GP3-5 store tremolo picking per note, GP6/GP7 per beat. A chord with it on one of
  three notes comes back with all three picked, in our save and in Guitar Pro 7's own
  conversion. Decided with the owner: a format limit, not a defect. `gp7_format_losses`
  (model) predicts those differences; `known_losses` lists them for `.gp`, so the save asks
  the format-loss question. That dialog now shows what becomes of each detail ("tremolo
  picking: nothing became Sixteenth", from `Difference::readable`) and says "with these
  details changed" / "Save anyway", since a limit can add as well as drop.
- Tests: `lyrics_differing_only_in_their_line_breaks_are_equal` (model),
  `tremolo_picking_on_one_note_of_a_chord_is_a_gp7_format_loss` (session, end to end via
  `testing::chord_with_tremolo_notes`); `save_format_losses` snapshot regenerated (the
  read-back dialog's snapshot moved 18 px: both dialogs share one window).
- `ours/27` and `ours/29` in the reference folder saved again; 27 of 27 pass
  `guitar_pro_problems`.

## 2026-12-09 — Review fixes: multi-tab close, media fallback, Windows Insert keys

- A Close All / Close Others whose Save was cancelled (Save As or the format-loss question)
  is called off whole: `abandon_save` clears the queued closes too. Before, the next close
  of one changed tab went on to close the tabs Close All had queued.
- The video's status uses `heard_playable` like the grid and the recording: a soloed video
  that stops playing falls back to the score (no longer to a recording that is missing,
  which was silence), and never undoes a Master mute.
- Windows: egui-winit made Shift+Insert a paste (it ran Paste Around) and Ctrl+Insert a
  copy, so Edit Section and Insert Measure could not be pressed. Its clipboard shortcuts are
  off there; `clipboard_keys` makes Ctrl+C/X/V events itself (text from `arboard`, already
  in the tree) and keeps the Insert/Delete clipboard keys only while a text field has the
  keyboard. Unit-tested on Linux; to be confirmed on Windows.

## 2026-12-09 — Self-update: download, verify, stage, swap, probation

- Approved change of the 2026-11-13 "never downloads or replaces itself" decision for all
  four layouts in `docs/milestones/m20-plan-self-update.md`: Linux AppImage, Linux extracted folder,
  Windows zip folder and macOS bundle. Package-managed (deb/Snap/Flatpak), read-only and
  unknown copies still point at the release page; a source build never updates.
- New crate `gscore-update` (L3, native): layout detection over a small `Probe` trait,
  asset choice, `SHA256SUMS`, a chunked HTTPS download with a hard cap and Cancel, ZIP
  through `craft-zip`, `.tar.gz` through `craft-tar` + `flate2` (both bounded), unsafe-name
  and link refusal, a same-filesystem staging folder, a `gscore-cli --version` preflight
  with a temporary config folder and a 20 s timeout, a JSON journal written atomically, a
  swap with `.old` files (main binary last), rollback on failure, and one probation start
  (`boots` counter): a new build that crashes before confirming is restored by the next
  start. On Windows the helper is `gscore-cli update --apply --wait-stdin`, copied out of
  the install first, so the running images are free; the app holds the pipe and exits.
- App: the update window now offers **Never install**, **Skip this version**, **Open
  release page** and, for a copy the app may replace, **Download and replace**; progress
  and the ready-to-restart window show the archive, its size and the SHA-256. The install
  is applied only when the user chooses **Restart now**, after the existing unsaved-change
  questions; a cancelled close forgets it. Settings › Editor gained "Offer to download and
  replace an update" (default on). Startup checks an interrupted journal before the window
  opens, and the first healthy start confirms after 5 s.
- Release workflow: the Linux stage is now uploaded as `.zip` beside `.tar.gz` and the
  AppImage, so the updater's bounded ZIP reader covers every directory install.
- Tests: `gscore-update` 39 (detection table, checksums, archive attacks with hand-built
  ZIPs, tar, swap/rollback/probation, a fake release server running the whole
  download→verify→stage→preflight→apply→confirm path, and a wrong checksum leaving the
  install untouched); app update parser/UI tests; the `update_available` snapshot was
  regenerated and looked at (the three answers for a source build). `cargo xtask layers`
  passes, including the wasm checks.
- Open: the Windows and macOS paths are compiled but not tried on those machines (manual
  checks listed in the note); signing/notarization (M20) still missing, so Gatekeeper and
  SmartScreen warnings remain; no delta updates or package-manager integration.

Review fixes (same day):
- A start that meets a staged or half-finished swap now acts on the phase before the
  version: the old build (the one that starts when the swap stopped before the main
  binary) restores the `.old` files instead of deleting them, and removes the staging
  folder of an update the user never restarted into. Test:
  `a_swap_cut_off_before_the_main_binary_is_undone_by_the_old_build`.
- The offer tests writing (`confirm_writable`: an empty folder created and removed beside
  the install, and in an extracted install folder). Write bits called a root-owned `/opt`
  folder and Program Files writable, so the refusal came only after the download.
- The download has no total time limit any more (a slow line could not fetch the archive
  in 300 s): 30 s to connect, 60 s for the answer, 60 s per read.
- A normal quit during the probation start confirms the new build (a quit within 5 s used
  to roll it back), and progress no longer blocks the download when the window does not
  repaint.

## 2026-12-10 — A `.bak` only of what another program wrote

The desktop app left a `<name>.bak` beside every song it ever saved over. Decided with the
owner: a backup is worth it only for a file another program (Guitar Pro) wrote last, so the
user can go back to that version there; a file GuitarScore keeps gets none.
- The `.gp` writer adds `Content/GuitarScore` ("Written by GuitarScore.", the same bytes in
  every save). The score carries no sign of its own: the writer copies Guitar Pro's version
  header, and the notes' state block is the user's text to Guitar Pro (which keeps it) and
  is left out of a song with nothing to keep. `gscore_io::written_by_guitarscore` reads it.
- `gscore_session::save_with_backup` with `Backup::OtherProgram` (the desktop Save): a file
  without the mark is backed up, replacing an older `.bak` (it then holds the version the
  other program wrote last); a file with it is not. `save` keeps `Backup::FirstOverwrite`
  for `gscore-cli convert`/`edit` (owner: the command line stays as it was).
- Files saved by earlier GuitarScore versions have no mark, so their first save after this
  refreshes their `.bak` once.
- Open (owner, with Guitar Pro 7): that Guitar Pro opens a file with the extra entry, and
  that its own save drops it. If Guitar Pro kept it, a Guitar Pro edit after ours would get
  no backup.
- Tests: `our_saves_carry_the_mark_and_other_files_do_not`,
  `the_app_backs_up_only_what_another_program_wrote` (session);
  `ctrl_s_saves_a_gp_file_in_place_with_a_backup` now saves twice (the second save makes no
  backup and leaves the first alone).

## 2026-12-10 — Trying an update without a new release; Linux updates from the `.tar.gz`

- `GSCORE_UPDATE_TEST_VERSION=v0.5.1` makes the update check compare GitHub's latest
  release with that version instead of the build's own, so a copy installs the current
  release over itself (owner's idea, to test the update without publishing one). Allowed
  in release builds: it only makes the copy believe it is older; the download is still
  this project's latest release checked against `SHA256SUMS`. The window says
  "v0.5.1 (update test)". The startup recovery and the journal keep the real version, and
  `start_new` removes the variable, so the restarted copy does not offer the same release
  again.
- The Linux release no longer uploads the stage as `.zip` beside the `.tar.gz` (added the
  day before only to reuse the ZIP reader; the tar reader came anyway). A Linux folder
  updates from the `.tar.gz`, the archive people unpack by hand, so the path an update test
  takes is the one users get. `Layout::archive_kind` says `TarGz` for it.
- Tests: `the_test_version_is_compared_and_shown`, `an_update_test_says_so_beside_the_version`
  (app), the asset choice takes the
  `.tar.gz` even beside a Linux `.zip`.

## 2026-12-10 — The update check can offer pre-releases

- Settings › Editor › "Also offer pre-releases" (`update_pre_releases`, off; desktop). On,
  the check asks GitHub for the newest releases (`/releases?per_page=20`) instead of
  `/releases/latest` and offers the highest version that is not a draft, a pre-release or
  not; a tag that is no version is skipped. The asset, link and checksum rules are the
  same, so a pre-release installs like a release. The browser keeps asking for the latest
  full release (its own updates are the service worker). Asked by the owner, to test the
  self-update from a pre-release.
- Test: `with_pre_releases_the_highest_version_in_the_list_is_offered`.

## 2026-12-10 — GP7 keeps our score text: written as CDATA

Owner's GP7 check of the hidden marker: Guitar Pro drops `Content/GuitarScore` when it
saves (as wanted), so the `.bak` rule works. It also showed that Guitar Pro 7 displays
a title, artist or notices written as plain text but drops them on its own save; the
same notices written as CDATA came back byte for byte, our `::GS1:` block included. The
exporter now writes the score's text fields (title, subtitle, artist, album, words,
music, copyright, tabber, instructions, notices), track names, short names and lyric
lines as CDATA, the way Guitar Pro writes them. Test:
`score_text_and_track_names_are_written_as_cdata`. Owner check pending: a fresh save
keeps title, artist and notices through a GP7 save.

## 2026-12-10 — Update window: three answers, notes that look scrollable

- Owner's first look at the update window with a real offer: the title bar and text did not
  reach across the window, and the notes did not look scrollable. Cause: four buttons are
  wider than the alert's fixed 460 px, so the modal grew for them while the title bar and
  body stayed 460 px; the notes' floating scroll bar showed only on hover.
- "Never install" is gone from the window (it read as "skip this version" or as "stop
  checking"; it turned off Download and replace). The switch stays in Settings › Editor.
  Three answers fit the window again.
- The notes sit in a framed, darker box with a solid scroll bar, up to 180 px tall.
- Tests: `the_offer_has_no_never_install_button`; snapshot `update_available` updated.

## 2026-12-10 — Release notes drawn from their Markdown (craft-markdown)

- The update window's notes were shown with a few line rules (headings, `- ` items, `**`
  removed); inline code, links, numbered and nested lists showed as raw text. They are now
  read by craft-markdown (craft-libs, suggested by the maintainer) into craft-flow's model
  and drawn in `app::updates::notes`: headings in the bold face, nested and numbered lists
  with hanging indents, bold, italics, strikethrough, inline code, quotes, code blocks, and
  links that open (only `https://`). Tables show their cells' text. At most 400 blocks.
- Brings craft-flow, craft-html, craft-wordmodel and craft-math (same craft-libs commit);
  the web build compiles it too (no new warnings).
- Test: `release_notes_are_drawn_from_their_markdown`; snapshot `update_available` updated.

## 2026-12-10 — The update windows are wider

- The offer and its steps (download progress, ready to restart, failure) use a 580 px
  alert (`alert_with_width`, `WIDE`) instead of the 460 px of every other question, so
  the notes and the install facts wrap less. Owner asked for a little more width.
- Snapshot `update_available` updated.

## 2026-12-10 — The update downloads in the background

- Owner's request after the first real update: work on while it downloads. "Download and
  replace" closes the offer; the notifications open with a pinned entry (title, progress
  bar with MB of the release asset's size, Cancel; steps after the download move the bar
  without a measure), and the bell shows a small progress ring while it runs (owner: the
  list must pop up at once, not only the indicator).
- Ready: a notification "… is downloaded and checked" with **Restart now** (new
  `MessageAction::RestartForUpdate`), and the list opens again. Failure: an alert whose
  **Show** brings the offer back (release page, try again). Cancelled: a quiet notice.
- The progress, ready and failure windows are gone (`Install::Failed` too). A new check
  while a download runs or waits only opens the notifications. Quitting without the
  restart discards the staged copy (as "Not now" did); a restart called off at the
  unsaved-songs question puts the update back to waiting, with its notification.
- Tests (install.rs): `the_progress_says_how_much_of_the_download_arrived`,
  `the_download_runs_in_the_notifications_and_ends_with_a_restart_button`,
  `a_failed_download_is_an_alert_that_shows_the_offer_again`,
  `cancel_in_the_notifications_stops_the_download`,
  `a_called_off_restart_leaves_the_update_waiting`.

## 2026-12-10 — A leftover backup stops the update before anything moves

- Owner's second Linux run failed at "Restart now": "the previous backup
  …/licenses/Bravura-OFL.txt.old already exists". The `.old` files were left by the first
  test update (to v0.5.2, which has no updater to confirm and clean up) and a by-hand reset
  that missed `licenses/`. The swap noticed the stale backup only at that file, after
  others had moved, and its rollback then restored every `.old` it found, the stale ones
  included (same content here; with another version's files it would have mixed them).
- `swap::no_leftover_backups` now checks every backup the update would write: once after
  the download (so the failure notification comes before "Restart now" is offered) and
  again in `apply` before the journal says swapping. Nothing moves when one is there; the
  message names one and the count.
- Test: `a_leftover_backup_stops_the_swap_before_anything_moves`.
- Then, owner's choice: the updater removes such leftovers itself. After the download, if
  no journal exists (no update in progress: one that is over, or a release without the
  updater that never cleaned up), the `.old` backups of the files the update replaces are
  deleted (`swap::remove_leftover_backups`); other `.old` files in the folder stay. While a
  journal exists they may be the way back, so they stay and the update is refused as
  above. Tests: `backups_of_a_finished_update_are_removed_before_the_next`,
  `backups_of_an_update_in_progress_are_kept`.

## 2026-12-10 — Windows: the helper is checked before an update is offered

- Owner's question: does Windows find out early when `gscore-cli.exe` (the helper that
  swaps the files in after the app closes) is unusable? It was only checked for being
  there; one that exists but does not start (blocked by a scanner, broken) showed only at
  "Restart now", after the download.
- `gscore_update::confirm_helper` runs the installed `gscore-cli.exe --version` (settings
  in a temporary folder, no console window, at most 20 s) for a Windows zip folder; a
  failure makes the copy `Layout::NoHelper`, whose refusal names the file and the reason,
  so the window offers only the release page. The staged build's preflight shares the
  runner (`answers_version`).
- The layout (detection, write test, helper check) is now worked out on the update check's
  own thread when a newer release is found and sent with the answer, so neither the write
  test nor a slow first start of the helper can stall the UI. A test's fake answer still
  detects on the UI thread.
- Owner's Windows test of the update itself (build before this change): worked.
- Test: `a_windows_folder_needs_a_helper_that_starts`.

## 2026-12-10 — Practice view: a small video; logo while loading, icon in About

- Owner's phone check of a share link with a video: the floating Video window (480 pt
  wide, with the full control rows) reached past the phone's right edge. The native
  picture is only shown while it lies wholly inside the app, so it stayed black and the
  video never played.
- The practice view now has its own small video instead (`video_mini`): half the screen's
  width (200 to 320 pt), above the bottom bar on a phone, under the track's chip from the
  floating drawer's width on. No transport (the player plays the song, the video follows);
  a row above the picture chooses the sound, "Video" (only the video's own) or "Score"
  (only the synthesized tracks), and minimizes it. The drawer's new Video tile (shown
  when the song links a video) brings it back.
- Loading screen: the logo (`web/assets/logo.svg`, the dark-background logo) in place of
  the plain title; cached by the service worker.
- Help › About in the browser shows the app icon too (png decodes it; eframe's reader is
  native only).
- Test: `the_practice_view_shows_a_small_video_that_minimizes_into_the_drawer`.
- Owner: no bar in the video at all, everything from the drawer. The small video is now
  only the picture. The drawer's last row holds the Video tile (show or minimize) and a
  split tile, "Original" | "Score", choosing what is heard (one source at a time).
- Owner: hiding the video while only its sound was heard left the song silent (a hidden
  video is paused). Minimizing now hands over to the score and showing it again brings
  the video's sound back; "Original" shows a minimized video. The split tile is one tile
  wide, icons only.

## 2026-12-10 — Browser loading bar: 100 % means the app opens

- Owner: the bar reached 100 % quickly, then the app took a while to come up. The bar
  only counted the SoundFont's download. Measured in a headless Chromium (2 MB/s): about
  1.5 s of decoding the SF3 after it, then 4 s more. Natively: SF3 decode 0.9 s, the
  engine's start 2.7 s, nearly all of it readying the recorded pluck sets.
- One bar for everything after the editor runs: the download fills 0-50 %, the worklet's
  preparing the rest, with real progress (`preparing` messages, in hundredths): the SF3
  decode a quarter (`sf3::expand_with_progress`, per sample), then the pluck sets and the
  stroke air one by one (`SynthEngine::prepare`, into their shared caches, so the engine
  then starts in about 15 ms).
- Recorded after: the bar keeps moving to the end and the editor opens as it fills.
- Tests: `decoding_reports_its_progress_up_to_the_end`,
  `preparing_reports_a_step_per_set_and_fills_the_caches`.
- Owner: the text should say what really happens. The worklet now names each step with
  its progress ("Unpacking the sounds…", "Loading plucks…", "Loading strum noises…";
  the owner wanted no pluck set named), and the page shows it in place of
  "Preparing sounds…" (`data-guitarscore-sound-step`), centred, two lines high.

## 2026-12-10 — Practice view polish; share links pasted into an open tab

- Drawer: the Video and Original | Score tiles moved up, under the speed row. The split
  tile's seam is drawn on whole pixels with each half's fill stopping short of it (it
  looked crooked where the filled half ran into a line at a fractional position).
- The practice view never shows the notifications list: on a phone it covered the screen
  when something failed. A message waits, unread on the bell, for the full interface.
- The video sits in the bottom right corner on every width (above the floating drawer from
  a tablet's width on; it was under the track chip there) and moves by a slim grip above
  it (the picture itself belongs to YouTube's player, which takes its touches).
- A share link pasted into the address of an open tab only changes the fragment, so the
  page did not reload and nothing opened. The running app now looks for a `#s=` link each
  frame (`take_share_link`, also used at start) and a `hashchange` listener wakes it: the
  song opens as a new tab without reloading (the sounds stay loaded).
- Tests: `a_message_does_not_pop_up_over_the_practice_view`,
  `the_practice_video_sits_bottom_right_and_its_grip_moves_it`.
- Owner: back from the practice view in a short window the grid panel was cut off at the
  top, its border out of reach, the docked video spilling over. The grid's and the sync
  strip's heights did not count the window: together they took all of it and the score
  was gone. The grid now leaves the strip its height and the score 110 pt (only when the
  window is that short; egui's raise of the maximum to the fitting height stays), the
  strip leaves the score 110 pt, and a height held by the window is not stored as the
  user's. Test: `the_grid_panel_fits_a_short_window_after_the_practice_view`.

## 2026-12-10 — craft-libs re-check: egui 0.37 only through its fork

- Answered the question around craft-libs PR #199: merged 2026-10-24, reverted the same day
  (#251, no stated reason), replaced by #268 (2026-10-25) which did the 0.37 migration on the
  fork. No code changed in GuitarScore.
- Current `main` (`aa29aa3`): `craft-ui` needs `storytold/egui` `c4550042` (upstream `0.37.0`
  plus E1-E44 in `PATCHES.md`) and a `storytold/winit` fork. A probe path-dep without the
  `[patch]` gives 143 errors in `craft-ui-contract` against crates.io `egui 0.37.0`, all on
  fork-only API. Version numbers match; the toolkit does not. `docs/milestones/m26-evaluation-craft-libs.md` updated.
- Unchanged: the toolkit-free crates we adopted (`craft-settings`, `craft-keymap`, ...) still
  build next to crates.io egui; `craft-ui`/`craft-automation` still wait on the maintainer's
  fork decision.

## 2026-12-10 — v1.0 fixes: browser preview, practice view, recorded palm mutes

- Browser: the recent songs' preview shows the first page from the copy of the song the
  browser kept (it said a preview needs a file on disk).
- Practice view: every button and tile has a tooltip; the player's buttons and the Save,
  Open, Settings and Full interface tiles add their keys from the keymap.
- Practice view: the video resizes from each edge and corner (a band outside its frame;
  the picture is the player's). It keeps 16:9 and stays on screen.
- Electric palm mutes play recorded palm mutes, light and heavy blended by the Palm mute
  knob, tuned to their written pitch. See guitar-modelling.md, "The electric's recorded
  palm mutes". Tests: `an_electric_palm_mute_plays_its_recorded_chug_on_its_beat`,
  `the_palm_mute_knob_blends_the_light_and_heavy_takes`, `two_palm_takes_add_up`, and
  the tuning test over the palm sets.

## 2026-12-11 — Share Link options (draft, worktree)

- Draft of the maintainer's mobile-sharing idea: File › Export › Share Link… opens a window
  with a checkbox per track (drum kits marked), quick choices (`All`, `No drums`, `Shown
  track`), "Include the video and its sync points", "Include the sound settings (tones,
  effects, mixer)", and a ✓/✗ per messenger for the link's length (Instagram 1 000, SMS
  1 600, Discord 2 000, Slack 4 000, Telegram 4 096, email 32 000, WhatsApp 65 536).
- The link is built from a reduced copy of the song (`share_song::reduce` deletes the
  unchecked tracks, remaps sound entries and views, drops the video or the sound state as
  asked); the open document is never touched. Native builds run in the background with a
  generation counter (one build at a time, the newest options win); the browser builds in
  the frame, as before.
- Why: measured 2026-12-11 on the test songs, a band song's link is 5 500–30 000 characters
  and most messengers cut well below that. Dropping GP's own per-track sound data would
  make links 13–19 % shorter (46 % with a drum kit's articulation catalogue); plugin state
  costs ~1.3 link characters per byte, so "include the sound settings" off removes it.
- Open: rebuild on song edits, default of the sound checkbox (plugin state is huge and
  machine-specific), trimming GP sound data, verifying the messenger limits per client,
  snapshots and the browser smoke test. See `docs/milestones/m27-handoff-share-options.md`.

## 2026-12-13 — Sound automation (several sounds per track)

- A track keeps a list of sounds: sound 1 is its own (the existing state, so old songs
  read unchanged), further sounds carry their name, RSE path and General MIDI program on
  the track (`gscore-gp::SoundEntry`) and their engine, tone/chain, plugin instrument,
  compressor send and trim in the notes block (`song_state::SoundSettings`). Switches
  (bar, place as Guitar Pro's fraction, sound) live on the measure (`SoundSwitch`), so
  inserting, moving and deleting bars carries them.
- Model and commands: add, rename, delete (with its switches, later ones moving down),
  set a sound's program/path, and set/remove a switch; each is one undo step. `gscore-edit`
  commands (`add_track_sound`, `rename_track_sound`, `set_track_sound_program`,
  `delete_track_sound`, `set_sound_switch`, `remove_sound_switch`) have the CLI grammar
  and are covered by `panic_hunt`. Tests: `sound_tests` (undo, bar edits, deletion) and
  `track_sounds_and_switches_round_trip_through_gpif`.
- GP7/GP8: `<Sounds>` is read into the sound entries and `Sound` automations become
  switches; a saved file writes them back (kept sounds verbatim, the first one replaced
  only when the app renamed it or changed its program, and new ones generated). GP3-5:
  a mix-table instrument change becomes a sound named after its program and a switch, and
  a switch is written back as the nearest beat's instrument change.
- Playback: `PerformanceTrack::sound_changes` carries each switch's tick and sound;
  `midi` emits the program change, volume, pan and sends there, so the SoundFont and MIDI
  out play a track's clean verse and distorted chorus without a new track. A note already
  sounding keeps its old sound (no cut). The score writes each switch's sound name in the
  beat-text lane.
- UI: the track panel's Sound section lists the sounds (edits the selected one), with `+`
  and `A`; the grid header has an `A`; `A` opens the Sound automation window (sounds,
  switches, add at the cursor or a typed bar/place); a click on a sound's name in the score
  opens it on that track. The accent moved to `Shift+A`, the heavy accent to
  `Alt+Shift+A`; in step entry `A` still enters the note A.
- Lanes: every distinct sound a track plays is a `PerformanceLane` with its own engine,
  sound and engine key; a note is fixed to the lane in force when it starts, so a switch
  never cuts a ringing note. The modelled strings get a slot per lane (own string model
  and chain by its key); plugin instruments get one instance per lane; the synth drops
  only the engine lanes' notes from the SoundFont (MIDI output and export keep every note).
  The mixer sums a multi-lane track's lanes, each through its own chain, trim and latency
  line, into the track's one strip (fader, pan, sends and meters apply once).
- The Sound automation window follows the established window shell: owned id, custom title
  bar, remembered centered position, fixed width, scrolling body, accessible labels for
  the fields and the sound chooser, and a Tools menu entry whose shortcut comes from the
  keymap.
- Open: a lane's own volume/pan still applies through the track strip (the program and
  sends change on the SoundFont/MIDI path); the window's look and the new score label need
  the owner's check; snapshots were updated for the new Sound row. GP5 RSE effect changes
  (not only the program) are still not read (gaps #34). `cargo xtask ci` green.

## 2026-12-16 — M29 Track A: model diff engine (A1–A7)

- `gscore-model::diff` now aligns bars by content fingerprints (header plus every track's
  measure content, including chord/octave/note value/effects) with an own LCS bounded at
  4000 bars per side (index pairing beyond), then pairs unmatched runs as changed,
  inserted or removed. Track matching goes by name (including GP3-5 binary-form names),
  rename-at-position for mostly same bars, same position, then instrument.
- Bars/voices/beats/notes: beats are keyed by onset and use an LCS when the rhythm
  changes (`rhythm_changed`); beat fields cover duration, note value, dots, tuplet, rest,
  text, chord, octave, strokes and effects, notes cover fret/tie/kind and all effects,
  with readable `what` names. Song-wide fields, bar headers, GP sound fields and sound
  switches along aligned bars are compared; layout, score views, media/embedded audio/sync
  points and GP file metadata are one-line summaries. `compare.rs` comparisons are
  unchanged (only `BeatContent`/`NoteContent` gained `Clone` for reuse).
- Tests: 24 diff tests in `gscore-model` (bar insert/delete/change/move/repeated riffs,
  track add/remove/rename/reorder/binary name/instrument fallback, fret/effect/split
  beat/chord note/second voice, all song and header fields, all GP sound fields and
  switches, all four summaries, robustness pairings and the 300×8 release bench moved to
  `gscore-cli` at <20 ms against the 200 ms limit). `gscore-io/tests/test_diff.rs` covers
  all pairs of `testdata/basic` and GP5-vs-GP7 format-caused differences.
- `cargo fmt`, clippy for `gscore-model`/`gscore-io`/bench test, model tests, io diff test
  and `cargo xtask layers --skip-wasm` pass.

## 2026-12-16 — M29 B: sound block moved down and sound diff (branch `m29-b-sound-state`)

- Moved the serialized sound block out of `gscore-app` into `gscore-sound-state` (layer 3):
  `SongState`, `TrackState`, `TrackSound`, `SoundSettings`, `Buses`, `ViewState`,
  `DrumPartSound`, `SoundEngine`, `TrackIdentity`, the chain settings (`BlockChoice`,
  `BlockSetting`, `ChainSetting`, `StringChains`, `Tone`, `DrumPart`, default chains) and
  the serialized settings types (`PresetTone`, `StringSound`, `PickupSetting`,
  `PluckSetting`, `ChainPreset`, `ReverbBus`, `CompressorBus`, `ChorusBus`,
  `DrumPartTone`), `MidiOutRoute`, `TrackDrumPart`, the codec and base64. The app
  re-exports them; JSON and `::GS1:` blocks are byte-for-byte unchanged (new golden test).
  `ChainKnobs` moved to `gscore-guitar` and `gscore-audio` re-exports it; the new crate
  is in the wasm-checked core list.
- `SongState::of_song` decodes the notes block (current and legacy) or an opened song's
  track/song state read-only; an unreadable block is reported as
  "GuitarScore sound settings unreadable". `sound_text` writes sorted stable `key = value`
  lines. `sound_diff` compares engines, MIDI routes, plugin instruments (settings blob
  opaque "changed"), tones/string models, chains block by block by slot, output, sends,
  transpose, drum parts, further sounds, buses and master. Knob labels live in
  `gscore_sound_state::labels` and the Sound chain window uses the same constants.
- Tests: `gscore-sound-state` 51 pass (moved `song_state`/`chain_settings` tests plus
  golden block, decode, unreadable, `sound_text` and sound diff tests); `gscore-app`
  lib 481 pass (1 ignored network test), `test_share` 4 pass; `cargo xtask layers` full
  (including wasm) passes; changed-crate clippy `--no-deps -D warnings` passes. Workspace
  clippy with `-D warnings` is blocked by existing `gscore-model/src/diff/mod.rs`
  (A0 stub) `arithmetic_side_effects`; `cargo check --workspace --all-targets` passes.

## 2026-12-16 — M29 C/D and step 1 integration: text diff, goldens, docs and checks

- Merged track C/D into `m29-tab-diff`: `gscore-cli diff` accepts `OLD NEW`, Subversion's
  `-u -L ...` form and git's seven-argument external-diff / one-argument unmerged forms,
  falls back to `diffy` unified text or the binary message for non-songs, and returns GNU
  diff exit codes (0 equal, 1 different, 2 error; git form defaults to 0 unless
  `GIT_EXTERNAL_DIFF_TRUST_EXIT_CODE` is set). `gscore-cli diff-text` writes stable
  per-bar/track text and the decoded sorted sound block. `gscore-layout::ascii_tab` gained
  `render_range`. `diff_text` renders headers/summaries, fields, beats and notes in words,
  side-by-side or stacked old/new ASCII tab (`--width`, default 100), sound chains/knobs,
  summaries and optional colour (`--color auto|always|never`).
- Integration after merging A and B: bars align by matched tracks (added/removed/renamed
  tracks no longer shift every bar), measure-1 tempo is no longer a bar fingerprint,
  layout summaries omit default tracks and track names, and the 10 `diff_*.txt` goldens
  now come from the real `gscore_model::diff` and `gscore_sound_state::sound_diff` on
  pairs edited from `testdata/basic/`. Added real-CLI tests (edited song, sound block and
  unreadable block) and real-tool tests for git and Subversion (`svn diff --force --diff-cmd`
  because Subversion marks `.gp` as binary; plain text files still use the fallback).
- `gscore-cli diff --tab-only` shows only the header, summary line, bar labels and the
  old/new ASCII tab of changed, inserted and removed bars (no beat words, sound or other
  sections), for large changes. Git uses `diff.gscore.command "gscore-cli diff --tab-only"`
  (or `git -c`); Subversion passes it via `-x "--tab-only"`; `docs/diff.md` documents both,
  and `looks_like_gnu_diff` recognizes `--tab-only`, `--width` and `--color` when they lead
  Subversion's `-x` arguments.
- Drum tracks use the program number as a drum kit, not a General MIDI instrument: the
  diff now says `drum kit: Power (16) → Standard (0)` instead of `program: Hammond Organ
  (16) → Piano (0)`; the kit names moved to `gscore-model` and the app's drum-kit picker
  shares the same table.
- `docs/diff.md` describes what is compared and how to set up Subversion and git
  (`diff-cmd`, `*.gp diff=gscore`, `diff.gscore.command` / `diff.gscore.textconv`);
  `docs/usage.md` lists `diff` and `diff-text`; `docs/parity.md` notes Guitar Pro has no
  diff. Step 1 boxes in `docs/milestones/m29-tab-diff.md` are ticked.
- Checks: `cargo xtask ci` green (fmt, workspace clippy `-D warnings`, all workspace tests
  in the sandbox, layers including wasm checks). Cross-target clippy for Windows/macOS
  could not run here (no rustup / non-Linux target std in this environment); `gscore-cli`
  is a console binary with no `gscore-win-console` dependency. Wording and beat names await
  the maintainer's review of the goldens; steps 2 (app diff/TortoiseSVN) and 3 (merge)
  remain.

## 2026-12-16 — M29 step 2: diff in the app (branch `m29-step2`)

- `guitarscore --diff OLD NEW [--labels A B]` (and `guitarscore OLD NEW [--labels A B]`
  for TortoiseSVN) opens a read-only diff tab. Both files are read and diffed off the UI
  thread (`Tasks::diff`: `gscore_model::diff` + `gscore_sound_state::sound_diff`); a
  read error shows a notice and opens no tab. The tab's `Document` is `Document::read_only`
  (no journal, not reopened/recent, never dirty); edit, save, playback and recovery paths
  ignore or refuse a diff tab, and closing it never asks.
- The diff view is a new `gscore-app/src/app/diff/` module: header with labels, read-only
  badge, summary and Previous/Next change buttons (shortcuts from the keymap); aligned song
  grid from `SongDiff::bars` with old/new rows per matched track, added/removed track single
  rows, gaps for inserted/removed bars on the missing side, status colours (same track
  colour, changed amber-yellow, inserted green, removed red), ruler with new and old bar
  numbers, clickable columns/rows and accessible labels; chosen-bar preview lays out a
  one-bar song per side with `gscore-layout` (compact tablature, header cropped), highlights
  changed beats/whole-bar rhythm changes, lists beat/note and bar-header changes in words,
  and says when a side has no bar or track; right-hand sound panel lists per-track Guitar
  Pro fields, sound switches, `SoundDiff` fields and block changes by slot with knob names,
  added/removed tones, unreadable blocks, mixer buses and master chain.
- `gscore-edit` gains `previous_change` / `next_change` (`ActionId`, `ACTIONS`, default
  keymap `Shift+F8` / `F8`), handled in a diff tab (wrapping) and harmless elsewhere.
- Docs (subagent worktree, merged): `docs/diff.md` has Diff in the app, TortoiseSVN Diff
  Viewer setup on Windows (`.gp` extension, `%base %mine --labels %bname %yname`, registry
  keys, owner/console and `gscore-win-console` notes) and `git difftool` setup (app and
  text tool, `trustExitCode` vs `diff.gscore.trustExitCode`, `-d` unsupported);
  `docs/parity.md` and `docs/usage.md` updated with the app diff and keys.
- Tests: startup parsing (`--diff`, labels, two files, errors), diff state next/previous
  wrapping, grid bar titles/colours, `gscore-app/tests/test_diff.rs` headless tests (open a
  changed+inserted+removed+sound pair from `multi_staff.gp`, read-only guard, F8/Shift+F8
  change walk and keymap rebind, error notice, column/row clicks, snapshot) and
  `tests/snapshots/diff_view.png` generated headlessly (1200×800, light theme). `cargo
  xtask ci` green (fmt, workspace clippy `-D warnings`, workspace tests, layers/wasm).
- Open: maintainer's visual check of `crates/gscore-app/tests/snapshots/diff_view.png`
  (and the dark theme if wanted); step 2 milestone box for the visual check left unticked
  until then. Step 3 (three-way merge) remains.

## 2026-12-16 — M29 step 2 follow-up: change list, context previews, notation switch, Compare with

- Diff view follow-ups (maintainer feedback): right panel now has a **Changes** section
  listing every bar change (clickable rows, per-track beat/note lines and header changes),
  song/layout summaries, track changes and clickable sound switches, followed by the
  Sound differences section. Unchanged grid cells are dimmed (30 % track colour blended
  into grid background); changed/inserted/removed cells are bright with an outline and a
  header colour legend.
- Chosen-bar previews now show one context bar before and after (and context around
  insertion/removal when the chosen bar is only on one side), with code-diff colours:
  additions green, removals red, old value of a modification darker red and new value
  darker green (beat columns plus per-string highlights); the selected measure is
  outlined. Notation can be switched between Tablature, Standard notation, Slash notation.
- **File › Compare with…** opens a native dialog (prefilled with the active song's file,
  browse buttons, Compare) and opens the diff tab without command-line arguments.
- Tests added: change-list click navigation, notation switch, Compare dialog; snapshot
  updated (`diff_view.png`).

## 2026-12-16 — M29 step 3: three-way merge (`gscore-model`, `gscore-sound-state`, CLI, app)

- `gscore-model::merge::merge(base, mine, theirs, choices) -> Merge { song, conflicts,
  track_origins }`: reuses `SongDiff` alignment to plan bars/tracks; keeps mine's Guitar
  Pro data/layout; merges song fields/headers/track fields/channels field by field, notes
  without `::GS` block; inserted/removed bars and tracks carried; removed-vs-changed and
  different simultaneous insertions are conflicts; beat-by-beat measure merge with
  rhythm-change bar conflicts; choice vector indexed by stable conflict order (Mine
  default, Theirs resolves). Added `PartialEq` derives on `gscore-gp` model types for
  comparisons (docs/guitarpro.md). Unit tests 7 pass.
- `gscore-sound-state::merge`: sound block three-way merge per track as one unit, buses
  and master chain as units, views/media opaque; unreadable block conflict keeps mine's
  notes; `merge_all`/`finish_song` re-encode the block. 3 tests pass.
- `gscore-cli merge BASE MINE THEIRS [-o OUT] [--path P]`: default Mine choices, safe save
  via `gscore_session::save` (`.bak`, atomic replace, read-back check), stdout conflict
  list, exits 0 clean / 1 conflicts / 2 error. `tests/test_merge_tools.rs` covers clean
  merge, conflict + backup, missing input exit 2 and real `git merge` with
  `merge.gscore.driver` (4 tests pass).
- App: `guitarscore --merge BASE MINE THEIRS [-o OUT]` and `guitarscore --merge-tool BASE
  THEIRS MINE MERGED` (TortoiseSVN order); loading/merging runs off the UI thread via
  `Tasks::merge`; merge tab is read-only (edits/playback blocked, Save routed to
  `save_merged`), shows merged grid with dimmed track colours and red/orange conflict
  cells, Conflicts panel with clickable locations and Mine/Theirs buttons + Take my bar,
  central bar preview with conflict beats highlighted and Take my bar; choices re-merge
  inside `catch_unwind` and replace the read-only document song; Save writes output via
  `gscore_session::save` with backup/read-back. `tests/test_merge.rs` 4 tests (clean save,
  conflict resolution/Take my bar/save backup, read-only, snapshot `merge_view.png`).
- Docs: `docs/diff.md` three-way merge, git merge driver/mergetool, Subversion/
  TortoiseSVN setup; `docs/usage.md`, `docs/parity.md`, milestone step 2/3 ticks, devlog.
- Checks: `cargo xtask ci` green (fmt, workspace clippy `-D warnings`, workspace tests in the
  CI sandbox, layers including wasm checks); `cargo xtask corpus` on the 6 GP7 test files
  reports 0 new and 0 known losses. Open: maintainer's whole review of the enhanced diff
  view, merge view and snapshots (`diff_view.png`, `merge_view.png`, updated File menu
  snapshots).

## 2026-12-17: a fermata stands over its own beat

- A fermata was a bar's mark: the Fermata tile set it for the bar at offset `0/1`, the
  score drew it over the bar's first note whatever beat it belonged to, and playback held
  the bar's end. Now each fermata stands over a beat: the tile puts it over the cursor's
  beat, the score draws it over that beat's column, playback holds where that beat ends,
  and a bar may hold several (as in Guitar Pro). Model: `Song::fermatas`, `fermata_at`,
  `set_fermata(measure, at, …)`, `beat_onset`; command `set_fermata measure=… at=3/4 …`
  (`at` optional, default 0); `MeasureSpan::holds`.
- GPIF `<Offset>` is read as quarter notes from the bar's start ("3/1" = the fourth beat
  of 4/4), as alphaTab reads it; to be confirmed with a GP7-made file.

## 2026-12-17: diff and merge feedback round

- Diff: an inserted or removed bar is one line (**Bar added** / **Bar removed**, counted
  once) and framed whole in the preview; a bar repeat sign is a change of its own
  (`BarDiff::simile`, also in the text diff); the sound view groups by place in chain
  order with knobs old and new and no repeated value tables; a layout change shows the
  first page old and new (`settings_page::paint_first_page`).
- Canvas widgets hover one step lighter (`style::on_canvas`): the panels' hover colour
  was the canvas colour, so hovers on the diff and merge canvas did not show.
- Merge: conflict details are plain words, never stored Guitar Pro data
  (`merge::field_label`, `detail_pair`); ticked Mine/Theirs boxes are filled blue
  (`style::check_box`); "Take … for this bar" removed; sound conflicts show the block's
  knobs per side; what each side changed folds out under the chosen conflict and names
  header changes and removed/added bars; a conflict about a whole bar records the bar on
  each side (`MergeConflict::sides`), so a bar removed on one side shows as removed
  instead of the next bar.
- Every conflict can be judged: `MergeConflict::values` holds each side's value in full
  (`merge/readable.rs`: nested settings as field lines, stored XML as names and texts,
  lyrics, line layout, MIDI program, whole tracks); the merge view shows them side by
  side under the checkboxes, bar header values above the bars, line layout with each
  side's first page. Sound boards: the checkbox in each side's heading, and both sides
  ring every knob either side turned (a strings conflict showed no knobs on the side that
  changed no knob).
- The bars shown side by side in diff and merge mark a tempo change on their first bar
  (`LayoutOptions::tempo_before`): an excerpt used to start from that bar's tempo, so its
  own change looked like no change and showed only in the result with its bar before.
- Lyrics merge as one decision (`merge_lyrics`): the lyric lines as the song reads them,
  shown with the track that carries them. The beats are compared without their syllables,
  and the merged song takes the lyric lines, lyric track, GP7 track lyrics and beat
  syllables from the side the decision took (`copy_lyrics`). Two versions used to make
  every beat with a new syllable a conflict whose two sides read the same.
- Line layout conflicts show pages, not bars: a line break conflict (now in words) shows
  each side's page with that bar framed, bars per line the first page where the sides'
  lines part (`layout_pages`, `settings_page::paint_page`). The stored GP7 line layout
  text (`gpif_systems_layout`/`_default`) is no longer a question; export derives it from
  the breaks. The Conflicts panel fold-out also opens under conflicts without a bar.

## 2026-12-17: merge view review — lyrics per track, layout changes, stable preview track

- Lyrics on every track checked and tested: the layout draws each track's own syllables
  (`lyrics_are_drawn_for_every_track`), GP7 round-trips two tracks' lyrics
  (`gp7_files_keep_lyrics_on_several_tracks`), and a GP5 export reports the other tracks'
  lost lyrics as a format loss (`a_gp5_export_reports_the_lyrics_of_other_tracks_it_cannot_keep`).
  Model tests cover two tracks' own lines and undo, moving the lyric track when the old
  one is empty (and synchronizing), and the editor test opens the lyrics dialog on the
  cursor's track and writes there.
- Merge lyrics preview: a lyrics conflict now records the first merged bar where the
  sides' syllables differ (`first_differing_lyric_bar`), keeps the full values above, and
  shows both sides' bars with their lyrics under them (`conflicting_lyrics_show_each_sides_lines`).
  Lyrics conflicts no longer count as editable bars for own versions.
- Layout changes in the merge view: the "Merged by themselves" list now includes the
  diff's layout, score views, media and file metadata summaries (`summary_detail`,
  `summary_conflict`), so page setup, bars per line, line breaks and the rest appear as
  they do in the diff; tested by `layout_changes_are_listed_among_merge_changes_by_themselves`.
- Non-track conflicts (tempo, section, bar header) always preview the first track instead
  of whatever was last selected (`selected_track = conflict.track.unwrap_or(0)`); tested by
  `a_conflict_without_a_track_always_shows_the_first_track`.
- Docs: `docs/diff.md` merge section says lyrics are decided per track with the bar
  preview, lists layout/media summaries among automatic merges, and states the first-track
  rule.

## 2026-12-17: merge view review round two — rows, beats, previews and page changes

- Merge conflicts table: each conflict row has the fold arrow at its left (like the diff's
  Changes table); clicking it opens the details beneath the row as individual table rows
  (`change_table::detail_row`), and the fold state belongs to the conflict, not the chosen
  row. Up/Down just moves the selection; an opened row stays open. Beat decisions show only
  that beat's change (`side_lines` filters to the conflict's beat; a bar header conflict
  shows only its header).
- Conflict text differences are yellow (the open-conflict colour), not orange.
- Merge bar previews: checkbox first, play and With band right-aligned; more context bars
  (two bars around lyrics conflicts; one around other bar conflicts; the diff previews show
  two bars either side too). Bar header conflicts show their rendered bars instead of raw
  header values; tempo and fermata conflict values render in words ("no tempo change",
  "no fermata") where they are used.
- Beat text changes frame the beat text itself (`HighlightTarget::BeatText`) instead of
  the notes when only the text changed, in the diff and merge previews.
- Diff layout summary page previews lay out all tracks as printed and show the page where
  the two versions' lines first differ, framing the differing line; the merge layout
  previews also cover multi-track layout, systems layout and page setup conflicts.
- Tests: beat fold-out scope and open row (`a_beat_decision_folds_out_only_that_beats_changes_and_stays_open`),
  beat text highlights (`a_beat_text_change_frames_the_text_not_the_notes`,
  `beat_text_has_a_rect_above_the_staff`), readable tempo/fermata conflicts; snapshots
  regenerated for the merge and diff views.

## 2026-12-17: merge follow-up — direction, Space, note track, highlights, drum program

- A bar or track that only theirs has in a two-way merge from a diff (mine is the diff's
  new side) is worded as removed in mine, matching the diff: conflict location says
  "removed in mine"/"added in mine", and the folded changes say **Bar removed** / **Bar
  added** the same way round.
- Space toggles the chosen row's folded details in the diff Changes panel and the merge
  Conflicts table.
- A conflict that names no track previews the first track with a note in its bar (else the
  first track), instead of always track 1.
- Merge preview frames: side previews now frame the conflict's actual bar in the context
  range (they used measure 0); beat text conflicts in two-way merges also target the text;
  lyrics conflicts target the lyric syllables in the bar (`HighlightTarget::Lyrics`).
- Line break conflicts frame the whole line that starts at the bar in the page previews.
- Changing the MIDI program of a drum track keeps its GP7 drum sound (all kits play the
  same RSE kit), so a save no longer rewrites the `<Sounds>` label ("Drum Kit" to "000
  Drum Kit"). Merge track program conflicts name drum kits on drum tracks instead of
  General MIDI instruments (no more "piano to Hammond organ").
- Tests: two-way removed bar wording, Space toggles in diff and merge, first track with
  notes, lyrics and beat text highlight targets, drum program keeps its RSE sound;
  `merge_line_break` snapshot regenerated.

## 2026-12-17: diff playback cursor, band symbols, compact removed bars, merge edit panels

- Diff playback cursor: `Playback::preview_tick()` exposes the excerpt's tick, and while a
  diff side plays, `bar_preview::paint` draws the score's playback cursor (bar tint plus
  gliding beat column) in that side's preview (`PlaybackCursor`, `diff::bar::playback_cursor`);
  the preview requests repaints while it plays. Snapshot `bar_preview_playback_cursor`.
- "With band" button: no longer the generic stacked-rows icon; it groups up to three
  distinct instrument symbols of the side's song (`instrument::song_symbols`,
  `icons::band_toggle`), widening with the count. Diff and merge snapshots regenerated.
- Removed-bar preview: the red "Mine removed this bar" box was justified in the scroll
  area's available height and covered the screen; it now has a fixed 72-point box so the
  result preview stays visible. Snapshot `merge_removed_bar` added.
- Lyric conflicts highlight the lyrics in every bar of the preview (context included), not
  only the conflict's bar (`bar_preview::lyric_rects`).
- Merge bar edit mode hides the tab strip (Save/tab switching compete with the banner) and
  the track panel (song title/sounds are not part of the bar's music); `merge_edit`
  snapshot regenerated.
- GP7 sound writer: `bare_sound` only repairs a bare sound whose `<Label>` is missing or
  the preset's own (and only a single sound), so a file's own label ("Drum Kit") is kept
  instead of being rewritten as "000 Drum Kit"; test
  `a_sounds_element_with_a_label_of_its_own_is_kept_whole`.

## 2026-12-17: preview contrast, bar numbers, merge cursor, click to seek

- The preview's Play/Stop and "With band" icons sit in ordinary filled button boxes with
  the normal text colour and a little more padding than the compact toolbar buttons, and
  turn accent blue with a white icon while playing / when "With band" is on, like the
  chosen notation switches; unchecked checkboxes in the merge rows have a lighter fill and
  a visible outline (`style::check_box`).
- Diff previews number their bars as each version does (new `LayoutOptions::measure_number_offset`,
  set from the range start in `range_layout`); missing-bar context now shows two bars either
  side of the gap on that side too, matching the two either side of a selected bar.
- Merge previews draw the playback cursor too, and clicking a beat in the playing side's
  preview in the diff or merge view seeks the excerpt there (`Playback::seek_preview`,
  `bar_preview::Spot` / `spot_tick`); tests for tick mapping and excerpt numbering; snapshots
  regenerated.

## 2026-12-17: unfolded value conflicts list only the differing lines

- Under an unfolded conflict with full side-by-side values (stored Guitar Pro data, nested
  settings, lyrics), the detail rows no longer list every line of both sides; `changed_lines`
  matches identical lines one for one and shows only the lines each side has instead of the
  other's, so a drum-sound `<Label>` change is two rows, not the whole `<Sounds>` tree.
  Test: `value_rows_list_only_the_lines_that_differ`.

## 2026-12-17: layout page previews fill the centre and follow the diff zoom

- A diff's layout-change page previews were a fixed 260 points wide and ignored the score
  zoom. They now take half the centre at 100% (clamped 220–430 points) times the score
  zoom, inside a scroll area that scrolls both ways when enlarged. Tests:
  `page_previews_fill_half_the_width_and_follow_the_zoom` and the zoom key in
  `a_layout_change_shows_the_first_page_old_and_new`; `diff_layout_pages` snapshot
  regenerated bigger.

## 2026-12-17: layout previews follow a track's own break, not a removed bar's shift

- A layout diff where only a track's own layout changed (e.g. a new line break at bar 91
  on track 3) previewed every track on its pages: per-track line breaks do not show in
  the all-track layout, and comparing raw line starts framed a shifted line made by the
  removed bar 50 (page 15, identical music). `changed_track_layout` now detects a
  track-only layout change and previews that track alone, labelled with its name;
  `changed_break` pairs the changed break's bars through the diff's bar alignment and
  frames that line on both pages (track 3 at bar 91 in the reported files).
  Tests: `a_tracks_own_line_layout_previews_that_track_at_its_break` and
  `a_tracks_own_line_layout_change_previews_that_track_at_its_break`.

## 2026-12-17: Layout kind in the merge view, preview frames reach the notes

- Merge conflicts about layout (page setup, multi-track layout, line break, bars per
  line, track line layout) now say **Layout** in the Conflicts table's Kind column and
  in the centre heading, as the diff view's Changes panel does; `conflicts.rs` classifies
  them once (`is_layout_conflict`, `kind_label` takes the conflict).
- Preview rectangles around lines/bars/beats reach the notes instead of stopping at the
  staff box: `bar_preview::line_box`/`measure_box` cover all tracks of the line and the
  ink of their notes (beams, ledger lines, slurs, high/low notes), assigned to the
  nearest system so neighbouring lines are not included; `ink_extent` includes beams and
  other note ink too. Used by diff layout page previews and merge layout page previews.
  Tests: `line_and_beat_boxes_reach_the_notes_outside_the_staff`; merge `Layout` row
  assertions in the line break and bars-per-line tests. Snapshots `diff_layout_pages`,
  `diff_removed_bar`, `merge_line_break`, `merge_removed_bar` regenerated.

## 2026-12-17: diff detail tables top-align wrapped rows

- The diff's detail tables (song, layout, track, sound rows) used an `egui::Grid`, which
  centers every cell vertically in a row: a one-line label beside a wrapped value sat
  midway down the row. Each cell now gets the row's measured height and top-aligned text,
  so labels and the first lines of wrapped values line up. Test:
  `table_rows_align_wrapped_values_at_the_top`; snapshot `diff_view_sound` regenerated
  (single-line rows stay the same height, their text starts at the top of the row).

## 2026-12-17: practice view on a phone: Songs, simple mixer, sheets, Sound page

Landed (`app/practice/`):
- A Songs tile shows the start (recent songs) over the open song, which stays open: Back
  to it, or the same song in the list, returns at once without a reload; another song
  that opens takes over. Playback stops while the start shows.
- Below 900 points the practice mixer is one row per track: colour, name, volume (its
  gain under the slider), mute and solo (`practice/mixer.rs`); pan, sends, meters and the
  sound button stay in the full strips, shown on a wider practice view.
- Every window opened from the practice view is a sheet over all but the drawer, at any
  size: Settings, the Sound chain, the Tuner, Open a link (`style::sheet_window`).
- The Sound tile opens a drawer page: what plays the track (MIDI synth or modelled
  strings) and its tone presets or General MIDI programs, the track panel's picker
  (`GuitarScoreApp::sound_choice`), and a button to the whole Sound chain.
- "Choose by screen width" is a switch that stays in the drawer instead of vanishing
  once tapped.

Open: steel guitar buzz on high frets, the reload's decode and pluck preparation time.

## 2026-12-18: practice view: master and click rows, tuner and settings pages, Songs folder

- The small-screen practice mixer has a Click row (volume; M switches the click off) and a
  Master row (the song's master volume) after the tracks.
- The tuner is a drawer page (the window stays for the full interface); its tone stops
  once the page is left or the drawer shut (`practice_tuner_kept`).
- The Settings tile opens a drawer page with the click's volume and sound; "All
  settings…" opens the full settings as a sheet.
- The Open a song and Open a link tiles are gone: the Songs tile (now the folder icon)
  leads to the start, which has both. Sheets cover the start too.
- The video's picture steps aside while the start shows over the song (before, it fell
  back to its floating window over the list). Test:
  `the_practice_video_hides_behind_the_songs_start`.
- The Settings and Share Link sheets reach the screen's bottom like the Sound chain's,
  the floating drawer over them and their content kept above it (they stopped above the
  drawer, the score showing below, and read as windows). `practice_window_sheet` is gone.

## 2026-12-18: acoustic takes ring as bright as they were recorded

- A steel melody on a B string tuned to G# buzzed at frets 14 and 15: the note borrows the
  steel pick set's G-string fret-12 mf take, which rang 9 dB brighter on the string model
  than in its recording (the set's takes strayed from 31 dB darker to 24 dB brighter, the
  middle half 11 dB apart; the nylon's finger takes within 2.3 dB).
- Pluck files are version 4: each take keeps how bright its note rang in the recording
  (`PluckEntry::recorded_brightness`, measured as playback measures a take on the string,
  `ring_brightness`). The acoustic sets got it with `plucks --brightness`, which measures
  without cutting again (every take's samples unchanged, checked); the electric and bass
  sets stay version 3 (their highs are the string model's).
- `PluckBank::tone` evens each take to its `aim`: its own brightness brought to within
  2 dB of its recording's plus its set's median offset (the set's colour on the string
  stays). The tone's limit is 18 dB (was 12: the D string's fret-5 take a fret up stayed
  10 dB over its neighbours). The note heard rings 5 dB darker above 2 kHz.
- Tests: `a_take_rings_as_bright_as_it_was_recorded`, `a_set_reads_back_as_written`.
- Not changed: the takes still differ between strings as recorded (the steel's G takes at
  fret 12 about 24 dB brighter than its B takes). A buzz rule from the recordings (a take
  that brightens as it rings) also caught open strings and was dropped.

## 2026-12-18: a string's highs die alike at every pitch

- The steel buzz was the string model's: its loop reads the delay line at a fraction of a
  sample (third-order Lagrange), which takes the highs down on every pass by an amount
  that depends on the fraction (none near a whole sample, 0.23 dB a pass at 8 kHz
  halfway). A few cents moved a note's 4-8 kHz from falling 23 dB over a second to 41.
  The stiffness moved the fraction with the open string: an A#4 from strings tuned
  196-208 Hz lost 26 dB, from every other one 33-39 (the computed pluck alike).
- Each loop now has an `Evening` after its stiffness allpasses: a symmetric five-tap
  `1 - b (1 - cos w)²` (2 samples' delay, taken off the line) whose `b` brings the
  interpolation at 8 kHz to a halfway read's, matching within 0.01 dB a pass from 3 to
  8 kHz. Every pitch's highs die as a halfway read gives, as most notes' did: the A#4
  falls 37-42 dB over ±50 cents and 39 from every open string. Set once per update (the
  target delay); worked out every sample it made the strings 48 % slower. The strings'
  benchmark is about 8 % slower (315 to 340 ms a second of audio, on a loaded machine;
  both over the 250 ms budget there).
- The acoustic takes' tone limit is 24 dB (the steel's D-string fret-5 mf take a fret up
  stood 10 dB over its neighbours at 18).
- Test: `the_highs_die_alike_at_every_pitch` (without the evening, 20-40 dB).

## 2026-12-18: takes that rattled as they were picked are passed over

- The buzz heard on a string tuned to G# at frets 13-15 ("plucked with teeth") was in the
  attack of the steel's G-string fret-12 mf take: a burst at 9-12 kHz and strong 3-7 kHz
  partials in its first 30 ms (the evening fixes above touched only what rings after).
  Its attack's top stood 15 dB over its same-strength neighbours.
- `PluckBank::mark_rattles` marks rough each take whose attack's top stands more than
  12 dB over the median of its same-strength neighbours (same fret on the strings either
  side, the frets either side on its own string). New: steel pick low E fret 12 ff and G
  fret 12 mf; nylon finger low E fret 12 mf, A and G fret 5 mf (the electric's and the
  bass's none).
- Where a note's regular take is rough, `PluckBank::source` takes the neighbouring string's
  clean take of the note's strength (within 5 semitones of open pitch) when it lies nearer
  the note than its own string's stand-in. The G# string now plays the B string's takes
  from fret 9 up (at most 3 semitones off, against 7-10 on its own string). `fret_for`
  takes the velocity to follow the same choice.

## 2026-12-18: the acoustic takes cut again on today's string model

- From fret 9 up the steel's A string (and a string tuned to B, which plays the A
  string's takes) sounded broken: its fret-12 takes, cut 2026-12-01 and played on a
  string model changed five times since, rang their 7th and 8th partials 18-29 dB above the
  recording (the D and B strings' fret-12 takes 15-19 dB). A take is cut by dividing the
  recording by the model's response: a changed model leaves it off its recording.
- Cut again: steel pick, steel finger, nylon finger (the nylon pick gained nothing, kept).
  The A string's fret-12 takes now stray 2-5 dB rms from their recording (were 9-13); the
  steel pick's median 5.0 dB (6.1).
- `examples/plucks.rs --fidelity` sets each acoustic take, played at its own note, beside
  its recording (`partial_levels`); `--played` (and every cut) writes how each take plays
  to `data/plucks/played.txt`. Test `the_acoustic_takes_play_as_they_were_cut` holds
  playback to it within 2 dB: a change of the string model fails it until the sets are
  cut again.
- `RATTLE_DB` 11 (was 12): the steel's open high E ff (a click at the top) and two nylon
  finger fret-5 takes are passed over too.
- Tried and dropped: a neighbouring string's take for notes more than 2 semitones from
  their own string's take (the fretboard audit grew from 154 to 217 uneven notes).

## 2026-12-18: an acoustic string plays one take up the whole neck

- Cut again, the steel's A string still sounded like another guitar from fret 9 up: its
  fret-5 and fret-12 recordings differ where the pick sat on the string (the pick stays
  put, the string shortens: dull partials at the 5th-6th at fret 5, at the 3rd and 8th at
  fret 12), and the take changed in one step at fret 9.
- `PluckBank::home`: the steel and nylon sets play each string's fret-5 take (each
  strength its own; a rough one's stand-in) at every fret, moved to the note's pitch. A
  string, and a chord across the strings, stays alike up the neck. The electric and the
  bass keep the nearest fret's take.
- `TONE_SHIFTS` -7 to +15 semitones, every semitone; measured only for the takes that
  play (the electric and bass to 5). Loading the steel pick set 0.49 s (was 0.67).
- The fretboard audit: 67 notes standing out from their neighbours (197). Left: the
  highest frets (19-20), a take moved 15-20 semitones.
- Test: `an_acoustic_string_plays_one_take_up_the_neck`. `a_beat_excerpt_plays_with_its_tracks_tone`
  listens from 0.2 s (a silent string's pick sound, slowed, lasted past 0.1 s).

## 2026-12-18: fix flaky merge/diff test wait helper (CI failure)

- `closing_an_unsaved_merge_asks_first` failed on the CI runner: `wait_until_idle` checked
  `is_busy()` before kittest processed the queued click, so a click that starts a background
  save was followed by only 60 fixed frames instead of waiting for the job. The helper in
  `test_merge.rs` and `test_diff.rs` now processes a frame first, then waits while busy.
  Tests: `cargo test -p gscore-app --test test_merge`, `--test test_diff`.

## 2026-12-18 — M22.2 guitar synthesis plan

- Planned [M22.2](milestones/m22.2-guitar-synthesis.md) around instrument character,
  a comparison of resonators and hybrid excitation, and a first listening round
  using existing recordings. No playback changes.

## 2026-12-18 — M22.2 research

- Reviewed [nine studies](milestones/m22.2-research-guitar-synthesis.md) from
  2022–2026. Split the first experiment into reconstruction, prediction at omitted
  frets and score playback. Judge dry, clean and driven electric separately.

## 2026-12-18 — M22.2 first offline experiment

- [Synthetic fret-5 control](milestones/m22.2-evaluation-first-listen.md), 36
  M22 notes. Matching partial number worked better on steel, frequency on five of
  six electric strings. Local listening renders only. No playback changes.

## 2026-12-18 — M22.2 Studio 01

- Repeated the [fret-5 experiment](milestones/m22.2-evaluation-first-listen.md)
  against real DI. Verified 13 listening WAVs including three level-matched
  comparisons. No production changes. Awaiting the maintainer's listening verdict.

## 2026-12-18 — Steel 02

- Steel verdict D over B, A and C buzzy. Replaced an unintended double attack in
  the high E comparison with the sustained take. Verified matched levels and
  isolated decay. Added a comparison of B with reference dynamics. Audio only
  in the local listening pack, no production changes.

## 2026-12-18 — Steel 03

- D still preferred despite buzz. B sounded hammer-like even with the envelope
  comparison available. Measured the high E and made an isolated third-harmonic
  listening test with attack-only and sustained cuts. No playback changes.

## 2026-12-18 — Steel 04

- Neither third-harmonic cut resolved the piano quality. D still closer. Compared
  simultaneous microphone and pickup recordings through separate signal paths
  on high E and B. Verified two RMS-matched listening WAVs. No playback changes.

## 2026-12-18 — M22.2 acoustic reference

- Recorded the maintainer's choice of WA47 as the primary steel fitting and
  listening target. Keep the piezo for diagnostics. No playback changes.

## 2026-12-18 — Steel 05

- Y (WA47) preferred, especially the pluck. Tested two possible sources of
  B-string ringing separately and reconstructed the mic sustain on B and high E.
  Verified identical attack samples. No production changes.

## 2026-12-18 — Steel 06

- Both mic reconstructions sounded identical to the maintainer. The unwanted
  ring was near 329 Hz. Verified three reductions of the B-string note's
  fundamental with the same attack, plus a matched reconstruction comparison.

## 2026-12-18 — Steel 07

- Kept the preferred −12 dB fundamental adjustment. Found 197.1 Hz on mic and
  piezo, matching open G. Verified a three-way listening test of that resonance.
- The maintainer chose −18 dB at 197.1 Hz for this take. Preserved the original
  attack and recorded both settings as a note-specific listening reference.

## 2026-12-18 — Steel 08

- Predicted fret 5 from twelve WA47 takes. Pooling nearby partials reduced
  median spectral error from 7.67 to 6.55 dB but worsened high E decay. Verified
  three listening reels. No production changes.

## 2026-12-19 — Desktop recovery, save races and tuning

- Design: the app hands the initial new song to the session writer. It serializes
  the base before replayable edits from the same queue. Idle frames retry full queues
  and a 16 MiB backlog limit protects memory. Save As updates the recovery path even
  when later edits prevent a saved marker.
- Close checks for newer edits. Replacing a merge invalidates its pending save mark.
  Tuning rejects unsupported rates before allocation. Added regressions for all five fixes.

## 2026-12-20 — Windows file-open event

- The larger recovery journal pushed `Event::Opened` over Clippy's size threshold
  on Windows. Box the whole successful open result in place of boxing the song
  alone. This keeps one allocation and the same file-opening and recovery behavior.
- Verified with `cargo xtask ci`, Clippy on Windows MSVC and both macOS targets,
  and Windows x64 release builds of the app and CLI via `cargo xwin`.

## 2026-12-20 — M28 input discovery

- Added `gscore-cli audio-inputs` using the audio host selection shared with
  outputs. Tested empty and duplicate names and checked native device IDs.
  The local ALSA scan listed four logical endpoints. No capture or guitar required.

## 2026-12-20 — M28 settings and simulated capture

- Added local input preferences and a bounded mono ring. Synthetic callbacks test
  channel choice, mix, peak, hostile values, partial blocks, starvation and overwrite.
  Settings tests cover TOML round trips, wrong types and out-of-range values.
- Release `engine_bench --check` measured 0.401 ms to mix, write and read one
  second of stereo input at 48 kHz. Whole engine 466.659 ms (500 ms budget).
  `cargo xtask bench` stopped before that example on the separate modelled strings
  check (338.647 ms against 250 ms). Ran the engine example directly.

## 2026-12-20 — M28 desktop input settings

- Split Audio I/O into Output and Audio & MIDI input. The device picker scans
  off the UI thread and retains missing selections. Channel, rate, buffer, A4
  and monitor preferences are editable without starting capture.

## 2026-12-20 — M28 single-note pitch detector

- Added allocation-free YIN analysis with full-rate period refinement and a
  fundamental power check. Eight synthetic tests include a 268-case chromatic
  sweep, two-note rejection and a low B through simulated stereo capture.
- CI and web smoke passed. Release `engine_bench --check` averaged 56 µs per
  A4 window at 48 kHz and 456/790 µs per B0 window at 48/96 kHz. Whole engine
  389.2 ms per second. Ran the example separately because `cargo xtask bench`
  stopped at modelled strings (300.726 ms against the 250 ms budget).

## 2026-12-20 — M28 desktop tuner listening

- Added explicit Start/Stop, native input worker, level and cents display,
  chromatic and open-string targets, and shared reference A for tuner tones.
  Checked synthetic integer stereo input, silence, cancellation, errors, DADGAD
  controls and snapshots. No real microphone or guitar tested.
- Release engine example measured 335 µs for one second of capture and
  56–760 µs per detector window. Whole engine 396.294 ms per second.
  `cargo xtask bench` stopped at modelled strings (301.170 ms against 250 ms).

## 2026-12-21 — Input setup and muted tuner monitoring

- Moved input selection to Settings with automatic scans, a silent input test
  and mono mix for newly chosen sources. Both meters show quiet levels down
  to −96 dBFS. The tuner starts muted and requires confirmation for dry playback.
- On isolated PipeWire null sinks a 440 Hz signal produced 92 readings in three
  seconds with no dropped blocks. Verified silence, playback and re-muting through
  a second virtual sink. No physical microphone or speakers used. CI and web smoke passed.
- Release engine example measured 342 µs for one second of capture, 58–767 µs
  per detector window and 388.848 ms for the engine. `cargo xtask bench` stopped
  at modelled strings (289.234 ms against 250 ms).

## 2026-12-21 — Automatic listening and steadier tuning

- The desktop tuner opens its configured input muted. Added a feedback warning
  to the monitor tooltip and checked it with a disabled switch. The tooltip and
  confirmation suggest headphones only for microphone users. Reviewed both
  tuner tabs offscreen. The readout refreshes every 150 ms and bridges 650 ms gaps.
- A simulated low E with noise lost pitch at 416 ms. Following a quieter
  continuation kept it within five cents through 1152 ms and rejected a different
  quiet tone. Physical guitar and microphone checks remain.
- Release engine check passed at 388.600 ms per second, 347 µs for capture
  and 57–742 µs per detector window. `cargo xtask bench` stopped at modelled
  strings (297.583 ms against 250 ms).

## 2026-12-21 — Tuner string offsets

- Added a collapsed editor for local offsets per tuning. Numbered targets and
  their reference tones share the correction. The note picker has independent
  offsets by tuning and MIDI note. Chromatic remains unchanged.
- Reviewed the expanded and collapsed panel offscreen. Tested decimal input,
  switching modes, reset, settings round trip, meter arithmetic and reference A.

## 2026-12-21 — Tuner button spacing

- Restored standard vertical padding on Chromatic, string buttons, Audio I/O
  and Reset offsets. Reviewed both tabs offscreen with and without a string offset.

## 2026-12-21 — Tuner height after collapsing string offsets

- Sized the Close and Retry row to its controls. An expand-collapse regression
  test and offscreen render confirm the tuner returns to its original height.

## 2026-12-21 — Tuner and layout integration

- Reviewed the layout work against the tuner branch with the same collision
  checker. Fixture overlaps fell from 43 to zero and synthetic ones from 817
  to 101. Inspected ornaments and chord bends. Release edit and layout took
  1.498 ms for all tracks of multi_staff. The concurrent benchmark missed the
  modelled strings budget (612.773 ms against 250 ms).

## 2026-12-21 — Tuner reconnects a lost input; capo targets

- `tuner_input::Listener::poll` reports `Stopped { message, lost }`. A missing,
  busy or silent input is reopened every two seconds, same device only; the
  monitor stays muted. Permission and settings failures still wait for Retry.
  Route changes (`DeviceChanged`) no longer stop the stream.
- "Capo on fret N" in Listen raises string targets by the shown track's capo.
- macOS microphone text names monitoring and says nothing is recorded.
- Tests: error classification, a missing ALSA device is lost, an out-of-range
  reference is not, reconnect timing, capo arithmetic, `tuner_waiting` snapshot.
  Unplugging a real interface is not checked yet.

## 2026-12-21 — Monitoring through a track's sound chain (M28 step 5)

- Grid loudspeaker on stringed tracks picks the monitored track; the input runs
  through its chain (built-in blocks and plugins, own host process, shared
  parameters) on the monitor's own output stream. Knob edits are heard live.
- One app-level live input feeds the tuner and the monitor; it opens while the
  tuner listens or a track is monitored and reconnects a lost device.
- Mixer Input strip: meter, trim (±24 dB), monitor level, latency, mute (closes
  the input). The tuner's Mute monitor is now a passthrough in front of the chain.
- Confirmation once per session (the app's alert, naming the input and its
  channel, with a way to the input settings); Audio I/O can turn it off.
- The monitored chain is worked out as playback does (`wanted_tone`), and starting
  monitoring reads the song when nothing is loaded: it is heard before the first
  play, not only after a mix change sent the chains.
- Monitor callback: block-based, chains swapped from the worker and freed there,
  drift backlog shed after a second; `test_monitor_no_alloc` (stats_alloc) shows
  no allocation while running, swapping chains and taking knobs.
- Not checked on hardware yet: latency figures, plugin chains live, drift.

## 2026-12-21 — Tuner dot motion

- The maintainer reported good tuning with an interface. The dot now eases
  between readings over 125 ms and resets on a new scale or signal loss.
  The numeric readout keeps its 150 ms cadence. Tested with simulated pitches.
- Restored microphone feedback advice in the tuner tooltip alongside track routing.

## 2026-12-21 — Monitor latency in Audio I/O

- Show one input buffer in milliseconds, the observed callback size even for
  fixed requests, and estimated monitor latency split by stage. Checked the
  32-frame setting at 48 kHz offscreen and tested the plugin calculation.
- Average latency over half a second for Settings and Mixer and limit changes
  to the observed buffer display to twice a second. Reset on stream loss.
- Checked removal of a plugin reporting 96 frames while an amp remains.

## 2026-12-21 — Monitor output buffer

- Added a stepped knob and menu in Audio I/O, with Automatic as the default.
  Settings shows the observed output callback size. Checked the UI offscreen,
  release after dragging from 128 to 64 frames, independent input selection,
  saved preferences and host buffer requests. Hardware latency remains unverified.

## 2026-12-21 — Monitor gain and Mixer speaker

- Extended monitor gain to 400% after effects and before limiting. Matched the
  Input fader to the mixer dB scale. Reused the grid speaker on stringed strips.
- Fixed a missing-glyph panic when clicking without an input. Simplified the
  startup confirmation and automatic mute notice. Reviewed Mixer and alert snapshots.
- Mirrored track sends in the monitor stream. Fixed the built-in chorus falling
  through to an empty bus in playback and export. Tested the callback for allocations
  and checked reverb pre-delay, return mute and limiter behavior.
- CI and web smoke passed. Separate release runs after CI missed both budgets
  per second of audio (modelled strings 416.566 ms vs 250 ms, whole engine
  537.951 ms vs 500 ms). Capture took 428 µs. These are not live latency tests.

## 2026-12-21 — Browser tuner listens through the microphone (M28 step 6)

- `gscore_audio::Microphone` (wasm): `getUserMedia` with the browser's voice
  processing off into an `AnalyserNode`; the UI thread runs the shared pitch detector
  on its newest window about every 32 ms. `Meter`/`Stopped` moved to `input_reading`.
- The tuner's Listen page works in the browser behind **Use microphone**; no input
  choice, no monitor switch. Refusal waits for Retry; a lost microphone is asked for
  again every two seconds. Closing the tuner stops the microphone.
- Smoke test: a refusing `getUserMedia` shows the reason; an oscillator at 110 Hz
  reads A2 (−0.00 cents), asked for without voice processing. The tone check's Play
  button moved down with the new Play a tone | Listen row.
- `engine_bench` times the monitor (one second through a five-block chain and a
  reverb send: 38.9 ms). The Settings level test reconnects a lost input as the tuner
  does. Browser monitoring is not needed for now (maintainer).

## 2026-12-22 — Practice drawer tuner listens

- The practice drawer's Tuner page has the window's Play a tone | Listen row (`modes`):
  on the desktop it opens listening to the chosen input, in a browser on the tone until
  Use microphone. `Listening::show` takes `window`: the page has no Close (its back arrow
  leaves it), only Retry when the input failed or went away. Audio I/O… opens the
  settings as a sheet over the page, which stays.
- `show_tuner` no longer drops listening each frame in the practice view, which would
  have undone the page's Listen.
- Snapshots `practice_tuner_listen` (tablet) and `practice_tuner_listen_phone`.

## 2026-12-22 — Browser input and channel choice

- Owner: the browser should let you choose the input like the desktop (Audio I/O),
  with the channel, remembered, falling back to the default when it is gone.
- `gscore_audio::MicrophoneList` (`enumerateDevices`, read field by field) and
  `Microphone::start(reference, device, channel)`: `deviceId` as `ideal`, channels
  asked for up to the chosen one, a `ChannelSplitterNode` for one channel;
  `MicrophoneInfo` says what was opened (label, rate, channels, `fell_back`, `mixed`).
- `settings_window/input_web.rs` is the browser's `input` module (`#[path]`): device,
  channel, reference A, Test input with the desktop's reconnect; the Audio I/O tab has
  the Output | Audio & MIDI input pages in the browser too, and `open_input_settings`
  is shared. A level test that heard the microphone allows the tuner to listen.
- The tuner's input line is shared; in the browser it names the opened input and warns
  on a fallback or a mix. `live_input_web.rs` reopens when the device, channel or
  reference A changes; after a fallback it lists the inputs once and takes the saved
  name under a new id (a `deviceId` changes when the site's data is cleared).
- Smoke: `tuner_listens_to_the_chosen_input` (D3 on the stub's channel 2, saved in
  `localStorage`, found again under a new id, fallback and mix with the inputs gone).

## 2026-12-22 — Listen asks for the microphone at once

- Owner: the browser should ask when you go to Listen. The Use microphone button is gone:
  listening opens the input. The tuner still opens on its tone until a microphone was
  heard this session, so opening it never asks by itself. After a refusal, Retry or
  leaving Listen and coming back asks again.
- While the browser asks, the tuner reads "Allow the microphone if the browser asks".
- Smoke: opening the tuner must not ask, the click on Listen alone must.

## 2026-12-22 — Practice video clear of the controls, Firefox phone emulation

- The practice view's video could lie over the drawer (the tuner page on a phone): it was
  only kept on screen. `practice_ui` now hands it a `VideoRoom` (the screen below the
  title bar and what lies over the score: bottom bar or mixer, drawer card, track chip),
  and `mini_place` puts it where it is wanted, else the shortest way beside the controls,
  else smaller, else nowhere while there is no room. The place it was dragged to is kept,
  so it returns when the drawer is put away.
- Firefox's Responsive Design Mode with a phone chosen was unusable: it emulates the
  phone's `devicePixelRatio` (3) but reports `devicePixelContentBoxSize` in the monitor's
  own pixels, which eframe sizes the canvas by. The app laid itself out for a third of the
  screen and drew it three times too large, so clicks missed. `web/index.html` works the
  size out from the pixel ratio where the two disagree by more than two pixels.
  Reproduced and checked in headless Firefox 162 with touch simulation on.
- The practice drawer's tuner leaves out the channel and "Listening at … Hz"; the hint for
  a silent input and all warnings stay. Dropped blocks show in the tuner window only.
- Tests: `the_practice_video_steps_aside_for_the_controls_and_shrinks_when_it_must`,
  `the_practice_video_steps_aside_for_the_tuner_and_returns`, smoke
  `an_emulated_pixel_ratio_sizes_the_canvas`.

## 2026-12-22 — Sound chain latency

- Halved the first convolution partition and dry delay to 64 samples, saving
  1.33 ms per cabinet, body or room at 48 kHz. Whole transforms use the existing
  contiguous FFT loop. Long stages still spread the work. Gain converts on knob edits.
- Release probe against 93f5333e, 48 kHz mono sine plus noise in 64-frame calls,
  median of five paired runs on CPU 4, each the median of 21 one-second renders.
  Cabinet 4.37 → 3.00 ms, drive/amp/cab/delay/reverb 40.75 → 39.50 ms.
  The full chain timings overlap. After alignment the RMS difference signal was
  −89.7 dBFS and −65.7 dBFS respectively. Reverb modulation runs on its own clock.
  No hardware loopback or listening test.
- `cargo xtask ci` passed. On CPU 1 after CI, `cargo xtask bench` stopped at
  modelled strings (360.714 ms per second, budget 250 ms). The separate
  `engine_bench --check` passed at 454.247 ms per second (budget 500 ms).

## 2026-12-22 — Low-latency monitoring

- Monitor tracks and sends process the first 64 impulse taps directly. Kept the
  full FFT tail, aligned dry and wet paths, and left playback and export alone.
  Tested the stage boundary, reset, direct convolution and callback allocations.
- Release `monitor_latency` at 48 kHz, first frame above threshold for playback
  vs monitoring: amp/cab 65 → 1, amp/cab/two-second room 129 → 1. Monitor p99
  34 and 71 µs per 64 frames respectively over 7,500 blocks. Excludes hardware.
- On CPU 1, `cargo xtask bench` still missed the modelled strings budget
  (370.064 ms vs 250 ms). Separate `engine_bench --check` passed (456.054 ms
  vs 500 ms). These measure playback.

## 2026-12-22 — Pasting across tracks and bar lines

- Reproduced a rejected four-bar paste and checked it with and without the
  preceding eighth-note pickup, including GP7 save, reopen and undo in memory.
- Clipboard design: `gscore-edit` keeps partial bar boundaries and removes only
  identical adjacent curve points in the copy. Its journalled `paste_tie`
  command asks `gscore-model` to mark the existing note. The interactive tie
  command fills intervening beats and had reached 32 bars before a paste.
- Added synthetic curve, tie and boundary tests. The copy audit now reports
  failed commands even when the song stayed unchanged.

## 2026-12-22 — Preserve imported beats when pasting

- Four of 326 cross-track samples across 27 local scores exposed distinct
  pitches at the same bend position or a lost grace variation. All 326 now
  pass journal replay, GP7 save and reopen, and undo. No scores were added.
- Copy complete beats and prepare bounded recovery data before cutting.
  Added synthetic range, grace, voice, rollback and replay checks. Fixed the
  per-beat audit to clear the previous selection before testing the next beat.
- Rechecked the four-bar phrase with and without its pickup. Release copy
  took 0.31–0.49 ms and paste took 3.56–6.61 ms in these two runs.

## 2026-12-23 — Preserve the original order of imported curve points

- The per-beat audit found one endpoint earlier than its middle points.
  That blocked a beat, a track and a whole-score paste. Check position and
  pitch bounds independently of order. Added bend and whammy replay cases.
- Repeated the per-beat, track and whole-score checks and all 326 cross-track
  samples across 27 local files with zero failures. The six-file GP7 corpus
  and browser smoke checks passed.
- Clarified that reusing approved workspace dependencies needs no new approval.

## 2026-12-23 — Sound automation from the score menu

- Right-click a beat and choose a track sound. Keep the hit separate from the
  cursor inside a selection. The menu and automation window use the written
  onset on that staff and voice. Existing points open the track's editor.
- Checked both menu pages offscreen and tested a mixed-duration bar, selection,
  existing point and undo through the app.

## 2026-12-23 — Cursor placement in Sound automation

- Restored cursor placement after the first change (changed by 1746cc66).
  A bar selection takes priority. An occupied beat advances to the next free
  bar start. The add row shows the destination on hover. Added an app test.

## 2026-12-23 — Movable Sends block for track sounds

- Tap a sound at any chain slot, with independent reverb, compressor and
  chorus levels or track defaults. Align the tap with later plugins. Mix
  each sound's sends before summing the dry signals. Live input follows its
  monitored chain. Multi-sound SoundFont tracks still share one stream.
- Checked overlapping sounds, bypass, plugin timing and placement, GP7
  reopen, worklet messages, monitor routing, undo and the offscreen UI.
- Release checks measured 375.296 ms per second for the whole engine (500 ms
  budget) and 42.852 ms for monitoring. The modelled-strings test in
  `cargo xtask bench` still missed its 250 ms budget at 299.564 ms.

## 2026-12-23 — Track performers and sound change badges

- Added **Played by** in Rename track, saved in the track state and shown
  dimmed beside the name. Checked combined undo, reordering and GP7 reopen.
- Gave sound changes a separate row and clickable waveform badge. Checked
  the offscreen panel, grid and dialog and a beat with text and a switch.

## 2026-12-23 — Written tempo while no media plays along

- The score follows its sync points only while the recording or the video is
  heard or the Video window is open. Otherwise it keeps the written tempo and
  the count-in. Before, a song opened without its recording was still bent.
- A song saved with its video muted opens with the Video window hidden. Each
  tab keeps whether its window is shown; turning on the sound of a video not
  loaded yet shows it. Added playback and app tests.

## 2026-12-23 — Section names: typed at once, clear of beams

- The section dialog gives its title the keyboard when it opens: New section,
  type, Enter. Added an app test.
- Tab and paste work through a whole form. In the GTK window, GTK acted on a Tab
  as well and gave the keyboard to the web page of a linked video, also while that
  was hidden; now it leaves alone every key the app has taken (`cargo xtask gtk
  --headless --keys` checks it). Keys pressed during one slow frame are handled in
  order: a Tab gets a frame of its own (`key_order.rs`), and what follows a paste
  waits for the clipboard's text, for half a second at most.
- A new section puts a double barline before it, in the same undo step. Not at
  the song's start, beside a repeat sign, or when a section is renamed.
- A section name ran into a beam: a low note in the group turns the stems up,
  over a note whose own stem would point down. The rows over the staff now
  clear the beams and tuplet numbers as drawn. Added a layout test.
- Tab selects the whole text of the song's fields (track panel and settings),
  so copying and pasting work without the mouse. Added an app test.

## 2026-12-23 — A held pre-bend is one arrow

- A pre-bend held over a tied note drew its arrow alone, and the tied note a second
  amount with a hold line of its own. Now the hold line runs on from the arrow's tip,
  over a barline too, and a release on the tied note falls from it. Added layout tests.
- Open: tied over a system break, the first line shows only the arrow.

## 2026-12-23 — All-tracks line breaks stay on their bars

- The all-tracks view's line breaks are one text of bar counts, which inserting, deleting
  and moving bars left as it was: they landed on the wrong bars. They now move with
  their bars and go with a deleted one, as a track's own do; undo restores the file's text.
- Merge decides them bar by bar. Three ways it never asks; two songs without their
  original ask once, when a bar both have differs. Added model and merge tests.

## 2026-12-23 — The shown tracks are remembered for each file

- One track, all tracks or a score view comes back when a file is opened again and after
  a crash, with the cursor and the selection (`FilePosition::score` in the settings). A
  view is kept by its name; when it is gone, all tracks show. Added an app test.

## 2026-12-23 — Bars per line with several tracks

- With several tracks shown, a line holds at most the smallest bars-per-line limit any of
  them has (maintainer's choice); before, the limits were ignored. The vertical screen view
  still fills the window's width. Added a layout test.

## 2026-12-23 — One bracket around all tracks of a system

- With several tracks shown, one thick bracket joins all their staves, as in printed
  scores, in place of one around each track's notation and tab. A piano's brace stands
  left of it. A single row left in a system has none. (Guitar Pro draws only the thin line.)
- The vertical screen view leaves room for the track names, which touched its edge.
  Regenerated two golden pictures, added layout tests and a snapshot.

## 2026-12-23 — Printing

- File › Print… (Ctrl+P, ⌘P) prints what the PDF export writes. On Linux and macOS a window
  asks for the printer, copies, pages, orientation (this print only, laid out again), pages
  per sheet, sides and scaling, links to the page layout settings, and `craft-print` hands the PDF to CUPS (`lp`). The printers and the preview's layout are found in the
  background; the last printer is remembered (`printer` in `config.toml`).
- Pages per sheet (1, 2, 4) are arranged by `gscore_layout::sheets`, which both the PDF
  (`to_pdf_sheets`) and the window's preview are drawn from, so they cannot differ.
- The job names the score's paper (`media=A4`). Without it a queue set to Letter prints an A4
  score on Letter.
- In the browser the browser's print dialog opens on the PDF. A phone's browser does not print
  a PDF in a page reliably (Safari on an iPhone: the first page or an empty one), so a touch
  device gets the system's share sheet with the PDF, or the file where there is none. On Windows the PDF opens in
  the default viewer (a file in the temporary folder, removed by a print a day later):
  `craft-print`'s Windows part needs about 70 crates to build, with C code. `Cargo.lock`
  names them, but no build compiles them.
- Everything goes through `PrintSystem`; the tests
  put a stand-in there and never reach a real printer.
- The toolbar has a Print button right of Save. The practice view's tile saves a PDF and does
  not print, so it is now "Save as PDF" with an icon that says so.

## 2026-12-23 — A first line that does not fit under the title

- With a large score on small paper (A5 sideways at 200 %) the first system ran past the
  bottom of page 1: `place_systems` moved every system that did not fit except the first. Now
  page 1 is a title page there, and the system stays whole on page 2 (maintainer's choice). At
  normal sizes no single track of the test files comes near a page's height.
- A track taller than a whole page is split between its staves (a piano's hands), each piece
  with its own brace and name. A staff's notation and tab are never parted.

## 2026-12-23 — M18: export progress, held notes on resume

- Audio and stem exports show their progress in the notifications, with a Cancel each. The
  offline render tells a watcher how far it is about every tenth of a second of sound
  (`RenderStep`, `Watch`) and stops when it says so (`PlayError::Cancelled`). Encoding (all
  but WAV) cannot be interrupted, so a cancel then counts once it is over.
- Resuming after a pause strikes the notes still held again, in the SoundFont, the MIDI output,
  the modelled strings and plugin instruments: bends where they were, a hammer-on with a stroke of
  its own. Left out: drum hits, dead notes, pick scrapes, notes with less than a thirty-second
  left. A seek, or a track muted or soloed while paused, strikes nothing again.
- M29's documents say what is true: steps 1-3 are in `main` since 2026-12-17.

## 2026-12-23 — Stems rendered side by side

- The stem export (app and `gscore-cli wav --stems`) renders several stems at once
  (`gscore_audio::side_by_side`: all cores but two), the bus stems first, as each is a pass
  over every track. A 6:34 song with 12 tracks and 3 buses on 16 cores: 92 s before, 24 s now
  (debug build, audio code optimized), every file byte for byte the same.
- Stems with plugins take turns, so that a sampled instrument is not loaded several times at
  once.
- What is left is one pass over the whole mix (about 20 s here, as for the mix export): the
  engine computes its tracks on one core.

## 2026-12-23 — One render spread over the cores

- An audio export (app and `gscore-cli`) computes its tracks on several cores
  (`synth/shares.rs`): every engine follows the whole song, but computes the strings, voices
  and chains of its share only; one more adds the strips up in their order and runs the
  buses, the loudness gain, the master and the limiter. The mixer hands each strip's sound
  over as a value (`StripSound`) in playback too, so both go through the same code.
- The samples are those of one engine, bit for bit (a test compares them). What tracks share
  must therefore be followed by every engine: the SoundFont's voices, and the turns of the
  recorded pick noise on miked acoustics.
- The bus stems come out of one pass over the tracks instead of one each.
- The song of the entry above, same machine, on battery: the mix 23.5 s before, 11.7 s now;
  the stems 24.8 s before, 13.5 s now. What is left is mostly the busiest track's own chain.
- All renders together keep two cores free (`cores.rs`). The loudness measurement stays on
  one core, as it runs while the song may be playing.
- Songs with a plugin on a track are rendered by one engine as before: the mixer lines the
  tracks up by each plugin's latency, which only the engine running it knows.

## 2026-12-23 — Sound chain spectrum and EQ

- The EQ, Spectrum and compressor share a shaded live trace. Hover over the
  Spectrum or compressor plot to read a band's centre frequency and level in dBFS.
- The EQ shows numbered handles and shades each band's contribution to the white
  response curve. A synthetic signal exercises both displays in a headless snapshot.
- Frequency bars show each band's level in dBFS. The translucent fill and blue
  trace share one curved edge. Peaks hold for 1.5 s then fall at 24 dB/s.
  The EQ labels gain and signal level separately. Changing the probe resets
  the held peaks.

## 2026-12-23 — Effect block menu

- Click an effect on a track or master board to select it. Clicking the highlighted
  effect opens the picker, even immediately after adding or replacing it.
  Right-click keeps the existing actions.

## 2026-12-23 — A hardware loop, without the hardware (M32 steps 1 and 2)

- `gscore_audio::hardware_loop`: a sound leaves a chain for spare outputs and comes back on
  an input, as an external block like a plugin's. Send only, insert, parallel (the chain's
  mix), mono and stereo, levels, one user at a time. A lost return stops the send and the
  sound passes until it is back. `SynthEngine::set_loop_output` puts the send on its
  outputs; the main mix stays on 1 and 2.
- `test_hardware_loop.rs` plays the engine through a simulated interface (output 3 back on
  input 2, a known delay and gain, callbacks of unequal size): the return is the dry track
  at the cable's gain, on the frame that was measured.
- `gscore-cli audio-loop` measures a cable. On a private virtual interface the delay never
  moved within a start but differed by 256 frames (5 ms) between starts, and the devices'
  timestamps were worse than that: it has to be measured each time the streams open.
- Open: a real interface, the streams in playback, the tabs, saving, export.

## 2026-12-23 — The Send block's tabs, and a Send for drum kits (M32)

- The Sends block is now **Send**, with **Internal** (the mixer's buses, as before) and
  **External**: send only, insert or parallel, output and input channels, send and return
  levels, mix. The chosen tab is the one that runs, the other keeps its settings. External
  makes no sound yet and says so; the sound passes.
- The song keeps the mode, the levels and a random loop id. The channels are in this
  computer's settings (`hardware_loops`) under that id, so another person's song opens no
  output. Outputs 1 and 2 are never offered. A shared link leaves an External block out.
- The interface is the output device of Settings › Audio I/O; its input is found by the
  device's id or name (`gscore_audio::interface`).
- A whole drum kit can have a Send block. Its chain always went through the same code; only
  the app refused it. Single parts still cannot: their chains end in the kit.

## 2026-12-23 — The delay of a real USB interface (M32)

- `audio-loop` on a USB interface with 2 outputs and 6 inputs (Linux, PipeWire's Pro Audio
  profile, 48 kHz), through the interface's own digital mix: 3390 frames (70.6 ms) at each
  of 20 stream starts, in two runs, and steady within each start.
- The streams' timestamps scattered by up to 241 frames between the same starts, so
  counting frames is the measure to use, not timestamps.
- The virtual interface measured before had jumped by 256 frames between starts. So one
  measurement can last on a real interface, but not on every system.
- Not measured: the way through the converters and a cable (the click came back too faint),
  other buffer sizes and sample rates, a reconnected interface, Windows and macOS.

## 2026-12-24 — External sends play (M32)

- `gscore_audio::loop_board`: a player started with a board opens the interface's input as
  well and small buffers for both streams. Four loops and one for measuring; their channels
  and delay change while it plays. The app starts a player so only when the song has an
  External Send with channels on the chosen interface.
- `playback/loops.rs` gives the loops out in track order; channels have one user, the next
  track is told who. A bypassed block leaves its loop free.
- **Measure** plays three clicks at -20 dBFS through a loop no chain uses and sets the Delay
  knob. The knob is the interface's delay; the loop's own margin (40 ms) is added unseen.
- The mixer and a block's dry sound now wait up to 16384 frames (8192 before).
- Two faults only real streams showed (private PipeWire server, `--example hardware_loop`):
  a send on output 3 of a numbered (Pro Audio) interface played on output 1, as the server
  matches channels by name; and a debug build overflowed the player thread's stack at every
  start on PulseAudio, as the 185 KB engine was moved by value (now boxed).
- Checked there with 4 and 8 outputs: the send reaches only its output, and after measuring
  the return and the dry track start on the same frame.
- The channel numbers `audio-loop` printed for inputs from 3 on were wrong before this, not
  the delays.

## 2026-12-24 — Recovery after an interrupted edit (M31.0 and M31.2)

- Traced one fret edit through history, recovery, save and playback at `73768469`.
  The M31 audit ranks the remaining checks and proposes sharing the backup write
  after testing a failed overwrite and retry.
- The session test compares pending redo and every undo against a live editor
  after a snapshot, with and without a torn journal entry. The app test checks
  the loss notice. No runtime changes.
- `cargo test -p gscore-session -p gscore-app --test test_recovery` passed all 22 tests.
  `cargo xtask ci` passed with localhost available to the automation tests.

## 2026-12-24 — Save and close decisions (M31.7, base `d9df139b`)

- Added two-tab checks before extracting `app/save_close.rs`. All 23 file tests
  passed before the move and after it, alongside two independent state tests.
- Kept a save target and its next action together. A second save cannot replace
  the first. Separated close actions, dialogs and event handling from file
  operations, and moved both platforms' pickers and save workers out of `tasks.rs`.

## 2026-12-24 — Overlapping saves, edits and recovery (M31)

- Reproduced a silent close in `undo_during_save_cannot_silently_close_the_tab`.
  Undo matched the old disk state while a save was replacing it. The app now
  keeps the tab, batch or window open and asks the user to retry after saving.
- Delivered delayed results through the task queue after an edit, undo and a
  merge choice. Compared a restored new song and replayed the final buffered
  edit from disk after an idle flush. All 30 focused tests passed.
- `cargo xtask web --smoke` passed. Inspected the offscreen snapshot of
  `basic/note_lengths.gp`. A run during overlapping builds reported plugin
  and doc-test failures. `cargo xtask ci` passed on its own without code changes.
- The M31.7 API review records candidate simplifications for WAV export,
  merge choices and mixer strips, with callers and checks for each.
- M31 (2026-12-24). Reproduced and fixed two save coordination bugs. An
  unrelated failure could release another tab's save, and a busy picker
  could leave Save As pending forever. Only save failures cancel a pending close.
- Moved backup policy into `save/backup.rs`. Reproduced the CLI accepting a
  directory as a backup and the desktop writing through a backup symlink.
  Added retry, GP7 preservation and GP5 loss reporting tests.
- Checked redo after rejected edits, keyboard editing through loop playback,
  and pause, resume and seek on a repeat. Focused tests, panic hunt, corpus
  and browser smoke passed. `cargo xtask ci` passed.

## 2026-12-24 — Review of the first M31 part

- Broke eleven rules on purpose, one at a time (close and Save As during a save,
  unrelated failures, both backup policies, redo after a rejected edit, held notes on
  resume). A test failed for each.
- Fixed a slip of the save and close move: a save refused because another one runs no
  longer called off the window close, which would then have waited forever. No way to
  reach it by hand was found, as keys and buttons are blocked under the question.

## 2026-12-24 — Performance baseline and two call sites (M31.7, M31.8)

- Baseline at `b3742cb0` plus the fix above, release, three runs each with no other
  build, Core Ultra X7 358H, `powersave` governor, not pinned to a core. multi_staff.gp:
  open 2.9–3.0 ms, edit and layout 0.12 ms (every track 0.57–0.59 ms). note_lengths.gp:
  0.18–0.19 ms. Budget 16 ms. Whole engine 351–355 ms per second of audio (budget 500 ms).
- The worst case of the modelled strings (96 ringing) took 286–290 ms, over its 250 ms
  budget, as in earlier entries. `cargo xtask bench` stopped there; it now measures the
  whole engine too and fails afterwards.
- `write_wav_with` takes `RenderChoices`, the merges take `MergeChoices` and return
  `MergedSong` (see the M31.7 API review). No change in behaviour.

## 2026-12-24 — The browser's mixer and saved files (M31.6)

- The smoke test saves the edited song, takes the bytes of the download itself and opens
  them under `localhost` instead of `127.0.0.1`: another origin, so no rescue copy or
  recent song can stand in. The song sent to the worklet must equal the edited one byte
  for byte, and the unedited file's must not.
- Muting: `testdata/web/alternating_tracks.gp` has one track in each bar. Loudness of bars
  1 and 2: open 0.057 and 0.025, second muted 0.060 and 0.000, first muted 0.000 and 0.031.

## 2026-12-24 — Mixer strips take one entry per track (M31.7)

- `strips::StripExtras` replaces four per-track lists passed beside the rows. The
  compressor and the drum room sends were neighbours of the same type.

## 2026-12-24 — A strings budget that can be met (M31.8)

- Raised the modelled strings' worst case from 250 to 325 ms per second of audio
  (maintainer's decision). It had failed on every run, so a real slowdown would not have
  been noticed. The strings themselves are unchanged.

## 2026-12-24 — M31: workflow tests across crates, and six faults they found

- New tests follow a song through edit, save or crash, open, play, draw and render, over
  every test song of every format, and through the app with a tone, a reverb and a linked
  recording (list and findings: `docs/milestones/m31-refactoring-and-testing.md` M31.9).
- **GP3-5 mixer values are steps of 8.** Volume, pan and the sends are 0 to 16 in the
  file's channel table; they were read as MIDI's 0 to 127, so these songs played at an
  eighth of their volume and far to the left. Checked against PyGuitarPro's reader and the
  same songs saved as `.gp`. A value above 16 is from our own older exports and is kept.
  The five GP5 golden files changed in volume (15 to 120) and pan (8 to 64) only.
- **Channel entries past 64** (a track added to a song with a full table) move to a free
  entry in the written copy. Before, the `.gp` save was refused and the GP5 export
  unreadable. A `.gp` song exported as GP5 keeps its tracks' volume and pan.
- **Background answers know their song.** A sync belongs to its tab and starts again if
  the song changed meanwhile; a cancelled decode or sync says nothing. While a file dialog
  is open, a song that finishes loading waits for its answer.
- **A merge that kept a track from each side could not be saved**: both were on the same
  MIDI channel. The rules of the channel table, spelled out in a dozen places, are now in
  `gscore-gp/src/io/channel_table.rs`, which gives every track a channel before a write.
- **Comparisons and merges of files played with default sounds**: the tones and buses were
  in the songs' notes and never reached playback. The saved merge was right.
- **A change to a sound added in GuitarScore was gone after saving and opening**: the file
  named it differently from the sound itself. Older saves get theirs back where only one
  added sound fits.
- Two sounds of a track cannot have the same name any more: the second gets a number, when
  added and when renamed. In a file their changes could not be told apart.
- **Inserting a bar at the start against a changed first bar** was a conflict with the music
  twice; bars are paired by their notes before their position now.
- **GP5 export failed for every song with a 3/4, 6/8 or other signature than four beats set
  in GuitarScore**, and GP3/GP4 export for songs with a bar without a voice. Every test song
  now goes through every format in five signatures.
- Merging a track added on one side with a score view changed on the other is no conflict
  any more.
- Undoing a change to a track's sounds leaves nothing behind in a song from an older format.
- Playback from after a sound change, and bent notes there, play the new sound.
- Volume and pan changes within a song are played (gradual ones too) and saved, from GP3-5
  and GP7. A change on the song's first beat sets the mixer. They cannot be edited yet.
- Tempo changes of GP3-5 songs survive a save as `.gp` and a link (those at a bar's start
  were lost); gradual ones are played gradually, also from GP7; a tempo Guitar Pro hides is
  not drawn, until the user sets it; GP7 tempos counted in dotted quarters and the like play
  at their speed.
- Beam breaks, joined beams and stem directions the user set in Guitar Pro are drawn, and
  those of GP5 songs survive a save as `.gp`.
- Header and footer texts of a GP5 song go into the `.gp` file, and the first save as `.gp`
  says in one line what Guitar Pro 7 has no place for ("Not kept: equalizers, humanize").
- GP3 and GP4 exports keep tempo, instrument, volume and pan changes; a sound change keeps
  its place in every older format.
- Open: a `.gp` saved from a GP3-5 song before today still holds the quiet values.

## 2026-12-24 — M31: long editing sessions

- `gscore-cli/tests/test_editing_sessions.rs` runs 40 random edits in a row on every test
  song: the cached drawing must equal a fresh one, a save must come back the same in notes,
  sound and drawing, and undo must give the opened song. A failing session is cut down to the
  edits that matter. Two sessions per song take about 5 s; `SEEDS=30` runs more.
- Fixed (findings 29-37 in `milestones/m31-refactoring-and-testing.md`): bass bars saved with
  a treble clef, `gscore-cli edit` losing transposition, tones and score views, grace beats
  and former drum tracks that could not be saved, voice 2 alone in a bar, two-point whammy
  bars, the tempo after a jump back to bar 1, undo of a removed drum hit, keyboard ties.
- The check for losses also compares clefs, whammy shapes and added sounds.
- Open: a `.gp` file saved before with a wrong bass clef keeps it; opening the original again
  or setting the clef repairs it.

## 2026-12-24 — M31: playing, moving about and changing things meanwhile

- `gscore-cli/tests/test_playback_sessions.rs`: from every bar and half bar of every test
  song, each note comes with the same sound as when played through; speed changes, pauses and
  a metronome turned on and off send every event once; swapping in the same song leaves every
  sample of the synthesizer as it was.
- Fixed (findings 38-40): muting a track reset the practice speed; notes lost or doubled while
  a mixer control moved; a beat sent twice, a jump in time and a fermata begun again.
- `Scheduler` keeps its place in the piece's time, holds included. `NoteCursor` replaces two
  copies of the search for due notes.
- Open: muting ends the sounding notes of the other tracks.

## 2026-12-24 — Loops start over on the beat (M31)

- `Command::Loop`: the transport starts a loop over on its own clock and carries what it ran
  past the end into the next pass, so passes do not drift. All players have it (synthesizer,
  MIDI output, browser worklet). `Playback::poll_loop` gives them the range, counts their
  passes for the speed trainer and catches the rest.
- The strings begin the recorded plucks of the next pass before the loop's end
  (`Guitars::look_ahead`), and look as far ahead as the speed asks for: at half speed plucked
  notes were 38 ms early.
- Measured: at 50, 100 and 150 % every note of three passes within 4 ms of its written time.
- Open: the first plucked note after Play is 40 ms late. MIDI output keeps its own clock
  through a loop, as it does through a song.

## 2026-12-24 — Exports on the grid (M31)

- Wanted by the maintainer: an exported file must be aligned with a DAW's grid.
- A render starts 40 ms before the song (the first plucks' run-up) and drops it, like a
  plugin's latency. Blocks end where a note starts, for which the RustySynth fork renders
  blocks of any length. MP3 files carry LAME's tag with the encoder's delay.
- Measured in exported files at 120 and 133 bpm, 44.1 and 48 kHz: clicks 1 to 2 samples after
  the grid (the click's own rise), plucks 1 ms (the pick's), the same for every note.
- Found on the way: the metronome was silent with modelled strings since 2026-12-13.
- The chains of a track's separate sounds rest while silent, as the chain of a track with
  one sound does: a sound that is never used changes no sample.
- Tests are not heard: the browser smoke test played through the speakers (Chromium runs
  muted and without the sound system now, its analyser still hears the page), and monitoring in a test program
  writes silence, like the synthesizer.
- Open: tempos are whole microseconds a quarter, at most 0.5 ms off after 1000 beats.

## 2026-12-24 — Crash recovery under long sessions (M31)

- Random sessions of 40 edits, undos and redos on every test song come back whole after a
  crash, from the journal and from the last snapshot alone (12 sessions a song tried, 2 in the
  test run; `SEEDS=12` for more).
- Fixed: a restored song replaced an open tab of its file even with unsaved edits in it, and
  deleted that tab's recovery copy (`GuitarScoreApp::recovered`).
- Fixed: Save after a restore replaced a file that another program had written since the crash
  without the "changed on disk" question. The journal's `meta` has the file's checksum now; a
  folder of an older version without it compares with the file as it was opened.
- Fixed: a restored song had none of the sounds, mixer settings and linked media saved in its
  file. `gscore-session` depends on `gscore-sound-state` for it.
- The random sessions run on songs with a linked recording now, and compare it.

## 2026-12-24 — Sync points follow their bars (M31)

- Inserting and deleting a bar moves the sync points of the linked recording, a GP8 file's own
  and the master effects' automation points (`edit/anchors.rs`); `gscore-model` reads the
  points in the media state for it (`serde_json`).
- For now, moved bars leave the markers at their times, because the recording's order does not
  change. What markers do when a song gets longer or shorter is to be discussed with the
  maintainer. A marker without a place is left out of the time map instead of ending the sync.

## 2026-12-24 — Muting leaves the other tracks alone (M31)

- Mute and solo swap the rebuilt song in instead of stopping and starting it, so the other
  tracks' notes ring on. A silent track keeps its MIDI channel, its strings and the keys of its
  sounds; bent notes borrow a silent track's channel last.
- `Scheduler::replace` returns `Replaced`; `Scheduler::settle` sends the ends of the notes the
  new sequence lost and the sound of tracks that come back. It allocates nothing.
- Resuming after a mute while paused strikes the held notes again.
- Fixed: a MIDI port whose only track was muted went on playing it.
- Each part switched off makes `muting_a_track_leaves_the_others_ringing` fail (SoundFont and
  modelled strings).

## 2026-12-24 — Volume and pan changes in comparisons and merges (M31)

- `SoundPointChange` (was `SoundSwitchChange`) has every point along a track where its sound,
  volume or pan changes; the diff view, the merge's list, `gscore-cli diff` and `diff-text`
  show them. Two near-identical comparison functions became one.
- Fixed: a merge deleted a bar or track without a question when the other side had changed
  only how it sounds.
- A new rhythm on one side merges with a sound, volume or pan change on the other. The same
  new track on both sides is one track, compared with its notes.
- Open: volume and pan changes cannot be edited; a comparison without a changed bar opens on
  bar 1, the change is the first row of the Changes panel.

## 2026-12-24 — Master volume and pan changes are played (M31)

- `Song::master_points` reads them from the kept master effect; `mix.rs` plays them on every
  track, multiplied with the track's own changes. The file keeps them as before.
- Points that Guitar Pro has switched off (`ByPassedAutomations`, a bypassed effect) stay
  silent.
- An export to an older format names them as lost; a comparison lists them.
- Open: which starting volume Guitar Pro 7 takes when the parameter and the first point
  differ (`docs/gaps.md`).

## 2026-12-24 — A deleted bar's sync marker goes to the next bar (M31)

- Decided: bars inserted or deleted in a synced song correct the tab. No edit moves a marker
  in the recording (`gscore-model/src/edit/anchors.rs`).
- Fixed: with few markers, deleting a bar that had one shifted the bars before it, and
  deleting the first bar moved the start to the start of the recording. The next bar inherits
  the marker unless it has its own or a repeat leaves the order open. It counts as automatic,
  so the next sync may correct it.
- Open: the song's last bar takes its marker along (`docs/gaps.md`).

## 2026-12-24 — One notification when a sync no longer fits (M31)

- It repeated with nearly every edit, because its text named a bar. The song's tab remembers
  that it was said until the next automatic sync; playback only says that the points made no
  map.

## 2026-12-24 — A share link opens as the song that was sent (M31)

- Compared, for every track alone and all together: notes, tempo, volume, pan and master
  changes, sound changes, video and the time each quarter note is heard. The songs at hand
  (252 tracks) play the same through a link and through a `.gp` save.
- Fixed: a link lost volume and pan changes, Guitar Pro's sounds and which staves a track
  shows (its reader skipped what the file reader does); deleting a track or leaving it out
  lost tempo changes on its beats; markers inside a bar named a wrong beat with another first
  track; rounded last markers drifted.
- The link format is the same (2). A marker may have a sixth number, which older builds
  ignore.
- Fixed in MIDI import: a held note beside a new one on its string, and two drum hits at once
  on one string.

## 2026-12-25 — Sync markers follow their notes; tests side by side (M31)

- Decided: a marker inside a bar follows its note when beats are inserted, deleted or pasted
  before it. Without its note it keeps its time in the bar; one that would be out of order is
  dropped. A marker on a bar's start stays with the bar
  (`gscore-model/src/edit/beat_anchors.rs`, `Song::keep_sync_points`; a batch is one step).
- `cargo xtask ci` runs six test suites at a time on 16 cores, each with a home folder of its
  own; seven that measure time run alone after them. With seven at a time the suites took
  74 s instead of 236 s, with the same tests. `cargo xtask test` runs only the tests.

## 2026-12-25 — Plugins, control channel and updates checked (M31)

- Plugins: the host's delay was fixed at 512 frames. A device that asks for more at once got
  the sound late, or none. The delay now grows with what the engine is asked for
  (`gscore_guitar::Chain::set_asked`, `RemoteEffect::set_asked`), up to 4096 frames, in
  playback and in input monitoring. The
  audio side keeps its own packets, so no second queue is needed; blocks lost in a stall no
  longer leave a note hanging or a knob unturned.
- Exports: decided to write the file and warn when a plugin did not play
  (`Event::AudioExportedWithout`), rather than fail the whole export.
- Control channel: waiting requests are matched by a number of the app's own
  (`Pending::ticket`).
- Updates: one window at a time prepares or installs (`gscore-update/src/hold.rs`, a lock
  file beside the journal); cancel and quit clean up; the new app is started once with
  `--version` before the update is offered.

## 2026-12-25 — Beam groups and the tempo's note (M31)

- Beams follow the bar's own groups (`Song::beam_groups`, `BeatSpot::at`) and run across rests
  shorter than a quarter, clear of them. Checked bar by bar against Guitar Pro's print of
  `multi_staff`. A group with notes shorter than an eighth is beamed beat by beat: our choice,
  not yet checked in Guitar Pro.
- `TempoMark` (`gscore-gp`) keeps the note a tempo counts and its decimals beside the whole
  quarters everything else uses. It counts only while it says the same tempo, so no edit or
  undo has to know about it. Drawn by one `TempoSign` in the page header and over bars;
  compared, merged with its tempo, and carried by share links.
- What a bar's drawing depends on is one `BarContext` in place of ten arguments.

## 2026-12-25 — The lines around the music come from the file (M31)

- Decided: draw the header and footer texts a file has. One form in the model, GP5's page
  setup (a text and a switch for each line); `gscore-gp/src/io/page_texts.rs` reads it from
  Guitar Pro 7's style sheet and writes it there. The conversion to HTML blocks is gone.
- Lines a file did not change look as before (ours: "Page 1/2", the bare copyright notice).
  Changed ones have the file's text, switch and alignment; font and size stay ours.
- 65 `.gp` files at hand have only standard texts, so nothing changes in them.

## 2026-12-25 — The view stays where the user looks (M31)

- The page scrolled to the cursor whenever the song's revision changed. It now does so when
  the cursor moves or something is edited at it. After an edit made elsewhere (texts, mixer,
  tracks, tunings, page setup, and undoing them) the cursor is only kept in view if it was.
- A header text typed in place never scrolls the page.

## 2026-12-25 — Merges under random edits (M31)

- The random editing sessions (`tests/sessions/`) now also feed comparisons and merges:
  what one side changed must all be there, nothing asked; what two sides changed must merge
  into a song that can be saved. Short sessions find more: one edit hides what another lost.
- A merge keeps the order one side gave the tracks and asks when both changed it.
- Tremolo picking is a beat's, as in Guitar Pro 7: an added note takes it, setting or
  clearing it reaches the whole chord. GP3-5 files with it on some notes stay as read.
- A repeat or a jump back plays the bars in the sounds they had the first time, so a riff
  is not played in the sound of the solo in its first ending (decided by the maintainer; not
  checked in Guitar Pro). A jump forward, as into the second ending, goes on in the sound
  playing.
- The media strip tests wait for a recording however long it takes to load.

## 2026-12-25 — MIDI files out and in (M31)

- A song exported as a MIDI file and opened again has its tracks, bars, rhythm and pitches.
  It had none of these reliably: see findings 91 to 97 in the milestone.
- Reading: channels with one program in one MIDI track are one song track (not in a format-0
  file, which has all instruments in one track). Each quarter note takes sixteenths, triplets
  when they are clearly nearer, or a finer grid only when its notes lie exactly on it, so
  that a part played by hand does not turn into 64ths.
- A guitar or bass below its lowest string is tuned down as a whole, not only its lowest
  string: every chord stays playable. Which tuning was really used a MIDI file does not say.
- Tempo changes less than a quarter note after another are kept and hidden: the steps of a
  gradual change, not marks.
- Writing: keys and sections (as markers) are in the file. A fermata slows the tempo from the
  last note before the hold, within its bar, by just the time it takes.

## 2026-12-25 — Bends and sounds in MIDI files (M31)

- Export: a bent note borrows any channel that is quiet for as long as it sounds, also another
  track's, which gets its sound and centred wheel back before its next note. Notes of a chord
  that move alike share a channel, in live playback too.
- Import: the wheel is a slide when it moves only at the end (or start) of a note, a vibrato
  when it swings four times or more, the whammy bar when it goes below the note, else a bend.
  A vibrato is taken off first, so a bend with vibrato keeps both. Both notes of a slide are
  put on one string. Volume and pan changes in a file are not read yet (M30).
- Playback: a whammy bar movement belongs to its own beat when the note is tied on. After it
  the bar stays where it was, as a bend does; not checked in Guitar Pro.

## 2026-12-25 — Printing under random edits (M31)

- The editing sessions are now also laid out on pages: findings 102 to 107 in the milestone.
  In 60 random runs per file and 40 real songs no bar is cut off or left out any more; the
  overlaps that remain are in `docs/gaps.md`.
- Only a bar alone on its line closes up below what its notes need, and only on pages. The
  tracks of a system share one time grid for this too, so their beats stay in line.
- Several tracks' lines still take no extra bar by squeezing, as before.
- The space under a staff follows what hangs there (dynamics, P.M.), so a few systems with
  several tracks are a little taller; the layout references were made again for this.

## 2026-12-25 — The app used at random, and the browser's synthesizer (M31)

- `app/random_use.rs` clicks, types and drags in the app while it plays: findings 108 and 109
  in the milestone. Six sessions of 60 steps take about 7 s; `SEEDS=60 STEPS=130 WORKERS=9`
  looks further, `FROM=1000` at other seeds. In tests a file dialog can be answered with
  Cancel (`Tasks::cancel_dialogs`), so no window opens, and only a silent player is used.
- `gscore-worklet`: `lib.rs` is the JavaScript wrapper only, `late_engine.rs` the
  synthesizer, tested natively against `SynthEngine` (finding 110). `MidiEvent::from_bytes`
  is the way back from `bytes`; both had been written out by hand on either side.

## 2026-12-25 — A bass's high frets and slides

- Bass takes reach fret 5 (pick) or 12 (fingers); higher notes play them faster. Their loop
  part stays within its recorded range now, and evening the tone only dims a bass. Takes
  recorded higher up would replace this (M22.2).
- A finger sliding up a bass string (`StringVoice::set_slide`) rubs highs off, lands without a
  hammer-on's tap and leaves the pickup where it is. Slides on other strings are unchanged.

## 2026-12-25 — The delay: a Time knob, stereo, dirt and ducking

- The note values were two rows of buttons, and the row without the chosen one lit its first.
  They are one stepped knob now (`string_sound::stepped_knob`), short to long.
- Stereo gives the right side its own time (`delay_right`, absent in mono). Ping-pong works in
  both: mono only means one time.
- Dirt saturates inside the feedback, before the cuts, at no more than unity gain, so a long
  trail still fades; its make-up is outside. Ducking lowers only what is heard.
- New settings are written only when used, so older files and tones stay as they were.

## 2026-12-26 — Volume, pan and tempo lanes in the track grid

- A lane is one row under its track or the Master row and unfolds in place; the bar lines stay on
  top. Places are thousandths of a bar, and points closer than 6e-4 are one (`SAME_PLACE`), which
  also lets a sound change at a third of a bar be removed.
- The song's start has the mixer's own value; only a gradual start is a point there. A tempo
  written again is no automation.
- The tempo's switch is `tempo_off` in the media state. Playback, exports and the song's length
  use `playback::with_heard_tempo`; with sync points the written tempo still spaces the bars.
- The master's points carry bar numbers, so a merge takes them bar by bar and moves them with
  inserted bars (`merge_master_points`); before, any two changes were one question.
- Muting the video closes the Video window its sound had opened (`VideoView::by_sound`).
- The settings window looks for devices while it is open, so a test must not wait for it to
  settle.

## 2026-12-26 — M26: a window to choose how a MIDI file is imported

Opening a MIDI file shows its tracks with the instrument, sound and tuning the import guesses,
and how many notes do not fit; all of it can be changed, and the rhythm grid of the file. The
import (`smf.rs`) takes these choices; without any it does what it did. Strings are counted up
to 8 now (a chord on an eighth string could put two notes on it).

A recovery journal of such a song starts from the song as chosen, since the file alone gives
another one, and remembers that it is a MIDI file, so Save never writes over it. Common tunings
moved to `gscore-model` (shared with the Tuning dialog), with C#, C and B standard and
Drop C#, C and B added.

The maintainer tried it and is happy with it. Open: joining and splitting tracks.

## 2026-12-26 — Crescendo and decrescendo hairpins

- GP7 marks every beat under a hairpin; neighbouring beats of a voice with the same mark are
  one. The score draws one straight wedge per line of music, in the row of the dynamics; where
  it goes on in the next line it starts as far open as it had got. A dynamic written under it
  parts it.
- Played as velocity: from the dynamic at its start in even steps (by time) to the one after
  it, else one step (16) louder or softer by its last beat. Worked out in written order, so a
  repeated bar plays the same each time.
- A beat inserted inside a hairpin belongs to it.
- A fade in, fade out or volume swell stays on its own note, as in Guitar Pro. Its lines are
  curved now, in the score and on the tiles, so it is not taken for a hairpin.
- Found on the way: undo did not take an octave sign back, and the comparison the undo tests
  use did not look at octave signs. Both do now.

## 2026-12-26 — Dynamics heard behind the tone

- Dynamics only set how hard the strings are struck, and the tones evened that out: from mf
  to f the built-in tones gave 2.1 dB (clean), 1.0 (bass), 0.7 (steel), 0.6 (overdrive) and
  0.2 dB (distortion); p to fff on the distorted one 0.1 dB.
- A track played by modelled strings now also has a level behind its chain: 2 dB from one
  dynamic to the next, none at mf (`DB_PER_DYNAMIC` in `gscore-play/src/dynamics.rs`). mf to f
  is 2.2 to 4.1 dB now. A hairpin moves it through held notes too; with two voices the louder
  one decides, and a rest keeps the level.
- It travels as a control message of our own (85) that only the mixer takes, sent on a seek
  like volume and pan. SoundFont tracks, drums, MIDI ports and MIDI files do not have it.

## 2026-12-26 — One hairpin is one steady fade

- The maintainer heard nothing without a dynamic, and from pp to f only the first two notes
  change. Every beat has a dynamic in the file: with pp set on the first beat and f on the
  last, those between still say mf, and the hairpin took the first of them for its goal.
- A hairpin now goes from its first beat's dynamic to the one on its last beat or after it,
  whatever the beats between say; only a softer one under a crescendo (louder under a
  decrescendo) starts a new one. With no goal it goes three dynamics (mf to fff), not one.
- The level moves evenly in time and the strikes evenly in decibels (in even velocity steps
  most of the change came first). pp to f on the distorted tone: about 1 dB a beat over eight
  beats; before, 4 dB on the second beat and 2 dB over the rest.

## 2026-12-26 — A closed tab stays closed

- The list of open tabs was saved when a tab opened and at a normal exit, but not when one
  closed: a program that was stopped brought the closed tab back at every start (seen with an
  imported MIDI file). Closing a tab saves it now.

## 2026-12-26 — Command palette

`gscore-edit` registers `command_palette` as a rebindable window action.
`gscore-app` searches the same action catalogue and dispatches through
`perform_action`. Dynamics use the edit palette's selected beats and command
batch so one undo restores the selection's marks.

2026-12-26 — Changed the default palette shortcut to Ctrl+Shift+P (⇧⌘P on macOS).

## 2026-12-26 — Effect signs keep clear of each other

- Without notation an accent was a small typed ">" over the tab; it is the music font's sign
  now, as large as by the noteheads (the heavy accent too). By the noteheads an accent stood
  right on the head's edge; it keeps a gap.
- The collision check had let this through: it only counted overlaps, ignored lines, and only
  listed what it found in the songs with every effect. It now wants a gap between a sign and a
  note, sees lines, curves and arrowheads through a sign, and fails (189 finds at first).
- `measure/settle.rs`: once a bar is drawn, a sign that runs into something (H and P, trill,
  tap, accent, "PH", a bend's amount, 8va) moves up until it is clear, and the system keeps that
  room. A sign that is clear stays where it was. A chord hammered on together writes one H.
- Wide fret numbers keep apart over a low note between them; slides stop before fingering signs.

## 2026-12-26 — Commands with values in the palette

- `app/command_values.rs`: short commands (bar, repeat, bend, tempo, ...), every effect by name,
  and every edit command by its id. Each says what it does before it runs; one undo step.
- `gscore-edit::parse_line_at` reads the CLI's command language at a cursor: places left out are
  the cursor's or the selection's, values may come without names, texts may have spaces.
  `parse_line` itself is unchanged except that switches also take `on` and `off`.
- `repeat 10` stores nine jumps back, which the score shows as "x10".
- A chosen command that needs a value asks for it in a second step: the field empties, a line
  says what to enter, and the values that fit are listed. Commands with several values ask for
  one after the other.

## 2026-12-26 — Places, groups and windows in the palette

- `app/command_search.rs`: a search that forgives (letters left out, first letters, other
  names) and marks what it found; the song's places for `@`. `:45` and `:+8` go to a bar. The
  score shows a place while it is chosen and goes back on Escape; not while playing.
- Rows belong to groups with a picture each; `go:` or `note effect:` lists only that group.
- `app/command_windows.rs`: what the menus and tiles open, and which window goes with which
  command. A value step ends with a row for that window.
- Open tabs and recent songs are found by name. The palette stands at the top of the window.
- What cannot run now is greyed at the end of the list, with the reason. The last six commands
  are kept in the settings (`recent_commands`). The tab in front is listed too, and tabs are
  found by title and file name.
- Patterns: `brush d-du -udu`, `pick`, `arpeggio`, `slap ssp-` and `fingers pima` go over the
  selected beats or the cursor's bar and start again. Spaces only group, `-` is no stroke
  (Guitar Pro 8 uses the space for that). Not yet: golpe, wah.
- Shapes by name (`prebend 1/2`, `bend-release`, `dive 1`) from the editors' own presets;
  `tuplet 5:4`; and values alone: `7/8`, `1/8`, `5:4`, `G maj`, `ff`.
- Added what the menus had and the palette lacked: the video window, unlinking audio and
  video, the score's theme and page view, the interface size, clearing the recent files.
- Also the toolbar's and grid's switches (loop, Return on Stop, metronome, count-in, speed
  trainer, mute, solo, monitoring, automation lanes) and the tone presets of the shown track.
- Escape closes the Sound automation and the Plugins window too; a test opens every window and
  presses it. The palette moves the shown track up and down.
- The score shows a value while it is chosen in the command palette (bends, patterns, tempo,
  signatures, dynamics), silently: it is laid out from a copy of the song with the edit, so the
  song, its history and its recovery journal are untouched until Enter. Not while playing. The
  palette's list gets shorter, or the palette moves down, where it would cover the bar.
- The same for effects that are only on or off, note lengths, rests and ties.
- Ctrl+Space opens the palette too (Control+Space on macOS). It no longer dims the app behind it.
- The shortcut editor adds further keys to a command (Add key), besides replacing them (Change),
  and shows each key in a box, as the palette does.

## 2026-12-26 — Wah signs

- A beat's `<Wah>` (Open, Closed) is drawn (`o`, `+`), edited and compared; before it was only
  kept. It is a sign only: Guitar Pro does not play it either.
- Where a bar has other beat signs (pick strokes, `T`/`S`/`P`, fades), the wah signs get a row
  over them: side by side they would meet the next beat's in fast playing.
- Leland has no wah glyphs and takes Bravura's. GP3-GP5 files cannot hold the signs.

## 2026-12-26 — Wah block

- `gscore-guitar/src/wah.rs`: a state variable band-pass, 400 Hz (heel) to 2200 Hz (toe), Q 1.5 to
  8, a quarter of the lows kept. The pedal stands still, follows the picking, rocks on the
  song's beats, or follows the wah signs.
- The signs travel as our own controller 86 (as the dynamics' 85): one at the start and one at
  each sign, sent again on a seek, a loop and an edit. Only the mixer hears it; MIDI files and
  devices do not get it.
- Touch hears the strings before the chain, wherever the block is: after an amp, which evens
  the picking out, it hung open. It takes off what has been ringing a while, so each stroke of
  steady eighths says "wah".
- Open: the live input (monitoring) does not follow the signs.

## 2026-12-26 — Transposing the recording

- The recording played along with has its own transposition (semitones and cents), behind the
  tuning fork in the strip; kept in the media state as `pitch`, not in share links.
- `gscore-audio/src/recording_pitch.rs`: the phase vocoder of `craft-audio-dsp` (the commit of
  craft-libs already used; the crate has no dependencies). Measured in stereo: about 1.5 % of a
  core, within 1.5 cents.
- It is 2048 frames late (43 ms at 48 kHz): the voice reads that much ahead, also after a change
  of the practice speed, and fills it at each jump, so a first beat is not lost. At 0 the
  recording does not go through it.
- Open: drum hits lose some edge (energy about 11 dB under the hit in the 10 ms before it).

## 2026-12-26 — A solo is heard alone at once

- Pressing solo while playing left the other tracks audible for a second or more: their
  SoundFont notes rang out past their fader and chain (up to 3 dB louder), and the reverb bus
  kept their tail. A song started with the solo on was clean.
- `mixer/fades.rs`: what a track that leaves still sounds fades out in 20 ms from its fader's
  level. After a solo the buses fade out, are emptied and come back in 20 ms with the soloed
  tracks' sends; a mute lets them ring out, so the other tracks' reverb has no gap.
- A strip's latency delay line moves with its track: the soloed one took over the place, and up
  to 43 ms, of another track when a pitch block or plugin was in the song.
- A bend's borrowed channel stays with its track when others are muted or soloed.

## 2026-12-26 — Pitch block

- `gscore-guitar/src/pitch.rs`: the same phase vocoder as a block of the sound chain, with
  semitones, cents and mix. Measured from low E to the high E's 12th fret, -12 to +12: exact to a
  cent, within 1 dB, no wobble; 0.7 % of a core for a mono track.
- The chain reports its 2048 frames as it does a plugin's, so the other tracks wait for it; the
  dry share waits in the block. At 0 it passes the dry sound, just as late, so turning the knob
  through 0 does not move the track in time.
- The browser made up for no latency before (it has no plugins): now up to 4096 frames, two
  pitch blocks in a row at 48 kHz.
- A new block starts at 0 semitones: nothing changes until a knob is turned.
- "Live" is a second way of shifting (`live_shift.rs`): a reading
  place that drifts in a short delay line and jumps to where the waveform is most alike, or to
  the front when a note is struck. Both sides share the place, so the stereo picture stands.
- Against computed strings and chords at -1 and -2 semitones it was nearer to the exact sound than
  the phase vocoder (low E at -2: -31 dB of error against -7; an open E minor: -6 against -5).
  A longer span helped chords by 1 dB or less for 5 ms more delay; two or three bands with places
  of their own were worse. An octave away, chords are rough either way.
- It drifts 1.05 periods of the track's lowest open string (capo included, `ChainKnobs::tuned`, for
  playback, the live input and exports): 8 ms late on the average in E standard, 10 with a low B,
  15 on a bass, which a fixed span for a low B did not keep clean.
- A stroke is heard by the bend of the wave against its most over the last period, not by loudness.
  Modelled strings over a ringing low E, -2 to +2 semitones: nine of ten attacks within 5 ms (by
  loudness the median was 10 to 14, the worst 22). Upwards the place then keeps some way ahead, so
  the attack is not played twice.

## 2026-12-26 — Barre, golpe and slashed beats are kept

- Read against Guitar Pro 7.6's user guide, the list of what is missing is in
  `docs/milestones/m33-guitar-pro-7-parity.md`.
- A GP7 save dropped a beat's `<Golpe>`, `<Slashed />` and `BarreFret`/`BarreString` without a
  word: no test file has them, so `gscore-cli audit` never saw one. They are kept in
  `GpifBeatKept` and in share links.

## 2026-12-26 — Notation signs of Guitar Pro 7

- Barre, golpe, mordents, turns, timers, slashed beats, stems, beams and accidentals are drawn and
  set (`edit_effects.rs`, `BeatEffect`, `NoteEffect`); mordents and turns are played
  (`gscore-play/src/ornaments.rs`).
- Accidentals (`gscore-model/src/spelling.rs`): a GP7 note names its written pitch, GP5 only says
  that a sharp and a flat are swapped. A chosen spelling is kept against the key it was read in,
  and is forgotten in another key.
- Sustain pedal: GP7's `SustainPedal` automations of a track (`0 1` down, `0 3` up) become
  `Measure::pedals`, so bars carry them. The model works with stretches (`PedalSpan`): an edit cuts
  its stretch out of the others, then adds its own. Drawn in a row of its own under the track's
  lowest staff, ink and lyrics (`marks/pedal.rs`).
- Playback lengthens notes last (`gscore-play/src/pedal.rs`), so no trill or bend gets longer. A
  jump away from the pedal lifts it. A beat heard while editing does not ring on.
- Timers need the play order and the tempo, which only `gscore-play` knows:
  `gscore_play::timers` gives the times and the caller passes them in
  (`LayoutOptions::with_timers`). They count to the first pass, as in Guitar Pro.
- A tab's rhythm beside standard notation is a page setting (`PageSetup::tab_rhythm`), kept in
  GP7's stylesheet as `TablatureNotation/forceRhythmicBand`. The key was found by elimination.
- The barre sign follows Guitar Pro's: bold, with a solid line that ends at the last held note.
- Rasgueados have Guitar Pro's 18 patterns (`gscore-model/src/rasgueado.rs`): fingers, directions
  and shares of the beat. The strokes fill the written beat, however long it is. Without a pattern
  (Guitar Pro 5, older files) it stays three quick strikes. `rasg.` and barres share their drawing
  (`marks/held.rs`).
- The settings window changes the song at once: no Apply, Revert or Done. Each change is an undo
  step, and undo works with the window open.

## 2026-12-26 — Tempo labels

- The score draws every tempo change from one list (`Song::tempo_changes`), so one between beats
  is drawn too. A point with a label is written even when the tempo stays the same: that is where
  a gradual change starts.
- A tempo between beats lost its label, its note value and whether it is hidden on saving. They
  are kept in `MeasureHeader::mid_tempo_signs`, and in share links.
- `set_tempo_label` sets label and hidden; the point window has both fields. Moving a point takes
  them along. Playback is not rebuilt for a label.

## 2026-12-26 — MusicXML export

- `gscore-io/src/musicxml`: MusicXML 4.0, `score-partwise`. A track with notation and tablature
  has two staves with the same notes, as other programs write it. The tab staff only repeats what a tab
  shows: signs on it twice confuse readers.
- Joins are worked out first (`links.rs`): ties, hammer-ons, slides, tuplet brackets and signs
  over several beats need the next note. Beams are written because some programs draw no others.
- Lengths are exact: the divisions are the least common multiple of every length in the song.
- Checked by hand against the official MusicXML 4.0 schema (`xmllint`, every test file) and by
  drawing it with Verovio. The tests compare every note's time and pitch with the song.
- Dead slaps have no notes: a rest with the words. Rhythm slashes, fades and timers are left out.
- Drum staff places, names and articulations moved to `gscore-model/src/drums.rs`.

## 2026-12-28 — Recorded drum kits

- `gscore-audio/src/drum_kit.rs`: a kit file holds each drum in up to four loudness levels with
  several takes. A drum never plays the same take twice in a row. The dice start the same every
  time, so an export repeats.
- The kit is a choice of each drum track and saved with the song (`TrackSound::drum_kit`). A song
  with a drum mix of its own but no kit was mixed on the SoundFont and stays there.
- The recorded kits were 4 to 7 dB quieter than the SoundFont's drums and got the machine's
  tones for the SoundFont's parts. Now a preset (`gscore-sound-state/data/drum_presets.json`) holds
  the kit and its whole mix, set to the SoundFont's loudness; the machine's tones apply to the
  SoundFont only.
- The first change to a built-in mix writes the whole mix into the song, so a later release
  with better presets does not change it.
- Humanize never plays a hit early: it is struck when it is due and then waits. Its three knobs
  (timing, strength, hands) are on the drum kit box's page of the Sound chain window, and the
  kit's room is a page of that window too.
- Humanize works on the SoundFont's drums as well: `KitPlayer` keeps a late hit back, and the end
  of its note as long, so no note is ended before it began.
- Each sound of a drum track has its own kit, mix, room and Humanize, by the engine key of its
  lane. The track stays one strip on one channel: a private controller (`DRUM_SOUND`) names the
  sound in force, and the mixes left behind ring out. MIDI files and devices never get it.
- Audio exports keep tones, trims, engines, kits and plugins by track and sound and look the engine
  keys up in the sequence they render. A further sound's tone and engine used to be left out.
- The level behind the tone follows the dynamics by 1 dB a step, not 2: 2 was too noticeable.
- Browser: the worklet decodes a kit a few packets per block, as its thread also makes the sound.

## 2026-12-28 — Recorded sounds in a repository of their own

- The drum kits (18 MB) are layers of the OCI artifact `ghcr.io/gerrit91/guitarscore-sounds`, so
  new kits do not grow this repository's history, and a version stores only its new files again.
  `assets/sounds.txt` pins them by size and SHA-256, which is a layer's address too;
  `cargo xtask sounds` and the web and release builds download them with `curl` and check them.
- The SoundFonts come from there as well: FluidR3 GM (byte for byte the one of Ubuntu's package
  that the releases took) and GeneralUser GS (before, from its author's repository).
- The plucks are there too, but still built in: the string model needs them in tests and in the
  browser, and they are cut for one version of it.

## 2026-12-28 — Where in a bar a sound changes

- Guitar Pro 7 writes a `Sound` automation's position in quarter notes (`3.5`), not as a fraction
  of the bar as its tempo and mixer automations. Read as a fraction and clamped, a change on beat 2
  and one on beat 3 both landed at the end of the bar, and a save wrote that place to the file.
- Now converted on reading and writing (`gscore-gp/src/io/sound_places.rs`). Our older saves wrote
  fractions: the mark in the archive (`writer_mark.rs`) got a second line, and a save without it
  is read the old way. A place an older save lost cannot be found again.
- All the Guitar Pro files looked at are in 4/4. That 6/8 counts quarter notes too is assumed.

## 2026-12-28 — Deleting a sound of a track

- The changes that only led back from the deleted sound go with its own ones
  (`drop_switches_of`); with one sound left, only Guitar Pro's opening point stays. A change
  that had no effect before the deletion is the file's own and stays.
- `gscore_session::with_sound_settings` keeps each sound's tone, kit and sends with it for every
  way a sound is deleted or moved: the panel, a typed command, a window, `gscore-cli edit`.
  Only the panel did, so after a typed deletion the sounds behind it had each other's settings.
- The selected, pinned and shown sound follow in one place too (`Tab::follow_sound_list`); the
  panel corrected a selected last sound twice.

## 2026-12-28 — The plucks come from a crate

- `gscore-guitar` takes its recorded plucks and pick noise from `guitarscore-plucks`, a crate of
  data only in `guitarscore-sounds`, pinned by commit; its own copies (2.7 MB) are gone. Cargo
  fetches it, so tests, the browser build and a fresh checkout need no extra step, and nothing
  has to be decided for missing files. The bytes are the same, so nothing sounds different.
- The `plucks` and `recode_samples` examples take the folder of a `guitarscore-sounds` checkout.
  New plucks: commit them there, then name that commit here.
- A build from source finds the SoundFont that `cargo xtask sounds` put into `assets/soundfonts`,
  as it does the drum kits, when none is installed.

## 2026-12-28 — What the score shows

- Bar numbers (every bar, the first of each line, none), dynamics and the "sl." of slides are page
  settings, read from and written to Guitar Pro 7's style sheet (`System/barIndexDrawType`,
  `StandardNotation/hideDynamics`, `Staff/drawSlOnSlides`), in commands, diffs and share links.
- Guitar Pro's Rock and Jazz styles hide dynamics, so most of its files do. They follow the file
  now; entering a dynamic in such a song says once where to show them. Crescendos stay: whether
  Guitar Pro hides them too is open.

## 2026-12-28 — Automation: jumps and a table

- A click on a lane goes to its bar; points are added from the right-click menu, and a double
  click on one opens its values.
- Two points on one beat are a jump. The first is kept two thousandths of a bar before the beat:
  files and the player then need no order of points at one place, and a tempo change nearer than
  one thousandth is taken for the one on the beat. `LaneData::arranged` decides for the menu,
  dragging, typing and deleting alike which of them is the first.
- `PointTable` lists a lane's points; bars, beats, values and labels are typed cell by cell.

## 2026-12-28 — Small Guitar Pro 7 gaps

- The palm mutes' window does let ring too (`set_let_rings`); one `NoteMark` runs through the
  matching, the command and the window.
- Double and triple clicks on the score select the bar and the track.
- Header and footer: `SetPageLine` changes one line's text, place, size, bold and switch. All lines
  but the page setup's are in Guitar Pro 7's style sheet (`Header/...`, `Footer/...`,
  `Global/Font/...`); a value equal to Guitar Pro's usual one is taken out again.
- The fretboard shows the next beat's or the bar's notes too, and turns for left-handed players.
- `Song::template` leaves one bar of rests and everything set up before writing. Artist, copyright
  and tab author stay.
- PNG: `page_to_png` draws the layout's operations with `vello_cpu`, which egui already builds. A
  score of several pages becomes numbered files; existing ones are never overwritten, since the
  save dialog could not ask about them.

## 2026-12-28 — Transposing instruments and concert tone

- `Track.transpose_chromatic/octave` say how far an instrument sounds from its written notes. They
  were read but only the octave was used; `transpose_set` tells "at pitch" from "nothing said",
  where a string instrument sounds an octave lower.
- `TrackView` answers for the layout, note entry and accidentals alike: `shown_key`, `shown_pitch`,
  `staff_shift`. In concert tone only the semitones are left out, not the octave.
- `key_shifted` moves a key to the one with the fewest accidentals.
- Writing Guitar Pro 7 now always writes `<Transpose>`; a note's kept spelling follows a changed one.
- MusicXML exports the written notes with `<transpose>`, and the import reads it, a clef's octave
  and a song key that only transposing parts tell.
- Layout: dynamics keep clear of an accent below a high note, of the P.M. and let ring rows without
  a tab, and of the marks over the next staff. The random printing test found them.
- The panel shows only tracks that transpose; a control for every track would have changed 116
  snapshot pictures.

## 2026-12-28 — One window for a new track and a track's properties

- `track_window.rs` (was `new_track.rs`) replaces the New track popup and the rename window: the
  same fields for both, one undo step. A new track has its sound in it as well; the sounds of a
  track that exists stay in the track panel, where a track can have several.
- The menus say "Track properties…" instead of "Rename…". The panel's symbol picker and the window
  share `symbol_grid`, so a new track can have any of the 15 symbols (8 before).
- A new track no longer takes the written pitch of the track beside it (a guitar added after a
  trumpet read in B flat), and beside a drum track the sound list offers the drum kits.

## 2026-12-28 — Batch converter on the command line

- `gscore-cli convert-all FOLDER --to FORMAT -o OUTPUT_FOLDER [--recursive] [--allow-losses]`
  converts every readable file through the same `convert` code. Subfolders keep their names
  (folder links are not followed); existing outputs and duplicate output names are skipped and
  reported; one bad file does not stop the rest, and any failure gives exit code 1.

## 2026-12-28 — PNG options on the command line

- `gscore-cli render --page N` takes `--dpi N` (36 to 1200, 300 by default) and
  `--transparent` (no paper behind the drawing); both are refused for SVG and PDF.
- `page_to_png` takes `transparent`. The `ColorToken::Paper` masks behind fret numbers and
  grace fret numbers are still drawn on a transparent page (paper-coloured patches), left as
  they were to decide how they should look.

## 2026-12-28 — Left-handed necks in the other two windows

- The fretboards in Tools › Palm mutes and let ring and Tools › Fingering follow
  `Settings::fretboard_left_handed`: string 1 stays on top and the names at the left, while
  the nut and the open-string column move to the right. Clicks and drags use the same
  `Columns` geometry as the drawing, tested for every fret and both hands.

## 2026-12-28 — Tuner string buttons toggle the tone

- In the tuner's "Play a tone" view, clicking the sounding open string's button again stops
  its reference tone, as the tuning dialog's string buttons already do.

## 2026-12-28 — Several cursors

- Ctrl+click adds a cursor; frets, Delete, lengths, effects and moves happen at all of them as one
  undo step. `gscore-edit/src/multi_cursor.rs` keeps the others beside the editor's own cursor, not
  as a kind of `Selection`: what works on a range stays as it was. Undo stores all places.
- `set_cursor`, a selection and any edit that changes the number of beats or bars at a cursor go
  back to one, so the others never point at something else.
- The palette's snapshot has the picked notes as its targets. They are no run: hammer-ons and
  slides start at each of them, where a selection leaves out its last note.

## 2026-12-28 — To the next string on the same fret

- `move_to_string` has `keep=fret`: the fret stays and the pitch changes. It has
  Alt+Up/Down, as editors move lines; the move at the same pitch went to Ctrl+Shift+Up/Down. At the
  same pitch the low frets of a string have no place on the one above, so a riff with open strings
  could not move at all. `StringStep` says which way and what stays; joined notes, chords and
  several cursors work as before. The note's stored spelling is dropped, as its pitch is new.
- A move that cannot go any further (a string, a semitone or an octave) does nothing and shows no
  message. Each note goes as far as it can; `Song::notes_to_move` says which do.
- A beat text wider than its bar ran into the next bar's: the second row was chosen within a bar.
  The rows are now chosen along the line, at the width the bars have there (found by the random
  print test, whose edits changed with the new command).

## 2026-12-28 — Copy and paste with several cursors

- Each cursor copies the note on its string, or its beat when the cursors take beats. As many
  cursors as pieces take one each, notes on the cursor's string; otherwise all pieces go down at
  each cursor, as far apart in time as they were and on their own strings. A single copied beat,
  range or bar goes to every cursor.
- A piece brings its length, as pasted beats do. Where it lands inside a longer beat or a rest,
  that one is split and the gaps get rests, so an empty bar takes the rhythm (`selection/pieces.rs`).
- `paste_note` puts one note with its effects on a string; the rest of a paste is made of the
  commands there were, in one batch.
- Deleting a note and the one tied to it with a cursor on each failed: the first deletion took both.

## 2026-12-28 — Tunings read as standard, and the tab's rhythm per voice

- `PageSetup::standard_reading`: `TrackView::key_shift` takes back what the staff's tuning and capo
  add to standard tuning, so the staff, the key, clicked notes and the layout cache follow from that
  one place. All strings but the lowest must be moved alike (`tuning_shift`): Drop C counts as a
  whole tone down, Drop D and open tunings as standard. An instrument with a key of its own is
  read in that key alone; concert tone wins over both. MusicXML is written as heard.
- `PageSetup::tab_voices`: the rhythm of each voice above the tab, below or not at all. A bar's
  context carries the places with the voices the staff never uses hidden, so they take no room, and
  the layout cache needs no key of its own.
- Rhythm above needs room over the tab. The tab's marks (bends, vibrato, letters, lanes) are drawn as
  over a plain tab and then moved up by the system's `Tops::rise` (`measure/raise.rs`): what
  stands free moves as a whole, a bend's arrow stretches, ties and slides stay at their numbers.
  The collision tests draw every test file and every pair of effects that way too.
- With two voices on one side only the first that plays in the bar is written; before, a bar with
  notes in the second voice alone had no stems.

## 2026-12-28 — Notes at several cursors to another voice

- One batch of `move_to_voice`, made on a running copy from the last beat to the first
  (`voice_move_at_cursors`), so numbers stay right where rests come and go and a tied note moves once.
  The cursors stay in their voice at their time, as one cursor does.

## 2026-12-28 — Marks moved by hand in design mode

- `Beat::moved` keeps a mark's place with a checksum of the notes it was made for: the voice, length
  and strings of its own beat, for H, P and "sl." also the second note's. While they differ the place
  is not used, so an undo brings it back. Frets, other beats, bar widths and bars put in before do
  not matter, and copied bars bring their marks along.
- A place is measured across from where the mark usually stands at its note, and up or down from
  the outer staff line it was put next to (`StaffLine`, kept with it), not from where the layout
  would put the mark: that may change with the next collision rule, and the mark must not jump.
- A place is for the staves that were shown (`MarkPlace::staves`): a tab alone has its stems and
  triplet brackets below it, right where a dynamic was put clear beside the notation. With other
  staves shown the mark stands at its usual place and can be given one more; moving it or putting
  it back never touches its places for other staves. (A place that followed its staff line into
  the other views was tried first, and ran into those brackets.)
- Everything changed by hand is orange: marks, the handles of moved beats and of bars with a width
  of their own. The rest is blue, whatever color the cursor's voice has.
- Across a mark can go anywhere in its own bar, up and down six spaces beyond its staves.
- A slur and a "P.M." or "let ring" line are one mark with two ends (`MarkEnds`, measured from
  where the ends would be on the moved mark). A slur keeps its form when an end moves: its control
  points turn and stretch with the line between the ends. A line over several bars is drawn bar by
  bar; `movable::find` joins the parts into the mark of the beat it starts on, and a moved one gets
  its dashes drawn anew. Ties, and slurs cut by the end of a line, cannot be moved.
- With other staves, or the page seen another way, the view goes to the cursor's line
  (`tab.shown_look`): nothing is where it was.
- Drawing: whoever draws such a mark leaves a tag behind it (`DrawOp::Mark`). `movable::place` is
  the last step of a layout: it takes the tags out, moves the marks, and lists them all with their
  boxes (`Layout::movable`) for the design mode. A chord's letters on one spot are one mark.
- Saving: in the block in the song's notes (`moved.rs`), with a checksum per bar of the staff. When
  opened, bars that read the same keep their marks, also after bars were put in elsewhere; others
  lose them and a notice names the bars. A share link leaves the checksums out: nobody changes the
  song on the way. A merge puts both sides' marks on the merged song the same way.
- "Reset the layout made by hand" (Track menu on the page, command palette) clears widths, moved
  beats and marks of the whole song in one undo step.
- Every mark that can be moved has a thin frame in design mode. It stays within 5 staff spaces
  across of where the layout puts it and inside its own bar, and up or down within 6 of there or
  of the outer lines of its staff (a dynamic, text or chord diagram: of all its track's staves). The bar is checked
  when the page is drawn: a mark put over a line's clef would otherwise lie in the bar before once
  the lines break differently. The song keeps the place given.
- Undoing an edit made away from the cursor (design mode, mixer, texts) leaves the cursor alone;
  a design edit scrolls the view only when none of what changed is in it.
- The recovery question counts changes as the change history does (`FoundSession::changes`): it
  told the journal's entries, which hold every step of a drag and every undo and redo.

## 2026-12-28 — Batch converter: unreadable folders and links

- `convert-all` reports an unreadable subfolder as one failure with its reason and converts
  the other files; the input folder itself still fails at once.
- A link to a readable file is converted like a file. Links to folders are still not followed,
  and a broken link is a failure with its reason.

## 2026-12-28 — Transparent PNGs without paper patches

- On a transparent page, the `ColorToken::Paper` masks behind fret numbers and grace fret numbers
  now clear what was drawn under them in `png.rs` (the string line disappears there), so the
  background shows through. SVG, PDF, the screen and PNGs with paper are unchanged.

## 2026-12-28 — Own tunings in the MIDI import window

- Each string track's tuning list now offers the user's saved tunings after the proposed tuning
  and before the common ones, under their saved names. A bass gets bass tunings (told by
  the pitch of the highest string), a guitar the others; a tuning with the same notes as a
  common one appears once,
  named as the user saved it. The proposal and automatic choice are unchanged.

## 2026-12-28 — Drum presets in files

- A drum preset can be exported to and imported from the same JSON preset file as a guitar
  tone, marked as a drum preset; older tone files still open. Opening the wrong kind says so
  and changes nothing. A kit this version does not know is kept in the preset and named in
  the message, and a taken name gets a number as for tones.
- The drum track's preset list has the same "Import tone" and "Export tone" entries as a
  guitar tone. Its Snapshot picture was updated for the two buttons.

## 2026-12-28 — Batch converter window

- Moved the folder walk and per-file loop of `convert-all` into `gscore-session` (`run_batch`,
  `convert_all`): a callback for each finished path, progress counts, and a stop check between
  files so the file being written finishes first. `gscore-cli convert-all` now calls it and
  prints the same output as before.
- Desktop Tools › Convert files… converts a folder to Guitar Pro 7, 6, 5, 4 or 3 with folder
  dialogs, Include subfolders (default on), Convert even when the format cannot keep everything
  (default off), and a Convert button that is off until both folders are chosen. It runs in the
  background with "N of M" progress and Cancel, then shows the counts and a scrolling list of
  skipped or failed paths with reasons; existing files are never overwritten. Escape closes it
  (cancelling a running conversion). In the command palette too; not in the browser.

## 2026-12-29 — Prevent line break and bars per line from a bar on, taken out again

- Both were built and removed before they reached `main`: the bars per line are to be set per
  section of the song instead (`docs/milestones/m34-layout-arranger.md`).
- Marks moved by hand were written into share links twice (with every beat and in the notes'
  block); now only in the block.

## 2026-12-29 — Indent, line space, stems in design mode

- Page setup: `first_indent_mm` (GP7's `Global/firstSystemMarginMillimeter`, not checked in
  Guitar Pro) and `line_space_percent` (`gsLineSpace`). Screen views have no indent.
- Design mode: a button per playing voice beside the first tablature, when it carries the
  rhythm. It is the page settings' own choice, for the whole song.

## 2026-12-29 — Every sign can be moved by hand

- 40 more kinds of marks: sections, tempos, swing feel, endings, jumps, repeat counts, pedals,
  sound changes, fermatas, hairpins, barres, rasgueados, octave signs, vibratos, whammy lines,
  all signs of beats and notes, tuplets, fingers and string numbers.
- A bar's marks are kept on its first beat, those at a place in the bar on the beat at or before
  it. Their places hold until the bar has the mark no more, whatever its notes are.
- A mark over barlines (`Shape::Run`) moves as one. On the next line of the page it is a mark of
  its own. `every_sign.txt` has one of each sign; a test moves every one of them alone.
- Bars per line: the number for a whole track is called a maximum, and the window says when it
  changes nothing.

## 2026-12-29 — Layout arranger, first version

- `LineRules` on the song and on each section's marker, commands `set_line_rules` and
  `set_section_line_rules`, saved in the notes' block (`SongState::lines`), in diffs, merges and
  share links. `gscore-layout/src/arrange.rs` works the lines out; `Layout::crowded` names bars
  with too little room.
- The window (Tools › Layout arranger…, command palette) changes the score at once.
- `gscore-cli render` shows arranged lines and marks moved by hand.
- Found by the random print test: a flag on the parenthesis of a ghost note, and the first
  voice's dots under the second voice's heads. Both fixed.
- Open: with more random songs (`SEEDS=12`) older faults show, see the backlog.

## 2026-12-29 — Layout arranger, second version

- One window for score views and lines, *Views and layouts*: all tracks, score views and single
  tracks, with the tabs Layout and Tracks, in tables, resizable. Opened from the eye button, the
  View menu, the page layout settings and the command palette; no longer in the Tools menu.
- Score views inherit the layout of all tracks, a track alone has its own
  (`LineScope::inherits`).
- Crowded bars are listed below their row, a click away, with *Make it fit*
  (`Document::fitting_rules` tries real layouts).
- Switched-off icon buttons say on hover what they do and why they are off, here and in the grid's
  header, the merge view, the tone window and the tunings.
- Rules per view (`LineScope`, `for=` in the two commands). A track's go by its key, a score
  view's by a new key of its own, so they follow both. Merged view by view.
- `LastLine` and its automatic rule: a few leftover bars join the line before.
- `LayoutOptions::line_scope` says whose rules hold; without it the number of tracks decides.

## 2026-12-29 — Layout arranger: always on, lines by hand, lines from Guitar Pro

- The layout always applies; the switch "Arrange the lines by this layout" is gone, and with it
  line breaks by hand and the bars per line window. Page breaks stay.
- `set_line_bars` gives one line of a section its own number of bars, per view. Design mode: `+`
  is now one bar more on the line and `-` one fewer, orange once changed. The table lists these
  lines below their section, each with a trash can.
- `take_file_lines` takes a file's lines over, exactly as they are in every test file. Offered by a
  button and, once, in the bell; not for Guitar Pro's untouched 3 and 4 bars per line.
- A song that fills only one line on *auto* is not stretched over the page. A bar number keeps
  clear of a bend's arrowhead at the end of the bar before.
- Open: writing the lines into Guitar Pro's own fields.

What a view's layout is based on is a choice of its own (`set_line_base for=view2 base=view1`): nothing,
all tracks or a score view. A duplicated view is based on its original, and
the arrow in a view's row takes out everything set for it; rules put back by hand leave nothing
behind. The page break tile is a switch without a window; page breaks are listed among the changes by
hand, and with several tracks shown one goes from all of them. Crowded notes are orange in the
score while lines are arranged.

Crowded is now judged by the real gap between neighboring notes, not by how much a line is
squeezed: `Layout::crowded_notes` names the places where they touch, and only those are orange and
only their bars are listed. *Make it fit* follows, so it allows more bars on a line than before.
The list of views shows a track's color and instrument instead of its number.
A click on crowded bars shows the whole line above the window, not only the cursor's staff. The
staves of a view's tracks are switched with the track panel's tiles.
The layout's section names have more room and end in "…" where they are too long, as all text in
the app's tables. The window says that single lines are changed in the design mode, and what that
means when the tab is edited later.

## 2026-12-29 — Pinned recent files

- Recent songs can be pinned on the start screen (a pin at the end of a row, shown on hover
  for an unpinned song) or by right-clicking the row ("Pin" / "Unpin"). Pinned songs come
  first in pinned order, then the others, newest first; in File › Open Recent a separator
  follows the pinned ones.
- Pinned songs are kept apart (up to 20), do not count towards the 20 recent files, stay on
  "Clear recent files" and stay in the browser's list when the copy is gone. The settings
  file merges them like the recent list; a file from before has none.

## 2026-12-29 — SVG images from the app

- `page_to_svg` writes one page as an SVG document with that page's size in millimetres and
  only its own operations; `to_svg` is unchanged.
- File › Export › Images (SVG), also in the command palette, writes one `.svg` per page
  (`song-1.svg`, ...), asking about overwriting and reporting as PNG does, and downloads
  each page in the browser as PNG does.

## 2026-12-29 — The metronome icon blinks on the beat

- While a song plays, the toolbar's metronome icon brightens on each beat and fades
  smoothly within it, stronger on a bar's first beat; it follows the player's heard
  position, so time signature changes and the speed count. During a count-in the count-in
  icon blinks instead. No extra repaints while stopped or playing.
- A "Blink on the beat" switch in the count-in options menu (also in the command palette)
  is on by default and kept in the settings.

## 2026-12-29 — Fixed tempo

- The speed control's menu has a "Fixed tempo" switch and a tempo in BPM (20 to 400), at
  first the written tempo at the cursor. While on, every written tempo change (a jump or a
  gradual one) is left aside; the speed in percent applies on top and the tempo readout
  shows the tempo heard. It belongs to the tab, is not saved, not an edit, and is heard at
  once while playing from the same beat. While a recording or video plays in sync the
  control is off and grey: the sync sets the tempo.
- `TempoMap::fixed` and `Sequence::with_fixed_tempo` in `gscore-play` build the map at one
  tempo, keeping fermatas' pauses at that tempo. Exports, MIDI files and the song's time
  stay on the written tempo.

## 2026-12-29 — Review of the four small topics

- Exported SVG pages have outlines (`outlines.rs`), each defined once: the first version named the
  fonts, and showed wrong signs where they are not installed.
- The beat blink: a fade cannot be read as time (maintainer). The metronome's button lights up for
  the first third of each beat and is off for the rest, brighter on a bar's first, in every bar of a
  longer count-in too. The app wakes up for each change: with the still cursor it draws every 50 ms
  only, and the light came that much late.
- The speed is a percentage or one fixed tempo, not both, as in Guitar Pro 8: the menu has a
  part for each, 25 to 110 % and tempos at 50, 75, 100 and 125 % of the song's own,
  with a field for any other, and the toolbar's field takes
  "90 bpm" and "80 %". Choosing one closes the menu. A fixed tempo rests in the practice view and in a
  comparison, where nothing shows it.
- Songs pinned in two running apps keep their order; with 20 pinned the others' pins are off and
  say why.
- A fixed tempo cannot be chosen while a recording or video sets the tempo; the menu says so and
  what changes it.

## 2026-12-29 — Selections: ends to drag, an image of the bars

- Near an end of the selection the pointer becomes a resize arrow and the end shows as a line; a
  drag from there moves that end alone, by beats or whole bars as it was selected. Not in design
  mode, where drags belong to the marks, nor with a modifier key held.
- The selected bars as one PNG (`excerpt.rs`): the bars as a song of their own, laid out without
  page and title and cropped to what is drawn. `LayoutOptions::goes_on` leaves out the final
  barline when the song goes on after them.
- "Layout of this section…" in a bar's menu, on the section's name and in the command palette opens
  the views and layouts at that section's row.

## 2026-12-29 — Transposing in the key, tones heard on hover, transparent images, arrow keys in design mode

- `transpose_passage` moves the notes of a passage by semitones or by steps of the key's scale, with
  the chord names and diagrams or without. Notes do not land beyond the neck's frets any more, and a
  trill's other note moves too.
- A tone under the pointer (`tone_hover.rs`): a second copy of the song gets the row chosen by the
  code a click runs, and only playback is given it. No undo step, nothing to save, and nothing on
  the screen changes. Not while A/B compares.
- Export: "Transparent PNG images", also in the command palette.
- Design mode: a click selects a sign, a handle or one end of a line; the arrow keys move it by a
  point, with Shift by ten. Presses less than a second apart are one undo step. The line's reset has
  the back arrow of the layout window; its plus and minus are drawn, so they stand in the middle.
  The tile's triangles point down, as on the page.
- A tone heard on hover jumped back and forth: the lists took their current row from playback, so the
  tried tone was marked and scrolled into view, away from under the pointer. They show the
  document's sound now, and the loudness measurement leaves a tried tone alone. Tested through the
  whole app with the pointer on real rows.
- Design mode: Ctrl with an arrow key moves by five, and no arrow key leaves the selected sign.
- Setting the program of a track's second or later sound stopped playback, by a click and so also on
  hover (choosing an acoustic tone sets the program). It is sent to the player now, like the first
  sound's. Adding, moving and deleting sounds and placing their switches play on as well.

## 2026-12-29 — Stability review after v0.8.1

- MusicXML counts padded staff bars, prioritizes sounding voices and reports overflow.
  Changing the transposition after notes have sounded gave an import error (changed
  the same day, below).
- Scale steps follow a tie's original key. Drum diagrams stay put. Naming or clearing
  the first section moves the manual lines with it, including on undo.
- Pasting a group fills the space after shortened beats. Volume and pan ramps use
  written measure lengths and keep a closing point at the end of the copied range.
- The palette borrows the editor's undo cursor snapshot for temporary navigation.
  The batch converter scans iteratively, checks cancellation during discovery,
  excludes nested output and skips dangling destination links.
- A kit header or packet failure tells the browser player which kit to retry.
  The worklet smoke check sends a broken kit before playing through the SoundFont.
- Interaction tests in `gscore-cli/tests/test_feature_interactions.rs` follow ties
  through GP and MusicXML, reopen first-section layouts, and compare the played
  volume and pan across a meter change, paste, GP save and undo. Inserting into
  a ramp also needs a closing point before the paste to preserve earlier bars.
  Multi-cursor tests cover 18 combinations of subdivisions, destinations and
  note or whole-beat mode.

## 2026-12-29 — Release checks after the first stability fixes

- Recovery checks the snapshot entry count even after a clean journal cut.
  A missing base can fall back to the snapshot. A restored document carries
  an empty `restored` file so that another crash before the next edit cannot
  hide work already in its base. A save entry still ends recovery.
  Unreadable journals and locks stop recovery. Source comparisons treat a
  read failure as a possible external edit and use the song size limit.
- The modelled pickup computes its linear interpolation positions once per
  block. A sample comparison covers both coils, pickup blending and bends.
  Release `cargo xtask bench` measured 337.544 and 337.771 ms per second
  of 96 strings before, 303.818 and 303.684 ms after (budget 325 ms).
  Full engine 419.045 and 421.483 ms before, 395.935 and 393.385 ms after.
  The second run opened the slowest basic file in 3.349 ms and took up to
  1.173 ms for editing and layout.
- Solo changes on a bus with plugin latency count silent frames separately
  from the fade-in. A second solo during that wait used to restart a fade
  at 75% gain in the regression case. It now stays silent.
- The default corpus includes the 18 GP reference scores. In these files
  the empty audio list moves out of MasterTrack and Dead becomes Muted.
  The audit adds the counts under each equivalent name and still reports
  a reduction. Three successive GP saves of each of 37 valid files (GP,
  GP5, GPX and compressed MusicXML inputs) passed the normal save checks.

## 2026-12-29 — Second look at the stability review

- A MusicXML part that changes to an instrument in another key (a clarinet in B flat, then
  in A) is imported again instead of refusing the whole score. Its later notes and keys are
  rewritten for the first instrument, so each sounds as it should.
- Random sessions extend the interaction tests. `test_copied_automation.rs` copies bars out
  of random volume and pan curves over random meters and pickup bars and compares what is
  played, of the copies and of the bars around them. Before the review 258 of its 400
  sessions failed. `test_random_interactions.rs` moves tied notes by scale steps through
  random keys and edits the first section with lines set by hand, each also saved and
  undone. `any_damage_leaves_a_state_the_song_really_had` cuts and breaks recovery files at
  random.
- A ramp counts a pickup bar as a whole one, as playback does. Taking its short length
  instead looks right and fails 9 of the 400 sessions.
- Each fix of the review was broken on purpose to see whether a test notices.

## 2026-12-29 — The newest features mixed with everything else

- The random editing sessions (`gscore-cli/tests/sessions/mod.rs`) had none of the newer
  edits: volume, pan, tempo and pedal points, moved marks, lines set by hand and what they
  are based on, score views, concert tone, transposed passages, several voices at once,
  held bends, mute and solo. They are in now, for the sessions that edit, save, undo,
  merge, print and crash. A test checks that every edit in the list is taken by some song.
- Found and fixed, each kept as a case in `test_editing_sessions.rs`:
  a master volume or pan moving from the song's start kept its old value when the master
  fader moved, and the song could not be saved. A change that became the song's start by
  deleting bar 1 had the same fault, on tracks too. A muted track that was soloed could not
  be saved. "Fill bars with rests" kept the place holder of an unused voice between the
  rests, so beats had other numbers after a save.
- Decided by the maintainer: mute and solo replace each other on a track, as Guitar Pro 7
  has one state for both (a GP5 track with both is soloed). When bar 1 is deleted and the
  next bar begins with its own volume or pan, the mixer takes that value, so the bar plays
  as before.
- `SEEDS=60` over all test songs, 660 sessions of 40 edits, runs without a fault. The
  print test at `SEEDS=12` still finds small overlaps (`docs/gaps.md`).

## 2026-12-29 — A changed instrument reaches Guitar Pro 7

- A track's list of sounds (`Track::sound_entries`) kept the old program and instrument path when
  its instrument changed, and a GP7 save wrote them: Guitar Pro 7 would go on with the old sound.
  `RseSound::take` now takes them off the track's own sound as well, also when a track becomes a
  drum kit; a further sound with another program loses its old path. Sounds keep their names.

## 2026-12-30 — The grid's waveform button is green with audio; readable pages for users

- The button of the sync strip is green while the linked recording was found and read, as the
  video's icon is red with a video. The tooltip says when audio is linked but not loaded.
- The README and the manual lead to pages for users: `manual/guitar-pro.md`,
  `manual/limitations.md`, `manual/version-control.md` (with pictures) and `CONTRIBUTING.md`. `parity.md`, `gaps.md` and
  `diff.md` stay as working notes.
- With `diff.gscore.command` set, git never starts the difftool. The page uses `textconv` instead.
- `cli.md` has every command. `manual/guitar-pro.md` names the formats not read and the settings in
  the notices, `manual/page.md` why lines follow rules. `manual/recordings.md` shows how recordings
  and videos are synced. `manual/keyboard.md` has the shortcut manager, `manual/writing.md` the history. The help of the
  edit commands says how a text with spaces is written (`%%My%20Song`).

## 2026-12-30 — Tones are tried at a loudspeaker of their row

- Any pause of the pointer over a list of tones played the row under it, so a list could not be
  read or scrolled in silence while the song played. Now each row has a loudspeaker at its right
  while the song plays, and only resting on that is heard (`tone_hover::spot`, for the tone presets,
  programs and drum kits in the track panel, the sound menus and the Sound chain window). Rows
  scrolled under a pointer that stands still are silent until it moves. No loudspeakers for fingers.
- While such a tone is heard the pointer is a loudspeaker, too. The app draws it over everything and
  hides the system's, as no system has such a pointer.

## 2026-12-30 — A window for the stems; the grid scrolls by its sections

- Export › Stems (WAV)… opens a window (`app/stems_window.rs`, `stem_plan.rs`): which tracks, file
  names by a pattern or typed, stereo or mono, sample rate, 16/24 bit or 32 bit float, dry or wet
  shared effects, with or without the mixer's volume and pan. The settings are kept. Files of
  shared effects hold only the ticked tracks' share. `wav --stems` has the same options but wet.
- A wheel over the grid's bar numbers and sections scrolls it sideways. Two buttons above the track
  list scroll to the previous and next section; the cursor stays.
- The eye's menu is the View menu's own part: radio circles for the tracks, check boxes for the
  switches.

## 2026-12-30 — New tracks start with an instrument, gradients, View Layout in the Song tab

- The new track window lists instruments in groups (`app/instruments.rs`), each with its sound,
  strings, staves, clef and written pitch. Strings, tuning, capo and staves can be changed before the
  track exists. Color and symbol are a button each. A new track gets a color no other one has.
- Tools › Track colors… (`app/track_colors.rs`) gives the ticked tracks the steps of a gradient,
  mixed in Oklab; the others keep their color. The grid shows it until OK, which is one undo step.
- The Song tab has the layout manager's table in a narrow form (`LineTable::narrow`), with a list of
  the views above it. Its button opens the manager in the middle of the screen.
- The audio, video and master rows have a color (`RowColors` in the song's media state): from the strip
  in the grid or as a step of the gradient. The waveform is drawn in it, weaker in the tall sync strip
  than in the grid.
- The new track window has the track panel's switch for what plays the track (MIDI, PM or Samples,
  MIDI out, Plugin). It is kept in the same undo step.
- The track panel's color menu has the picker in it. Behind the "Custom" button it was a second
  popup, which closed the menu and itself.
- The count-in's bars are radio circles.

## 2026-12-30 — Logo on the start screen

- The empty workspace starts with the logo (`packaging/guitarscore-logo-dark.png`, rendered from the
  SVG; the interface is always dark). About's PNG reader is shared (`about::png_texture`).

## 2026-12-30 — GitHub's alerts in the update window

- `[!NOTE]`, `[!TIP]`, `[!IMPORTANT]`, `[!WARNING]` and `[!CAUTION]` quotes in the release notes have a
  colored bar, a sign and a title (`updates/notes/alerts.rs`). Older versions show the marker as text.
  Open: a plain quote right after an alert is drawn as part of it (craft-markdown joins them).

## 2026-12-30 — The merge view like the diff, drum kits part by part, an 8 under the clef

- Drum sounds in the diff and the merge: a table per changed kit part, its chain old and new, its
  knobs folded (`diff/detail.rs` `show_kit`). A part a file does not name counts as unset.
- The merge view has the diff's groups and frames. A bar's beats of one track are one row
  (`MergeTab::lead`), and the rows go bar by bar. Left/Right fold a row's details, Ctrl+Left/Right
  take mine or theirs. A header conflict is marked in the ruler only.
- A merge compared a note's stored GP7 pitch, so a song saved once without and once with the
  track's transposition asked about every beat. Beats are compared by how they read
  (`spelling::compare_by_spelling`), a track's written pitch by what it means.
- The merge compares what is stored (it writes a whole file), the diff what it means, so a sound
  only renamed was asked about in its bars. Two tests hold them together, either version as mine:
  no question where the diff shows nothing, for songs saved again as GP7
  (`test_merge_asks_like_the_diff`), and a question for every kind of change, each side taken
  whole gives that side (`test_merge_every_change`). Merging a GP7 file with an older format is not
  a goal: it asks about beats that read the same.
- A track's row in the merge marks and lists only the track's changes, a sign's row its sign.
- The frame of a bar line is measured from what is drawn (`bar_preview.rs` `bar_line_rect`): it hid
  a double bar's second line and cut into the last note. A bar's frame ends past its bar line.
- Values are drawn as what they are (`value_marks.rs`): colors, volume and pan, Guitar Pro's stored
  numbers as bars. Sound boards and knobs of two versions stand side by side, framed green and red
  and drawn smaller to fit (`side_by_side.rs`; laid out at full size, so they take no clicks).
- Guitar Pro's channel strip repeats a track's volume and pan, which a save writes into it: a merge
  compares it without them. Linked media conflicts say what differs, as the diff does.
- Tests take every command and every sound setting through the diff and the merge
  (`test_merge_every_change.rs`, `gscore-sound-state` `merge.rs`): a change is shown, asked about and
  given back whole by the side taken; two people's changes are both kept, in every combination; any
  mixture of answers can be saved. A new command without a merge test fails. They found, now fixed:
  - Not shown in the diff: a changed clef, track symbol, "all voices in full color", marks moved by
    hand, and a guitar switched to the SoundFont.
  - Asked twice: a track's transposition, and a bar's clef.
  - Not asked: two versions with marks moved by hand (both sides' were kept), and a deleted bar whose
    master volume the other side had changed.
  - Mixed answers that could not be saved or lost something: mute from one side with solo from the
    other, drums with an instrument, a change to a sound the merge does not have, a tempo's label
    without its tempo, a transposed track made a drum kit.
  - Lost: a track's line layout when the other side renamed the track.
- The clef has a small 8 below where the notes sound exactly an octave lower than written
  (`TrackView::sounds_an_octave_lower`): guitars and basses, in concert tone too.

## 2026-12-30 — Mixer buses and the master chain in diff and merge

- The merge asks bus by bus and, of the master chain, place by place (`merge.rs` `merge_buses`,
  `merge_chain`), so two people's changes of different buses or places are both kept. It asked
  about all buses, and about the whole master chain, without saying what differed.
- Buses are drawn with level, mute and knobs side by side (`diff/detail.rs` `show_mixer_bus`), the
  master as its board. The text diff names the bus: a changed "Size" could be any bus's.
- The side taken is outlined for buses and drum kits too (`Sides::taken`).

## 2026-12-31 — Note spacing

- Settings › Page layout has a slider for the room between the notes, in seven steps
  (`LayoutOptions::note_spacing`, `gscore-cli render --note-spacing`). Normal has about half as
  much room again as before; the spacing there was is now "dense" (`NoteSpacing::PLAIN`).
- It is the reader's taste, so it is kept in the app's settings like the music font: one for every
  song, track and view, nothing in the song's file, no undo step, nothing in a diff. A first version
  had it among the layout manager's rules, where each view and section could differ.
- On pages, sections with a number of bars per line keep the plain spacing: their lines are filled
  to the page's width anyway. The screen view has no such lines and always follows the slider. The
  wider steps give fast notes the most (`Spacing::with`).
- Diff and merge show their pages with it, too. Previews of single bars keep the plain spacing.
- The Page layout tab has parts of its own: paper and margins, score, header and footer, and what
  is the same for every song (spacing and font).

## 2026-12-31 — Faults from longer random tests; volume and pan after a repeat

- Moving notes to another voice in a pickup bar filled the other voice up to the time signature, so
  the pickup grew and everything after it started later. It is filled as far as the bar lasts.
- Swapping voices struck tied notes again when the voice was not used in the bar before them.
- A hammer-on or pull-off reaches the next beat only. Playback also joined it past notes on other
  strings and played the later note softly, without a pick. In 305 `.gp` files Guitar Pro marks an
  end for 1 of 362 such notes, and for 99 % of those with their note in the next beat.
- Lyrics keep clear of an accent, a tie or a slur under the notes and of the marks above the tab
  ("PH", taps, trills): the room above the tab was fixed.
- Volume and pan follow the sound's rule after a repeat or a jump (`Line::held`): a second ending no
  longer gets the volume of a solo in the first one. The mixer's sliders show the same.
- `test_voice_edits.rs` plays its songs side by side and shortens what it finds: 15,494 moves and
  swaps with `SEEDS=36` are clean. "Fill bars with rests" was fixed on 2026-12-29 already.

## 2026-12-31 — Tempo, volume and pan after a repeat follow one rule

- The latest change played holds until the next one: a repeat brings no earlier value back
  (maintainer's decision). The tempo did so already; the volume and pan, which went back to what the
  bar began with the first time, now do too, with the same code (`Line::held`). A track's sound
  stays the exception: a repeated riff has its own again after a solo in the first ending.
- Grace notes take their length from the tempo that is playing, not from the one written at the bar.

## 2026-12-31 — Grand staff

- Every track has the choice "Single staff" or "Grand staff" beside the notation tiles, as in Guitar
  Pro, in the track panel and the window for a new track (`Command::SetGrandStaff`,
  `edit/grand_staff.rs`). New keyboards and synths start with a grand staff, all others with a
  single one. It is greyed out for drums and where standard notation is off.
- Notes below middle C move to the lower staff; tied, slurred and sliding notes stay together. Back
  on one staff they join the upper notes, in a free voice where the rhythms differ. A bar repeated
  on one of the staves only refuses it. Strings and frets are stored as Guitar Pro stores them.
- The staves a track shows (tab, slashes) are kept meanwhile, so a guitar switched by mistake comes
  back as it was: same strings, frets and voices (`test_grand_staff.rs`, over random songs).
- Each staff of a grand staff shows the kinds chosen for the track (standard notation, tab, slashes),
  as Guitar Pro stores them; it was standard notation alone. A guitar's lower staff has the guitar's
  strings, so its tab keeps the frets; a keyboard's has Guitar Pro's five bass strings.
- The playback cursor on the lower staff glided by the upper staff's rhythm; it has its own now
  (`Sequence::beat_span_at`).
- Barlines and repeat signs run through every row of a grand staff as one line. Its brace is drawn
  (`draw_brace`), as the font's grew as wide as it was tall; the screen view and the diff's bars leave
  room for it. A new track no longer takes over its neighbour's second staff.
- A note below its open string has a negative number in the tab, the ASCII tab and the diff ("-7");
  it was "?". A diff now also sees one such note changed to another.

## 2026-12-31 — One window for new tracks and track properties

- "Track properties" shows the window of a new track, with every field (`track_window.rs`): the
  instrument, the first sound, strings, tuning, capo, staves and written pitch. It opened a small
  window with a part of them before. The other sounds stay in the track panel.
- Another instrument brings what it does not share with the one before. Its strings come with
  `Command::SetTrackTuning` (`edit/new_strings.rs`): the notes keep their pitch and are fingered
  anew; one below the strings has a negative number. Strings changed by hand keep the frets, as in
  the tuning window.
- What the song does not take (notes on strings that would go) disables OK, which says why.
- "Edit track…" is gone from the menus: it only showed the track panel.

## 2026-12-31 — No design mode handles in a multi-bar rest

A multi-bar rest has a fixed width, so the handles of its bars did nothing. They are no longer
shown (`MeasurePlace::in_rest_run`), and the alignment guide does not snap to its bars.

## 2026-12-31 — Notes entered on standard notation

- The cursor is on the tab or on the standard notation, whichever staff was clicked
  (`gscore-edit/src/staff_line.rs`). On standard notation it stands on a line or space, `Enter`
  writes that note and Up and Down move it within the key (`Command::MoveNote`, with its effects and
  ties); Ctrl+Alt+Up and Down move the cursor alone. String and fret come from the fingering.
- Step entry: the note under the pointer snaps to the lines, and a click writes it. On the tab it is
  the last fret; dragging up or down chooses another (`ghost::FretDrag`). A beat with notes gets one
  more; a click on a note takes it out. The cursor stays on the clicked beat: only notes from the
  keyboard or MIDI move it on (maintainer's decision). A drag selects nothing while the mode is on,
  and Escape gives the held note up without leaving it.
- `TrackView::written_step` and `pitch_on_step` say which line a note is on and back, tested over
  every key, line and a transposing instrument.
- Fixed: B sharp and C flat were drawn an octave off in the keys that have them (C sharp, G flat and
  C flat major).

## 2026-12-31 — The palette starts with the score's modes; pictures by a task

- The edit palette's first section is "Score": step entry, design mode, and views and layouts. They
  stood among the tiles that write something ("Note input", "Staff"). Multi-voice editing stays with
  the voices.
- Step entry and design mode are never on together: each gives a click on the score its meaning.
- `cargo xtask pictures` takes the 24 pictures of the README and the manual (the `pictures` example
  of `gscore-app`). It makes its songs and a recording itself and finds windows, panels and controls
  by name. Only a picture that looks different is written; `--check` lists those.

## 2026-12-31 — Tuning of a grand staff; the title in the practice view

- The tuning window and Track properties changed the first staff only: a guitar's lower tab kept the
  old strings. A lower staff with the same strings now follows, in every tuning command
  (`Song::tune_staves`); one with strings of its own, as a keyboard's, keeps them. Strings that the
  lower staff has notes on cannot be taken away. A merge does the same (`Shared` in
  `merge/tracks.rs`): one side's new grand staff takes the other side's tuning.
- On a phone the track's chip covered the title. The page starts lower where it would
  (`room_under_chip`).
- The README's pictures of the practice view are in a phone's frame, without the desktop's title bar.

## 2026-12-31 — Small things in the settings and the track window

- The parts of the settings' Page layout and Audio I/O tabs (`style::sub_tabs`) and the tuner's two
  modes look like buttons.
- The number of strings and the octave have a frame with their steps in it (`icons::step_field`).
- The click volume and the note spacing have the grid's slider (`mixer::volume_slider`).

## 2026-12-31 — Faster tests

- Test builds optimize the libraries (`opt-level = 2`) and, lightly, the crates below the app
  (`Cargo.toml`, `profile.dev`). The checks for overflow and the debug assertions stay on.
- Tests that open Audio I/O or picture a scrolled list wait until the app rests
  (`common::settle`): a fixed number of steps was too few on a fast or a busy machine.

## 2026-12-31 — Instrument symbols and toolbar

- 145 symbols: one for each of the 128 General MIDI programs, the nine drum kits, the instruments
  that share a program (7-string guitar, ukulele, ...) and two general ones. The IDs in the GP7
  property are stable; the earlier ones still read. The outlines are in `instrument/outlines/`.
- Variants of an instrument reuse its artwork with a mark (`Part::Placed`); `Part::Gap` separates
  overlapping shapes.
- A track without a chosen symbol gets one by its program, percussion bank and string count.
- New Track and Track properties offer every MIDI sound, with percussion, world instruments, synth
  sounds and effects in groups at the end. The symbol picker has the same groups. Both open at the
  track's own instrument.
- Redrew the playback and note tool buttons. The transposition controls share their height.

## 2026-12-31 — Instruments without strings

- New tracks and Track properties say which instrument a track is (`set_track_instrument`,
  `instrument/gp_type.rs`: Guitar Pro 7's type for each symbol). A new piano or trumpet was a string
  instrument before, and an electric guitar in the saved file.
- Strings, tuning and capo are greyed out for them, tablature until the track exists. Guitar Pro
  stores the tablature switch for every track.
- MIDI and MusicXML imports give each track its instrument's type instead of a voice's.
- `UseOneChannelPerString` is written for guitars and basses alone, as Guitar Pro does.
- A merge takes an instrument's type and name from the same side.
- A new instrument's clef is written in every bar: from bar 2 a bassoon or viola fell back to treble.
- Alto and tenor clef were swapped when reading and writing Guitar Pro files (`C3` is the alto clef).
- Lyrics are below the staff, above it or hidden (`PageSetup::lyrics`), as Guitar Pro's stylesheet
  says (`hideLyrics`, `drawLyricsUpside`). Its files have each switch under `System/` and `Staff/`:
  either one counts, and a change writes both. To check in Guitar Pro 7.
- Lyrics stay on a track's first staff: Guitar Pro's manual says other staves cannot show any.
- Fingers without strings are 1 to 5 from the thumb (`Finger::sign_on`), in MusicXML too.

## 2026-12-31 — The grid's icons on one line

- The grid's icons are outlines like the toolbar's, 14 pixels tall in a 16 pixel box; a test checks
  each. The sound switches' "A" is an icon in a button of the usual size.
- `vector_icon::paint` puts every icon on whole pixels, so none is blurred or half a pixel off.
- Below 20 pixels the pedal is drawn without its meter and screws.
- The sound wave and the video sign are 20 pixels wide and as tall as the others.
- A hairline divides the bar numbers from the section names.

## 2027-01-01 — Track changes while the song plays

- Adding, removing, copying or moving a track stopped playback as if another song was opened. The
  bars stay the same, so it is held (`Playback::hold`) until the sounds kept by track number are
  handed over, and goes on at its place (`Playback::play_on`), playing or paused.
- How often a repeat is played ("x3") is bold and larger than the bar numbers; so are the numbers of
  the endings, a little.

## 2027-01-01 — The practice view's start and drawer in cards

- The start is made of cards of rows (`practice/rows.rs`), as a phone's lists look: the logo, the
  song that is open, the ways to open another, the recent songs. The ways to open come first.
- The drawer keeps tiles for what is switched while playing (loop, speed, trainer, count-in, click,
  return on Stop, mute, solo, video); everything else is a named row in the cards under them.
- The cards scroll: the drawer leaves 40 % of a phone's screen to the score, and fits a phone held
  sideways.
- What is heard is one choice: Score, Audio (the recording), YouTube, those the song has. Before, a
  song with only a recording had no way back to the score, and with both, "Score" left the
  recording playing.
- The mixer is a page of the drawer on every screen (F3 opens it); the strips of the full
  interface are not shown in the practice view any more.
- Play, the bar buttons, the drawer's button and the track's chip have the tiles' round corners.
- The practice view has a note spacing of its own (`practice_note_spacing`), as it has a zoom:
  until one is chosen, Dense on a phone (two bars a line instead of one), Normal on larger screens.

## 2027-01-01 — The practice drawer's pages in cards

- Every page behind the drawer's rows has the drawer's look: its controls in cards, choices (the
  sound's source, Listen or Play a tone, the click's sound) as one segmented tile, buttons a
  finger's height, and what leads on ("Sound chain of …", "All settings…") as a row with an arrow.
- A page the screen is too low for (a phone held sideways) scrolls, so its way back stays visible.
- Songs shows the start from its top each time: it came back scrolled to where the last song was
  chosen, with the way back to the open song out of sight.

## 2027-01-01 — CI green again, Rust 1.101.0

- Clippy warnings in code no change of the day had touched failed CI (`-D warnings`): only the
  changed crate had been linted before the merge. The whole workspace is linted before a merge now.
- Rust is pinned to 1.101.0, the latest stable, here and in the workflows.
- A settings test clicked a list while the search for audio devices could still move it.

## 2027-01-01 — Sections in the grid: a click goes there

- A click on a section in the song grid's ruler puts the cursor on its first bar (playback goes on
  from there); a double click selects its bars in every track, a triple click the whole song, as
  clicks do in the score. Shift-click and dragging are as before.
- The Song tab's section list answers clicks the same way, and marks the section the cursor is in
  while nothing is selected.
- The ruler and the section list have the bars' right-click menu (cut, copy, paste, the bar's
  entries), for every track; a section right-clicked is selected first.
- A section's start line goes up through the bar numbers.
- Dragged bars (a section by its name, or the selected bars) hang on the mouse half transparent,
  over every track (`grid/carry.rs`): their old place is faded, and the section they would trade
  places with, or the line where they go in, is marked. Escape puts them back: before, it counted
  as letting them go there. Sections dragged in the Song tab's list look and behave the same.

## 2027-01-01 — The browser check on a busy machine

- CI's browser check failed once with "the tuner started no tone". The check before it changes the
  page's pixel ratio for a moment; an app frame drawn then has its buttons elsewhere, and the click
  that opens the tuner missed. Found by slowing the browser down (3 of 9 runs failed, none of 21
  after the fix).
- After each click or key the check waits until the page drew some frames, not only a fixed time,
  and a click takes no time on the page's clock: pressed longer than 0.8 s, it is not a click.
- A failure of the tuner check leaves a picture (`smoke-tuner-failed.png`).

## 2027-01-01 — Octave signs, clefs that hold, fermata window

- Octave signs (8va, 8vb, 15ma, 15mb) are one line with a hook over all their beats, over the
  barlines of a system too, and the standard notation is written lower or higher under them, as
  in Guitar Pro. Tablature and sound stay. A measure number stands over the line. Entering notes there follows the written place.
- A clef holds until the next clef change; with several bars selected it changes exactly those.
  It changed a single bar before. The clef window shows each clef on a small staff.
- The fermata window opens with the beat's fermata chosen, or a medium one, and has the Remove
  button of the trill and tremolo windows.
- Signs in the choice rows of these windows are centered by what is drawn and fit their boxes.
- Signs the player must read while playing are larger: beat texts and "Free time" 1.3, P.M. and
  let ring 1.2, sound names 1.2, bend and whammy amounts, PH and P.S. 1.15, H, P and sl. 1.1.
  Marks are kept apart by the font's own text widths, no longer by an estimate.
- Voices are told apart only where one after the first has notes: rests left by deleted notes
  gave the cursor its voice color. A second click on a voice with only rests goes to the first
  of them, and Delete removes it.
- A right click on a voice's button clears it or every voice (`clear_voices`; also in the score's
  Voices menu and the command palette): the notes merge into voice 1 as with a move, in the
  selected bars or the whole track, and rests disappear. Where a bar is in the way nothing
  changes and the message names every such bar. A rest with a text or a chord is no rhythm of
  its own any more when notes are moved: what is written at it stays.
- Harmonics: on the tab the fret of a pinch or semi-harmonic stands in a triangle and that of
  every other one in a diamond. A natural one is touched at that fret; for an artificial or
  tapped one it is the fretted note, and the label above names the fret touched ("T.H. 17")
  instead of `5 <17>`.
  Frames on neighbouring strings join into one outline; beside a plain number they are flatter.
  On the notation staff a natural harmonic is a diamond where it sounds, a pinched one a
  triangle on the fretted note (both filled from a quarter on), and an artificial or
  tapped one the fretted note with an open diamond at the touch point, no longer the pitch
  heard. A.H., T.H., P.H. and S.H. tell them apart, and each has its string number in a
  circle, which is larger for every note; a chord's stand in one stack, the highest string on
  top. Dynamics clear circled string numbers that hang under a beam.
- With the cursor alone, a note effect goes on the note under it and no longer on its whole
  chord, so a plain bass note can sit under a harmonic. A selected beat, or a cursor on a
  string the chord does not use, still means every note.
- Playback that begins inside a note strikes it there: from the cursor, after a click while it
  plays, behind a count-in, and in every pass of a loop. Meant are notes whose written length,
  ties included, reaches over the place (`PlayedNote::written_end`, `Held`); what only rings on
  from before, by let ring or the sustain pedal, stays silent, also when playback is paused and
  goes on. Drum hits and notes with less than a thirty-second left are not struck. On the
  SoundFont and a MIDI port a moving note's borrowed channel is set up first, which a jump used
  to skip.
- A recovery folder's lock is given up explicitly. Closing its file was not enough while another
  program was being started (a plugin's process): that one inherited the lock for an instant, and
  recovery said the folder was in use by another window.
- The song switches the player's own MIDI device (an amp, a modeller, a pedalboard): every sound
  of a track has a list of MIDI messages, and a change can be "MIDI only"
  (`set_midi_point`). The port is chosen in the settings, each message has its channel; what is in force at a place is
  sent before playback begins there, and a loop that starts over sends only what differs
  (`gscore-play/src/device.rs`).
- Two lights in the status bar, MIDI in and MIDI out, blink with every message while an input,
  the device or a MIDI out track is in use (`MidiSent`, `MidiIn::received`).
- The random tests found two older faults. Merging dropped a change back to a track's first
  sound at the start of a later bar, as a bar read from a GP7 file does not say which it is.
  And a note's slides were kept in the order they were added, a saved song's in the file's
  order, so the two were not the same.

## 2027-01-02 — Let ring throughout

Found in 87 files saved by Guitar Pro 8.

- A track can let every note ring without a mark (`LetRingThroughout`, GP5's track flag, which
  was read and never used): played, saved, in Track properties, `set_track_let_ring`. Palm muted,
  staccato and dead notes stay short. `AutoBrush` goes from GP5 to GP7 and back too.
- A key's `TransposeAs` (sharps or flats once transposed) is kept in a save while the key stays.
- A song opened with its recording and sync points played without it until a mute was toggled: what
  is heard was worked out while the recording was still being read, and again only when the song
  changed. It is now once the recording is there (`recording_decoded`).
- Guitar Pro 8's solo and mute of the audio track are read when such a file is opened.
- The track panel's tuning button shows the notes of a tuning without a common name, lowest string
  first; it said "none".
- Chord diagrams up the neck were empty: Guitar Pro counts a diagram's frets from its base fret (395
  of 396 notes under such diagrams agree), we read and wrote them from the nut. Files written by
  GuitarScore before are told by their missing `barsStates`. `ShowDiagram` and `ShowName` are read,
  written and can be switched in the chord window; a chord without its diagram is its name.
- The style sheet's `System/drawChordInScore` is read and written: off, as in most songs Guitar Pro
  writes, the chords over the beats are their names alone. In the page layout, `set_page_setup
  diagrams=` and the command palette.
- Diagrams over beats close together take the room they need, the first fret's number included.
- The crosses and circles over a diagram stand clear of its nut, and the first fret's number close to its own grid.

## 2027-01-02 — Old files: ties over a gap, words on their track

Found by taking 48,703 GP3-5 files through the whole app (`gscore-cli/tests/test_song_folder.rs`).
None made it panic.

- GP3-5 files tie a note to one further back, over beats without its string. It was struck a second
  time. Guitar Pro 7 puts a tied note on every beat in between, over a rest within a bar too; the
  reader does the same now (`held_ties.rs`). A tie over a rest and a bar line stays as it was: no
  save of Guitar Pro's shows what it does there.
- The lyrics of GP4 and GP5 files were on the track after theirs: the file counts tracks from 1.
- Saving called these a defect, and no longer does: a section without a name, spaces around lyrics
  and a tempo's label, notes hidden in a rest, a dynamic outside ppp to fff, two tempos at one
  place. Grace notes of different speeds in a chord are named as a limit of the format.
- Saving as GP3-5 wrote every tempo change on the first track, on a beat far away when that track
  rested. Each now goes on the beat of any track nearest its place, two at one place on two tracks;
  a gradual change that starts from a new tempo keeps that tempo.
- Two more defects a save named and that were none: notes of a kind no one knows are plain notes (as
  alphaTab reads them), and neither a note written above MIDI's highest nor a drum in C sharp major
  has an accidental of its own.

## 2027-01-02 — Zoom at the pointer, one window

- A pinch or Ctrl+wheel over the page kept the scroll offset, so what was looked at went away. What is
  under the pointer stays there now (`page_zoom.rs`); in the vertical screen view, where the lines
  break anew, the bar there stays at its height.
- A second start opened a second window. It hands its file to the open one now (`single_window.rs`):
  the window listens on the loopback address and keeps port and secret in a private file in the
  settings folder, one per screen. Comparisons and merges from the command line have their own window
  (Subversion and Git wait for it), as do another build and `--new-window`.

## 2027-01-02 — The recording in the file

- **File › Sync Audio… › Save the Audio in the File** (per song, off by default, also in the command
  palette): Save puts the linked recording into the `.gp` file as its Guitar Pro 8 backing track,
  with our sync points (`media_gp8::to_embed`, `tasks/save.rs`, `gscore-gp`'s `backing_track.rs`).
  This reverses the decision of 2026-12-04, as an option. The link stays; the copy plays where the
  linked file is missing, and a save there keeps it.
- What Guitar Pro 8 does: in the 44 recordings of its own example songs the stored file has the
  format of the original (34 Ogg, 7 MP3, 3 M4A; the Ogg ones about 150 kbit/s). So those are stored
  as they are; WAV, AIFF and FLAC become Ogg at 192 kbit/s (not in the browser, which has no
  encoder). What Guitar Pro does with a WAV is not known. A recording over 48 MB is left out, and
  the save says so.
- Only the recording's file name is written, no folders. A share link holds neither the audio nor
  its name, also of a Guitar Pro 8 file.
- Unlinking a recording takes it out of the file with the next save; a Guitar Pro 8 file's own came
  back when the song was opened again.
- The sync strip shows the tempo from a marker to the next beside its flag, where it changes and
  there is room (as Guitar Pro 8 does when zoomed in).

## 2027-01-02 — Effects on the recording

- The Audio row and its mixer strip have a stomp box: the recording's own sound chain, in the same
  window as the Master's (`MixChain`), with every block and plugin but the Send. It is kept with the
  recording's other settings in the song's media state, so undo, unlinking, diffs and merges cover it;
  a share link leaves it out, and Guitar Pro does not know it.
- The synthesizer runs it after the transposition and before the recording's volume
  (`recording_voice.rs`, in the browser too). The voice reads ahead by what the effects hold back, so a
  plugin or pitch block does not put the recording behind the score; an echo sounds on after a stop.
- A block that does not work in a chain (a Send on the recording, the master or a drum part, a second
  Send) is listed greyed out with the reason; so is the wah's **Signs** mode off a track's own chain.
- The sync strip has a button for saving the audio in the file. Its tip (and the menu entry's) says how
  much the audio adds: pointing at it makes the recording ready in the background, as the save does, and
  the save uses that. An estimate would not do: at the same setting, music takes 1.3 to 2.4 MB a minute.

## 2027-01-02 — The video's picture in the corner, more recent songs

- Linux: closing a song with a video, with another such song behind it, showed the old picture in the
  window's upper left corner for a frame. The web view was made visible again before it had a place,
  and WebKit draws its last picture at full size even in a view without one. A removed video stays
  parked outside the window now, and the view is clipped to its rectangle (`gscore-gtk/src/video.rs`;
  reproduced and checked frame by frame in a headless mutter).
- 200 recent songs are kept (20 before). **File › Open Recent** lists the newest 20 and the pinned ones;
  the start page and the command palette search them all.

## 2027-01-02 — Every test that draws holds the GPU lock

- CI's `test_practice` died with SIGSEGV, no test failing: its snapshot tests never took the lock that
  keeps the runner's software Vulkan to one device (see 2026-11-14 and 2026-11-18), nor did 33
  others. All do now, and `tests/test_gpu_lock.rs` reads the sources and names a test that draws
  without it.
