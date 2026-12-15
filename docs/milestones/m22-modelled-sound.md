# M22: Modelled guitar sound

**Status:** about 85 %. Every kind is built and fitted to the maintainer's recordings (electric, bass, acoustic, nylon); the maintainer's verdict against RSE is open.

## What is missing

Estimate 2026-12-15, rough, from `AGENTS.md`, `docs/gaps.md`, `docs/devlog.md` and the git history; the maintainer corrects it.

- [ ] The "done when": the maintainer judges electric, acoustic and bass comparable to RSE for composing, on reference passages covering every technique.
- [ ] RSE sound names mapped to built-in tones and shipped (`cargo xtask tones rse` exists; no mapping ships, `docs/gaps.md` item 1).
- [ ] Distinct bass tones: all eight are the maintainer's clean bass so far; Warm Jazz and Clean Single Coil are the same clean tone.
- [ ] The drum kit's built-in part tones (empty until the maintainer designs them).
- [ ] Bundled impulse responses, or the decision to stay with computed cabinets.
- [ ] The amp's cost (4× oversampled, about a third of the chain time in `cargo xtask bench`).
- [ ] Open tuning work awaiting the maintainer's ear (fretted notes under distortion, see the latest devlog entries).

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
