# AGENTS.md: guide for AI agents and contributors

## 🚨 AGENT PROTOCOL (Read First)
To avoid execution errors and "weird behavior," all agents must follow these three rules:
1. **TOOLING:** Follow the strict tool-use protocol in `docs/tool-guide.md`. **Never** mix Top-Level tools (read, write, shell, websearch) and Execute-Only tools (codegraph, rust-analyzer).
2. **STABILITY:** Adhere to the stability rules in Section 2 of this document. No panics, no `unwrap()`, and verify all changes with the required tests.
3. **DIRECT ACTION:** You are an agent with full write access. **Do not provide code for the user to copy-paste.** You must implement changes directly using the `write` and `edit` tools. Saying "I will provide the code for you to add" is considered a task failure.

---

## 1. What this project is

**GuitarScore** is a cross-platform (Linux first, also Windows and macOS) desktop editor for guitar tablature, with a workflow and feel similar to Guitar Pro: fast, **keyboard-only note entry**, a clean modern UI, and solid playback. It opens and saves Guitar Pro files. The command-line name is `guitarscore`.

Not goals: pixel-copying Guitar Pro, full engraving parity with MuseScore, or a DAW.

### Legal / IP rules
- Similar *workflows and shortcuts* are fine. **Never copy Guitar Pro's assets, icons, logos, name, or UI artwork.**
- Do not use code or data from proprietary software. File format knowledge (via the MIT-licensed `guitarpro` crate, now integrated as `gscore-gp`, and public documentation) is fine for import/export.
- **Do not copy code from GPL-licensed projects** (MuseScore, TuxGuitar, and others) unless the maintainer explicitly decides on a compatible repository license. Studying their *behavior and output* as a reference is fine.
- Test and demo scores must be created by the maintainer or be clearly permissively licensed. Never commit copyrighted tabs.
- Every third-party asset (font, icon, soundfont, sample) keeps its license file next to it and gets a row in `THIRD_PARTY.md` (path, title, author, source, license) in the same change. Check licenses before bundling; do not guess.

**GuitarScore must never crash, never panic, and never lose the user's work.** A user who forgets to save must still get everything back after any failure. This outranks features, speed, and elegance. **A known crash bug blocks new feature work:** fix it before building on top.

A malformed file, a bad command parameter, a corrupt settings file, an odd keystroke, or a full disk must produce an error the user can act on, never a panic.

### Rules for code
1. **Non-test code never panics.** No `unwrap()`, `expect()`, `panic!`, `unreachable!`, `todo!`, or `unimplemented!`. Return the crate's error type and propagate with `?`; use `ok_or(..)?`, `let .. else { return Err(..) }`, `if let`, or `unwrap_or*` only where the fallback is truly correct (never one that silently corrupts a document). **Unfinished or unsupported features return an "unsupported" error.** The only exception is a provably infallible literal: `#[allow(clippy::expect_used)]` plus `.expect("why it cannot fail")`.
2. **Enforced by tooling.** The workspace `Cargo.toml` defines `[workspace.lints]` (denying `clippy::unwrap_used`, `expect_used`, `panic`, `todo`, `unimplemented`, `unreachable`, `indexing_slicing`; enabling `arithmetic_side_effects` in parsing, layout, and sequencing code). **Every crate must contain `[lints] workspace = true`.** `clippy.toml` allows these in tests only (verify the option names for the pinned toolchain). CI and the definition of done run clippy with `-D warnings`.
3. **No `unsafe`.** `unsafe_code = "forbid"` workspace-wide. Any exception needs a written design note, an isolated crate, and the maintainer's approval. The exceptions: `gscore-plugin` loads native plugin libraries and hosts VST3's COM interfaces (maintainer, 2026-11-26 and 2026-11-29; `docs/plugin-hosting.md`), allowed in `src/clap/library.rs`, `src/clap/editor.rs`, `src/vst3/` and the test plugins only; and the Linux GTK host finds and loads `libgscore_gtk.so` and `libEGL.so.1` (maintainer, 2026-12-05; `docs/plan-gtk-video.md`), allowed in `gscore-gtk`'s `src/lib.rs`, `src/egl.rs`, `src/host.rs` and `gscore-gtk-loader`'s `src/lib.rs` only; and the Windows GUI app attaches to the terminal it was started from (`AttachConsole`; maintainer, 2026-12-10), allowed in `gscore-win-console`'s `src/lib.rs` only. All are checked by `cargo xtask layers`.
4. **Input-derived numbers are hostile.** This covers file contents, command parameters, selections, and arithmetic on them. Use `get()` instead of `[i]` or `[a..b]`; slice strings only at char boundaries; use `checked_*` and `saturating_*` for lengths, offsets, durations, and counts; guard division by zero and NaN/inf-to-integer casts; cap allocations that are sized by input.
5. **Bound all recursion and loops** over input-derived structures with depth limits or seen-sets (files can be deep, cyclic, or enormous).
6. **Do not cascade failures.** Handle lock poisoning (`lock().unwrap_or_else(PoisonError::into_inner)`) and treat thread joins as `Result`s.
7. **Third-party code can panic too.** Every call into the Guitar Pro reader in `gscore-gp` (derived from the `guitarpro` crate and not yet held to these lints) and into any other parser of untrusted data happens inside `gscore-io` behind `std::panic::catch_unwind`, converting panics into errors. Fix such bugs in `gscore-gp` with a regression test, and record the change in `docs/guitarpro.md`.
8. **Commands are transactional.** A command either fully applies or leaves the model unchanged (validate before mutating, or work on a copy).
9. **Never block the UI thread** with file I/O, parsing, or other long work. Use background threads with progress and cancellation. Use bounded queues; cap undo history by memory.
10. **Prove every fix.** Each crash fix comes with a small synthetic regression test that panicked before the fix.

### Containment as a last resort
- Keep `panic = "unwind"` in all profiles (never `abort`).
- Install a panic hook that records diagnostics (message, location, backtrace) to a log file.
- Wrap in `catch_unwind`: command execution (roll back to the pre-command state), importers and exporters, each layout pass, and the per-frame UI update where practical. After a caught panic, write an emergency recovery snapshot and show a friendly notice instead of exiting. This is a safety net, not a licence to panic.
- The audio engine runs on its own thread(s) with the same containment. If audio fails, playback is disabled with a message, and **editing continues**.

### Never lose work
- **Recovery journal:** every applied command is appended to a journal in the recovery directory, plus periodic full snapshots (by command count and elapsed time) written off the UI thread. Writes are atomic or checksummed so a half-written file is detected and ignored.
- **Crash recovery on startup:** if a session did not exit cleanly, offer to restore it from the journal and snapshot.
- **Autosave never overwrites the user's file.** It writes only to the recovery directory. Explicit saves use the safe-save procedure (section 5).
- On window close, SIGTERM, and system shutdown (best effort), write a recovery snapshot and prompt about unsaved changes.
- Crash reports are written locally. Nothing is sent anywhere without explicit consent.

### Stability tests (required)
- **Fuzz and property tests for every importer:** arbitrary and mutated bytes must never panic or hang. Keep deliberately corrupted files in `testdata/corrupt/`.
- **`panic_hunt` test for commands:** iterate over *every* registered command, apply it to varied songs (empty, one measure, huge, unusual tunings) with adversarial parameters (negative, huge, NaN, empty, wrong type). It must return `Ok` or `Err`, never panic, and model invariants must hold. Every new command also comes with a graceful-failure test.
- **Property tests:** random command sequences keep model invariants; undoing everything restores the original song.
- **Recovery test:** kill the process mid-edit, restart, and verify the session is restored.
- **Panic-injection test:** a test-only hook that makes a command or layout pass panic, to verify rollback and the recovery path.
- Every dependency is a potential crash source: prefer well-maintained crates and review how they handle untrusted input.

## 3. Working agreements for agents

- **Keep the tree building at every step.** Sessions can end abruptly; a green tree plus the devlog is how the next session picks up.
- **Devlog:** after each task, append a terse entry to `docs/devlog.md` (what landed, numbers, what is still open). Keep `docs/gaps.md` (ranked known shortfalls) and `docs/parity.md` (checklist of Guitar Pro features: live, partial, missing) up to date when your work changes them, with the date.
- **Pick work in this order:** crashes and data-loss risks, then the current milestone, then `docs/gaps.md`, then parity items that are cheap because the building blocks already exist.
- **Verify UI changes visually.** Render offscreen to PNG with the snapshot example (no window, no focus stealing) and look at the image. Compare tablature layout against the MuseScore reference (section 5).
- **Everything automatable is a command or CLI subcommand.** `gscore-cli` provides headless `info`, `dump` (ASCII tab), `render` (SVG/PDF), `midi`, `play`, `convert`, `edit`, `bench` and `roundtrip-check`, so agents and tests can exercise the whole pipeline without the GUI. `gscore-cli control` and `gscore-cli mcp` drive a running development build through its automation channel (`docs/automation.md`, M26).
- **Project tasks live in `xtask`** (`cargo xtask ci | layers | bench | web`), not in ad-hoc shell scripts.
- **Parallel agents:** use separate target dirs (`CARGO_TARGET_DIR=target/agent-<name>`), put new commands in a new module, keep every `Cargo.toml` valid at all times (write manifests atomically: temp file, then `mv`), make small surgical edits to shared files, and re-read before editing them.
- Ask the maintainer before irreversible or architectural decisions; write a short design note for anything that affects several crates.
- **Branches:** work on a feature branch in the main checkout, never commit on `main`
  (check the branch right before each commit; the maintainer may have merged meanwhile).
  Commit only when the checks in section 6 pass. The maintainer pushes, opens pull requests
  and merges; agents do not.

## 4. Code quality

Write the best idiomatic Rust you can. Use generics, traits, enums, and iterators wherever they earn their place: removing real duplication, enabling tests, or making invalid states unrepresentable. Do not add abstraction speculatively; wait for two or three real uses.

Avoid the "big ball of mud":
- **Small, focused crates and modules**, each with one clear job and a short public API. Keep everything else private (`pub(crate)` or less).
- **Small traits, defined where they are consumed.** No giant "manager" or "service" traits.
- **Composition over hierarchy.** Plain structs, enums, and functions. No god object: the app struct holds state and delegates.
- **Explicit over magic.** No global mutable state, few macros, typed errors in library crates (for example via `thiserror`).
- **Layering is enforced by `cargo xtask layers`** (section 5). No cycles.
- **Soft limit of about 400 lines per file.** Split by responsibility, not by kind of type.
- **Prefer pure functions** for layout, conversion, and sequencing, so they are trivially testable.
- **No instrument assumptions.** Do not hard-code 6 strings, standard tuning, 4/4, a single voice, or ASCII text. Support 4 to 8 strings (bass, extended range), arbitrary tunings, capo, time signature and tempo changes, repeats, multiple voices, and Unicode titles and lyrics. Test with several configurations.
- Public items have rustdoc comments; each module starts with a short comment on its responsibility.
- **At the end of each milestone, review the architecture for creeping coupling** and propose refactors before moving on.

**Performance is a feature.** Layout and rendering must stay incremental: cache layout per measure and per document revision, never relayout or rescan the whole score per frame, and keep key-press-to-screen latency within one frame on large scores. Benchmark heavy paths (layout, import, sequencing) in release mode with a large test score, and record before/after numbers in the devlog.

Communication: the maintainer is new to Rust and reviews the code. After each task, summarize what changed, which files to read first, and any non-obvious design decisions or Rust idioms (briefly). The code itself should not be dumbed down.

## 5. Architecture

Cargo workspace. Layers are listed from lowest to highest; **a crate may depend only on lower layers**, and `cargo xtask layers` (reads `cargo tree`, uses the table in `xtask/src/layers.rs`) fails the build otherwise. A new crate must be registered there.

```
guitarscore/
  Cargo.toml                 # workspace, [workspace.lints]
  rust-toolchain.toml        # pinned toolchain (with rustfmt, clippy, the wasm target)
  clippy.toml, kittest.toml  # lint options for tests; snapshot tolerance
  AGENTS.md, CLAUDE.md, THIRD_PARTY.md, LICENSE, README.md
  docs/                      # architecture, development, usage, web, parity, gaps, devlog,
                             # guitarpro (the vendored reader's changes), guitar-modelling
  testdata/                  # maintainer's own test songs with Guitar Pro's PDF and MIDI export;
                             # testdata/corrupt/ for broken files
  corpus/                    # gitignored: the maintainer's larger private collection
  assets/                    # fonts/ (Bravura, Noto Sans), soundfonts/ (licenses only)
  packaging/                 # desktop file and app icon (AppImage)
  web/, docker/, Dockerfile  # the browser build's page, worklet and service worker; nginx
  xtask/                     # project tasks: layers, ci, bench, web, tones, corpus
  crates/
    gscore-version/           # L0: the build version baked in at compile time
    gscore-gp/                # L0: Guitar Pro song data + reading/writing GP3-5, GPX, GP7+ (derived from guitarpro, MIT)
    gscore-model/             # L1: document model (wraps gscore-gp's song), positions, queries, edits, invariants
    gscore-gtk-loader/        # L1: finds and loads libgscore_gtk.so beside the app; the eframe window is the fallback
    gscore-win-console/       # L0: lets the Windows GUI app print to the terminal it was started from (one unsafe call)
    gscore-io/                # L2: GP files <-> model: format detection, limits, catch_unwind (bytes in, bytes out; no file system)
    gscore-layout/            # L2: model -> positioned draw ops (pages, systems, notation, tab), SVG and PDF. No GUI imports.
    gscore-play/              # L2: performance (engine-neutral notes), MIDI sequence derived from it, channel allocator, metronome, SMF export, Player trait. No device crates.
    gscore-guitar/            # L2: modelled strings (digital waveguides, M22); no dependencies, render never allocates.
    gscore-plugin/            # L2: CLAP and VST3 plugin hosting (native only, M24); the one crate allowed `unsafe` (docs/plugin-hosting.md).
    gscore-automation/        # L2: the local control channel (native only, M26): JSON-lines protocol, token, loopback server and client, PNG/WAV helpers (docs/automation.md).
    gscore-edit/              # L3: cursor, selection, clipboard, commands, undo/redo, keymap
    gscore-audio/             # L3: output backends (midir, cpal, rustysynth) implementing Player; the tuner
    gscore-update/            # L3: self-update (native): detection, bounded download, archive safety, journalled swap
    gscore-session/           # L4: open, safe save and export, recovery journal, autosave, settings files
    gscore-worklet/           # L4: the browser's AudioWorklet synthesizer (wasm only)
    gscore-cli/               # L5: headless tool (info, dump, render, midi, play, convert, edit, bench, ...)
    gscore-app/               # L5: egui/eframe application (desktop and browser); the `guitarscore` binary
    gscore-gtk/               # L6: the Linux GTK 4 + WebKitGTK window (egui in a GLArea, video in an overlay); unsafe for EGL and raw handles
```

Dependency restrictions enforced by the layers check: only `gscore-app` and `gscore-gtk` may use egui, and only `gscore-app` may use eframe, winit, rfd or `wry` (the Windows/macOS system web view); only `gscore-gtk` may use `gtk4`, `gdk4`, `gdk4-x11`, `webkit6` or `egui_glow`; only `gscore-audio` may use `cpal`, `midir`, or `rustysynth`; only `gscore-plugin`, `gscore-gtk` and `gscore-gtk-loader` may use `clack-*` or `libloading`; nothing below `gscore-app` may use a GUI crate; only `gscore-model` and `gscore-io` may use `gscore-gp` (and only `gscore-io` may use `gscore_model::interop`).

### Key design decisions

1. **Document model.** The `guitarpro` crate (MIT) reads and writes GP3-5, GPX, GP7+, MusicXML and MuseScore files and has its own score model. Since the app saves back to GP files, converting to a separate model risks silently dropping any field we do not map. **Default plan: use the crate's model directly**, wrapped by `gscore-model` with helper methods (queries, position types such as track/measure/voice/beat indices, invariant checks). Introduce our own data structures only where the editor demonstrably needs them. **Decision gate at M2:** evaluate the crate against the maintainer's real files, including corrupted ones. Because the crate is young and single-maintainer, the plan allows **vendoring it into the workspace** (MIT), in particular to fix panics. Never scatter direct uses of the crate's types across the code base; go through `gscore-model`.
   **Decided (2026-11-01):** `gscore-model` wraps the crate's song model. The crate was vendored to fix data-loss bugs and then integrated as our own crate `gscore-gp` (unused parts removed); origin, license and every change are in `docs/guitarpro.md`.
2. **No custom score file format.** The score is saved as a GP file (see "Saving"). User settings and UI state (theme, keymap, recent files, window layout) live in separate serializable config files, never inside score files.
3. **Layout is headless.** `gscore-layout` turns the model plus viewport settings into a `Vec<DrawOp>` (lines, glyphs, text, rects). Colors are **semantic tokens** (for example `Staff`, `NoteText`, `Cursor`, `Selection`), never hard-coded RGB. The GUI maps tokens to a theme. This keeps layout testable without a window and makes theming a day-one feature.
4. **Theming from day one.** Light and dark palettes defined once. Icons are monochrome SVG recolored by the theme. (Black icons on a dark theme are unusable; do not ship that.)
5. **The UI is thin and data-driven.** UI state is plain serializable data, so it can be saved, restored after a crash, and inspected by tests. All actions go through commands; UI code never mutates the model directly.
6. **Every edit is a command.** Commands have an id, label, `enabled`, parameters, `apply`, and `undo`. They power undo/redo, the recovery journal, the keymap, the CLI, and the `panic_hunt` test.
7. **Keymap is data.** Keys map to *command ids*: a built-in keymap (names in section 7) and the user's overrides in the settings, kept by `craft-keymap` (M26). **A binding means a typed character, not a physical key position.** Letters, digits, and symbols are bound by the character the user's layout produces (for example `C`, `+`, `5`); non-character keys (arrows, Enter, Tab, Backspace, Escape, F-keys) are bound by name; modifiers combine with either. One exception (maintainer, 2026-12-03): a digit-row key that types no digit (AZERTY's `&é"'(` row) enters its position's digit, unless what it types is bound itself (AZERTY `-`). Rules:
   - Use the logical key or text events the GUI toolkit provides; verify how egui reports them (it may offer both logical and physical key information).
   - Test the keymap on QWERTY, QWERTZ, and AZERTY layouts, including characters that need Shift or AltGr (on some layouts `+`, `-`, or even digits need Shift; fret entry must still work, and the numpad is an alternative).
   - Dead keys and IME composition must never be interpreted as commands; in note-entry mode ignore composition events.
   - Do not bind keys with AltGr, and avoid browser-reserved combinations (new tab, close tab, and similar) in case a web build happens.
   - The keymap loader reports conflicts and unknown command ids as errors shown to the user, never as panics, and falls back to the default keymap.
   - **Never write a shortcut as text.** Every place that shows a key — menus, tab and empty-strip menus, toolbar and palette tooltips, dialogs, the empty workspace, in-app help — looks it up from the keymap when it is drawn (in `gscore-app`: `toolbar::menu_shortcut` for the one key a menu shows, `toolbar::key_hint` for a tooltip), so a user's override shows at once. A menu entry for an action goes through `action_button`, never a plain button. The only fixed chord text is what the app reads itself and the keymap cannot own (the interface zoom, `Ctrl+Shift` with `+`, `-` and `0`), and the code says so in a comment. A test rebinds an action and reads its menu again (`menus_show_every_key_from_the_keymap_and_follow_a_rebind`); `docs/usage.md` lists the defaults and is documentation, not the app.
8. **Playback behind a trait.** `gscore-play` defines the `Player` trait (load a sequence, play, pause, seek, stop, tempo scale, live events, replace); `gscore-audio` implements it for a MIDI port, the native synthesizer and the browser's worklet. See section 8.
9. **Audio thread rules** (internal synth). The audio callback must not allocate, wait on locks, do I/O, or panic. Send events through a bounded lock-free queue or channel.
10. **MIDI channel allocation.** `ChannelAllocator` in `gscore-play`, not in the model. Default: one channel per track; the first drum track on channel 10 (index 9, General MIDI), further drum tracks on channels of their own, played as drums by the built-in synthesizer (our RustySynth fork) so each has its own mixer strip, and moved to channel 10 for MIDI output and MIDI files (`Sequence::general_midi`). Notes needing independent pitch bend or slide borrow a free channel temporarily (copy program, volume, pan; reset bend afterward; release). If channels run out, degrade gracefully instead of failing. Verify the internal synth's channel support (expected 16) before designing around more.

### Portability (the browser build)
A browser (WebAssembly) build exists since 2026-11-04 (`docs/web.md`). These rules keep it working:
- **The core crates must compile for `wasm32-unknown-unknown`:** `gscore-gp`, `gscore-model`, `gscore-io`, `gscore-layout`, `gscore-play`, and `gscore-edit`; so must `gscore-audio` and `gscore-worklet` (the browser's synthesizer). `cargo xtask layers` runs `cargo check --target wasm32-unknown-unknown` on them.
- In those crates, **no direct use of `std::fs`, `std::thread`, `std::time::Instant`, or `std::time::SystemTime`** (the time types panic on that target as far as we know; verify). Pass such capabilities in through small traits (for example `Clock`, `Storage`, `BackgroundRunner`) implemented in `gscore-session` or `gscore-app`.
- **`gscore-io` works on bytes, not paths:** bytes in, `Song` out, and `Song` in, bytes out. File system work (safe-save, backups, recovery journal files) belongs to `gscore-session`.
- **Do not rely on `catch_unwind` in core logic.** On `wasm32-unknown-unknown` a panic aborts the instance by default, so the never-panic lints and rules in section 2 are the primary defense; containment is only a native safety net.
- The browser build opens with a file picker and saves with a download, keeps settings in browser storage, plays through the internal synth in an AudioWorklet (no MIDI output), and has a smaller feature set than the desktop app (`docs/gaps.md`).

### Notation fonts (SMuFL) and visual quality
- Use **SMuFL-compliant fonts** (for example Bravura, or Leland as used by MuseScore). Check each font's license (typically SIL OFL) before bundling.
- Refer to glyphs **by SMuFL name** (via the SMuFL `glyphnames.json`), not by raw code point. Draw ops carry the name; the renderer resolves it.
- Use the font's **metadata JSON** (bounding boxes, anchors, engraving defaults such as staff line and stem thickness) in layout instead of magic numbers.
- **Fret numbers:** MuseScore draws them by default with an ordinary text style ("Tablature fret number") and offers bundled tab-specific fonts as an alternative. Follow the same approach: a normal OFL text font by default, configurable later. Use SMuFL tab glyphs (such as tab clefs) where they exist. Verify against the SMuFL specification.
- **MuseScore as the visual benchmark.** Its tablature and scores look great, and GuitarScore should reach comparable polish: spacing, line thickness, fret number placement over staff lines, beam and stem proportions, margins. The maintainer exports the same song from MuseScore; layout work is compared visually against it. Do not copy MuseScore's code (GPL).
- Font loading uses the GUI's custom-font mechanism and stays inside `gscore-app`.

### Saving
- Primary save format: **GP7+ (`.gp`) first**. Add `.gp5`, `.gp4`, `gp3` and `.gpx` writing once round-trip tests pass for it. Re-check the crate's current status before deciding.
- **Preserve unknown data.** Fields we do not edit (for example sound-engine data) must survive a load-save cycle unchanged where the crate allows it. Where it cannot, report exactly what would be lost.
- **Safe save:** write to a temporary file and rename atomically; keep a `.bak` of a file another program wrote last (the desktop app; its own `.gp` saves carry a `Content/GuitarScore` entry and get none; decided 2026-12-10) or of the original the first time a file is overwritten (the command-line tool); after writing, **re-read the saved file and compare it with the in-memory song**, and tell the user if anything differs.
- Saving into an older format than the one the file was opened in can lose features. Warn before doing so, and default to "Save As" for files opened from a different format.
- No custom score format unless a concrete need appears; if it does, write a short design note first and get the maintainer's approval.

## 6. Testing and definition of done

A task is done only when `cargo xtask ci` passes. It runs:

```
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --no-fail-fast   # on Linux in a sandbox shaped like the CI runner
cargo xtask layers        # dependency graph, lints, std usage, wasm checks
```

The tests run as GitHub's runner runs them: no sound card, no SoundFont, no settings
(bubblewrap hides them; `--no-sandbox` turns that off). Never report CI as passing without
this run. A test that needs a device or a SoundFont brings its own or skips itself.
Code for Windows or macOS is also linted for those targets (`docs/development.md`).

Disk: a full build of the workspace is tens of GB, and cargo never deletes old builds.
Don't make extra target folders (a second `--target-dir`, a copy of the repo); a git
worktree has its own `target`, so remove the worktree (`git worktree remove`) once its
branch is merged. `cargo xtask ci` warns when `target/` passes 40 GB.

Also, when relevant:
- commands added or changed: `cargo test -p gscore-edit --test panic_hunt` (part of the
  workspace tests, worth running on its own while working), and every menu, tooltip or button
  that offers the command shows its key from the keymap, never as typed text (AGENTS.md
  section 5, decision 7)
- importers, exporters, `gscore-gp`, or `gscore-model` touched: check the maintainer's files in
  `corpus/` by hand (`gscore-cli info`, `render`, `midi`), and run `cargo xtask corpus`:
  it saves every GP7 file in `testdata/` and `corpus/` again and fails if a save loses
  something that has no verdict yet (`gscore-cli audit`, the verdicts in
  `gscore-io/src/audit.rs`). A loss is fixed in the writer or reader, or given a verdict
  with its reason; never silenced
- hot paths touched: `cargo xtask bench` and record the numbers in the devlog
- the browser build touched: `cargo xtask web --smoke`

Required kinds of tests (in addition to the stability tests in section 2):
- **Model:** unit tests for invariants (beat durations fill measures, valid fret and string ranges).
- **Commands:** apply then undo must equal the original song. Write one shared helper and use it in every command's tests.
- **Import:** parse each file in `testdata/` and compare against expected summaries (track count, measure count, note counts, tempo). The maintainer compares against Guitar Pro manually and records the expected values.
- **Round trip:** load, save to GP, load again; the musical content must be equal, and unsupported features must be reported, not silently dropped.
- **Layout:** render `DrawOp`s to **SVG** and compare against golden files in `crates/gscore-layout/tests/golden/` (`GSCORE_UPDATE_GOLDEN=1` rewrites them). Update goldens only with the maintainer's approval of the visual change.
- **App:** snapshot tests with `egui_kittest` in `crates/gscore-app/tests/snapshots/` (`UPDATE_SNAPSHOTS=1` rewrites them; `kittest.toml` sets the tolerance); look at a changed snapshot before accepting it.
- **Playback:** convert a small song to MIDI events and assert timings and notes; the `.mid` files Guitar Pro exported in `testdata/` are the reference.

## 7. Workflow spec

This is the heart of the project. List the actions you do constantly in Guitar Pro. Each becomes a named command in `gscore-edit`. **Do not guess keys.** Leave the key column empty until the maintainer fills it in.

| Command id | What it does | Default key | Notes |
|---|---|---|---|
| `cursor_left` / `cursor_right` | move cursor to previous/next beat | Arrow Left / Arrow Right | |
| `cursor_measure_start` / `cursor_measure_end` | first/last beat of the bar (its start when empty) | Home / End | |
| `cursor_home` / `cursor_end` | start/end of the tab (track) | Ctrl+Home / Ctrl+End | |
| `select_all` | select every bar of every track | Ctrl+A | copy, cut and delete then act on the whole song |
| `cursor_up_string` / `cursor_down_string` | move cursor between strings | Arrow Up / Arrow Down | |
| `enter_fret` | type a fret number on the current string  | [0-9] | For multi-digit numbers there is a small time window ~0.5s in which a second digit can be provided |
| `set_duration` | set note/beat duration | + / - | Plus makes the note shorter, minus makes it longer |
| `insert_beat` / `delete_beat` | add/remove a beat | insert / delete | Using `cursor_right` also adds a bit if the last note in the bar is reached and the bar is still not complete |
| `insert_measure` / `delete_measure` | add/remove a bar | ctrl+insert / ctrl+delete | Also works over multiple bar selections |
| `copy` / `cut` / `paste` | on selection (beats or bars) | ctrl+c, ctrl+x, ctrl+v | As Guitar Pro: pasted beats replace the selected beats whatever their size (extra copied beats are added, extra selected ones removed); with only the cursor, copy takes its beat and paste inserts after it. Copy then paste with a selection of every track unchanged duplicates the bars after it (a one-track bar selection, as the score makes, is pasted over); `copy_all_tracks` (ctrl+shift+c) copies every track's bars (of a beat selection in the score: the whole bars it touches); `paste_around` (ctrl+shift+v or ctrl+shift+Insert) asks before or after the selection or at a bar typed in, whether to add or overwrite the bars there, how many copies, and which of their time signatures, tempo, sections and texts come along |
| `undo` / `redo` | there history should not be limited and ideally persisted | ctrl+z / ctrl+y | |
| `play_pause` / `stop` | Starts / stops the playback | space | |
| `clear_note` | remove the note on the cursor's string | | unbound |
| `previous_measure` / `next_measure` | cursor to the first beat of the previous/next bar | Ctrl+Left / Ctrl+Right | |
| `save` | save the file | ctrl+s | |
| `close_tab` | close the active tab (asking about unsaved changes) | ctrl+w | Leaves an empty workspace when the last tab closes |
| `edit_beat_text` | text written above the current beat | t | the dialog's text field takes the keyboard at once (Guitar Pro's shortcut) |
| `toggle_step_entry` | step entry on/off: every note, chord or rest entered moves the cursor on (M23) | N | as MuseScore's note input; also a button beside the voices in the edit palette's Note input, and the Tools menu. In the mode: a-g notes by name, A-G into the chord, alt+digit a fret into the chord, r a rest, Escape leaves |

## 8. Sound plan

Each stage plugs in behind the `Player` trait:

1. **MIDI output** (`midir`) and `.mid` export. Done (M7).
2. **Internal synth:** `cpal` + `rustysynth` (SoundFont) for sound without external setup;
   also in the browser as an AudioWorklet. Done (M9, browser 2026-11-04). It stays for
   drums, other instruments and as the fallback.
3. ~~Sampled libraries (SFZ)~~: set aside (maintainer, 2026-11-03) in favour of stage 4.
   Plugin hosting (CLAP, later VST3) is M24, the current milestone (2026-11-26).
4. **Physically modelled guitars and basses:** a pure-Rust string model (digital
   waveguide) that plays every technique, with pickup, amp, cabinet and body stages.
   Design note: `docs/guitar-modelling.md`; milestone M22, the current one.

## 9. Milestones (one at a time; stop and summarize after each)

Headless editing and saving came before the UI (maintainer decision, 2026-11-01): features are
built and tested through the command layer and the CLI first, and the UI drives the same
commands. Details of every step are in `docs/devlog.md`; known shortfalls in
`docs/gaps.md`; feature status against Guitar Pro in `docs/parity.md`.

### Done

- **M0** (2026-11-01): workspace, toolchain pin, workspace lints, `xtask layers` with the
  wasm check, CI.
- **M1** (2026-11-01): `gscore-model` wraps the Guitar Pro song model.
- **M2** (2026-11-01): import of GP3-5, GPX and GP7 through `gscore-io` (with
  `catch_unwind`); `gscore-cli info`, `dump`, `roundtrip-check`; the `guitarpro` crate
  vendored and integrated as `gscore-gp`.
- **M3** (2026-11-01): safe save as GP7 (atomic, `.bak`, read back and compare).
- **M4** (2026-11-01): commands with undo in `gscore-edit`, `panic_hunt`,
  `gscore-cli commands` and `edit`.
- **M5, M6** (2026-11-01): headless layout (tab and standard notation, SMuFL, SVG goldens)
  and the egui app with light and dark themes and the snapshot example.
- **M7** (2026-11-01): MIDI output and `.mid` export; bends and slides on borrowed channels.
- **M8** (2026-11-01): keyboard editing in the app through the keymap.
- **M9** (2026-11-02): internal SoundFont synthesizer.
- **M10** (2026-11-02): performance budgets (16 ms per edit, 2 s to open) and
  `cargo xtask bench`.
- **M11** (2026-11-02): recovery journal, crash recovery, autosave.
- **M12-M16** (2026-11-02 to 11-03): app shell and settings, track and song grid with the
  mixer, edit palette with selection and every effect, track panel, app design.
- **M17** (2026-11-03 to 11-05): layout polish: bends and whammy, repeats and endings,
  dynamics, grace notes, voices, drum notation, chord diagrams, clefs, free time, bar
  repeats, octave signs, slash notation.
- **M21** (2026-11-03 to 11-05): pages and page setup, breaks, multi-track systems with
  editing across staves, five score views, PDF export.
- Pulled forward from M18-M20 and done: play from a selection and loop it, count-in (1-4
  bars, also before each loop pass) and metronome with its own click, every technique
  played (vibrato, let ring, palm mute, grace notes, trills, whammy, swing, strokes),
  export to MIDI and GP7/GP6/GP5/GP4/GP3, the browser build, release packages (Linux
  tarball and AppImage, Windows, macOS) with a bundled SoundFont.
- **Release v0.1.0** (2026-11-06).

### Current

- **M24: Plugin hosting** (maintainer, 2026-11-26: now; M22 waits for the maintainer's ear, M23
  for the maintainer to try it). Design note: `docs/plugin-hosting.md`. Plugins as the sound
  source of a track (an instrument fed the track's notes, beside SoundFont, modelled
  strings and MIDI out) and as blocks of a sound chain (track, drum part, bus, master).
  Desktop only.
  - Formats: CLAP first, then VST3 (its SDK is MIT since VST 3.8; built 2026-11-29). VST3 through the `vst3`
    crate's bindings and our own host code in `gscore-plugin`, its unsafe confined to that
    module (maintainer, 2026-11-27). Not VST2 (its SDK cannot be licensed).
  - `unsafe` approved by the maintainer (2026-11-26) for this, in the isolated crate
    `gscore-plugin` only, with a comment at each place saying it is the exception and
    why. Dependencies approved: clack (`clack-host`, `clack-extensions`; `clack-plugin`
    for the test plugin), MIT/Apache-2.0, on crates.io.
  - Never crash: a plugin that faults must not take the app down, so plugins run in a
    separate host process (shared-memory audio, a watchdog, a plugin that died is
    bypassed with a message and can be restarted). Scanning runs in the background, in
    that process too, and plugins that crash while scanned go on a blocklist.
  - Plugin editors (maintainer, 2026-11-26, replacing "no editor windows"; users expect them):
    a floating window owned by the host process, X11 through XWayland on Linux (the app
    stays native Wayland), a native window on Windows and macOS. The plugin's parameters
    are also drawn in egui in the Sound chain window, styled like the built-in blocks,
    with search and favourites, always available (the fallback without an editor or an X
    server).
  - Engine: `gscore-guitar` stays pure and wasm-clean (the plugin block comes in from
    `gscore-audio` on native builds); the plugin's latency is compensated so buses and
    sends stay in time; tempo and transport go to the plugin; WAV export and
    `gscore-cli wav` render offline; changes of sample rate and block size handled.
  - Saving: the plugin's state is an opaque blob kept with the tone or the song state,
    not in the GP file. A song opened where the plugin is missing falls back
    (SoundFont, or the block bypassed) with a message the user can act on, as a missing
    SoundFont does.
  - Steps: 1 a CLAP effect, headless (*done 2026-11-26*: `gscore-plugin`,
    `gscore-cli plugins --check`); 2 the plugin block in a sound chain (in process,
    experimental; *2a-2c done 2026-11-26*: track chains, parameter view, saved with the
    tone; master, drum parts and buses *2026-11-29*); 3 the host process, watchdog and scanning (*built 2026-11-27*: a process per plugin,
    pipes, watchdog, Restart; blocklist *2026-11-29*); 4 editors (*built 2026-11-27*: floating window of the plugin's own, settings kept); 5 a CLAP
    instrument (*built 2026-11-29*, CLAP and VST3: a track's source, notes and bends
    from the performance, latency made up, offline export, kept with the song); 6 VST3 (*built 2026-11-29*: scanning, effects, parameters and value texts,
    component and controller state, latency, offline, the X11 editor, instruments, a live
    restart on a latency change; Windows (Win32) and macOS (Cocoa) editors *2026-11-30*,
    not yet tried on those machines). Also built 2026-11-29: the
    song's transport for every plugin, bends without note expressions (MIDI dialect, the
    pitch wheel), latency made up on buses and drum parts, CLAP editors kept above on
    Wayland.
  - **Done when:** the maintainer plays a song through CLAP effects and an instrument of their
    choice, opens their editors, saves and reopens it with the same sound, and a crashing
    plugin only bypasses itself.

- **M22: Modelled guitar sound** (maintainer, 2026-11-03, made urgent 2026-11-06: the band's
  songs sound bad on General MIDI; without playback comparable to Guitar Pro's RSE nobody
  will compose with the program. Reference for "good enough": AAS Strum, which is fully
  modelled). Design note: `docs/guitar-modelling.md`. Order decided by the maintainer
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

### Next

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

- **M25: Practice on phones and tablets** (maintainer, 2026-11-20: people may practise away
  from home with a tablet or phone; written down, not scheduled). In the browser build
  (GitHub Pages), no native mobile app. A practice view, not mobile editing: editing
  stays keyboard-first, and egui's touch keyboard on the web (iOS above all) is too
  unreliable to build on.
  - Step 1, find out what breaks: the current site at phone and tablet sizes (headless
    Chromium's device emulation, screenshots in the smoke test) and on real devices
    (iOS Safari, Android Chrome): touch scrolling and pinch zoom in egui, audio starting
    after the first tap (AudioWorklet on iOS), memory while the SoundFont is decoded
    (about 100 MB at the peak), the file picker (cloud storage), installing to the home
    screen.
  - Step 2, the practice view, chosen by screen width (and by hand): a compact toolbar
    with only play/pause, the loop, the speed and speed trainer, the count-in and the
    metronome; no side panels or edit palette; the score fitted to the width and moved
    by swiping; a tap on a bar starts there, a second tap makes a loop; touch targets of
    at least 44 px. Tablets in landscape, with a keyboard, may keep the full interface
    with the interface zoom.
  - Step 3, practice helpers: the screen kept awake while playing (Screen Wake Lock
    API), recent songs kept in browser storage so a song opens again without the file
    picker, working offline once installed (the service worker already caches the app
    and the SoundFont).
  - Tests: the practice view laid out at phone and tablet sizes (snapshots), touch
    gestures driven in the browser smoke test, playback started by a tap.
  - **Done when:** the maintainer can open a song on a phone, loop a passage at a lower speed
    and play along, without zooming the page by hand or opening a menu meant for a mouse.
  - *Steps 2 and 3 implemented 2026-11-21* (branch `m25-practice-view`, `docs/devlog.md`):
    checked in headless Chromium only; real devices, touch tests and snapshots still open.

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
    `docs/craft-libs.md` (evaluation, no dependency added) and `docs/automation.md`.
    `gscore-automation` (JSON lines, token, loopback, connection file), `--control` in the
    app (development builds only; refused in a release build), `gscore-cli control` and
    `gscore-cli mcp`. Audio is the app's offline render of the bars (the same engine and
    settings), not a loopback recording of the device; no synthetic clicks or keys yet.
  - *Re-evaluated 2026-12-03* from craft-libs' source (`docs/craft-libs.md`): its UI crates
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
    `docs/handoff-craft-libs.md`, "M26 closed".

- **M27: Play along with a recording or a video** (maintainer, 2026-11-29; written down, not
  scheduled). Align the tab's playback to an audio file or a YouTube video, as alphaTab
  does (github.com/CoderLine/alphaTab, MPL-2.0, TypeScript: study its behaviour and
  docs, copy no code). Its model: sync points pin bars (or beats) to media times, the
  positions in between follow the notation's tempo; the app drives the media (play,
  pause, seek, rate, volume) and the media clock drives the cursor.
  - Step 1, the model: sync points (bar, beat, media time) kept with the song's
    GuitarScore state (not the GP file), a time map from them (piecewise between points,
    the written tempo inside each piece), and its inverse for seeking. Read Guitar Pro 8's
    backing-track sync data if a file has it (check the GPIF format first).
  - Step 2, a local audio file (desktop and web): decoded and played by our engine beside
    the tracks, at the practice speed (time-stretched or pitch-following, decide), the
    cursor following the time map; mute or solo the tab against it.
  - Step 3, a sync editor: a strip under the song grid with the waveform; drag a bar's
    marker to its place in the recording; tap along to place markers while it plays.
  - Step 4, YouTube: only through YouTube's IFrame player API (no downloading: its terms
    forbid it), so it needs a web view. The browser build can lay an iframe over the
    page; the desktop app would need a web view window (wry or similar, a new dependency
    to approve) or opening the browser build. Check YouTube's terms for an embedded
    player in a desktop app first.
  - *Headless groundwork 2026-12-02* (branch `m27-play-along`): `MediaSync`, GP8 sync-data
    exposure and undoable persisted media state; then typed `MediaState` and sync points
    (with repeat pass) retiming playback, no count-in while linked. No media playback, sync
    editor or browser integration yet. Maintainer decisions: no new decoder dependency (WAV/Ogg first), YouTube is
    media-only. Continuation and acceptance checks: `docs/handoff-m27.md`.
  - *Desktop steps 1-3 done 2026-12-03* (merged): recordings decoded with craft-audio and
    played at practice speed, automatic sync (approved by ear), the sync strip and the
    recording in the grid's Master row, markers chosen, moved and pinned with the keyboard
    or a double-click, a GP8 file's own backing track and sync points opened and saved, a
    linked recording embedded in the saved file (`docs/play-along.md`). Open: step 4 (browser, YouTube), `cargo xtask ci` and corpus.
  - **Done when:** the maintainer opens a band song with its recording, places a few markers,
    and the cursor and the tab's playback stay with the recording from start to end, also
    at 75 % speed.

- **M29: Diff and merge tabs in version control** (maintainer, 2026-12-15; written down,
  step 1 first). People who share tabs in a repository edit the same song, and version
  control sees a Guitar Pro file as a binary blob: no readable diff, no merge. GuitarScore
  reads every format into one model, so it can compare songs by their music.
  (`docs/plan-m28.md` proposes an M28 for audio input; this is numbered after it.)
  Maintainer answers (2026-12-15): Subversion through the `svn` command line and
  TortoiseSVN on Windows; the files are GP7/8 (`.gp`); the diff writes notes out in
  words; music in detail, the rest summarised.
  - Step 1, a text diff (the first deliverable):
    - The model compares two songs into structured changes, by track, bar, voice, beat
      and note (in `gscore-model`, beside `compare.rs`, whose `differences` keeps
      checking saves). Bars are lined up by content first (a sequence alignment of
      song-wide bar fingerprints), so four bars added to the intro read as "bars 5-8
      inserted", not as every later bar changed. Tracks are matched by name, then by
      position; added, removed and renamed tracks are reported as such.
    - `gscore-cli diff OLD NEW` prints them: a summary line, then song-wide changes
      (title, tempo, sections, signatures, repeats, lyrics), then per track the changed
      bars, each in words ("bar 17, Rhythm Guitar, beat 3: string 5 fret 7 → 9, palm mute
      added") with the bar before and after as a small ASCII tab. Exit code 0 equal,
      1 different, 2 error, as `diff` does.
    - Sound in detail, after the music (maintainer, 2026-12-15: sound chains and tones
      count), from both places a file keeps it:
      - Guitar Pro's own fields: a track's instrument (program), volume and pan, and
        the sound changes along the song ("bar 33, Lead Guitar: switches to Lead Drive").
      - GuitarScore's sound block in the song's notes (`::GS1:` lines, deflated base64,
        `app/song_state`): decoded, never shown as base64. Per track what plays it
        (modelled strings, SoundFont, plugin, MIDI out and its route), the tone, the
        chain block by block with its knobs ("Lead Guitar: amp gain 4.5 → 6.0, delay
        added in slot 3"), drum kit parts, the compressor send, the playback transpose;
        the song's buses (reverb, compressor, chorus) and the master chain. A plugin's
        own settings are opaque: "plugin settings changed", with its name.
      - Not in the file, so not in a diff: the tone library and settings on each
        machine (`tones.json`, `config.toml`), which plugins are installed.
    - One line each, not field by field: layout (line and page breaks, page setup,
      bars per line), score views, the linked recording or video ("sync points: 3
      moved, 2 added"), file metadata Guitar Pro writes on its own.
    - It works as Subversion's `diff-cmd`: it accepts the arguments `svn diff` passes
      (`-u`, `-L label` twice, then the two files) and shows the labels. The format comes
      from the content, so Subversion's temporary files open; files that are not songs
      fall back to a plain line diff, because `diff-cmd` applies to every file.
    - git as well, in two forms set up through `.gitattributes` (`*.gp diff=gscore`):
      - an external diff driver, `diff.gscore.command "gscore-cli diff"`: git passes seven
        arguments (path, old file, old hash, old mode, new file, new hash, new mode), and
        `/dev/null` for an added or deleted file; `gscore-cli diff` accepts that form
        too. `git diff`, `git log -p` and `git show` then print the full diff.
      - textconv, `diff.gscore.textconv "gscore-cli diff-text"`: one song as stable text,
        one block per bar and track, which git diffs line by line itself. Coarser than
        the full diff (git lines bars up, not GuitarScore), but it reaches `git blame`,
        `gitk`, `tig` and IDEs. Forge web views (GitHub, GitLab) show neither.
    - `docs/diff.md`: setting it up for `svn` (`~/.subversion/config` or
      `svn diff --diff-cmd`) and git. TortoiseSVN gets nothing until step 2 (maintainer,
      2026-12-15).
    - Tests: song pairs built with the edit commands (changed note, inserted and deleted
      bars, added and renamed track, tempo and section changes, layout only), golden
      outputs in `crates/gscore-cli/tests/golden/`, the svn and git argument forms,
      `/dev/null`, `diff-text`, the fallback.
  - Step 2, a diff in the app: `guitarscore --diff OLD NEW [--labels A B]` opens both
    read-only with the song grid coloured (added, removed, changed) and the two versions
    of the chosen bar side by side. TortoiseSVN's Diff Viewer for `.gp` calls it
    (`%base %mine --labels %bname %yname`), since TortoiseSVN expects a window, not text
    on standard output; so does `git difftool`.
  - Step 3, a three-way merge: base, mine and theirs, beat by beat (maintainer,
    2026-12-15). Changes on one side only merge by themselves, also two people's changes
    to different beats of one bar. A beat both sides changed is a conflict shown on the
    grid, settled by choosing mine or theirs for that beat, or for the whole bar at once
    ("take my bar"). Where one side changed a bar's rhythm, its beats no longer line up
    with the other side's: that bar is one conflict, settled for the bar. Entry points: Subversion's conflict files (`.mine`,
    `.rOLD`, `.rNEW` beside the tab, opened in the app as one merge), `svn`'s
    `merge-tool-cmd`, TortoiseSVN's Merge Tool (`%base %theirs %mine %merged`), git's
    `mergetool`, and git's merge driver (`*.gp merge=gscore`,
    `merge.gscore.driver "gscore-cli merge %O %A %B %P"`), which runs by itself during
    `git merge`, `rebase` and `pull`: it writes the merge into `%A` and succeeds when
    nothing conflicts, else leaves `%A` as mine and fails, so git marks the file
    conflicted and `git mergetool` opens the app. The merged file must keep what the model does not hold (layout,
    sounds, sync points), so it is built on one side's file, not re-made from scratch.
    Sound merges per track: a track's sound changed on one side only is taken; changed
    on both, it is one conflict for that track's sound (mine or theirs), as are the
    song's buses and master chain.
  - The fallback line diff uses `diffy` (MIT OR Apache-2.0; maintainer, 2026-12-15;
    `similar` is Apache-2.0 only).
  - The sound block's types and decoder move out of `gscore-app` into a lower crate both
    the app and `gscore-cli` use (maintainer, 2026-12-15), so the diff names every knob
    from one definition. Which crate (`gscore-session` or a new small one) is decided
    when building, by what those types pull in.
  - An added or removed track is one line: its name, instrument and tone name; its bars
    and chain are not listed (maintainer, 2026-12-15).
  - **Done when (step 1):** `svn diff --diff-cmd gscore-cli` on a `.gp` file that two
    people changed shows in words which bars, beats and notes changed, inserted bars read
    as inserted, and a plain text file in the same commit still diffs normally.

### Still open from earlier milestones

- **M18 (playback):** a speed slider, export to audio (WAV), fermatas and
  D.C./D.S./coda in playback; previous/next bar during a count-in should count in again
  instead of stopping. *Done 2026-11-06:* speed 50-120 % and a speed trainer, WAV export
  (desktop and `gscore-cli wav`), fermatas, D.C./D.S./coda/fine, count-in navigation.
- **M19 (SoundFonts):** a quality check by ear of the bundled FluidR3 GM (desktop) and
  GeneralUser GS (browser); a smaller default for the source build.
- **M20 (release):** signing and notarizing (Windows, macOS), the macOS file-dialog fix
  (`docs/gaps.md`), the name check (section 11), a user guide, a public test-file set,
  the real app icon (placeholder for now). *Done 2026-11-13:* SHA256SUMS with every
  release and an update check (asked at the first start, daily after a yes, Help › Check
  for updates). *Changed 2026-12-09* (maintainer): the check now offers "Download and
  replace" for an AppImage, an extracted folder or a macOS bundle the user owns; it
  downloads nothing before the click, verifies SHA-256, stages beside the install, swaps
  through a journal with `.old` files and one probation start, and refuses package-managed,
  read-only and unknown copies. *2026-12-11* (maintainer): the release's SHA256SUMS is
  signed (minisign, Ed25519; the key is the release workflow's `GSCORE_RELEASE_KEY` secret,
  `cargo xtask release-key` / `sign`), and the app installs only checksums signed by a key
  in `gscore-update`'s `RELEASE_KEYS`. Signing/notarization of the apps is still open.
- **M21 backlog** (maintainer, 2026-11-05): native printing, a bracket or brace, rotated names
  on later pages, the bars-per-line limit and the Settings preview for several tracks,
  remembering the shown tracks, moving multitrack breaks when bars are inserted or
  deleted.

### Backlog

- Pitched tracks without strings (voice, synth, piano, strings): notes keep their own
  pitch (GP7's `Midi`/`ConcertPitch`), standard notation only, no "?" for leftover
  negative frets.
- Second staves (a piano's or synth's bass staff): read, kept and played since
  2026-11-13; drawing and editing them followed the same day. Lyrics (read,
  shown, edited).
- Beat text colliding with high notes in the notation.
- Fuzzing with `cargo-fuzz`, a fretboard view, MusicXML import
  and export.

## 10. Dependency rules

- Ask before adding any dependency. State what it does, its license, its maintenance status, and how it handles untrusted input and failure.
- Allowed licenses by default: MIT, Apache-2.0, BSD, ISC. **Flag GPL, LGPL, and anything else** before use.
- Avoid C/C++ dependencies unless the maintainer agrees. System audio libraries needed by `cpal` (for example ALSA development headers on Linux) are acceptable; document them in the README.

## 11. Open questions and decisions

Open:
- Name availability for GuitarScore (GitHub, crates.io, domain) before wider publicity.

Decided:
- The repository license is MIT.
- Recordings for M27 are decoded with craft-audio (craft-libs, MIT OR Apache-2.0, git
  commit pin); its symphonia fallback (MPL-2.0, unmodified) for Ogg Vorbis and FLAC is
  accepted (2026-12-02).
- Bravura (with its metadata) as the music font, Noto Sans as the text font, both SIL OFL
  1.1 in `assets/fonts/` (2026-11-01).
- Performance budgets: from a key press to the new layout within 16 ms, opening a file
  within 2 s, in release builds; `cargo xtask bench` checks them (M10, 2026-11-02).
- PDF writing with `pdf-writer` + `subsetter` (MIT/Apache-2.0, pure Rust); printing
  happens from a PDF viewer, native printing later (2026-11-03).
- Self-update dependencies (2026-12-09, maintainer): `sha2` (MIT/Apache-2.0) for the
  release checksum, `craft-tar` (craft-libs, MIT/Apache-2.0) for `.tar.gz` members, and
  `flate2` (MIT/Apache-2.0, already in the tree through `craft-zip`) for gzip. ZIP uses
  the already-pinned `craft-zip`; HTTP uses the `ureq` the update check already had.
- A browser build exists (2026-11-04); the portability rules in section 5 keep it working.
