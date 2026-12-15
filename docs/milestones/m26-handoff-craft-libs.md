# Handoff: adopting craft-libs (M26), what is left

**Closed 2026-12-03.** Every item below is done or decided; see "M26 closed" at the end for
what the maintainer still tries by hand. The rest of this file is the record.

State on 2026-12-03, branch `m26-craft-libs` (local, not merged, not pushed). The
evaluation and the accepted plan are in `docs/milestones/m26-evaluation-craft-libs.md` ("Proposal for M26", accepted
by the maintainer in full on 2026-12-03). Each finished step has a **Done:** paragraph there
and an entry in `docs/devlog.md`; read both before starting.

## Ground rules for this work

- **Pin.** Every craft crate comes from
  `git = "https://github.com/storytold/craft-libs", rev = "092a2c6be3e16c3fd9f34e5c8e1ab475d87bf16a"`.
  Use the same rev for new ones. Bumping it is a decision of its own, not part of a step.
- **No craft `ui` features.** They need craft-libs' egui fork; we use crates.io egui 0.37.
  Use only the egui-free parts until the fork decision (item 8) is made.
- **Layers.** Only `gscore-app` may use egui, eframe, winit and rfd (`xtask/src/layers.rs`).
  The core crates must build for `wasm32-unknown-unknown` (`cargo xtask layers`).
- **Platform-only dependencies** go in a `[target.'cfg(...)'.dependencies]` table.
  Otherwise cargo warns "unused dependency" on the other platforms (see `craft-quit`, macOS
  only; `craft-platform` in `gscore-automation`, Windows only).
- **Checks before handing over:**
  - `cargo fmt --all`, `cargo clippy --workspace --all-targets`, the affected tests, then
    `cargo xtask ci` (it runs the tests as the CI runner does).
  - Windows and macOS clippy through the cross setup the maintainer's notes describe.
    Platform code must be lint-checked there; it cannot be run here.
  - Do not create extra target directories (disk).
- **Look and sound.** UI changes are looked at by the maintainer in the app before polishing.
  Never open the app window on the maintainer's screen; there is no Xvfb on the dev machine.
  Starting the binary with `DISPLAY` and `WAYLAND_DISPLAY` unset runs everything up to
  window creation.
- **Isolation.** Agents and tests set `GUITARSCORE_CONFIG_DIR` to a scratch folder (or to an
  empty value for no files). The settings and the log then stay out of the user's profile.
- Commit on the branch only, after checking the branch right before each commit. Never push.

## Done on the branch (for orientation)

| Commit | What |
| --- | --- |
| 5d697b34 | Settings in `config.toml` through `craft-settings` (old `settings.json` imported) |
| 1d7c63cf | Keymap on `craft-keymap` (chords, scopes, AZERTY digits by position) |
| 363b9fd7 | All native file dialogs through `craft-dialogs` (main thread, `Unavailable` = error) |
| c44fb8ca | "Changed on disk" question before Save (`craft-platform` `FileStamp`) |
| ab951cdc | Score page "Like the system" (`craft-platform` feature `appearance`) |
| e8424ccc | Control connection file owner-only on Windows (`owner_only`) |
| b551e684 | App log `gscore.log` (`craft-platform` `logs`) |
| 0731e102 | `craft-quit` on macOS; the close check moved to `App::logic` |
| e7f50c8d | Safe save, `save_json`, exports and the connection file through `craft-atomic` |
| c11cc0d6 | GP7/TuxGuitar containers and the GP7 writer through `craft-zip` |
| 62a19ec0 | Hostile-input sweeps through `craft-testkit`; `craft-xtask`'s SHA-256 |
| 14d4056d | A real save dialog in the browser (File System Access API) |
| 7f082292 | Synthetic clicks, keys and drags on the control channel |
| 9b360cfc | MIDI import with `craft-midi` |
| dde57676 | Not craft-libs: ties across rests/bars, beat-selection loop, browser update check (moved here from the `fix/ties-rests-loop-browser-updates` worktree) |
| ca1aa89c | Not craft-libs: a tie from far back fills the beats in between, as Guitar Pro does (replaces dde57676's tie across a rest, reverted in 01b3f4f8) |
| 5504a28d | Merge of `m27-marker-keys` (marker keys, GP8 backing tracks, the web build fix) |
| b28b1d16 | `ui.find` and clicks by control name on crates.io egui; clipboard fence |
| 6e3f87e5 | Exports in the browser ask where to save, as Save does |
| 0ce4bfa0 | Gate, tremolo, phaser and flanger chain blocks |

`cargo xtask ci` was green at e8424ccc, at 62a19ec0 and at 9b360cfc (the tip above). Workspace
clippy is clean after each commit. Windows and macOS clippy were clean with the `craft-quit`
dependency added; the later three commits were not cross-linted (this machine has no rustup
and only the Linux and wasm standard libraries, so the Windows and macOS targets cannot be
checked here). The platform-specific code added since is small: the connection file's Windows
branch (`owner_only` stage + `craft_atomic::retry_rename`), the Unix chmod, and
`craft-atomic`'s own crate (already used by `craft-settings`). Run the cross clippy and
`xtask ci` once more before handing the branch over.

**Not tried by the maintainer yet:** the new keys, the dialogs, the changed-on-disk question
and "Like the system". On macOS and Windows nothing was run, only lint-checked (macOS
Open…, Save sheet, quit; the Windows token file).

## Remaining, in the accepted order

### 1. Rest of step 1 (dialogs and platform)

- **Done 2026-12-03: `craft-atomic` under our safe save** (`gscore-session` `save`,
  `save_json` and `export`, the app's `write_export`, and `gscore-automation`'s
  connection file on Unix). Read-back and loss check stay ours; the `.bak` is taken before
  the write now. Windows and macOS clippy for this step still to run; no `.craft_tmp` sweep.
- **Done 2026-12-03: `craft-zip` in `gscore-gp`** (`io/archive.rs` new; the GP7 reader,
  writer, TuxGuitar and the fingerprint use it). Preflight, 4096 entries, 8 MiB central
  directory, 128 MiB total per file, duplicate names refused; the deterministic writer keeps
  saves byte-stable. `cargo xtask corpus`: 0 new losses.
- **Browser file service — decided 2026-12-03, partly replaced.**
  - The bundle was measured: force-linking `craft-platform`'s `browser` grew the wasm by
    17 KB (14.23 → 14.24 MiB; ICU is in the tree but unreachable code is dropped). Size was
    not the obstacle.
  - `Files::save` wants the bytes at picker time, so it must run in the gesture; our save
    computes bytes in the background. Pick-now/write-later is therefore ours
    (`src/browser_save.rs`: `showSaveFilePicker`, then `createWritable` when the bytes are
    ready, download as the fallback).
  - Its picker reads through rfd's web `read`, which panics on a failed read and aborts the
    wasm instance; our `read_web_file` exists to avoid that. Our picker and download stay.
  - **Done 2026-12-03:** exports (PDF, MIDI, GP, …) get the same dialog (maintainer: yes).
    The picker runs in the gesture, its handle is kept under the export's path, the export
    writes to it when its bytes are ready; refused or failed, it downloads.
  - Left: try both dialogs in Chrome and Edge by hand (headless Chromium has no picker).
- **Not used yet, optional:** `craft-dialogs`' `SaveFlow` and message boxes. Our in-app
  questions (`Dialog::Unsaved`, `Losses`, `ChangedOnDisk` in `app/files.rs`) already cover
  what they would.
- **`TempDir`:** no production use (all our temporary folders are in tests), so not
  adopted with `craft-testkit`. Revisit if the plugin scanner or a recovery folder needs one.

### 2. Synthetic input and named controls in the automation channel

- Add the methods `ui.click`, `ui.key`, `ui.drag` and `ui.find` to `gscore-automation`.
  Use craft-automation's parameter shapes, built on egui's `raw_input_hook` and the
  AccessKit tree, so an agent can test a UI change end to end.
- **Done 2026-12-03, partly:** `ui.click`, `ui.key` and `ui.drag` (positions in points,
  egui's key names, text typed like a keyboard; answered after the frame that saw them).
  **Done 2026-12-03, without the fork:** `ui.find` (name, role, `within`, `index`) and
  `ui.click` by name. egui 0.37 keeps each pass's AccessKit nodes in
  `ctx.viewport(|v| v.this_pass.accesskit_state)`, which is public; the app snapshots it at
  the end of each frame while the channel is on (`app/control/access.rs`). The note below
  was wrong on that point.
- **Checked 2026-12-03 (upstream crates.io egui 0.37):** `eframe::App::raw_input_hook`
  exists and runs on native and web, so clicks and keys by coordinates can be injected
  without the fork. Two parts cannot: `ui.find` by accessible name needs the AccessKit tree,
  which egui only hands to the platform adapter (the fork's host exposes it), and
  `egui_kittest` 0.37 does not call `raw_input_hook` (that is one of the fork's patches), so
  an automated UI test of synthetic input would need the fork — without it the feature can
  only be exercised against a running app over the channel. Decide together with item 8
  before building it.
- `craft-platform`'s **clipboard: not adopted (2026-12-03).** It would replace egui's own
  clipboard and bring arboard, wl-clipboard and x11rb for one guard. Its point, the fence,
  is ours instead: while the channel's synthetic input runs, `app::copy_text` keeps the
  copy inside the app and off the system clipboard (test
  `a_copy_during_synthetic_input_stays_off_the_system_clipboard`).

### 3. Chain blocks — built 2026-12-03 per sample, `craft-audio-dsp` as the reference

- **Done (0ce4bfa0):** `gscore-guitar/src/{gate,tremolo,phaser,flanger}.rs`, wired through
  `BlockKind`, the wire format (`GSS3`), the app's settings, knob panels and icons. Not on a
  bus. Each has its own knob panel rather than one generic one (our panels are per block;
  a generic one can come later). **The maintainer listens next**; keep only what sounds
  right.

The notes from before building:

- Start with gate, tremolo, phaser and flanger.
- Show them through one generic block over their parameter specs.
- Keep a block only if it sounds right in the app (the maintainer listens; no sound
  previews from us).
- **Why it is not a drop-in:** `craft-audio-dsp` effects work on blocks of planar channels
  (`process(&mut [&mut [f32]])`, `set_param`), while our chain is sample-by-sample
  (`process(left, right) -> (f32, f32)`) so a block in the middle of it needs buffering and
  adds latency per block (our latency compensation does not cover a chain block). Its
  `Gate`/`Tremolo`/`Phaser`/`Flanger` are simple enough to be written per sample instead
  (gate: envelope follower with hold; tremolo: LFO gain; phaser: all-pass chain with
  feedback; flanger: modulated short delay), which is what the sample chain wants; then
  `craft-audio-dsp` is a reference and a listener comparison, not the code.
- **Scope, whichever way:** `BlockKind` + `BlockSettings` + `PreparedBlock` in
  `gscore-guitar`; the knobs in `gscore-audio/chains.rs` and their encoding in
  `sound_wire.rs` (a version bump: the worklet is built with the app, but a page can keep
  an older one cached); the app's `chain_settings.rs` (JSON, tone files, song state) and
  the sound-chain window's knobs; tests (a gate closes below its threshold, a tremolo
  pulses at its rate, no NaN, wire round trip, `panic_hunt`); then the maintainer listens.
- It may become its own milestone with the sound work, as the evaluation said.

### 6. MIDI import with `craft-midi` — done 2026-12-03

- `.mid`/`.midi` opens as a song (`gscore-gp/src/io/smf.rs`): one track per channel, tempo and time
  signatures, channel 10 as a percussion track, notes on a standard-tuned guitar (lowest
  fret on a free string, chords across strings, octave shifts into range) or the kit,
  quantized to a 16th grid, ties over beats and barlines. Read only; save as GP7.
- Left: a tuning/quantization choice, bends and controllers, lyrics and markers. A guitar
  or bass note outside the instrument's range is moved by an octave and counted in the
  song's notices; a keyboard or synth part becomes a pitched track (notation only, exact
  pitches on the stand-in tuning, negative frets; see `docs/gaps.md` item 2), which also
  survives a GP7 round trip.

### 7. Small ones — done 2026-12-03

- **`craft-testkit`** (dev-dependency of `gscore-io`): `truncated_and_mutated_files_never_panic`
  now sweeps with `hostile::hammer` (every truncation + 400 rounds per file, a time limit
  per case). The full sweep is 58 s, so `cargo xtask ci` sets `CRAFT_HOSTILE_DIVISOR=10`
  (5.7 s); GitHub's `cargo test` sweeps all. `TempDir` still has no production use.
- **`craft-xtask`'s SHA-256** replaced ours (the file is gone); the layer check was not
  taken (no policy table for our extra rules).

### 8. Decision, not work — decided 2026-12-03: stay on crates.io egui

- Whether to move to craft-libs' egui fork (to use `craft-automation` and `craft-ui`
  directly). The maintainer chose to stay: `ui.find` works without it (item 2), and the
  craft `ui` crates are not needed. Revisit if a craft UI crate becomes worth having.

## Known notes and upstream issues

- `craft-keymap`: we do not call `Layout::adjust`. Its bracket fallback maps German `+` (on
  the US `]` key) to `]`. `with_position_fallback` is documented but not public at this rev.
  Noted for upstream in `docs/milestones/m26-evaluation-craft-libs.md`.
- `craft-platform` `appearance`: at this rev the watcher knows the theme only on Linux and
  the BSDs (portal). Windows, macOS and the browser use egui's `system_theme()`.
- macOS ⌘Q from winit's default menu likely calls `terminate:` directly, without our
  unsaved-changes question (not verified on a Mac). `craft-quit`'s `on_menu_event` handles that only with its `ui`
  feature and an app menu of our own. **Left as a known gap (maintainer, 2026-12-03).**
- `target/` had grown to about 78 GB when this was written. `cargo clean` frees it; the
  next build is a full one.

## M26 closed (2026-12-03): what the maintainer tries by hand

- Keys (chords, AZERTY digits), the native dialogs, "changed on disk", "Like the system".
- In Chrome or Edge: Save and an export ask where to save; Firefox downloads.
- `gscore-cli control` against a running development build: `ui.find`, `ui.click` by name.
- The four new blocks in a guitar chain: gate before the amp, tremolo, phaser, flanger.
- In Guitar Pro 7: a tie entered after a rest or several beats back fills the beats between.
- On macOS (later): ⌘Q still ends without the unsaved-changes question.
