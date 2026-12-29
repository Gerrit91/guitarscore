# Backlog

Ideas without a milestone yet. Leftovers of a milestone stay in that milestone's own file
(its "What is missing" list).

From `AGENTS.md` section 9, as it stood until 2026-12-15:

- [ ] Pitched tracks without strings (voice, synth, piano, strings): notes keep their own
      pitch (GP7's `Midi`/`ConcertPitch`), standard notation only, no "?" for leftover
      negative frets.
- [x] Second staves (a piano's or synth's bass staff): read, kept and played since
      2026-11-13; drawing and editing them followed the same day. Lyrics (read, shown,
      edited).
- [ ] Beat text colliding with high notes in the notation.
- [ ] Fuzzing with `cargo-fuzz`.
- [ ] Better drums than the General MIDI SoundFonts give (maintainer, 2026-12-15: they are
      fine to work with, but could sound better; not easy to get).
- [ ] Operating-system code signing: Authenticode for Windows (SmartScreen), Apple Developer
      ID and notarization for macOS (Gatekeeper). Not now (maintainer, 2026-12-15); free for
      open source on Windows through SignPath Foundation, about $99 a year on macOS.
- [ ] Checks on a real Mac, once one is available: the file dialogs on the main thread
      (`craft-dialogs`, M26), ⌘Q, plugin editors (M24), desktop video (M27).
- [ ] The drum kit's built-in part tones (kick, snare, toms, cymbals with chains of their
      own); empty until designed (maintainer, 2026-12-15: later).
- [ ] A cheaper amp block: 4x oversampled, about a third of the engine's chain time
      (`cargo xtask bench`, within budget today).
- [ ] GP5 RSE effect changes beyond the instrument read into sounds (`docs/gaps.md` item 34;
      rare, old format; maintainer, 2026-12-16).
- [ ] GP8 shortcuts that wait for a feature (go to bar, toggle loop, voices 1-4, panels,
      accidentals, barre, slap/pop, ...): the list and why each waits is in
      `docs/milestones/round-2026-12-07.md` section 7.2.

## Found by longer random tests (`SEEDS=12`, 2026-12-29)

None needs the layout arranger, unless it says so.

- "Fill bars with rests" with an otherwise empty second voice is drawn differently after a save:
  `insert_beat track=1 measure=1 voice=2 beat=1 duration=1/4`, `fix_bars track=1 from=1 to=1` on
  `steel_guitar_dadgad.gp5`.
- Rare collisions: a slur with a *pp*, a flag down with another voice's eighth rest (tenor clef),
  a tempo mark with a beat text's note sign, a bar number with lyrics, two "let ring" side by side
  in a narrow even grid.
- Moving notes to another voice can make a bar that is shorter than its time signature full, so
  everything after it starts later. Seen with `move_to_voice track=2 from=1 to=12 strings=4,5,6
  from_voice=3 to_voice=2` after 107 random edits (`another_voice_sounds_the_same_and_is_undone`,
  with two more commands in the list of random edits, 2026-12-29).
