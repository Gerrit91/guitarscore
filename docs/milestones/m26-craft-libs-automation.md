# M26: craft-libs and an automation channel for agents

**Status:** closed 2026-12-03; one hand check is left (2026-12-16, the maintainer's
answers). Added since: a MIDI import window (built 2026-12-26, the maintainer's look passed).

## What is missing

- [ ] In Chrome or Edge, Save and an export ask where to save (Firefox downloads): the
      maintainer's check.
- [x] A MIDI import window (next section).

## MIDI import window (added 2026-12-25, maintainer)

**Why:** a MIDI file does not say which instrument, how many strings or which tuning was
used. The import (`crates/gscore-gp/src/io/smf.rs`) guesses, and only the song's notices say
afterwards which notes did not fit.

**What:** opening a MIDI file shows what was found and a proposed layout, which is what the
import does today. The user can change it until the notes fit, then import.

Built 2026-12-26. It opens for every MIDI file (maintainer); Enter imports the proposal.

- [x] A row for each track: name, number of notes, lowest and highest note, import it or not.
- [x] Its instrument: guitar, bass, drums or notation only, and its sound.
- [x] Its strings and tuning: the proposed one and the common ones, those that fit first.
- [x] How well it fits, updated with every change: "all notes fit", or how many are moved
      by an octave or left out.
- [x] For the file, the rhythm grid: automatic, sixteenths only, or with triplets.
- [x] `gscore-cli convert` takes the same choices (`--midi-track`, `--midi-grid`);
      `gscore-cli midi-tracks` lists them and how well they fit.
- [x] The choices are kept: opening the file again fills them in, a tab from last time comes
      back with them and without the window, and crash recovery replays edits on that song.

Left for later (maintainer, 2026-12-26): joining tracks, and splitting one by its MIDI
channels. Not planned: a preview of the score, and moving single notes to other strings (the
editor does that after the import). Compare, merge and the preview of a recent song still use
the proposal.

**Where:** `crates/gscore-gp/src/io/smf_choices.rs` (choices and fit), `smf.rs` (the import),
`crates/gscore-app/src/app/midi_import.rs` (the window).

## Settled 2026-12-16 (maintainer)

The hand checks of "M26 closed" in `docs/milestones/m26-handoff-craft-libs.md`:

- [x] Keys (chords, AZERTY digits), the native dialogs, "changed on disk", "Like the
      system": seen working.
- [x] The gate, tremolo, phaser and flanger blocks in a guitar chain: fine.
- [x] A tie entered after a rest or several beats back fills the beats between, also in
      Guitar Pro 7: fine.
- [x] `gscore-cli control` with `ui.find` and `ui.click` by name: in daily use by agents.
- [x] ⌘Q on macOS and the file dialogs on a Mac: no Mac available; in the backlog's Mac
      checks.

## Original text

As it stood in `AGENTS.md` section 9 until 2026-12-15:

- **M26: craft-libs and an automation channel for agents** (maintainer, 2026-11-29; written
  down, not scheduled). craft-libs (github.com/storytold/craft-libs, Rust 2024, MIT OR
  Apache-2.0, v0.1.0, taken by git tag) holds the libraries of the "Craft Apps": egui
  widgets and shell (`craft-ui`, on egui 0.36; we are on 0.37), non-blocking native file
  dialogs (`craft-dialogs`), crash-safe writes (`craft-atomic`), settings and keymap
  (`craft-settings`, `craft-keymap`), i18n, GPU device choice, and `craft-automation`
  (drive a running app from tests and agents). Possibly audio, MIDI, SF2 and timeline
  crates (seen only in a summary: check). For printing, export and compression (maintainer,
  2026-11-29: "might also help for printing and exporting / compression"): `craft-print`
  (PDF to CUPS and Windows printing: our M21 backlog's native printing), `craft-pages`
  (page sizes, ranges, numbering), `craft-pdf` (PDF parsing and guarded authoring: against
  our own PDF export), `craft-svg` (SVG writing: our SVG goldens and export), `craft-zip`
  (bounded ZIP reader, deterministic writer: GP7 files are ZIP) and `craft-gzip`, PNG and
  other image codecs (image export). Also by name only, to look at: `craft-mcp` and
  `craft-mcp-server` (step 3), `craft-score`, `craft-midi`, `craft-sf2`, `craft-audio`,
  `craft-update` (our update check), `craft-i18n`. Most descriptions came from a summary
  of the README, not its text: confirm each before planning on it.
  - Step 1, evaluate (a written note, no code moved): crate by crate against what we
    have (our atomic save, keymap, settings, dialogs with the one-dialog lock, i18n not
    started), their API stability (v0.1.0, git tags, not crates.io), the egui version gap,
    the MSRV (1.95) against our pinned toolchain, the layer rules (`cargo xtask layers`),
    the wasm build, and section 10's dependency rules. Adopt only where a crate is clearly
    better than ours and keeps up with our egui; otherwise study and keep ours.
  - Step 2, an automation channel: `craft-automation` or our own (the backlog's "JSON
    control channel") so an agent can drive the running app: open a file, move the
    cursor, play/stop, read the state, take a screenshot, read the meters. Today agents
    can only check sound offline (`cargo xtask tones mix/render`) and the UI through
    test snapshots; the maintainer hears problems the offline renders miss (2026-11-29).
  - Step 3, an MCP server (answer to "would an MCP server help developing?": yes, as a
    thin layer over step 2): tools to open a song, play a range, record what the device
    plays (loopback), measure loudness, render a track, take a screenshot, list issues.
    Development only, not shipped in releases; no network listener by default.
  - **Done when:** an agent can open one of the maintainer's songs in the running app, play
    bars 11-12, and get back the audio and a screenshot without the maintainer's help.
  - *Steps 1-3 implemented 2026-12-02* (branch `m26-automation`, `docs/devlog.md`):
    `docs/milestones/m26-evaluation-craft-libs.md` (evaluation, no dependency added) and `docs/automation.md`.
    `gscore-automation` (JSON lines, token, loopback, connection file), `--control` in the
    app (development builds only; refused in a release build), `gscore-cli control` and
    `gscore-cli mcp`. Audio is the app's offline render of the bars (the same engine and
    settings), not a loopback recording of the device; no synthetic clicks or keys yet.
  - *Re-evaluated 2026-12-03* from craft-libs' source (`docs/milestones/m26-evaluation-craft-libs.md`): its UI crates
    are on egui 0.37 now, but on the fork `storytold/egui` (28 patches) that an app must
    patch in too. Open (maintainer): adopt `craft-dialogs` + `craft-platform` (no egui;
    main-thread dialogs for macOS, "changed on disk" before Save, owner-only token file on
    Windows), synthetic input and named controls in our channel, and whether to move to
    the fork. Accepted 2026-12-03 (all points, settings first, then keymap; MIDI import
    added). `craft-settings` done: `config.toml`, imported from `settings.json`,
    `GUITARSCORE_CONFIG_DIR`. `craft-keymap` done: chords per platform, step entry as a
    context, digits by position, shortcuts in `config.toml` (old keymap file imported).
  - *Closed 2026-12-03* (branch `m26-craft-libs`): dialogs, platform, atomic saves, zip,
    testkit, MIDI import, synthetic input with `ui.find` (no fork needed), browser save and
    export dialogs, and gate/tremolo/phaser/flanger blocks. Decided: stay on crates.io
    egui; ⌘Q on macOS left as a known gap. What the maintainer still tries by hand:
    `docs/milestones/m26-handoff-craft-libs.md`, "M26 closed".

## Related

- `docs/milestones/m26-evaluation-craft-libs.md` (evaluation crate by crate, and what was adopted)
- `docs/automation.md`
- `docs/milestones/m26-handoff-craft-libs.md`
