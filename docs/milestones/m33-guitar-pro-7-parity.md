# M33: What Guitar Pro 7 has and we do not

**Status:** started 2026-12-26. No v1 before the first two lists are done (maintainer,
2026-12-26): nobody coming from Guitar Pro 7 should miss something.

Compared with the official user guide of Guitar Pro 7.6 (242 pages), chapter by chapter,
against the code. What we have is in `docs/parity.md`; this is only what is missing.

## 1. Notation

- [x] A save dropped barre signs, golpe signs and slashed beats (2026-12-26: kept).
All of these since 2026-12-26 (branch `gp7-parity`), in the palette and the command palette:

- [x] **Barre** (whole or half, at a fret) over the staff.
- [x] **Golpe** (finger, thumb).
- [x] **Mordents and turns** (upper, lower, turn, inverted turn), also played.
- [x] **Timer** (minutes and seconds at a beat), worked out, as Guitar Pro does.
- [x] **Stem direction** and **beams** (joined, broken, secondary broken).
- [x] **Accidentals**: a note's spelling without its pitch; the five signs. With a capo or on a
      harmonic only a sharp and a flat can be swapped in a GP7 file.
- [x] **Slashed beats** inside a normal staff.
- [x] **Sustain pedal** marks (Guitar Pro 8 only, but wanted for keyboards), also played.
- [x] **Rasgueado patterns**: Guitar Pro's 18, chosen in a window, played in their own rhythm and
      directions, `rasg.` with a dashed line over beats in a row.
- [ ] Check in Guitar Pro 7: a file saved with all of these; and a file of its own with
      double accidentals, a barre, a pedal and a rasgueado opened here.
- [x] Gradual tempo changes in the score: every point is drawn with its label, or hidden
  (2026-12-26).

## 2. Tools

- [x] **Chords by name** (2026-12-27): a chord's shapes on the track's tuning, by difficulty, to
      choose from, with its notes. Beyond Guitar Pro: any chord
      note by note, rootless, shell and drop voicings, naming from the notes, a mark where the
      diagram and the notes differ. Finger numbers, suggested and
      changed by a click, kept in Guitar Pro 7 files.
- [x] **The track's chords in one list**, to use one again or change it everywhere; the diagrams at
  the top of the score (2026-12-28), Guitar Pro's `Global/DrawChords`. Check in Guitar Pro 7: a
  file saved with it on and with it off.
- [x] **Complete or reduce bars with rests** and **check bar durations** (2026-12-27):
  Tools › Fill bars with rests lists the wrong bars, goes to them and fixes them with rests at their
  end. Notes are never cut.
- [ ] Arrange bars by their notes' lengths: notes past a bar line go on in the next bar. Not now
  (2026-12-28): try Guitar Pro's Bar Arranger first; ours may do more.
- [x] **Move or swap voices**; edit all voices at once (2026-12-27): the chosen voice black,
      the others gray and locked, Guitar Pro's multivoice mode kept in GP7 files.
- [ ] **Automatic fingering** of notes already written (step entry has it for new ones).
- [x] **Move to another place on the neck** (2026-12-27): Tools › Fingering, by frets and strings.
  The imports of MIDI and of MusicXML without tab choose their strings with the same search.
- [ ] Let ring per string over a range (palm mutes have their dialog).
- [x] **Pickup bar** (anacrusis) as a switch, played as short as its notes (2026-12-28). Check in
  Guitar Pro 7: whether its number stays 1, and what the metronome clicks.
- [ ] Fretboard: left-handed; the next beat or the bar beside the beat.
- [x] **Tunings of one's own**, saved by name in the tuning window (2026-12-28).
- [ ] A partial capo (kept in the file, not set or heard). Guitar Pro's guide: its fret counts from
  the nut, whatever the capo's, and one before the capo does nothing. Not known: how the tab's
  frets count on its strings, and the order of `PartialCapoStringFlags`. Needs a GP7 file with one
  on some strings and notes on frets 0 and up, saved from Guitar Pro.
- [ ] New song from a template.
- [ ] Batch converter.

## 3. Files

- [x] **MusicXML** export (2026-12-26).
- [x] **MusicXML** import (2026-12-27).
- [ ] PNG export.
- [ ] Guitar Pro 1 and 2 (`.gtp`) and TablEdit: rare, last or not at all.

## 4. Score look (Guitar Pro's stylesheet)

- [ ] Transposing instruments and concert tone (a B flat clarinet, a guitar tuned down read
      as in standard).
- [x] The tab's rhythm shown beside standard notation (page settings, 2026-12-26). The stylesheet
      key `TablatureNotation/forceRhythmicBand` was found by elimination: check in Guitar Pro.
      The stem buttons do not turn a tab's stems.
- [ ] The tab's rhythm per voice: above, below or hidden (ours: below, first voice).
- [x] Bar numbers on all bars, each line or none; hiding dynamics and the "sl." on slides, as Guitar
  Pro's style sheet has it. Hammer-on and pull-off signs always show (decided 2026-12-28).
  In the page settings and the command palette; a song keeps its file's choice.
- [ ] Fonts and texts of the header and footer, edited (read and drawn since 2026-12-25).

## 5. Sound

- [x] **Drums** (2026-12-28): two recorded kits beside the SoundFont's, each with presets of a
      whole mix, and Humanize.
- [ ] Automatic let ring and brush on a whole track.

## Not wanted

PowerTab import (maintainer, 2026-12-26), ASCII tab import (maintainer, 2026-12-27), the scale tool and Fretlight guitars
(2026-12-26). File protection: unsure. An app in several languages: not decided.
