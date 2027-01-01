# Backlog

Ideas without a milestone yet. Leftovers of a milestone stay in that milestone's own file
(its "What is missing" list).

Open (gone through 2027-01-01, what was done is taken out):

- [ ] Fuzzing the file readers with `cargo-fuzz`. Until then: damaged copies of the test files,
      random editing sessions, and a folder of real songs through the whole app
      (`crates/gscore-cli/tests/test_song_folder.rs`).
- [ ] Operating-system code signing: Authenticode for Windows (SmartScreen), Apple Developer
      ID and notarization for macOS (Gatekeeper). Not now (maintainer, 2026-12-15); free for
      open source on Windows through SignPath Foundation, about $99 a year on macOS.
- [ ] Checks on a real Mac, once one is available: the file dialogs on the main thread
      (`craft-dialogs`, M26), ⌘Q, plugin editors (M24), desktop video (M27).
- [ ] A cheaper amp block: 4x oversampled, about a third of the engine's chain time
      (`cargo xtask bench`, within budget today).
- [ ] Effect changes of old files: GP5's RSE effects beyond the instrument (`docs/gaps.md` item
      34) and the mix table's reverb, chorus, phaser and tremolo in GP3-5 (item 35).
- [ ] Keys for what has none yet: a loop over the selected bars, the panels. The list with the
      reasons, as of 2026-12-07, is in `docs/milestones/round-2026-12-07.md` section 7.2; voices,
      accidentals, barre, slap and pop, printing and "go to bar" (command palette) came since.

## Found by longer random tests (`SEEDS=12`, 2026-12-29)

None needs the layout arranger, unless it says so.

- Rare collisions: a slur with a *pp*, a flag down with another voice's eighth rest (tenor clef),
  a tempo mark with a beat text's note sign, a bar number with lyrics, two "let ring" side by side
  in a narrow even grid.

## Talked about, not planned (2027-01-01)

Wishes from the Guitar Pro community, kept here so that they need not be thought through again.

- **Condensed view**: the shown track's repeated bars folded, although another track does not
  repeat there. Measured on 153 tracks of 26 songs, against a score with multi-bar rests: folding
  equal bars that follow each other leaves 79 % of the bars, with two endings 73 %, with returning
  passages written by name 62 % (20 % of the tracks at least halved). A folded bar also stands for
  several places in the song: cursor, loops, lyrics, sync and editing. If ever, only equal bars in
  a row with "x4", to look at, in the practice view.
- **Chord sheet** (only chord names in bars): without a generated accompaniment there is nothing
  to practise with, and that is a project of its own.
- **Setlists** (scores and recordings one after another): a list of songs with "next song" in the
  practice view would do, the next one loaded while the current one plays. The maintainer would
  not use it.
- **Writing books** (master pages, text, images, excerpts of scores, engraving details): a layout
  program's work; scores are exported for one as SVG, PDF or images.
