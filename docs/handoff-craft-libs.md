# Handoff: adopting craft-libs (M26), what is left

State on 2026-12-03, branch `m26-craft-libs` (local, not merged, not pushed). The
evaluation and the accepted plan are in `docs/craft-libs.md` ("Proposal for M26", accepted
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

`cargo xtask ci` was green at e8424ccc. Workspace clippy was clean after each later commit.
Windows and macOS clippy were clean with the `craft-quit` dependency added. The move to
`logic` came after that cross-check; that code is the same on every platform. Run `xtask ci` once more before
handing the branch over.

**Not tried by the maintainer yet:** the new keys, the dialogs, the changed-on-disk question
and "Like the system". On macOS and Windows nothing was run, only lint-checked (macOS
Open…, Save sheet, quit; the Windows token file).

## Remaining, in the accepted order

### 1. Rest of step 1 (dialogs and platform)

- **`craft-atomic` under our safe save** (`gscore-session` `save` and `save_json`).
  - What it adds: the Windows rename retry when an antivirus or indexer holds the file
    (ours fails; `save_json` even deletes the old file before a second rename).
  - Also: `F_FULLFSYNC` on macOS, writing through a symlinked song instead of replacing the
    link, keeping the file's permissions, and sweeping stale temporary files.
  - Our read-back and loss check stay ours.
  - The settings already use it through `craft-settings`; this is the song save and
    `gscore-automation::connection::write`.
- **`craft-zip` in `gscore-gp`.** It replaces our bounded ZIP reads and writer (GP7, GPX
  parts, TuxGuitar, the fingerprint, the backing-track asset). It brings
  `has_duplicate_names` (refuse a GP file with two entries of the same name) and the
  preflight. It wraps the same `zip` 9, so nothing is built twice. Keep the size caps
  (input 64 MiB, unpacked 128 MiB) at least as strict.
- **Browser file service** (`craft-platform` features `browser`, `browser_files`).
  - It replaces our `download` (blob, anchor, revoke) and the rfd picker in `web.rs` and
    `tasks.rs` (wasm parts).
  - It adds a real save dialog in Chrome and Edge (File System Access API).
  - **Blocked:** the app's browser build fails on `main`; the fix is on branch
    `m27-marker-keys`. Do this after that branch is merged, and check it with the browser
    build.
- **Not used yet, optional:** `craft-dialogs`' `SaveFlow` and message boxes. Our in-app
  questions (`Dialog::Unsaved`, `Losses`, `ChangedOnDisk` in `app/files.rs`) already cover
  what they would.
- **`TempDir`:** no production use (all our temporary folders are in tests). Fold it into
  the `craft-testkit` step.

### 2. Synthetic input and named controls in the automation channel

- Add the methods `ui.click`, `ui.key`, `ui.drag` and `ui.find` to `gscore-automation`.
  Use craft-automation's parameter shapes, built on egui's `raw_input_hook` and the
  AccessKit tree, so an agent can test a UI change end to end.
- Adopt `craft-platform`'s **clipboard** (feature `clipboard`, maybe `clipboard-system`)
  together with this. Its fence keeps synthetic Ctrl+C from replacing what the user copied.
  Today: egui `copy_text` in `app/editing.rs` plus our own record of what was copied.

### 3. Chain blocks from `craft-audio-dsp`

- Start with gate, tremolo, phaser and flanger.
- Show them through one generic block over their parameter specs.
- Keep a block only if it sounds right in the app (the maintainer listens; no sound
  previews from us).
- May become its own milestone with the sound work.

### 6. MIDI import with `craft-midi`

- Open a `.mid` as a song: tracks, tempo, time signatures, notes placed on strings and
  frets.
- `craft-midi` reads the file (hostile-input safe, lenient mode); the mapping to tracks,
  strings and frets is ours. Wanted by the maintainer ("Guitar Pro does it too").

### 7. Small ones

- **`craft-testkit`** as a dev-dependency for the readers' hostile-input tests.
  `hostile::hammer` adds a time limit per case that catches hangs; ours catches panics only.
  Our `truncated_and_mutated_files_never_panic` tests are the place. `TempDir` comes with
  this step.
- **`craft-xtask`'s SHA-256** (`fetch::sha256_hex`) in place of our hand-written one in
  `xtask`. Take its layer check only if its policy table covers our extra rules.

### 8. Decision, not work

- Whether to move to craft-libs' egui fork (to use `craft-automation` and `craft-ui`
  directly).
- First build GuitarScore on the fork on a branch and run the snapshot tests, to see what
  its 28 patches change.
- The maintainer decides.

## Known notes and upstream issues

- `craft-keymap`: we do not call `Layout::adjust`. Its bracket fallback maps German `+` (on
  the US `]` key) to `]`. `with_position_fallback` is documented but not public at this rev.
  Noted for upstream in `docs/craft-libs.md`.
- `craft-platform` `appearance`: at this rev the watcher knows the theme only on Linux and
  the BSDs (portal). Windows, macOS and the browser use egui's `system_theme()`.
- macOS ⌘Q from winit's default menu likely calls `terminate:` directly, without our
  unsaved-changes question (not verified on a Mac). `craft-quit`'s `on_menu_event` handles that only with its `ui`
  feature and an app menu of our own. Open; worth a look together with item 8.
- `target/` had grown to about 78 GB when this was written. `cargo clean` frees it; the
  next build is a full one.
