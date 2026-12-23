# AGENTS.md: guide for AI agents and contributors

Code and docs cite this file by section, rule and decision number: keep the numbering.

**Agent protocol:** follow `docs/tool-guide.md` (CodeGraph before grep, never guess an
external crate's API, your harness's own rules); keep the stability rules of section 2;
make changes yourself with your edit tools, never hand code over to copy and paste.

## 1. What this project is

**GuitarScore** (`guitarscore`) is a desktop editor for guitar tablature (Linux first, also
Windows, macOS and a browser build) with a Guitar Pro-like workflow: fast keyboard-only note
entry, a clean UI, solid playback. It opens and saves Guitar Pro files. Not goals:
pixel-copying Guitar Pro, MuseScore engraving parity, a DAW.

### Legal / IP rules
- Similar workflows and shortcuts are fine; **never copy Guitar Pro's assets, icons, logos,
  name or UI artwork**, nor code or data from proprietary software.
- **No code from GPL projects** (MuseScore, TuxGuitar, …); studying their behaviour and
  output is fine.
- Test and demo scores are the maintainer's own or permissively licensed; never commit
  copyrighted tabs.
- Every third-party asset keeps its license file next to it and gets a row in
  `THIRD_PARTY.md` in the same change. Check licenses; do not guess.

## 2. Stability

**GuitarScore must never crash, never panic, and never lose the user's work.** This
outranks features, speed and elegance. **A known crash bug blocks new feature work.** Bad
files, parameters, settings, keystrokes or a full disk produce an error the user can act on.

### Rules for code
1. **Non-test code never panics:** no `unwrap`, `expect`, `panic!`, `unreachable!`,
   `todo!`, `unimplemented!`. Propagate errors with `?`; fall back only where the fallback
   is truly correct. Unsupported features return an "unsupported" error. Only exception: a
   provably infallible literal with `#[allow(clippy::expect_used)]` and
   `.expect("why it cannot fail")`.
2. **Enforced by tooling:** `[workspace.lints]` in `Cargo.toml`; every crate has
   `[lints] workspace = true`; `clippy.toml` allows them in tests only; clippy runs with
   `-D warnings`.
3. **No `unsafe`** (`forbid` workspace-wide). An exception needs a design note, an isolated
   crate and the maintainer's approval. Approved, checked by `cargo xtask layers`:
   `gscore-plugin` (`src/clap/library.rs`, `src/clap/editor.rs`, `src/vst3/`, test
   plugins); `gscore-gtk` (`src/lib.rs`, `src/egl.rs`, `src/host.rs`) and
   `gscore-gtk-loader` (`src/lib.rs`); `gscore-win-console` (`src/lib.rs`).
4. **Input-derived numbers are hostile:** `get()` instead of indexing, char-boundary
   slicing, `checked_*`/`saturating_*` arithmetic, guard division by zero and NaN casts,
   cap input-sized allocations.
5. **Bound all recursion and loops** over input-derived structures.
6. **Do not cascade failures:** handle lock poisoning, treat thread joins as `Result`s.
7. **Third-party code can panic too:** parsers of untrusted data (including `gscore-gp`) run
   inside `gscore-io` behind `catch_unwind`. Fix `gscore-gp` bugs with a regression test and
   record them in `docs/guitarpro.md`.
8. **Commands are transactional:** fully applied or the model is unchanged.
9. **Never block the UI thread** with I/O, parsing or long work: background threads with
   progress and cancellation, bounded queues, undo capped by memory.
10. **Prove every fix:** each crash fix has a synthetic regression test that panicked
    before.

### Containment as a last resort
`panic = "unwind"` in all profiles; a panic hook logs diagnostics; `catch_unwind` around
commands (roll back), importers/exporters, layout passes and the frame update, then write a
recovery snapshot and show a notice. Audio has the same containment: if it fails, playback
is disabled and **editing continues**.

### Never lose work
Every applied command goes to a recovery journal, plus periodic snapshots off the UI thread
(atomic or checksummed writes). Unclean exit: offer restore on startup. Autosave writes only
to the recovery directory, never the user's file. Snapshot and prompt on close, SIGTERM and
shutdown. Crash reports stay local unless the user consents.

### Stability tests (required)
- Fuzz and property tests for every importer; broken files in `testdata/corrupt/`.
- `panic_hunt`: every command against varied songs and adversarial parameters returns
  `Ok`/`Err` and keeps invariants; every new command has a graceful-failure test.
- Property tests: random command sequences keep invariants; undoing all restores the song.
- Recovery test: kill mid-edit, restart, session restored.
- **Panic-injection test:** a test-only hook makes a command or layout pass panic to check
  rollback and recovery.

## 3. Working agreements for agents

- Keep the tree building at every step. After each task append a terse entry to
  `docs/devlog.md`; keep `docs/gaps.md` and `docs/parity.md` current, with the date.
- Order of work: crashes and data loss, then the current milestone, then `docs/gaps.md`,
  then cheap parity items.
- Verify UI changes by rendering offscreen with the snapshot example (no window) and looking.
- Everything automatable is a command or `gscore-cli` subcommand; project tasks live in
  `xtask`, not shell scripts. `gscore-cli control`/`mcp` drive a running dev build
  (`docs/automation.md`).
- Ask the maintainer before irreversible or architectural decisions; write a short design
  note for anything spanning several crates.
- Work on a feature branch in the main checkout, never on `main` (check the branch right
  before each commit). Commit only when section 6 passes. The maintainer pushes, opens pull
  requests and merges.
- The maintainer is new to Rust and reviews the code: after each task summarize what
  changed, what to read first, and non-obvious decisions or idioms.

## 4. Code quality

Idiomatic Rust; abstractions only once two or three real uses exist. Small focused crates
and modules with short public APIs; small traits defined where consumed; composition, no god
objects; no global mutable state, few macros, typed errors (`thiserror`). Files about 400
lines at most, split by responsibility. Pure functions for layout, conversion and
sequencing. **No instrument assumptions:** 4–8 strings, any tuning, capo, meter and tempo
changes, repeats, voices, Unicode. Public items have rustdoc; each module starts with a
comment on its job. Layout stays incremental (cache per measure and revision); benchmark
heavy paths in release mode and record numbers in the devlog.

## 5. Architecture

Cargo workspace in layers; **a crate depends only on lower layers**. The layer of every
crate and the restricted dependencies (GUI crates only in `gscore-app`/`gscore-gtk`, audio
device crates only in `gscore-audio`, `gscore-gp` only via `gscore-model`/`gscore-io`, …)
are in `xtask/src/layers.rs`, enforced by `cargo xtask layers`; register new crates there.

### Key design decisions
1. **Document model:** `gscore-model` wraps the song model of `gscore-gp` (the vendored
   `guitarpro` crate, MIT; changes in `docs/guitarpro.md`). Never use `gscore-gp` types
   elsewhere.
2. **No custom score file format.** Settings and UI state live in separate config files.
3. **Layout is headless:** `gscore-layout` produces `Vec<DrawOp>` with semantic color
   tokens, never RGB.
4. **Theming:** light and dark palettes; monochrome SVG icons recolored by the theme.
5. **Thin, data-driven UI:** UI state is serializable data; UI code never mutates the model,
   all actions go through commands.
6. **Every edit is a command** (id, label, enabled, parameters, apply, undo): undo, journal,
   keymap, CLI and `panic_hunt` all build on it.
7. **Keymap is data:** keys map to command ids (built-in keymap plus user overrides,
   `craft-keymap`). A binding is a typed character, not a physical key; non-character keys
   by name. Exception: a digit-row key that types no digit (AZERTY) enters its digit
   unless what it types is bound. Test QWERTY, QWERTZ, AZERTY; ignore dead keys and IME
   composition; no AltGr bindings; avoid browser-reserved chords; conflicts and unknown ids
   are user-visible errors with the default keymap as fallback. **Never write a shortcut as
   text:** every menu, tooltip, dialog and help looks the key up from the keymap when drawn
   (`toolbar::menu_shortcut`, `toolbar::key_hint`, menu entries via `action_button`). Only
   the interface zoom (`Ctrl+Shift` with `+`, `-`, `0`) is fixed text, with a comment.
8. **Playback behind the `Player` trait** (`gscore-play`), implemented in `gscore-audio`
   for MIDI out, the native synth and the browser worklet.
9. **Audio thread rules:** the audio callback never allocates, locks, does I/O or panics;
   events arrive through a bounded lock-free queue.
10. **MIDI channel allocation:** `ChannelAllocator` in `gscore-play`. One channel per track;
    first drum track on channel 10, further drum tracks on own channels in the built-in
    synth, moved to 10 for MIDI out and files (`Sequence::general_midi`). Bends and slides
    borrow a free channel (copy program, volume, pan; reset; release); degrade gracefully
    when channels run out.

### Portability (the browser build)
- `gscore-gp`, `gscore-model`, `gscore-io`, `gscore-layout`, `gscore-play`, `gscore-edit`,
  `gscore-audio` and `gscore-worklet` compile for `wasm32-unknown-unknown` (checked by
  `cargo xtask layers`).
- There: no `std::fs`, `std::thread`, `Instant` or `SystemTime`; pass such capabilities in
  through small traits implemented in `gscore-session` or `gscore-app`.
- `gscore-io` works on bytes, not paths; file system work belongs to `gscore-session`.
- Don't rely on `catch_unwind` in core logic: a wasm panic aborts the instance.

### Notation
SMuFL fonts (Bravura), glyphs by SMuFL name, engraving values from the font metadata, not
magic numbers. MuseScore is the visual benchmark (compare, never copy).

### Saving
- GP7+ (`.gp`) first; older formats once their round trips pass.
- **Preserve unknown data** through load and save; where impossible, report what is lost.
- **Safe save:** temp file plus atomic rename; a `.bak` of a file another program wrote
  last (the desktop app) or of the original on first overwrite (the CLI); re-read and
  compare after writing, and tell the user about differences.
- Warn before saving into an older format; default to Save As for files from another format.

## 6. Testing and definition of done

A task is done only when `cargo xtask ci` passes (fmt check, clippy `-D warnings`, workspace
tests in a sandbox like the CI runner, `cargo xtask layers`). Never report CI green without
it. Tests needing a device or SoundFont bring their own or skip. Windows/macOS code is also
linted for those targets (`docs/development.md`). Don't make extra target folders; a full
build is tens of GB.

Also, when relevant:
- commands changed: `cargo test -p gscore-edit --test panic_hunt`, and every place offering
  the command shows its key from the keymap (decision 7)
- importers, exporters, `gscore-gp` or `gscore-model` touched: `cargo xtask corpus` (a save
  loss is fixed or given a verdict in `gscore-io/src/audit.rs`, never silenced)
- hot paths: `cargo xtask bench`, numbers in the devlog
- browser build: `cargo xtask web --smoke`

Required tests besides section 2: model invariants; apply-then-undo equals the original (one
shared helper); import summaries for `testdata/`; GP round trips; layout SVG goldens
(`GSCORE_UPDATE_GOLDEN=1`, only with the maintainer's approval); app snapshots with
`egui_kittest` (`UPDATE_SNAPSHOTS=1`, look before accepting); playback timings against
Guitar Pro's `.mid` exports.

## 7. Workflow spec

The command ids and their keys: `docs/workflow.md`. **Do not guess keys.**

## 8. Sound

MIDI out and `.mid` export; internal SoundFont synth (`rustysynth`, also as the browser's
AudioWorklet) for drums, other instruments and fallback; modelled guitars and basses
(`gscore-guitar`, M22); CLAP/VST3 plugins (M24).

## 9. Milestones

One at a time; stop and summarize after each. Status list: `docs/milestones/README.md`;
ideas: `docs/milestones/backlog.md`.

## 10. Dependency rules

- Reuse dependencies already approved for the project without asking again, including
  when another workspace crate needs them. Keep the layer rules in section 5.
- Before introducing a new dependency, ask the maintainer and explain what it does,
  its license, maintenance and how it handles untrusted input.
- Allowed by default: MIT, Apache-2.0, BSD, ISC. **Flag GPL, LGPL and anything else.**
- Avoid C/C++ dependencies unless the maintainer agrees.

## 11. Decisions

Project-wide only; milestone decisions are in their files in `docs/milestones/`.

- License MIT. Fonts: Bravura and Noto Sans (SIL OFL 1.1) in `assets/fonts/`.
- Approved dependencies (no need to ask again): `pdf-writer` + `subsetter`; `clack-host`,
  `clack-extensions`, `clack-plugin`, `vst3`; craft-libs (pinned by git commit) where it
  fits; craft-audio's symphonia fallback (MPL-2.0); `gtk4`, `webkit6`, `libloading`, `wry`;
  `sha2`, `craft-tar`, `flate2`, `craft-zip`, `ureq`; `diffy`.
- Performance budgets (release): key press to new layout within 16 ms, opening a file
  within 2 s; `cargo xtask bench` checks them.
