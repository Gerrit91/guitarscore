# M35: What Guitar Pro 8 adds and we do not have

**Status:** the list (2026-12-28, moved here from `docs/parity.md` on 2026-12-29). Nothing here is
needed for v1: that is Guitar Pro 7's list (`m33-guitar-pro-7-parity.md`).

Checked against Guitar Pro's own ["what's new" page](https://www.guitar-pro.com/docs/gp8/basics/intro/whats-new),
[feature list and release notes](https://www.guitar-pro.com/c/10-guitar-pro-new-features) (8.0.2 to
8.1.5; none found for 8.0.0 and 8.0.1) and our code, not against the program: there is no licence
here. So what changes how a file is read or written waits for files saved from Guitar Pro 8
(maintainer, 2026-12-29); what is the program's own can be built now.

## 1. Can be built now

The first four are described for another agent in `m35-handoff-small-topics.md`.

- [x] **Pinned recent files**: a file kept at the top of the list.
- [x] **SVG from the app**, an image per page as with PNG.
- [x] **Visual metronome**: the beat is seen, also with the click muted. Gentler here than in Guitar
  Pro: the toolbar's button lights up on the beat, nothing flashes over the score (maintainer, 2026-12-29).
- [x] **Fixed tempo**: the song at one tempo, whatever its tempo changes say. We have speed in
  percent.
- [x] **Selection edges to drag**: a selection made longer or shorter by its ends, by beats or by
  whole bars, as it was selected.
- [x] **PNG of a selection**: the selected bars alone, cropped, with their bar numbers.
- [x] **Transparent images**: a switch in the Export menu for the PNG images, as
  `gscore-cli render --transparent` does it.
- [x] **Sounds previewed on hover while playing**: tones, programs and drum kits, in every list.
- [x] **Transposing by interval or scale degree**: a third up within the key, of a selection too;
  chord names and diagrams move along.

## 2. Waits for files from Guitar Pro 8

What it writes for these is not known. For each, one small file with little else in it.

- [ ] **Nested tuplets**, a tuplet inside a tuplet. Medium to large: lengths, beams, brackets,
  playback. **Such a file probably opens with wrong lengths here**: the reader takes a rhythm's
  `PrimaryTuplet` alone and passes over anything beside it without a word. A warning when opening
  one would be a first step. File: a triplet of eighths with a triplet inside, and a plain bar after
  it.
- [ ] **Decimal tempo**, 120.5 BPM. Medium: our tempo is a whole number everywhere, so a file loses
  the fraction. File: 120.5 at the start, a change to 90.25 in bar 3.
- [ ] **Fine tuning of a note's playback**: start, length and loudness of single notes, in ticks.
  Medium. Our Humanize varies whole tracks, not chosen notes. File: one note late, one short, one
  loud.
- [ ] **Cautionary accidentals**, a reminder sign in parentheses. Small. File: one shown, one hidden
  by hand, if the program can.
- [ ] **Piano fingerings**, 1 to 5 on keyboard tracks. Small. File: a chord and a run with all five.
- [ ] **A beat moved in design mode**: we keep an attribute of our own (`docs/gaps.md`, 11a).

## 3. Undecided

- **Focus**: the shown track louder or softer against the others, on one control. Helpful, but the
  mix changes without the faders showing it.
- **Scale diagrams**, a scale drawn on a neck above the staff. The scale tool itself is not wanted.
- **Polyphonic tuner**, all strings of one strum: hard to make reliable.
- **Numbered notation** (jianpu, 8.1): large, for few.
- **File protection** by a password: a forgotten one locks the owner out.

## Here already

| Feature | Ours |
|--------|--------|
| Audio track with sync points | Yes, and points found by listening to the recording; video beside it, YouTube in the browser |
| Transposing the audio track | 12 semitones and 50 cents either way (2026-12-26); not for YouTube |
| Pedalboard | The sound chain, with plugins, impulse responses and sends |
| Drum mix | A level and chain per kit part, two recorded kits, presets |
| Command palette | Also values, places in the score, commands with a silent preview (2026-12-26) |
| Moving beats and bars by hand (design mode) | Yes, and every sign of the score (2026-12-29) |
| Slash notation, sustain pedal, wah marks | Yes; pedal and wah are also heard, Guitar Pro never plays the wah marks |
| Automations in special paste | Yes |
| Music font | Bravura, Petaluma or Leland |
| Batch converter | Tools › Convert files… and `gscore-cli convert-all` (2026-12-28); not in the browser |
| PNG | An image per page (2026-12-28) |

## Not wanted

The scale tool and Fretlight guitars (2026-12-26). mySongBook, Guitar Pro's score shop, has no
counterpart here.
