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
- [x] **Automatic fingering** of notes already written (2026-12-28): "Whole neck" in Tools ›
  Fingering finds the easiest strings, as Guitar Pro's Automatic Finger Positioning.
- [x] **Move to another place on the neck** (2026-12-27): Tools › Fingering, by frets and strings.
  The imports of MIDI and of MusicXML without tab choose their strings with the same search.
- [x] **Let ring per string** over a range (2026-12-28), in the palm mutes' window.
- [x] **Pickup bar** (anacrusis) as a switch, played as short as its notes (2026-12-28). Check in
  Guitar Pro 7: whether its number stays 1, and what the metronome clicks.
- [x] **Fretboard** for left-handed players, with the next beat or the bar beside the beat
  (2026-12-28).
- [x] **Tunings of one's own**, saved by name in the tuning window (2026-12-28).
- [ ] A partial capo (kept in the file, not set or heard). Guitar Pro's guide: its fret counts from
  the nut, whatever the capo's, and one before the capo does nothing. Not known: how the tab's
  frets count on its strings, and the order of `PartialCapoStringFlags`. Needs a GP7 file with one
  on some strings and notes on frets 0 and up, saved from Guitar Pro.
- [x] **New song from a template** (2026-12-28): any song saved as one, without its music. Not in
  the browser.
- [x] **Batch converter** (2026-12-28): Tools › Convert files… in the desktop app and
  `gscore-cli convert-all FOLDER --to FORMAT -o OUTPUT_FOLDER` share the walk and conversion
  in `gscore-session`; the window runs in the background with progress and Cancel, and lists
  what was skipped or failed. Not in the browser.

## 3. Files

- [x] **MusicXML** export (2026-12-26).
- [x] **MusicXML** import (2026-12-27).
- [x] **PNG** export (2026-12-28), an image per page. Not yet: a selection; a transparent
  page in the app (the command line's `render --transparent` has it).
- [ ] TablEdit: rare, last or not at all.

## 4. Score look (Guitar Pro's stylesheet)

- [x] **Transposing instruments and concert tone** (2026-12-28): the key an instrument reads in and
  its octave in the track's properties; concert tone in the key window, the page settings and the
  palette; read from Guitar Pro 6 and 7 files, written to Guitar Pro 7, in MusicXML both ways.
  - [x] **A guitar tuned down, or with a capo, read as in standard** (2026-12-28): a song setting, as
    Guitar Pro's "Capo and shifted tunings impact standard notation"
    (`StandardNotation/translatedTuningImpactNotation`, off = ours on). Check in Guitar Pro 7: what
    a drop tuning and an open one do there, and an instrument that has a key of its own too (ours
    reads only in that key).
  - [ ] Check in Guitar Pro 7, with one small B flat song saved twice: where it saves concert tone
    (ours is an attribute of our own, `gsConcertTone`) and what a new song has; whether chord names
    follow (ours do not); accidentals and `TransposeAs`; whether a guitar from a GP5 file saved here
    stands in the right octave.
- [x] The tab's rhythm shown beside standard notation (page settings, 2026-12-26). The stylesheet
      key `TablatureNotation/forceRhythmicBand` was found by elimination: check in Guitar Pro.
      The stem buttons do not turn a tab's stems.
- [x] **The tab's rhythm per voice**: above, below or hidden (2026-12-28), in the page settings and
  the command palette, `TablatureNotation/tabRhythmPlacementVoice1` to `4`. Two voices on one side: the first
  that plays in the bar is written. Check in Guitar Pro 7: that 0, 1 and 2 are above, below and
  hidden (read from the defaults 1, 1, 2, 2), and how two voices on one side look.
- [x] **Marks moved by hand** in design mode (2026-12-28), which Guitar Pro has not: H and P, "sl.",
  bend amounts, texts, dynamics, chord diagrams, slurs, the P.M. and let ring lines (with their
  ends), and the T, S and P letters. A place holds as long as the notes of the mark's own beat stay.
  Every other sign too since 2026-12-29 (sections, tempos, endings, vibratos, tuplets, fingers).
  Later, if wanted: ties, bar numbers, lyrics.
- [x] The tab's stems per voice are set on the score itself (2026-12-29): a button beside the first
  tablature in design mode, for the whole song.
- [x] **Prevent line break** (2026-12-29): the line is squeezed for the bar; when it would get too
  crowded, the bar before comes down to it. Guitar Pro's guide does not say what it does then.
- [x] **Bars per line from a bar on** (2026-12-29, "Start at current system"), in the bars per line
  window; the first bar of the cursor's line is proposed.
- [x] Bars whose width was changed are marked in design mode (2026-12-29, orange), and the page
  settings have the space between lines and the first line's indent. Check in Guitar Pro 7: that
  `Global/firstSystemMarginMillimeter` is that indent; the space between lines is ours alone.
- [x] Bar numbers on all bars, each line or none; hiding dynamics and the "sl." on slides, as Guitar
  Pro's style sheet has it. Hammer-on and pull-off signs always show (decided 2026-12-28).
  In the page settings and the command palette; a song keeps its file's choice.
- [x] **Header and footer** (2026-12-28): each line's text, place, size and bold. The typeface and
  italic of a file are kept, not shown or set: the app draws with its own font. Check in Guitar
  Pro 7: a file with lines changed here.

## 5. Sound

- [x] **Drums** (2026-12-28): two recorded kits beside the SoundFont's, each with presets of a
      whole mix, and Humanize.
- [ ] Automatic let ring and brush on a whole track. Guitar Pro 7 writes `<AutoBrush />` on nearly
  every track, so following it would change how nearly every song sounds: listen to Guitar Pro
  first.

## Not wanted

PowerTab import (maintainer, 2026-12-26), Guitar Pro 1 and 2 files (maintainer, 2026-12-28), ASCII tab import (maintainer, 2026-12-27), the scale tool and Fretlight guitars
(2026-12-26). File protection: unsure. An app in several languages: not decided.
