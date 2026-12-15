# M23: Step entry and MIDI input

**Status:** about 90 %. Steps 1-4 built 2026-11-20 and merged. The maintainer has used step
entry a little without looking at the points below; all are still open and valid
(maintainer, 2026-12-16).

## What is missing

Estimate 2026-12-15, rough, from `AGENTS.md`, `docs/gaps.md`, `docs/devlog.md` and the git history; the maintainer corrects it.

- [ ] The "done when": the maintainer enters a riff and its chords from the keyboard, the note tools and a MIDI keyboard.
- [ ] Palette effects in step entry act on the cursor's (next) beat, not on the note just entered.
- [ ] Web MIDI in the browser (MIDI input is desktop only).
- [ ] A track played by a hardware MIDI out is monitored on the built-in synthesizer, not the device.
- [ ] Not part of M23, kept for later: real-time recording against the metronome with quantization.

## Original text

As it stood in `AGENTS.md` section 9 until 2026-12-15:

- **M23: Step entry and MIDI input** (maintainer, 2026-11-17, proposed as the next big thing
  once M22 is done; plugin hosting stays set aside: no wasm, `unsafe`, native plugin
  crashes, X11-only plugin editors on Linux). Headless first: the mode, the fingering
  and the input sources are built and tested through `gscore-edit` and the CLI, the app
  drives them. Order:
  - Step 1, step entry for the keyboard and the note tools (no MIDI yet): a step-entry
    mode in which entering a note or chord moves the cursor on by the entry duration,
    adding beats and bars as `cursor_right` does today, each step one undo step. Inputs:
    typed frets (a two-digit fret must still work: advance when the digit window ends
    or on the next note, not on the first digit), clicks on the fretboard and keyboard
    note tools, and note names by pitch (letters A-G, with keys for sharp/flat and
    octave up/down, like MuseScore's note input) whose string and fret the fingering
    picks. Rests by key; chords by holding a modifier, or by adding notes to the beat
    before it advances. The letter keys are only bound in the mode (they clash with
    shortcuts such as `t` otherwise). Duration keys work as they do now.
  - Step 2, the fingering (pitch → string and fret), in `gscore-edit`, shared by every
    input: playable on the track's strings, tuning and capo; close to the hand position
    of the previous notes; a chord's notes on different strings within a playable span;
    open strings preferred only where they fit. A key moves the entered note to the next
    string with the same pitch. Today's `place_for` (note tools: lowest fret on a free
    string) is its starting point and moves out of the app.
  - Step 3, MIDI input: an input port and channel filter in Settings › Audio I/O
    (`midir`, already a dependency; native first, Web MIDI in the browser where the
    browser has it), ports plugged in and out while the app runs, every message treated
    as hostile input. Note-on enters in step-entry mode (a chord: the notes that start
    within a short window), note-off is ignored. MIDI guitars in mono mode (one channel
    per string: Fishman TriplePlay, Roland GK, Jamstik) give string and fret directly,
    the fingering is skipped; the channel-to-string map is a setting.
  - Step 4, monitoring: incoming notes heard at once through the track's own sound
    (modelled strings, SoundFont), as live notes into `SynthEngine` beside the sequence;
    the latency is the output buffer's.
  - Later, not part of M23: real-time recording against the metronome with
    quantization (ties, rests, tuplets and swing from loose timing).
  - Tests: step entry over every input on empty, full and odd bars (tuplets, free time,
    the last bar); the fingering on unusual tunings, 7-8 strings, basses, capos and
    unplayable pitches (an error the user can act on, never a panic); MIDI parsing
    fuzzed with arbitrary bytes; `panic_hunt` covers the new commands.
  - **Done when:** the maintainer can enter a riff and its chords at the cursor from the
    keyboard, the note tools and a MIDI keyboard without moving the cursor by hand, and
    the fingering rarely needs a correction.
  - *Steps 1-4 implemented 2026-11-20* (branch `m23-step-entry`, `docs/devlog.md`);
    waiting for the maintainer to try it. Keys chosen for the step-entry layer are listed in
    the default keymap; `toggle_step_entry` is `N` (maintainer, 2026-11-20).

## Related

- `docs/devlog.md`: "2026-11-20 — M23: step entry, the fingering, MIDI input and monitoring"
