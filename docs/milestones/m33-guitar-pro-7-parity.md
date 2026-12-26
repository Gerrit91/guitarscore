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
- [ ] **Rasgueado patterns**: Guitar Pro has a window with 18 (ii, mi, mii, pmp, pei, pai, ami,
      ppp, amii, amip, eami, eamii, peami; some as a triplet or an anapaest), all played, and writes
      `rasg.` with a dashed line over beats in a row. Ours is one switch with three quick strikes;
      a file's pattern is kept, neither shown nor played.
- [ ] Check in Guitar Pro 7: a file saved with all of these; and a file of its own with
      double accidentals, a barre and a pedal opened here.
- [ ] Gradual tempo changes in the score: check what is drawn (they play).

## 2. Tools

- [ ] **Chords by name**: a chord's shapes on the track's tuning, by difficulty, to choose
      from. We have the diagram dialog and name the chord of a beat; no shapes for a name.
- [ ] The track's chords in one list, to use one again; diagrams at the top of the score.
- [ ] **Complete or reduce bars with rests**; arrange bars by their notes' lengths.
- [ ] **Check bar durations** as a tool that goes through the song (`gscore-cli info` lists them).
- [ ] **Move or swap voices**; edit all voices at once (we edit voices 1 to 4 one at a time).
- [ ] **Automatic fingering** of notes already written (step entry has it for new ones).
- [ ] Let ring per string over a range (palm mutes have their dialog).
- [ ] Pickup bar (anacrusis) as a switch: kept in the file, not set.
- [ ] Fretboard: left-handed; the next beat or the bar beside the beat.
- [ ] Tunings of one's own, saved; a partial capo (kept in the file, not set).
- [ ] New song from a template.
- [ ] Batch converter.

## 3. Files

- [ ] **MusicXML** export, then import.
- [ ] ASCII tab import (export is there).
- [ ] PNG export.
- [ ] Guitar Pro 1 and 2 (`.gtp`) and TablEdit: rare, last or not at all.

## 4. Score look (Guitar Pro's stylesheet)

- [ ] Transposing instruments and concert tone (a B flat clarinet, a guitar tuned down read
      as in standard).
- [x] The tab's rhythm shown beside standard notation (page settings, 2026-12-26). The stylesheet
      key `TablatureNotation/forceRhythmicBand` was found by elimination: check in Guitar Pro.
      The stem buttons do not turn a tab's stems.
- [ ] The tab's rhythm per voice: above, below or hidden (ours: below, first voice).
- [ ] Bar numbers on all bars, each line or none; which signs are hidden (H/P, sl., dynamics).
- [ ] Fonts and texts of the header and footer, edited (read and drawn since 2026-12-25).

## 5. Sound

- [ ] **Drums**: ours are a General MIDI SoundFont, Guitar Pro has sampled kits. Needs free
      samples and a decision of its own.
- [ ] Automatic let ring and brush on a whole track.

## Not wanted

PowerTab import (maintainer, 2026-12-26), the scale tool and Fretlight guitars
(2026-12-26). File protection: unsure. An app in several languages: not decided.
