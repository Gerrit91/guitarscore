# Backlog

Ideas without a milestone yet. Leftovers of a milestone stay in that milestone's own file
(its "What is missing" list).

From `AGENTS.md` section 9, as it stood until 2026-12-15:

- [ ] Pitched tracks without strings (voice, synth, piano, strings): notes keep their own
      pitch (GP7's `Midi`/`ConcertPitch`), standard notation only. Done 2026-12-31: grand staff, negative numbers instead of
      "?" in the tab, writing notes by staff line. Next: no
      tuning for these tracks, MusicXML with two staves, lyrics under the lower staff, piano
      fingerings.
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

- Rare collisions: a slur with a *pp*, a flag down with another voice's eighth rest (tenor clef),
  a tempo mark with a beat text's note sign, a bar number with lyrics, two "let ring" side by side
  in a narrow even grid.
