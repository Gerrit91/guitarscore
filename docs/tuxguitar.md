# Reading TuxGuitar files

GuitarScore reads TuxGuitar 2.x files (`*.tg`, and the uncompressed `content.xml` form
TuxGuitar's own tests use) into the same song model the Guitar Pro readers build. A
TuxGuitar song therefore opens in the app, plays, prints, exports to MIDI/PDF and saves as
Guitar Pro 7+ exactly like a Guitar Pro file. TuxGuitar files are **read only**: GuitarScore
never writes `.tg`; Save writes `.gp`.

## The format

A `.tg` file is a zip archive with exactly two entries:

- `version.txt` — one line, `TuxGuitar_file_format <major>.<minor>`. The major version must
  be 2 (TuxGuitar refuses any other major too); a newer 2.x minor is read and its extra
  elements are ignored.
- `content.xml` — the score as XML. Its root is `<TuxGuitarFile>` with a `<TGSong>` holding
  the song text, `<TGChannel>` records, `<TGMeasureHeader>` records (song-wide) and
  `<TGTrack>` records; a track holds its `<TGString>` tuning, optional `<TGLyric>` and its
  `<TGMeasure>` list; a measure holds its clef, key signature and `<TGBeat>` list; a beat
  holds up to two `<voice>` elements with a `<duration>` and `<note>` elements carrying the
  effects as child elements and attributes.

The reader is in `crates/gscore-gp/src/io/tg/` (`mod.rs` the archive and version checks,
`xml.rs` the serde schema, `model.rs` song/channels/headers/tracks, `track.rs` measures,
beats, notes and effects).

## What is mapped

- **Song:** title, artist, album, author, date, copyright, writer, transcriber and comments;
  the song's tempo and triplet feel from the first header.
- **Channels:** bank, program, volume, balance, chorus, reverb, phaser and tremolo; a track
  on a bank-128 channel is a percussion track.
- **Measure headers:** time signature, tempo (converted from TuxGuitar's `base`/`dotted`
  note value to quarter-note BPM), repeats and alternative endings, the section marker and
  its color, triplet feel and line breaks. Time signature and tempo carry over when a
  header omits them, as in TuxGuitar.
- **Tracks:** name, tuning (string 1 the highest, as both formats number them), capo
  (`offset`), color, fret count, solo/mute, and the track-level lyric line.
- **Measures and beats:** clef and key signature (carried over), two voices, each with its
  duration, dots and tuplet; rests, empty voices, and the stroke, pick stroke, chord
  diagram and beat text.
- **Notes and effects:** fret, string, velocity, tie, dead note, slide, hammer, ghost,
  accents, palm mute, staccato, let ring, vibrato, fade-in, bend, whammy bar, harmonic
  (natural/artificial/pinch/semi/tapped), grace (fret, speed, dynamic, transition, on-beat,
  dead), trill, tremolo picking, tapping/slapping/popping.
- **Trill speed:** Guitar Pro 7 has no field for it, so it is kept in a
  `GuitarScoreTrill` note property and read back; a GP3-5 export keeps it too.

## What has no equivalent (and is left out or approximated)

- TuxGuitar's per-note `alternativeEnharmonic` (a spelling preference) and the voice
  `direction` (a beam hint) are not modelled.
- A beat's exact `preciseStart` (sub-tick placement from a MIDI import) is not modelled;
  positions come from the durations.
- A chord diagram's string order is reversed into the model's lowest-first order; the
  display is the same.
- TuxGuitar stores lyrics once per track with a start bar, while the model's editor works
  per lyric line; the first line is mapped to the song's lyrics and to the track's kept
  lyrics.

## PowerTab

PowerTab (`.ptb`, the `ptab-4` binary format) is **not read yet**. The file is recognized
and the user gets a message to open it in TuxGuitar and save it as `.tg` (TuxGuitar itself
has a PowerTab importer). A PowerTab reader is a separate task: its binary layout, the
two-track synchronization and the tempo/section model need their own tests, and no
PowerTab sample files were available here to verify a port against.

## Origin

The format was reverse-engineered by studying TuxGuitar's `TGSongReaderImpl` (the
`TuxGuitar-lib` module) and its test files. TuxGuitar is licensed LGPL-2.1; **no TuxGuitar
code was copied**, and TuxGuitar's test files are not committed here (the tests build small
synthetic `.tg` archives instead). The reader follows GuitarScore's usual no-panic rules:
the archive is size-bounded, only two entries are accepted, and a truncated or malformed
file is an error, never a panic.
