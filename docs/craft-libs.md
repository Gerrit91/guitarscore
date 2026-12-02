# craft-libs: evaluation note (M26 step 1)

Date: 2026-12-02. Written for M26 ("craft-libs and an automation channel for agents",
AGENTS.md section 9). No code was moved as part of this note; its conclusions decide what
M26 builds.

Repository: <https://github.com/storytold/craft-libs>, the shared libraries of the "Craft
Apps". Released as **v0.1.0**, taken by **git tag** (not crates.io; the dependency line is
`craft-x = { git = "...", tag = "v0.1.0" }`). Licence: **MIT OR Apache-2.0** (compatible).
MSRV: **Rust 1.95**; this workspace pins **1.100.1**, so that is not a blocker. The UI
crates use **egui 0.36**; we use **egui 0.37**.

Method: the milestone summary plus the full READMEs of the crates that touch what we
already have (`automation`, `ipc`, `atomic`, `settings`, `keymap`, `dialogs`) were read.
The rest were checked by name and purpose only (the milestone's own caveat); they are
marked "summary only" below. Nothing was compiled against the workspace.

## Constraints that decide most answers

1. **egui 0.36 vs 0.37.** Any crate whose API exposes egui types (or drags `egui` into
   `gscore-app`'s tree at another version) cannot be adopted without downgrading the app
   or waiting for craft-libs to catch up. Cargo would build both versions side by side,
   but an `egui::Context` from 0.36 is not the 0.37 one, so widgets and host hooks do not
   compose.
2. **Layers and wasm.** `cargo xtask layers` forbids a GUI crate below `gscore-app`, and
   the core crates must compile for `wasm32-unknown-unknown`. `craft-automation` and
   `craft-ipc` are native only (sockets, threads, shared memory); they could only live in
   `gscore-app`/`gscore-cli`, which is allowed, but they still must not leak into the
   core.
3. **One maintainer, one process.** Most of the value craft-libs adds to its suite (portable
   folders, profiles, multi-instance merges, settings migrations, fault injection) exists
   for applications with many users, many windows and years of settings files. GuitarScore
   is one desktop app with a JSON settings file; the cost of switching is a format and
   migration change, not a feature.
4. **Dependency rules (AGENTS.md section 10).** Every new dependency needs a stated job
   and a review of how it handles untrusted input. A crate that pulls in `interprocess`,
   `objc2-app-kit`, `global-hotkey`, `craft-i18n` and `craft-host` is a large new tree for
   a small app.

## Crate by crate

| Crate | What it gives | What we have | Verdict |
| --- | --- | --- | --- |
| `craft-automation` | Control channel (JSON-lines, token, screenshots, perf), recorded actions, synthetic input over the app's access tree; desktop + every target for `actions` | Nothing (this milestone's step 2) | **Not adopted now; design studied.** Its `ui`/`agents`/`screen-testing` parts need egui 0.36 and a `WindowHost` abstraction we do not have. We built our own channel (`docs/automation.md`) with the same wire shape (`{"id","method","params"}` → `{"id","ok","result"/"error"}`), token handshake, bounded lines and a screenshot queue. Revisit if recorded actions or access-tree clicks become a requirement, and when its egui version matches. |
| `craft-ipc` | Per-user Unix sockets / Windows named pipes, token auth, instance discovery, launch on demand, focus hand-off, linked-file watching | A connection file + loopback TCP (ours) | **Not adopted.** Our connection file already finds the running instance; named pipes would only replace loopback. Its bounded-line and token rules are worth copying if this ever becomes multi-instance. |
| `craft-atomic` | Crash-safe writes: same-directory staging, `fsync`, macOS `F_FULLFSYNC`, Windows rename retry, private-file modes, `write_new`, orphan sweeper, fault injection | `gscore-session::save` (temp + rename, `.bak`, read back and compare) | **Not adopted (yet); ideas adopted.** We set our control file to mode 0600 ourselves. Worth a follow-up: (a) Windows transient rename retry, (b) a sweeper for stale `.part`/`.tmp` files, (c) an `AtomicFs`-style fault-injection test for the safe save. |
| `craft-settings` | TOML settings with section-wise defaults, merge on concurrent edits, schema migrations, `.bak`, broken file moved aside, read-only on a newer schema or a full disk | `gscore-session` JSON settings, sanitize on load, defaults; the app rewrites the whole file | **Not adopted.** The behaviours are good; adopting them means changing the settings format and writing a migration for the maintainer's existing file, which is a task of its own (and TOML comments/merges matter less for one instance). Reconsider if settings ever grow beyond one file, or when the app gets a `--config-dir`/portable mode. |
| `craft-keymap` | Chords, scopes, conflicts, command catalog, user overrides, shortcut sets, importers (InDesign/Illustrator), keyboard-layout rules (QWERTZ, AZERTY, AltGr, non-Latin layouts), a shortcut editor | `gscore-edit::Keymap` (characters → command ids), `gscore-session` keymap file, the app's shortcut editor | **Not adopted now.** Its layout matrix is the best reference we have for AGENTS section 7; use it as a test checklist. Its UI needs egui 0.36 and it brings `craft-i18n`/`craft-host`. Our command ids and defaults are the maintainer's, so the catalog stays ours. |
| `craft-dialogs` | Non-blocking native dialogs queued and answered on a later frame, `Unavailable` instead of a fake Cancel, case-insensitive filters, macOS free-standing Open panel | `Tasks` spawns dialog jobs; one-dialog lock in the app | **Not adopted, but read this one.** Its "Why blocking dialogs crash" section confirms our `docs/gaps.md` macOS item: a blocking `rfd` call inside the winit handler can re-enter it and abort. A follow-up task should move our dialogs to the same queue-behind-a-wake model, whether with this crate or our own `Wake` closure. Its Linux portal Save follow-up matches ours. |
| `craft-pdf`, `craft-pages`, `craft-print` | PDF parsing/authoring, page setup and ranges, native printing (CUPS, Windows) | `gscore-layout` writes PDF with `pdf-writer` + `subsetter`; page setup in the model; printing from a viewer (M21 backlog) | **Not now; `craft-print` is the one to evaluate** when native printing is picked up. `craft-pdf`/`craft-pages` duplicate what works. |
| `craft-zip`, `craft-gzip` | Bounded ZIP reader, deterministic writer, gzip | `gscore-gp` already reads/writes GP7 (ZIP) through its own dependency | **Not needed.** |
| `craft-midi`, `craft-audio`, `craft-sf2`, `craft-time`, `craft-score` | MIDI files, audio codecs, SoundFont loading, timeline/timebase, score model | `gscore-play` (sequence, SMF), `gscore-audio` (rustysynth, WAV), `gscore-model` | **Summary only; not applicable.** Replacing a working, tested engine with a young one would add risk, not remove it. |
| `craft-mcp`, `craft-mcp-server` | MCP helpers (mentioned by name only in the milestone) | Our `gscore-cli mcp` (step 3) | **Not adopted.** It may be a good reference for newer MCP revisions; ours is one file with no dependencies. |
| `craft-update`, `craft-i18n`, `craft-gpu-device` | Update check, translation catalogs, GPU adapter choice | Our update check (`ureq`); no i18n; eframe/wgpu choose the device | **Not now.** i18n would need every string extracted first; the others already work. |

## What M26 took from craft-libs

- The **wire shape** of `craft-automation`'s protocol (`id`, `method`, `params`; reply with
  `ok` and `result` or `error`), a token handshake, bounded line reads and a connection
  file with the port and token.
- The **frames-between-work** model: the socket runs on its own threads; the app answers
  between frames; `ui.screenshot` goes through the renderer's screenshot callback.
- **Security rules**: loopback only, a generated token compared in constant time, the
  connection file readable only by its owner, and nothing listening without an explicit
  `--control`.
- From `craft-dialogs`: the macOS blocking-dialog warning, to be fixed in a follow-up.

## What to revisit

1. `craft-automation` once it is on our egui version: recorded actions and access-tree
   clicks would extend our channel (which is otherwise the same idea, smaller).
2. `craft-print` when the M21 printing backlog is picked up.
3. `craft-atomic`'s fault injection and orphan sweeper as improvements to
   `gscore-session::save`, independent of the crate.
4. Our dialogs on macOS: the queue-behind-a-wake model from `craft-dialogs`.

No craft-libs dependency was added in this change.
