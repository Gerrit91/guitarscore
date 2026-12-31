# Guitar Pro reader/writer: origin and changes

GuitarScore reads and writes Guitar Pro files with code derived from the
[`guitarpro`](https://github.com/slundi/guitarpro) crate by **slundi**, MIT licensed.
Thank you!

- **Upstream commit:** `b62be7c5e4bedb0c6eb283ac40aa8371adab5c2a` (version 0.4.4)
- **License:** MIT; the notice is kept next to the code as
  `crates/gscore-gp/LICENSE-guitarpro`, and listed in `THIRD_PARTY.md`.

## Where the code lives

The `gscore-gp` crate (lowest layer):

| Module | Contents |
|---|---|
| `src/model/` | `Song`, `Track`, `Measure`, `Beat`, `Note`, effects, enums, `MidiChannel`: structs, enums, defaults, small helpers (public) |
| `src/io/` | GP3/GP4/GP5 binary codec (`Song*Ops` traits), GPIF XML import/export, GPX (BCFZ/BCFS) and GP7 (zip) containers, byte primitives, `GpError` (private; entry points are `Song::read_*` and `Song::write*`) |

Only `gscore-model` (which wraps `Song`) and `gscore-io` (format detection, size limits,
`catch_unwind`) may depend on it (`cargo xtask layers`).

Not taken over: upstream's CLI, web server, benches, test files, and the library modules
GuitarScore does not use (`analysis`, `convert`, the optimized/MusicXML/MNX/MuseScore
models; about 21k of 32k lines).

## Changes by GuitarScore

- 2026-12-16 (M29): derived `PartialEq` on the model structs/enums (display/logic neutral)
  so the three-way merge can compare track, bar, beat and header values; no reader or
  writer behaviour changed.

## History

1. 2026-11-01: vendored unchanged as `vendor/guitarpro` to fix the GP7 tuning bug.
2. 2026-11-01: fixes and additions below (changes 1-13).
3. 2026-11-01: unused modules removed; briefly split into `gscore-model/src/gp` (data) and
   `gscore-io/src/gp` (reading/writing), then, by maintainer decision, kept together as the
   crate `gscore-gp` (data in `src/model`, reading/writing in `src/io`). Moved to Rust
   edition 2024 with the workspace. The crate is still exempt from the workspace's no-panic
   lints (crate-level `allow`); see `docs/gaps.md`.

## Changes to upstream

Listed in order; paths refer to upstream's layout (`src/io/...`, `src/model/legacy/...`).
Code comments mark changed spots with "GuitarScore". Each fix could be offered upstream
(the maintainer handles any contact with upstream).

1. `src/lib.rs`: removed `mod tests;` and `mod test_audit;` (files not vendored).
2. `src/io/gpif_import.rs`, GP6/GP7 track import: reset `track.strings` before reading the
   tuning. `..Default::default()` filled it with E-standard 6-string tuning, so the
   "no tuning yet" checks never fired and every GP7 track came out in E standard.
3. `src/io/gpif_import.rs`, `extract_tuning`: reverse the pitch list. GPIF lists pitches
   from the lowest string up; the legacy model's string 1 is the highest.
4. `src/io/gpif_export.rs`: write the pitch list lowest string first (mirror of 3).
5. `src/model/legacy/track.rs`: new field `Track::has_tuning` (default `true`). Set to
   `false` by the GPIF importer when the file has no tuning (GP7 vocal/piano tracks); the
   placeholder E-standard strings stay because code indexes `strings`. The GPIF exporter
   writes a `Tuning` property only when `has_tuning` is true.
   `src/convert/legacy/mod.rs` sets it to `true` (unchanged behaviour).
6. `src/io/gpif.rs`, `src/io/gpif_import.rs`, `src/model/legacy/track.rs`: read the GP7
   `<InstrumentSet>` (type and name) into new fields `Track::instrument_type` and
   `Track::instrument_name`; tracks of type `drumKit` are marked `percussion_track`.
   Not written back by the exporter yet. `src/convert/legacy/mod.rs` sets both to `None`.
7. `src/io/gpif.rs`, `src/io/gpif_import.rs`, `src/model/legacy/track.rs`: read the
   tuning `<Label>` into new field `Track::tuning_label` (non-empty only). Not written back
   yet. `src/convert/legacy/mod.rs` sets it to `None`.
8. `src/io/gpif_import.rs`, `src/io/gpif_export.rs`: score metadata uses the same fields as
   the GP3-5 reader: `Tabber` <-> `writer` (was: import wrote the composer into `writer`
   and the tabber into `transcriber`; export read `transcriber`), `Instructions` <->
   `instructions` (was `comments`). `WordsAndMusic` (new `Score::words_and_music`) fills
   empty `words`/`author`.
9. `src/io/gpif_import.rs` (`flip_note_strings`), `src/io/gpif_export.rs`: note string
   numbers are converted between GPIF order (string 1 = lowest) and the legacy order
   (string 1 = highest) on import and export. Upstream stored GPIF order unchanged, which
   only matched its equally reversed tunings (change 3). Notes outside the track's strings
   stay unchanged.
10. `src/io/gpif_import.rs`: regression tests `tuning_tests` for 2–9.
11. `src/io/gpx.rs`: memory limits for untrusted input (`MAX_UNPACKED_BYTES`, 128 MiB):
    bounded reads of `score.gpif` and embedded audio from GP7 zips (zip bombs); BCFZ
    rejects declared sizes above the limit (was: reserved up to 2 GB); BCFS clamps file
    sizes (a negative size became a huge `usize`). Failed allocations abort the process,
    which `catch_unwind` cannot contain. `read_gpx` also accepts uncompressed BCFS.
    Tests in `limit_tests`.
12. `src/io/gpx.rs` (`read_le_i32`) and `src/model/legacy/headers/io.rs` (directions):
    index panics on truncated GPX containers and out-of-range GP5 direction measure numbers,
    found by the truncation/mutation test in `crates/gscore-io/tests/test_testdata.rs`.
13. Removed the modules GuitarScore does not use (about 21k lines): `analysis/`,
    `convert/`, `model/{optimized,musicxml,mnx,mscz}/`, `io/mscz/`, and their re-exports in
    `lib.rs`. (Change 5's edit to `convert/legacy/mod.rs` went with them.)
14. GP3-5 writer (`src/io/lyric.rs`, `src/io/song.rs`, `src/io/rse.rs`): always writes the 5
    lyric lines (indexing panicked for songs read from GP6/GP7); generates the 64-entry
    MIDI channel table when a song has none (one channel per track, drums on channel 10;
    panicked or produced an unreadable file before); writes exactly 11 master and 4 track
    equalizer values, as the reader expects (a default song held 10 and shifted the rest
    of the file).
15. GPIF writer (`src/io/gpif_export.rs`): voices holding only placeholder beats are
    written as empty and placeholder beats are skipped (GP5 -> GP6/GP7 used to turn them
    into real beats); writes `<InstrumentSet>` (name, type; drum tracks without a type as
    `drumKit`) and the tuning `<Label>`.
16. `src/io/gpx.rs` (`pack_bcfs`): refuses files whose block index table does not fit into
    the directory sector (about 4 MB) instead of overwriting the file data with it.

17. `src/io/gpif_import.rs` (`convert_note`): a hammer-on/pull-off is kept only on the
    origin (`HopoOrigin`); `HopoDestination` is ignored. The legacy model has one `hammer`
    flag that means "origin", as GP3-5 store it, so GP7/GPX and GP5 now agree. Regression
    test `effect_tests::hammer_is_kept_on_the_origin_only`.
18. `src/io/gpif.rs`, `src/io/gpif_import.rs`: read the whammy bar, which used to be
    dropped (`ornaments` measure 9). GP7 stores `<Whammy originValue=...
    destinationValue=...>`, GP6 stores the `WhammyBarOriginValue` /
    `WhammyBarDestinationValue` beat properties (on every beat, 0 = none); both become
    `BeatEffects::tremolo_bar`. Tests in `effect_tests`.
19. `src/io/gpif_import.rs` (`convert_note`): the harmonic fret is applied after all note
    properties are read, because Guitar Pro writes `HarmonicFret` before `HarmonicType`
    and the fret used to be dropped. Test
    `effect_tests::harmonic_fret_is_read_before_the_harmonic_type`.
20. Whammy bar (`src/io/gpif.rs`, `src/io/gpif_import.rs`, `src/io/gpif_export.rs`): the
    reader keeps GP7's `middleValue` and offsets (and GP6's `WhammyBarMiddleValue`) as a
    three-point shape (`build_whammy_effect`), and the writer writes `<Whammy>` with origin,
    middle, destination and offsets instead of the legacy `<Tremolo>` destination only.
    Dips (down and back up) used to vanish on save (54 beats in 10 maintainer files). Whether
    Guitar Pro accepts the written element is not verified. Test
    `effect_tests::whammy_dip_survives_writing`.
21. Note bends (`src/io/gpif_import.rs`, `src/io/gpif_export.rs`): the reader keeps
    `BendMiddleValue` and the offsets as a three-point shape (`build_note_bend`, sharing
    `shape_points` with the whammy bar) and derives the kind from it (bend, release,
    bend-and-release, prebend); bend-and-release (origin = destination) was read as no bend
    at all. The writer writes origin, middle (furthest point) and destination with offsets;
    it used `points[2]` and skipped bends with fewer than three points. Test
    `effect_tests::bend_and_release_survives_reading_and_writing`.
22. `src/io/gpif_export.rs` is held to the workspace's no-panic lints: `write_gpif_xml`
    returns `GpResult`; ids and bar numbers are computed with checked arithmetic; a track
    with fewer measures than the song is an error instead of an index panic; simile marks are
    stored instead of parsed back out of a string (which could panic) and are XML-escaped.

23. Mix table tempo (`src/model/mix_table.rs`, `src/io/mix_table.rs`): `MixTableItem::value`
    is a `u16` instead of a `u8`. The GP3-5 reader clamped tempo changes to 255 BPM, so
    faster tempos were lost on reading and saving. Regression test
    `tempo_changes_above_255_bpm_survive_gp5`.
24. Repeat counts in GPIF (`src/io/gpif_import.rs`, `src/io/gpif_export.rs`): GPIF's
    `count` is the number of plays (2 for a plain repeat), while the model, like GP3-5 after
    reading, stores the number of repeats. Both directions passed the number through, so GP7
    repeats played once too often and converting between GP5 and GP7 shifted the count.
    Regression test `repeat_counts_convert_between_repeats_and_plays`.
25. GP7 MIDI program (`src/io/gpif.rs`, `src/io/gpif_import.rs`): GP7 names a track's
    program in `<Sounds><Sound><MIDI><Program>`, not in `<GeneralMidi>` as GP6 does; the
    reader now falls back to the first sound's program. Before, every GP7 track got the
    default instrument. Covered by `gscore-play`'s comparison with Guitar Pro's MIDI export
    (`notes_and_programs_match_guitar_pros_midi_export`).
26. Note vibrato (`src/model/note.rs`, `src/io/gpif_import.rs`, `src/io/gpif_export.rs`):
    GP6/GP7 name the kind (`<Vibrato>Slight</Vibrato>` or `Wide`). The model used to keep a
    single `vibrato: bool`, so saving turned a wide vibrato into a slight one. It now carries
    `wide_vibrato`; the reader sets it from the tag and the writer writes the tag back.
    GP3-5 have no distinct flag, so a wide vibrato saved to GP5 becomes slight. Test
    `effect_tests::wide_vibrato_survives_reading_and_writing`.
27. Beat-level legato (`src/model/beat.rs`, `src/io/gpif.rs`, `src/io/gpif_import.rs`,
    `src/io/gpif_export.rs`): GP6/GP7 write `<Legato origin="true" destination="false" />`
    over a run of beats. The tag used to be ignored, so the slur vanished on save; it is now
    `BeatEffects::legato` and is read and written back. This is not a hammer-on or a slide
    (those stay note effects). Test `effect_tests::beat_legato_survives_reading_and_writing`.
28. Beat vibrato (`src/model/beat.rs`, `src/io/gpif.rs`, `src/io/gpif_import.rs`,
    `src/io/gpif_export.rs`): GP6/GP7 store a beat's own vibrato as the
    `VibratoWTremBar` beat property with a `<Strength>Slight</Strength>` or `Wide`. The
    property used to be ignored, so the wavy lines over notes 11 and 13 in `ornaments`
    disappeared. `BeatEffects::vibrato`/`wide_vibrato` now carry it, and the writer emits
    the property again. This is separate from a note's own `<Vibrato>` tag. Test
    `effect_tests::beat_vibrato_survives_reading_and_writing`.
29. Workspace standards for the whole crate (2026-11-02): the crate-level `allow` of every
    lint is gone. All code passes the workspace's no-panic lints (no `unwrap`, `expect`,
    `panic`, indexing or slicing) plus `arithmetic_side_effects` and the lossy-cast lints
    (`cast_possible_truncation`, `cast_possible_wrap`, `cast_sign_loss`); deliberate
    truncations go through named helpers in `io/primitive` (`low_i8`, `low_u8`, `low_i16`,
    `low_u16`, `byte_as_i8`, ...), so the bytes read and written are unchanged. Every file is
    under 400 lines: `gpif_import`, `gpif_export`, `gpif`, `gpx`, `headers`, `mix_table` and
    `primitive` became directories. Crashes found and fixed on the way, each with a test
    that panicked before (`io/crash_tests.rs`, `model::chord`, `io::gpx`):
    - GP3-5 writing: a track name over 40 bytes or a chord name over 22 bytes underflowed
      the padding (and non-ASCII names were padded by their UTF-8 length, shifting the
      file); names are now cut to their field (`write_fixed_string`).
    - GP5 writing: a repeat count of 127 overflowed (GP5 counts plays); a note on string 8
      (8-string guitars from GP7) overflowed the string-flag shift and is now refused with
      an error; a page-setup copyright without a line break was indexed past its end.
    - `Note::real_value` indexed past the tuning for a string the track lacks.
    - `PitchClass` display indexed the note tables with 12 (B#) or -1 (Cb).
    - BCFS: a negative or huge block number overflowed while computing the offset.
    The library no longer prints (`println!` in the clipboard reader, `eprintln!` warnings
    in the GPIF importer). GPIF fields that are parsed but not used yet are kept and marked
    `expect(dead_code)`. Mix-table values above 127 are clamped when writing GP3-5 (the
    low byte was written before). `gscore-io` still calls the crate behind
    `catch_unwind`, as a second line of defense.
30. Capo (`src/io/gpif_import/helpers.rs`, `src/io/gpif_import/mod.rs`,
    `src/io/gpif_export/mod.rs`, 2026-11-02): GP6 stores the capo as a `CapoFret` property
    on the track and GP7 on its staff; the importer ignored both, so every GP6/GP7 track
    came in without its capo, and the writer did not write it either. Both are read now
    (track first, then staff, clamped to 0-127) and `CapoFret` is written in the track's
    `<Properties>` next to the tuning. GP3-5 already store it as `Track::offset`. Test
    `tuning_tests::capo_fret_is_read_and_written`.
31. Master volume and pan (`src/model/song.rs`, `src/io/gpif/mod.rs`,
    `src/io/gpif_import/mod.rs`, `src/io/gpif_export/mod.rs`, 2026-11-02): GP7 stores
    them as the `I01_VolumeAndPan` master effect (`<MasterTrack><RSE><Master>`, two values
    0.0-1.0); neither the reader nor the writer handled it. New field
    `Song::master_volume_pan`, read and written (only when the song has one). Untouched
    GP7 files store `0.76 0.5`. Tests `display_tests`.
32. Shown staves (`src/io/gpx/part_configuration.rs`, `src/io/gpx/mod.rs`,
    `src/io/gpx/write.rs`, `src/io/song.rs`, 2026-11-02): GP7 keeps per track whether
    standard notation and tablature are shown in the binary `Content/PartConfiguration`
    (layout in the module docs; it matches alphaTab's reader). It is read into
    `TrackSettings::notation`/`tablature` (which GP3-5 already had) and written with every
    `.gp` file; the bytes for a one-track file equal Guitar Pro's. A track showing neither
    keeps its tablature.
33. Measure feel (`src/model/enums.rs`, `src/io/gpif/bars.rs`, `src/io/gpif_import/mod.rs`,
    `src/io/gpif_export/mod.rs`, `src/io/enums.rs`, `src/io/song.rs`, 2026-11-03): GPIF's
    `<MasterBar>` has a `<TripletFeel>` element (`Triplet8th`, `Triplet16th`, `Dotted8th`,
    `Dotted16th`, `Scottish8th`, `Scottish16th`) that was neither read nor written, so a
    GP7/GPX file lost its swing. `TripletFeel` gained the dotted and Scottish feels and
    both directions use the element. GP5 headers know only the triplet feels and GP3/4 only
    a song-wide eighth-note swing (which was also written for a sixteenth feel); other
    feels save as straight and the save check reports it. Test
    `feels_round_trip_through_gpif`.
34. Section titles (`src/io/gpif_import/mod.rs`, 2026-11-03): Guitar Pro writes a section's
    text as a CDATA block on its own lines (`<Text>\n<![CDATA[Chorus]]>\n</Text>`). The
    reader kept those newlines, so every marker title read from a GP6/GP7 file began and
    ended with a line break: the score drew the text below its frame (the first line of the
    galley is empty) and the section dialog showed the line breaks as boxes. Titles are now
    trimmed, an empty text falls back to the section letter, and only a marker with neither
    keeps the `Section` placeholder. Tests in `section_tests`.
35. Default section color (`src/model/headers.rs`, `src/io/gpif_import/mod.rs`,
    2026-11-03): GP6/GP7 files store no marker color, so the reader gave every section
    Guitar Pro's aggressive red (`0xFF0000`). It is now `Marker::DEFAULT_COLOR`, a light
    grey (`0xB0B0B0`) that the editor also offers as "Light grey" in its color palette;
    GP3-5 files keep the color stored in them. `gscore-model`'s `Section::DEFAULT_COLOR`
    uses the same value.

36. Grace-note beats (`src/model/beat.rs`, `src/io/gpif_import/beats.rs`,
    `src/io/gpif_export/beats.rs`, 2026-11-03): GP6/7 mark a whole beat as grace notes with
    `<GraceNotes>BeforeBeat</GraceNotes>` or `OnBeat`. The reader kept the beat as an
    ordinary one, so its (32nd/16th...) length made measures longer than their time
    signature, and the writer guessed "all notes have a grace effect" to write the marker.
    `Beat` now has a `grace` flag, set by the reader and used by the writer; the model,
    layout and playback treat such a beat as taking no time.
37. Grace notes in both forms (`src/model/grace.rs`, `src/io/gpif_import/mod.rs`,
    `src/io/song.rs`, 2026-11-04): GP3-5 attach a grace note to its main note, GP6/GP7
    give it a beat of its own, and each writer only knew its own form (attached grace
    notes were dropped when writing GPIF; grace beats were written to GP3-5 as ordinary
    beats, overfilling the measure). The GPIF reader now folds a grace beat into the next
    beat where nothing is lost (`fold_grace_beats`: plain notes, at most a hammer-on or
    shift slide, a 64th/32nd/16th, a main note on each string), the GPIF writers turn
    attached grace notes back into grace beats (`Song::with_grace_beats`), and the GP3-5
    writer folds grace beats and leaves out those that cannot be folded
    (`Song::with_attached_graces`). The GPIF reader stored every grace length as 1; the
    folded length is the beat's value. Tests in `model/grace.rs`.
38. The track's instrument symbol (`src/model/track.rs`, `src/io/gpif/bars.rs`,
    `src/io/gpif_import/mod.rs`, `src/io/gpif_export/mod.rs`, 2026-11-05): the app lets
    the user choose which instrument symbol a track shows, independent of the played
    sound, so it needs a place in the file. `Track` gains `symbol`, written as the GPIF
    track property `GuitarScoreSymbol` with a `<Text>` value and read back by
    `extract_symbol`. GP3-5 and the legacy formats drop it (their import leaves `None`).
    A round-trip test checks that it survives and that the instrument type is unchanged.
39. Brush and arpeggio speed and timing (`src/model/beat.rs`, `src/io/gpif_import/beats.rs`,
    `src/io/gpif_export/beats.rs`, 2026-11-05): GP3-5 already store a brush stroke's speed
    (`BeatStroke::value`, a note-value denominator), and the model now uses it instead of a
    fixed 32nd. GPIF has only the Brush direction and the `<Arpeggio>` direction, so the
    speed and the "starts/ends on the beat" timing are written as GuitarScore properties:
    `GuitarScoreBrush` and `GuitarScoreArpeggio`, each with `<Duration>` and `<Text>`
    (`on`/`before`). They are read back on import; Guitar Pro ignores the extra properties.
    `BeatStroke` gains `on_beat` (default true) and `BeatEffects` gains `arpeggio_speed` and
    `arpeggio_on_beat`. GP3-5 keep the brush speed but not the timing, and no arpeggio
    speed/timing; the loss is reported by the export comparison (`differences`).
40. Slash notation (`src/io/gpx/part_configuration.rs`, `src/io/gpif_import/helpers.rs`,
    `src/io/gpif_import/mod.rs`, `src/io/gpif_export/mod.rs`, 2026-11-05): bit 2 of a
    track's `PartConfiguration` flags is its slash staff, read into
    `TrackSettings::slash` and written back, with or without notation (Guitar Pro's print of
    `testdata/basic/staff.gp` shows notation, tab and slash for flags `0x07`). A
    `GuitarScoreSlash` track property carries the same switch; the flags win when a file
    has both.
41. Bars per staff (`src/io/gpif_import/mod.rs`, 2026-11-05): a GPIF master bar lists one
    bar per staff, not per track. A track with two staves (a piano's or synth's treble and
    bass) took two places, and every later track read its neighbour's bars (a band song:
    one vocal track showed the next one's). Each track now reads its first staff's bar; a
    missing entry is an empty bar so later bars stay in place. The second staff itself is
    not read yet. Test `a_track_with_two_staves_does_not_shift_the_tracks_after_it`.
42. Lyrics and chord diagrams (`src/model/beat.rs`, `src/io/gpif/bars.rs`,
    `src/io/gpif_import/beats.rs`, `src/io/gpif_export/beats.rs`,
    `src/io/gpif_export/mod.rs`, 2026-11-06): `Beat` gains `lyrics` (GP6/GP7's
    `<Lyrics><Line>..</Line>..</Lyrics>` on a beat, one `<Line>` per lyric line; trailing
    empty lines are dropped) and the GPIF writer now writes it the same way. The importer
    makes the first track with beat lyrics the lyric track. Tests in
    `gpif_import/lyrics_tests.rs`. The writer also
    writes each track's chord diagrams as a `DiagramCollection` property and each beat's
    diagram id as `<Chord>`, which the importer already read; diagrams used to be dropped
    on save. Tests cover both through a GP7 round trip.
43. Guitar Pro's RSE sound survives saving (`src/io/gpif/mod.rs`, `src/io/gpx/mod.rs`,
    `src/model/track.rs`, `src/io/gpif_import/mod.rs`, `src/io/gpif_export/mod.rs`,
    2026-11-07): the reader kept only the MIDI program of a GP7 track's `<Sounds>` and the
    writer dropped the element, so a save from GuitarScore lost the RSE sound its author
    chose (path, soundbank patch, pickups, effect chain). A second, lightweight pass over
    `score.gpif` (`capture_track_raw`) now records each track's `<Sounds>` and
    `<AudioEngineState>` elements verbatim — CDATA, unknown effects and all — and the GPIF
    writer emits them back unchanged. `Track` gains `gpif_sounds` and
    `gpif_audio_engine`; GP3-5/GPX leave them `None`. The model drops both when the
    track's instrument changes (another program, or a drum kit) and does not copy them to
    a new track, so Guitar Pro never plays the old instrument's sound; undo restores them.
    Tests in `gpif_import/sounds_tests.rs`, `gpif/raw_tests` and `gscore-model`
    `edit::tests::another_instrument_drops_the_gp7_sound_and_undo_brings_it_back`.
44. GuitarScore's own per-track sound state (`src/model/track.rs`, 2026-11-07): a track
    gains `sound_state`, an opaque JSON payload the app owns (what plays the track, its
    tone and chain, its sends, ...) for settings the Guitar Pro format has no field for.
    It is never read from or written to a Guitar Pro file; the app stores it in the song's
    notes block. It lives on `Track` so that inserting, deleting, duplicating and moving a
    track — and their undo, which keeps or restores whole `Track`s — carry it along like
    the name or the color. `gscore-model` exposes it through `TrackView::sound_state` and
    `Song::set_track_sound_state`; a new track starts without one. Test:
    `edit::tests::a_tracks_sound_state_follows_insert_delete_duplicate_and_move`.
45. A track's staves after the first (`src/model/track.rs` `Track::staves` and `Staff`,
    `src/io/gpif_import/staves.rs`, `src/io/gpif_export/mod.rs`, 2026-11-13). GPIF lists
    one bar per staff in each master bar; the reader kept only each track's first staff,
    and saving dropped the others (a piano's or synth's bass staff: 426 and 61 notes of
    a band song). Every staff's bars are read now, a further staff with its own
    tuning, tuning name and capo; the writer writes `<Staves>` (one `<Staff>` with capo and
    tuning per staff) and a bar per staff for tracks with more than one, and one-staff
    tracks exactly as before. The first staff stays on the track itself (`measures`,
    `strings`, `offset`), as GP3-5 have one staff only; `Track::all_measures`,
    `measure_lists` and `staves_mut` walk every staff, and the string flip, trill and
    grace passes use them. GP3-5 writers write the first staff only (the save check
    reports the rest). Tests: `gpif_import/staves_tests.rs`.
46. GP6 drum notes (`src/io/gpif_import/gp6_drums.rs`, 2026-11-13): GP6 stores a kit
    element and a variation instead of a fret; they were read as fret 0 (silent). They
    become GP7's articulation number, on the string GP7 gives that kind of drum, checked
    against `multi_staff.gpx` and its GP7 twin. Writing GPX still writes GP7-style drum
    notes (fret and string).
47. Drum staves are written with the `Neutral` clef (`src/io/gpif_export/mod.rs`,
    2026-11-13); they were written as treble (`G2`).

48. Guitar Pro's design-mode layout data (`src/model/xproperty.rs` (new),
    `src/io/gpif/bars.rs`, `src/io/gpif_import/{mod,staves,beats}.rs`,
    `src/io/gpif_export/{mod,beats}.rs`, 2026-11-14): GP7 and later write the layout a
    user sets up in the design mode as opaque `<XProperty>` key/value pairs (numeric ids)
    on `<Bar>` and `<MasterBar>`, and both were dropped on load, so saving from
    GuitarScore silently reset every resized bar. `Measure` and `MeasureHeader` gain
    `x_properties`, the properties the file had, kept verbatim and written back in the
    same order and shape (`Int`, `Double`, `Float`, `Text`); at most
    `MAX_XPROPERTIES` (64) per bar are kept, and a value this code cannot name is skipped.
    GP8 writes the same `<XProperties>` on a `<Beat>` too (beam overrides, and whatever its
    design mode needs); those are kept verbatim as well (`Beat::x_properties`), so a GP8
    file's own layout data survives a save even where this code cannot interpret it.
    The one id the model understands is the bar's width scale (`BAR_SCALE` 1124139520 on
    a bar, `MASTER_BAR_SCALE` 1124073984 on a master bar), read as
    `Measure::display_scale` / `MeasureHeader::display_scale`, clamped to
    `SCALE_RANGE` (0.25 to 4). A beat's design-mode offset has no id this code knows, so
    it is kept in GuitarScore's own `GuitarScoreSpacing` beat property (a `<Float>`, in
    staff spaces, clamped to `SPACING_RANGE`), which Guitar Pro ignores. Tests:
    `gpif_import/design_tests.rs`.
49. GP5 track flags (`src/io/track.rs`, 2026-11-15): the reader took the banjo flag from
    bit 0x02 (12-string) and visibility from 0x04 (banjo), and never read the 12-string
    bit, against its own doc comment and the writer (12-string 0x02, banjo 0x04, visible
    0x08). Every GP5 track came in invisible. Test
    `track::tests::gp5_track_flags_are_read_as_written`.
50. Track visibility in GP7 (`src/io/gpx/layout_configuration.rs` (new), `src/io/gpx/mod.rs`,
    `src/io/gpx/write.rs`, `src/io/song.rs`, `Song::layout_configuration`,
    `Track::layout_second`, 2026-11-15): GP7 keeps the eye of its track list (shown when
    all tracks are shown together) in the binary `Content/LayoutConfiguration`, which was
    dropped on saving. Decoded from two Guitar Pro saves of one song (all shown, six
    hidden): `u32` + two bytes, one byte per track (`ff` shown, `00` hidden) into
    `Track::visible`, a second byte per track of unknown meaning (kept), a `u32` that looks
    like the selected track (kept, reset to 0 if that track is gone). Data of the wrong
    length is ignored. Tests in the module, one on `testdata/basic/multi_staff.gp`.
51. Tie origins (`src/io/gpif_export/ties.rs` (new), `notes.rs`, `beats.rs`, `mod.rs`,
    2026-11-21): the writer marked only the tied note (`<Tie destination="true" />`), not
    the note the tie starts from. Guitar Pro needs both ends, `<Tie origin="true"
    destination="false" />` on the first note and both on a note in the middle of a chain,
    and struck every tied note anew without them (heard in the M22 reference tabs, notes
    tied across bar lines). The model keeps only the destination, so the writer finds the
    origins per staff and voice: the last note on the tied note's string, also across bar
    lines; a rest ends it, grace beats are passed over. Tests in the module. (Its reach: see 71.)
52. The save audit's remaining verbatim data (`src/io/gpif/{mod,bars}.rs`,
    `src/io/gpif_import/{mod,helpers}.rs`, `src/io/gpif_export/{mod,helpers}.rs`,
    `src/model/{song,track,measure}.rs`, `src/io/gpx/mod.rs`, 2026-11-24): a save still
    dropped several things the model does not use. A track's sound changes during the song
    (Guitar Pro's `Sound` automations) are kept on their bar (`Measure::sound_changes`) and
    written as `<Track><Automations>` again, bar 0's too, so editing bars carries them
    along; Guitar Pro's per-track playback settings (`PalmMute`, `AutoAccentuation`,
    `AutoBrush`, `PlayingStyle`, `UseOneChannelPerString`, `IconId`, `ForcedSound`) are
    kept element by element (`Track::gpif_playback`); the song's page header and footer
    templates and its words-and-music credit are kept (`Song::page_header`,
    `page_footer`, `first_page_header`, `first_page_footer`, `words_and_music`); the whole
    master effect chain including its bypass, bypassed automations and automation points
    (`Song::gpif_master_effects`, so a master volume change later in the song survives and
    the bar-0 value follows the model), GP8's `<AudioTracks>` and Guitar Pro's
    `<ScoreViews>` verbatim (`Song::gpif_audio_tracks`, `gpif_score_views`), each track's
    `<SystemsLayout>`/`SystemsDefautLayout` (an empty one included, with the derived layout
    winning once the model's breaks differ, `Track::gpif_systems_layout`), the channel
    strip's `<ByPassedAutomations>`, and the bar-0 tempo automation's `<Text>`
    (`Song::gpif_tempo_text`). `capture_gpif_sections` keeps the two whole GPIF sections
    verbatim. Tests in `gpif_export/repeat_tests.rs` and `gpif/mod.rs`.
53. The save audit's staff block and last small losses (`src/io/gpif/{mod,bars}.rs`,
    `src/io/gpif_import/{mod,notes,staves}.rs`, `src/io/gpif_export/{mod,notes}.rs`,
    `src/model/{track,note,headers,grace}.rs`, `src/io/gpx/mod.rs`, 2026-11-24): Guitar Pro
    7 writes every staff's tuning, capo, fret count, partial capo, tuning name and chord
    and diagram libraries in `<Staves><Staff><Properties>`, and the writer only wrote one
    for a multi-staff track, from the model. Every track is written this way now (the
    track-level properties stay for Guitar Pro 6), the modeled capo, tuning and fret count
    from the model (`Track::fret_count` and the new `Staff::fret_count`), and what the model
    does not have in `StaffKept`: a partial capo, a tuning shown with flats, its instrument,
    label visibility and name, and the whole chord and diagram libraries captured verbatim
    by `capture_staff_libraries` (the diagrams beats use are still numbered in the
    track-level collection; the staff-level library's ids are a Guitar Pro check for the
    maintainer). A note keeps its own `<XProperties>` (`Note::x_properties`, the trill run) and
    the file's own tie origin (`Note::tie_origin`, for ties that cannot be paired up from
    the tied ends alone), two editor-only marks for the notes a tie filled in
    (`Note::tie_filled` and `Note::tie_chain`; neither is written, so a saved tie reads
    back as an ordinary tie), a `Bended` marker of zero movement stays a zero bend the model
    plays and draws as none (`NoteView::bend`), a fermata's `<Length>` is kept (the model's
    fermata list is now `(type, offset, length)`), a tempo automation at a bar's very end is
    kept (`MeasureHeader::end_tempos`), and a grace beat carrying kept data is no longer
    folded into the next note (`fold_grace_beats`), so its `<Variation>` survives. Since
    2026-12-31 the same holds for a lyric syllable, a chord diagram, an octave sign that
    differs from the main note's and a moved column (all were lost on opening). GP3-5
    attach the grace note whatever else its beat carries (it was left out with the beat). A
    grace beat without notes keeps `OnBeat` in `GpifBeatKept::grace_on_beat`. Tests in
    `gpif_export/repeat_tests.rs`.
54. Save fidelity across alphaTab's test files (`src/io/gpif/{mod,bars}.rs`,
    `src/io/gpif_import/{mod,beats,notes,helpers,staves,tempo}.rs`,
    `src/io/gpif_export/{mod,beats,notes}.rs`, `src/io/gpx/{mod,write}.rs`,
    `src/io/beat/read.rs`, `src/io/chord.rs`, `src/io/headers/{mod,write}.rs`,
    `src/io/track.rs`, `src/model/{song,beat,headers,measure,track,grace}.rs`,
    `src/io/audit.rs`, 2026-11-28): every one of alphaTab's 226 GP3-8 test files now opens,
    saves as GP7 and matches its song; the GP7 and GP8 files also match their original
    `score.gpif` element for element. Fixes:
    - **Files that could not open:** an empty `<PrimaryChannel />`/`<SecondaryChannel />`
      (GP8 writes them) failed the whole file (`optional_integer`); a `<Name>` between a
      staff's `<Property>` elements (GP8) was read as a duplicate `Property` field
      (`PropertiesChild` collects the children in order); a fractional note `<String>`
      (`-2.5`) failed the file (`lenient_integer` truncates it). GP3's old-format chords
      read their per-string frets even when the diagram had no base fret, and GP3/4/5 read
      an extra byte before the name; the name is an int-byte-size string, and the frets
      only follow a base fret > 0.
    - **GP5 measure headers:** the alternate-ending mask was read before the marker (where
      GP3/4 keep it) instead of after the beams, shifting every following byte; reading
      and writing follow this order now.
    - **GP3-5 beats:** a rest stored as a note (`NoteType::Rest`, alone or beside real
      notes) is dropped and the beat becomes a rest, and a "normal" beat with no notes
      becomes a rest, so it neither sounds on the way out nor changes kind on a save. A
      whammy whose points do not move is no effect.
    - **Kept and written back:** a bar's octave sign (`<Bar><Ottavia>`, Guitar Pro's
      `clefOttava`, `Measure::clef_ottava`); `<PlaceHolder />`, an unresolved `<Chord>`
      reference, the four stem-direction elements and `<Timer>` on a beat
      (`GpifBeatKept`); GP7's `<MIDISettings>` (read as its `<MidiConnection>` and kept in
      `gpif_playback`); `<Anacrusis />` (`Song::anacrusis`); `PartialCapoStringFlags` in
      either form (`<Bitset>`, GP8, or `<Flags>`, GP7, `PartialCapoFlags`); tempo
      automations inside a bar at their exact positions, also where no beat starts
      (`MeasureHeader::mid_tempos`), and ones a damaged file points past the last bar
      (`Song::orphan_tempos`); the first bar's own tempo (it was overwritten by the song
      tempo); GP8's sync points (`Song::sync_points`, now with their `<Bar>`/`<Position>`);
      GP8's `<Assets>`, `<BackingTrack>` and the embedded audio file, written back to the
      path its `<Assets>` names (checked so a hostile path cannot escape `Content/`)
      (`Song::gpif_assets`, `gpif_backing_track`, `backing_track_audio_path`). The backing
      track's `<Enabled>` and `<FramePadding>` are also read for M27 synchronization
      (`backing_track_enabled`, `backing_track_frame_padding`; 2026-12-02).
    - **Shapes GPIF cannot hold:** a whammy or note bend with more points than GPIF's
      three, and the GP3-5 bend kind, go in `GuitarScoreWhammy`/`GuitarScoreBend` beat and
      note properties (`<Text>`); Guitar Pro reads the three-point approximation and our
      own save restores the whole shape. The three points Guitar Pro gets now use the peak
      nearest the middle of the note as the middle, not the point furthest from the start,
      so a prebend held and released reads back as one.
    - `<AudioTracks>` was inserted inside `<MasterTrack>` (the first `<Tracks>` in the
      document is the master track's list); it now follows `</MasterTrack>`. The section
      text keeps spaces when it is written inline; text on its own CDATA lines is trimmed
      as before.
    Tests: `gpif_import/fidelity_tests.rs` (the parsing fixes and the kept elements
    round-tripping), `gpif/mod.rs` (`capture_gpif_sections`), the `Beat <Lyrics>` verdict in
    `gscore-io/src/audit.rs` (an empty block is nothing to keep).
    Review (2026-11-28): `GuitarScoreBend`/`GuitarScoreWhammy` end in `@ origin middle
    destination`, the three values Guitar Pro was given; the property counts only while the
    file still has them (`split_shape_stamp`, `matches_stamp`), so a bend changed in Guitar
    Pro is not overridden by our stale copy. A tempo change inside a bar that lands on a
    beat lives on the beat alone; `mid_tempos` keeps only what no beat can take
    (`forget_kept`), so an edited in-bar tempo is saved with its edit. The `<Properties>`
    reader passes over children it does not know (`PropertiesChild::Other`) instead of
    refusing the file, and the track and staff readers are one type
    (`PropertiesWrapper`).

55. ZIP containers through `craft-zip` (`src/io/archive.rs` (new), `src/io/gpx/mod.rs`,
    `src/io/gpx/write.rs`, `src/io/tg/mod.rs`, `src/io/gpif/fingerprint.rs`, 2026-12-03,
    M26): GP7 `.gp` (and the TuxGuitar `.tg` zip) now open through `craft-zip` instead of
    hand-written bounding around `zip`. The end records and central directory are
    preflighted before anything is indexed (single disk, one end record, exact directory
    arithmetic), the entry count is capped at 4096 and the central directory at 8 MiB
    before `zip` parses them, and all entries read from one file share the old 128 MiB cap
    (`archive::MAX_TOTAL_BYTES`) instead of each having its own. An archive with two
    entries of one name is now refused: `zip` kept one of them without saying which, so a
    file that disagrees with itself could be read two ways. Writes go through `craft-zip`'s
    deterministic writer (same 1980-01-01 on every entry), which also refuses duplicate
    names; the bytes are still the same on every save. Tests:
    `an_archive_with_two_entries_of_one_name_is_refused` (the duplicate is patched into a
    written archive, since `zip` will not write one).

56. Generated RSE sounds play in Guitar Pro 7 (`src/io/gpif_export/gm_sounds_rse.rs`
    (new), `src/io/gpif_export/mod.rs`, 2026-12-09): a track from GP3-5 (or a new one) got
    a `<Sounds>` element with only a `<SoundbankPatch>`. Guitar Pro 7 opened such a file and
    drew everything, but its RSE engine played nothing for those tracks; only the drums
    (through their fallback) were heard. The patch alone is not a preset: Guitar Pro's own
    saves always carry `<Pickups>` and an `<EffectChain>` inside the sound. The reader now
    also writes those, per General MIDI program, from Guitar Pro's own saves of the
    `probes/guitar-pro-saved` files (all 128 programs; `gm_sounds_rse.rs` is generated from
    them). A bare sound that an older GuitarScore build wrote is completed on the next save
    when its path and patch are the program's, so existing files repair themselves. Every
    track also gets `<ForcedSound>-1</ForcedSound>` when it had none, the channel-strip's
    `DSPParam_11`/`DSPParam_12` pan/level automations (Guitar Pro's RSE reads the
    automation, not the bare parameter), and a stringed track gets
    `<UseOneChannelPerString/>`. The `.gp` bytes still round-trip. Test:
    `gm_sounds::tests::a_gp5_track_is_saved_with_guitar_pros_sound` and
    `a_bare_generated_sound_is_completed`; `cargo xtask corpus` found no new loss. Notes
    now also carry their sounding MIDI note (`<Property name="Midi"><Number>…</Number>
    </Property>`): Guitar Pro 7's own saves write it on every note, and a pitched note
    without it plays nothing. `gpif_check` requires it with the two pitches, string and
    fret.
    The RSE `<ChannelStrip>` is kept whole too (`Track::gpif_channel_strip`): its 16
    parameters and automations were reset to 0.5 except volume/pan on every save, which
    changed the track's level and EQ; a save now writes the file's own strip back, updating
    only indices 11/12 and their bar-0 automations when the user changes volume or pan.
    Tests: `channel_strip_tests` (an unchanged strip is byte-identical; a volume change
    keeps the other 14 values) and the reference round trips.
    The per-program defaults also include the 16 RSE channel-strip values
    (`gm_sounds_rse::parameters`), so a track choosing an acoustic guitar on a MIDI
    program gets Guitar Pro's acoustic-guitar preset, pickups, effect chain and strip;
    only volume and pan come from GuitarScore. A GP5-to-GP7 conversion now matches Guitar
    Pro's own conversion of the same file in all 0-8 strip values (verified on the
    `megadeth-a_tout_le_monde_5` source); the app's volume/pan still differ when its mixer
    has different levels.
57. GP3-5 writer: every note on a string of its own, trills at any speed
    (`src/io/measure.rs`, `src/io/note/write.rs`, 2026-12-11). A beat's notes are stored as
    one bit per string followed by the notes; two notes on one string (drum notes from a GP7
    kit, which has no real strings) set one bit but wrote two notes, so the reader fell out
    of step and every later bar was garbage (GP5 exports of band songs did not reopen). A
    drum note now moves to a free string (its sound is its MIDI note), the track's own
    strings first; a second fretted note on one string, a note beyond string 7 and a drum
    note with no string left are left out, and the export's re-read lists them (string 8
    used to refuse the export). A trill slower than sixteenths (GP6/GP7 write quarter and
    eighth trills) is written as sixteenths and a faster one as sixty-fourths, instead of
    refusing the export. Tests: `own_string_tests`, `trill_tests`, `crash_tests`, and
    `gscore-io`'s `test_gp5_exports.rs` (every test song exports to GP5 and reads back with
    every beat).

58. A file's own RSE sound label is kept (`src/io/gpif_export/mod.rs`, 2026-12-17). The
    repair for a bare sound an older GuitarScore build wrote treated any single sound with
    only a path and patch (no pickups or effect chain) as generated and rewrote it from the
    program's preset, changing a drum file's own `<Label>` "Drum Kit" to "000 Drum Kit".
    It now completes a bare sound only when its `<Label>` is missing or equals the preset's
    label (and there is one sound), so a file's own sound is written back verbatim. Tests:
    `a_sounds_element_with_a_label_of_its_own_is_kept_whole`,
    `a_bare_generated_sound_is_completed`.
59. GP3-5 mixer values and tracks past channel 64 (`src/io/midi.rs`,
    `src/io/channel_table.rs`, `src/io/gpif_export/mod.rs`, `src/io/gpif_import/mod.rs`, 2026-12-24). The channel
    table keeps volume, pan and sends in steps of 8 (0 to 16); they were read and written
    as MIDI values. Values above 16 (our older exports) are kept. A track added to a song
    with a full table is written on a free entry; before, a `.gp` lost its volume and pan
    and a GP5 file got 65 entries and did not open. The same goes for two tracks on one port
    and channel with an entry each (a merge of one added on each side). The table generated for a `.gp` song
    takes over its tracks' volume, pan and sends (drum tracks share a channel: the
    first's). Tests: `midi::tests`,
    `channel_table::tests` and `gscore-cli`'s `test_workflows.rs`.
60. Changes to a sound without a path (`src/io/gpif_export/mod.rs`, `src/model/track.rs`,
    2026-12-24): a sound added in GuitarScore is written with its program's path, but the
    `Sound` automation switching to it said `Midi/<program>`, which names nothing in the
    file. Both use `sound_as_written` now; an old `Midi/<program>` names the one added
    sound with that program. Test:
    `a_change_to_an_added_sound_round_trips_and_is_found_in_older_saves`.
61. GP5 beam groups and GP3/4 bars without a voice (`src/io/headers/write.rs`,
    `src/io/measure.rs`, 2026-12-24): a GP5 time signature is followed by four beam groups;
    as many as the model had were written, so a signature set in the app (one a beat) made
    the file unreadable. A bar without a voice made a GP3 or GP4 export fail; it gets the
    empty beat a GP5 one already got. Test: `gscore-cli`'s
    `every_test_song_exports_to_every_format_in_any_time_signature`.
62. Mix changes (`src/io/mix_table/`, `src/io/beat/write.rs`, `src/io/mix_points.rs`,
    `src/io/strip_points.rs`, `src/io/beat_places.rs`, 2026-12-24): each of the six values
    of a GP4/GP5 mix change has its own bit for "all tracks" (the volume's was read for
    all); GP3 and GP4 wrote a change only when it was empty; a beat's place is counted from
    the lengths before it, not taken from its stored start. A track's volume and pan
    changes are `MixPoint`s on its bars, read from the mix tables (a duration, in quarter
    notes, makes a gradual change) or from the channel strip's `DSPParam_12`/`DSPParam_11`
    automations, and written as either; tables or a strip that already say the same stay
    as read. Automations in `<ByPassedAutomations>` are kept and not played. Tests:
    `mix_points_tests.rs`, `mix_sound_tests.rs`, `mix_table/tests.rs`.
63. Tempo changes (`src/io/tempo_points.rs`, `src/io/gpif_import/tempo.rs`,
    `src/io/gpif_export/tempo.rs`, 2026-12-25): `Song::tempo_points` lists them all. One at a
    bar's start is on the bar's header, one where a beat starts in that beat's mix table, any
    other in the header's `mid_tempos`; GP3-5 files are read into that form
    (`import_tempo_points`) and written from it, on the first track. A GP3-5 change that
    takes some quarter notes is two points, the first gradual (GP7's `Linear`). Name
    (`Text`) and hidden mark (`Visible`) are kept. A tempo's second number in GP7 is its
    note (1 eighth, 2 quarter, 3 dotted quarter, 4 half, 5 dotted half): read as quarters
    and written back as quarters. `import_mix_tables` moves the changes of a song from
    before (an old link). Tests: `tempo_points_tests.rs`.
64. Beams and stems the user set (`src/io/beams.rs`, `src/model/xproperty.rs`,
    2026-12-24): GP5 flags a beat's join to the beat before; GP7 has the join to the next as
    beat properties (1124204546: 1 joined, 2 split; 1124204552: only the first beam goes on),
    `TransposedPitchStemOrientationUserDefined` for a chosen stem direction, and a master
    bar's beam groups in eighths (1124139010 = 8, then 1124139264 and up). The meaning of the
    beat numbers is taken from alphaTab's reader. The model keeps GP7's form; `import_beams`
    and `export_beams` translate. Tests: `beams_tests.rs`.
65. Page texts and what is left out (`src/io/page_texts.rs`, `src/io/gp7_lacks.rs`,
    2026-12-24, changed 2026-12-25): the texts and switches of the lines around the music are
    read from Guitar Pro 7's style sheet into GP5's page setup, and written back where they
    changed. Each program's own text stands for the other's. A print by Guitar Pro 7 ("1/1",
    two copyright lines) shows that it uses the style sheet, not the HTML blocks in
    `score.gpif`, which are kept as they are. `Song::page_line` has the lines GP5 lacks too
    (tab author, running header, later page numbers, alignments).
    `Song::lost_in_gp7` names what a `.gp` file has no place for. A GP5
    equalizer's level is the last of its values (`RseEqualizer::gain` is never read).
66. Faults found by random editing sessions (2026-12-24): a bar without a clef of its own is
    written with the one its tuning shows (`MeasureClef::for_strings`); a grace beat the user
    made has the beat property `GuitarScoreGraceBeat`, so reading does not fold it; an unused
    voice before a used one keeps its place; a non-drum track leaves the drum channel;
    `Song::start_tempo` is the first bar's tempo; a tied note on a shared string goes where
    the note it holds went (`spread_pitched`).
67. One reader for GPIF text (`src/io/gpif/mod.rs`, 2026-12-24): `Gpif::parse` keeps the parts
    the serde model does not hold (sounds, channel strips, libraries), for `.gp`, `.gpx` and
    `read_gpif_xml` alike; the last one left them out. `Song::take_track` removes a track
    and keeps the tempo changes on its beats. `Song::tempo_points` lists a change written
    twice once.
68. MIDI import (`src/io/smf.rs`, 2026-12-24): a held note keeps its string and new ones take
    others where they can, a string struck again ends its note, and drum hits at one time
    each get a string. Since 2026-12-25 also: title, keys, markers, tempo changes inside a
    bar, tuplets and short notes, one track for channels that play one instrument, and a
    guitar tuned down (or with a seventh string) for low notes. The pitch wheel
    (`src/io/smf_pitch.rs`) becomes bends, slides, vibratos or the whammy bar, and program
    changes become the track's sounds.
69. Multivoice mode (`Song::multi_voice`, 2026-12-27): GP7's `<MultiVoice>` in `<Score>` was
    dropped on saving. Its text is `0>` when the other voices are gray and locked and `1>`
    when every voice is open to edits; the `>` is part of what Guitar Pro writes. Every
    Guitar Pro file seen has `0>`; the meaning of `1>` is documented by alphaTab's exporter.
    Not in share links. Test `the_multivoice_mode_is_kept`.
70. MusicXML (2026-12-29). Count the staff bars after padding shorter parts to the
    longest one before allocating them. When voice names change across the score,
    give the four available voices to sounding notes first and report excess notes
    in the import preview and song notices. A track has only one transposition: after
    a change of instrument the later notes and keys are rewritten for the first one, so
    that every note sounds as it should, and a notice says so. Regression tests
    are in `gscore-io/tests/test_musicxml_import.rs`.
71. Tie and hammer-on marks the file does not have (`src/io/gpif_export/ties.rs`,
    `src/io/gpif_import/{mod,notes}.rs`, `src/model/{note,grace}.rs`, 2026-12-31): a save
    added `<Tie origin="true">` and `HopoDestination` to notes that had none. The writer
    looked back to the last note on the string over any number of beats; Guitar Pro links a
    note to the voice's next beat only. In 406 `.gp` files (about 63 600 tied notes and
    15 400 hammer-ons) no link goes further; a grace note of the tied note's own fret is the
    tie's origin itself. Where the file marks one end only of a link to the next beat,
    `Note::tie_unmarked` or `NoteEffect::hammer_unmarked` (`UnmarkedEnd`) remembers it with
    both frets, and the save leaves that end unmarked while the frets are the same and the
    user has not made the tie or hammer-on anew. A file with no far end marked anywhere (an
    early GuitarScore's) is still completed. Tests in `ties.rs`.
72. Accents, bends, tempos and sounds of a `.gp` save (2026-12-31).
    `src/io/gpif_export/notes.rs`: a normal accent is bit 8 (it was 2, which Guitar Pro does
    not know). `src/io/gpif_import/helpers.rs`, `src/io/gpif_export/helpers.rs`,
    `src/model/effects.rs`: a bend or whammy shape has all its four offsets, a middle that is
    outside the bend is not a point of it, and the file's own numbers are written back while
    the points are the ones they give (`BendEffect::written`). `src/model/tempo_mark.rs`: a
    tempo that is whole when written with two decimals has no mark, so 90.0001 can be saved.
    `src/model/track.rs`, `src/io/gpif_export/mod.rs`: a renamed sound keeps its own `<Sound>`
    (`SoundEntry::renamed_from`). `src/model/{track,measure,chord}.rs`: no field is left out
    when empty, because share links read them by position. Tests in
    `gpif_import/effect_tests.rs`, `gpif_export/repeat_tests.rs`, `tempo_mark.rs` and
    `gscore-io/src/share.rs`.
