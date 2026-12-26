# M33: What Guitar Pro 7 has and we do not

**Status:** started 2026-12-26. No v1 before the first two lists are done (maintainer,
2026-12-26): nobody coming from Guitar Pro 7 should miss something.

Compared with the official user guide of Guitar Pro 7.6 (242 pages), chapter by chapter,
against the code. What we have is in `docs/parity.md`; this is only what is missing.

## 1. Notation

- [x] A save dropped barre signs, golpe signs and slashed beats (2026-12-26: kept).
- [ ] **Barre** (whole or half, at a fret) over the staff: draw, set.
- [ ] **Golpe** (finger, thumb): draw, set.
- [ ] **Mordents and turns** (upper, lower, turn, inverted turn): kept in the file; draw, set, play.
- [ ] **Timer** (minutes and seconds at a beat): kept in the file; draw, set.
- [ ] **Stem direction** (automatic, turned): read and drawn; set.
- [ ] **Beams** (automatic, joined, broken, secondary broken): read and drawn; set.
- [ ] **Accidentals**: change a note's spelling without its pitch; the five signs.
- [ ] **Slashed beats** inside a normal staff: draw, set (we have a slash staff per track).
- [ ] **Sustain pedal** marks: Guitar Pro 8 only, but wanted for keyboards (maintainer,
      2026-12-26).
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
- [ ] Bar numbers on all bars, each line or none; where the rhythm stands in the tab; which
      signs are hidden (H/P, sl., dynamics).
- [ ] Fonts and texts of the header and footer, edited (read and drawn since 2026-12-25).

## 5. Sound

- [ ] **Drums**: ours are a General MIDI SoundFont, Guitar Pro has sampled kits. Needs free
      samples and a decision of its own.
- [ ] Mordents and turns played; automatic let ring and brush on a whole track.

## Not wanted

PowerTab import (maintainer, 2026-12-26), the scale tool and Fretlight guitars
(2026-12-26). File protection: unsure. An app in several languages: not decided.
