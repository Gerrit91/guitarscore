# M22: Modelled guitar sound

**Status:** done 2026-12-15, 100 %. The maintainer's verdict: modelled electric, acoustic
(steel and nylon) and bass playback are good enough to compose with, the "done when" is met.
Every kind is fitted to the maintainer's recordings, and the 16 built-in tones each have
their own settings.

## What was open (settled 2026-12-15, maintainer)

- [x] The "done when": good enough for composing.
- [x] Distinct bass tones: the eight bass tones differ and sound fine.
- [x] RSE sounds: no mapping table ships, but `rse_program` reads the instrument from Guitar
      Pro's sound name and the track starts on that program's tone; enough.
- [x] Tuning under distortion (fretted notes no stiffer than the open string, `71def836`):
      heard, fine. (`ca740611`, fretted highs, stays unmerged: it took a held lead note's
      fizz under gain.)
- [x] Bundled impulse responses: dropped, the computed cabinets are enough; an IR from a
      WAV file stays a local option.
- [x] The drum kit's built-in part tones: to `docs/milestones/backlog.md`.
- [x] The amp's cost (4x oversampled, about a third of the chain time; the bench is within
      budget): to `docs/milestones/backlog.md`.

## Original text

As it stood in `AGENTS.md` section 9 until 2026-12-15:

- **M22: Modelled guitar sound** (maintainer, 2026-11-03, made urgent 2026-11-06: the band's
  songs sound bad on General MIDI; without playback comparable to Guitar Pro's RSE nobody
  will compose with the program. Reference for "good enough": AAS Strum, which is fully
  modelled). Design note: `docs/milestones/m22-design-guitar-modelling.md`. Order decided by the maintainer
  (2026-11-06): **the playback sequence first**, then the engine, with **all sounds at
  full quality** (distorted and clean electric, bass, acoustic), none left rough.
  - Step 0, the playback sequence: per-note events with track, string, fret, pitch,
    start, end, and every technique as it changes over time (bend and whammy curves,
    slides, vibrato, damping, hammer-on and pull-off without a new pluck, harmonics,
    strokes). The MIDI and SoundFont path is derived from it, so both engines play the
    same notes. *Done 2026-11-06* (`gscore_play::Performance`; MIDI keeps today's channel
    borrowing by maintainer decision, no channel per string).
  - The string engine behind the `Player` trait: digital waveguide per string with exact
    tuning, loss filter and dispersion; every technique played by the model. Bass on the
    same engine. *First version 2026-11-06* (`gscore-guitar`, played by `SynthEngine` for
    tracks whose engine is `Modelled`; Settings › Audio I/O "Modelled guitars and basses
    (experimental)", `gscore-cli wav --modelled`); waiting for the maintainer's ear.
  - Electric guitar: pickup position, amp (clean to high gain), cabinet. Acoustic guitar:
    commuted-synthesis body, string coupling, two vibration directions, pick attack.
    Then noises and strum feel.
  - Per track: engine (SoundFont or modelled) and model, as commands with undo; drums
    and other instruments stay on the SoundFont synth.
  - Pure Rust, wasm-clean, `render` never allocates or blocks; impulse responses (if any)
    with licenses in `THIRD_PARTY.md`. Faust only for prototypes, its library licenses
    checked before any generated code is committed.
  - Tests: deterministic rendering, pitch within a few cents, decay and bend targets, no
    NaN, clipping or allocation in `render`, `panic_hunt` over parameters; a real-time
    budget for a 16-track song in `cargo xtask bench`.
  - **Done when:** the maintainer judges electric, acoustic and bass playback comparable to
    RSE for composing, on reference passages covering every technique.

## Related

- `docs/milestones/m22-design-guitar-modelling.md` (design note: the string model, chains, recorded plucks)
- `docs/reference-recordings.md`
- `docs/milestones/m22-handoff-acoustic-clicks.md`, `docs/milestones/m22-handoff-acoustic-chords-next.md`
