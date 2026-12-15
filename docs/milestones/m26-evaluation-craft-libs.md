# craft-libs: evaluation note (M26)

Second evaluation, 2026-12-03, replacing the first one (2026-12-02), which was written from
the milestone's summary and a handful of READMEs. This one was made from the source:
craft-libs `main` at `dd63284` (2026-12-03), 250 crates. For every crate that touches
GuitarScore, its README, its `Cargo.toml` (features, optional dependencies) and, where it
mattered, its code were read. The dependency trees were resolved with `cargo tree`, and
`craft-platform` plus `craft-dialogs` were compile-checked with our toolchain (Rust 1.100,
17 s, no warnings of their own). GuitarScore itself was **not** built against craft-libs'
egui fork (see constraint 1).

Repository: <https://github.com/storytold/craft-libs>. Licence: **MIT OR Apache-2.0**
(compatible; code may be taken with attribution). MSRV 1.95 (we pin 1.100.1). Git only, not
on crates.io. The v0.1.0 tag (2026-10-12, egui 0.36) is far behind `main`: pin a commit
(`rev = "..."`), as `craft-audio` already is (adopted 2026-12-02 in `gscore-audio`).

**Re-checked 2026-12-10** (`main` `aa29aa3`), after PR #199 ("update egui to 0.37"): that PR
was merged on 2026-10-24 and reverted the same day (#251, no reason given in the PRs); #268
("Migrate shared UI to egui 0.37 and preserve current docking and printing fixes") replaced
it on 2026-10-25. The result is what constraint 1 below describes, and it still holds:
craft-libs is on **egui 0.37 only through the fork** `storytold/egui` (`c4550042`, base
upstream `0.37.0`, plus E1-E44 in the fork's `PATCHES.md`, and a `storytold/winit` fork).
A path dependency on `craft-ui` in a workspace **without** the `[patch]` fails against
crates.io `egui 0.37.0`: 143 errors in `craft-ui-contract` alone, all on fork-only API
(`RecordShift`/pass records, IME reset events and `ime_context`, AccessKit focus and parents,
`RawInput::latin_layout_chars`, RTL `LayoutJob::direction`/`TextDirection`, `FontFeatures`,
`Key::Numpad*`, `ViewportBuilder::with_tool_window`). So the UI crates are no closer than
before: matching version numbers, not a matching egui. The toolkit-free crates we use are
unaffected by the fork. Probe: a path dependency outside the tree; nothing added.

## What decides most answers

1. **The egui fork.** The first note said "craft-libs is on egui 0.36, we are on 0.37". That
   is no longer true. The UI crates (`craft-ui` and everything built on it) now need
   **egui 0.37 from the fork `storytold/egui`**, pinned at one revision. That revision
   carries 28 patches: IME preedit, focus rules, popups swallowing the closing press, layer
   order, `Event::SystemTheme`, kittest running `raw_input_hook`, and others
   (`docs/craft-framework.md` §3.7 there). A `[patch]` only applies at the workspace root,
   so an app that uses them has to patch egui, eframe, egui-wgpu, egui_kittest and the
   rest to the same fork revision. `craft::egui_fork::check_lockfile` checks that.
   Adopting any UI crate therefore means:
   - building GuitarScore on a fork that moves with craft-libs' `next` branch;
   - re-checking our snapshot tests (some patches change input and popup behaviour);
   - keeping that pin in step with every craft-libs update.

   That is a maintainer decision, not an implementation detail.
2. **Toolkit-free crates are adoptable now.** Crates without `egui` in their default
   features compile next to our crates.io egui 0.37 without conflict.
   `craft-platform` and `craft-dialogs` (without `ui`) were checked: no egui in the tree,
   rfd 0.17.2 and raw-window-handle 0.6.2 as in our lockfile.
3. **They bring `craft-i18n`.** Both pull `craft-host` and `craft-i18n` unconditionally.
   `craft-i18n` pulls ICU4X (numbers, plurals, dates, calendars) and its CLDR data (about
   1 MB in `data/`). Taken together, `craft-platform` + `craft-dialogs` add about 25 crates
   that are not in our lockfile yet, nearly all of them ICU, plus `chrono` and `postcard`.
   Everything else they use is already there. The maintainer is fine with that: translations
   may come later, and `craft-i18n` would then be the base (2026-12-03).
4. **Layers and wasm.** Only `gscore-app` may use rfd, egui and windows, so dialogs and
   platform services belong there. `craft-dialogs` is native only; `craft-platform`
   builds for wasm (its `browser` feature has downloads and the picker).
5. **Dependency rules (AGENTS.md §10):** each adoption needs a stated job, a review of how
   the crate handles hostile input, and the maintainer's yes.

## Crate by crate

**Adoptable now (no egui) and worth it:**

| Crate | What it gives | What we have | Verdict |
| --- | --- | --- | --- |
| `craft-dialogs` (no `ui`) | Native file and message dialogs that never block the event loop: queued, shown at the end of the frame on the main thread with the window as parent, answered on a later frame through a wake closure. `Unavailable(why)` instead of a fake Cancel (no portal, no parent, a panic inside rfd). Case-insensitive filters. `save::SaveFlow` (Save / Save As / Copy, "changed on disk since opened: replace, save elsewhere, cancel"). An `Override` for tests. | `Tasks::spawn_dialog`: blocking rfd on a worker thread, one-dialog lock in the app. `docs/gaps.md` item 13: **on macOS Open… does not work this way** (rfd needs the main thread), and a blocking dialog there can abort the app (their README explains the winit re-entry). | **Adopt** (M26). It fixes a known platform gap we would otherwise write ourselves, and its tests cover the macOS, portal and hung-dialog cases. Native only; the browser path stays ours. |
| `craft-platform` (default features) | Comes with `craft-dialogs`. Useful parts: `watch::FileWatch` (an open file changed on disk: one worker thread, metadata compare every 250 ms, our own saves recognised; `disk_differs` at Save time); `owner_only` (Windows ACL "user and SYSTEM only", the Windows equivalent of mode 0600); `temp::TempDir`; `logs` (an app log with `RUST_LOG`-style filters, rotation, a size cap, and a crash hook). Feature `appearance`: the desktop's light/dark preference, high contrast and reduced motion, with change notices. On Linux and BSD it reads the XDG desktop portal (and the GNOME and KDE settings), on Windows and macOS the system settings, in the browser the media queries. It adds `craft-theme` (no egui; `ecolor` 0.37 from crates.io) and `zbus` (already in our lockfile through rfd). | No "changed on disk" check: a file edited meanwhile by Guitar Pro or replaced by a sync folder is silently overwritten on Save. Our control channel's token file is 0600 on Unix but has **no owner-only ACL on Windows**. Crash reports, session reopen and recovery autosave already exist (`gscore-session`). The light/dark choice is the score page's only (`ThemeChoice`; the chrome is always dark) and never follows the desktop. egui's own `system_theme()` comes from winit, which reports none on X11 and Wayland. | **Adopt with `craft-dialogs`**, using `FileWatch` (with `SaveFlow`'s changed-on-disk question) and `owner_only` for the token file. Keep our crash report, recovery journal and session reopen: theirs would be a swap, not a gain. Add `appearance` for a third choice for the page: *Follow the system*. The `logs` service is optional: a general app log would help with reports from Windows and macOS. |
| `craft-print` (no `ui`) | Submit a PDF to CUPS or the Windows spooler: printers, driver options, copies, duplex, colour. No UI framework. | We write PDF (`gscore-layout`); printing goes through a PDF viewer (M21 backlog). | **Adopt when native printing is scheduled.** It takes exactly the PDF we already make. |

**`craft-platform`'s services one by one** (2026-12-03):

| Service | What we have | Verdict |
| --- | --- | --- |
| `logs` (app log: filters, rotation, size cap, per-instance files; crash hook) | No logger is installed. The `log` lines eframe, winit, wgpu and egui write (GPU and window problems on a user's machine) go nowhere; our own reports are a dozen `eprintln!` and the plugin host's log behind `GSCORE_PLUGIN_LOG`. | **Adopt.** One log file next to the crash reports. Our crash report stays (it is tied to recovery); their crash hook is not needed. |
| `browser` + `browser_files` (downloads with cleanup; the browser's picker and save) | Our own `download` (blob, anchor, revoke after 10 s) and an rfd picker with our own read workaround. | **Adopt.** It replaces that code and adds a real save dialog in browsers with the File System Access API (Chrome, Edge), falling back to a download elsewhere, and limits on what a pick may hand over. |
| `temp` (`TempDir`: private, created exclusively, removed on drop) | The plugin scanner and tests make folders named `temp_dir()/gscore-...-<pid>` by hand (predictable names in a shared `/tmp`). | **Adopt** for the scanner and the tests; small, removes the hand-made names. |
| `clipboard` (one path for copy and paste with limits, rich flavours, `holds_ours`, a paste probe, and a fence so synthetic input never replaces what the user copied) | egui's `copy_text` for the copied notes as a line of text, paste through egui's events, and our own record of what we copied. | **Adopt together with synthetic input** (proposal point 2): the fence is what keeps an agent's Ctrl+C from replacing the user's clipboard. Until then it would change little. |
| `autosave` (a timer that copies documents to a recovery folder every few minutes, with sidecars) | `gscore-session`'s recovery journal: every edit is appended as it happens (with snapshots), crash detection through a lock, restore on the next start. | **Keep ours.** Theirs can lose the minutes since the last copy; ours loses nothing that was applied. |

**`craft-settings` in detail** (2026-12-03; compiles next to our crates.io egui):

| What it does | What we have today | Gain |
| --- | --- | --- |
| A value that does not fit resets only its section; the rest is kept | `load_json`: one bad value or a JSON syntax error means **all** defaults, and the next `save_settings` writes them over the user's file. Recent files, plugin folders, audio device, everything is gone. | No lost settings |
| A broken file is moved aside (`config.broken-<time>.toml`), never deleted; `config.toml.bak` holds the previous version | No backup; the broken file is overwritten | The user's edits survive |
| A file from a newer build opens read-only, so an older build never overwrites it | An older build drops the keys it does not know on its next save (serde), so a release build next to a development build loses the newer build's settings | Builds side by side |
| Unknown keys and comments survive a save | Dropped | Same |
| Two running instances merge their changes per key (rules for recent lists and windows) under a lock | The last one to save wins whole | Same |
| `GUITARSCORE_CONFIG_DIR` empty = settings in memory only; set = another folder; a `portable` marker next to the executable | None: an agent driving the app over `--control`, and a test, change the real settings (recent files, window) | Agents and tests never touch the user's profile; portable installs |
| Schema versions with one migration step each | Ad hoc (`open_file` still written "for older versions") | Clean upgrades |
| The browser's localStorage through the same store | A separate `save_web_json` path | One code path |
| Imports a legacy file on first start (our `settings.json`), leaving it in place for a rollback | – | Moving over loses nothing |

What stays ours: the settings types and their range checks (`sanitized`). The file becomes
TOML (`config.toml`). **Adopt.**

**`craft-keymap` in detail** (no egui by default; its `egui` feature compiles against our
crates.io egui 0.37; the fork only adds the Latin letter on Russian, Greek and other
non-Latin layouts):

| What it does | What we have today | Gain |
| --- | --- | --- |
| Scopes: panel and context bindings that win over the app's while active (`Active`), and a typing rule for text fields | Step entry as a second layer; the sound-chain board and the sync strip take their keys by hand (`take_sound_chain_keys`, `take_media_strip_keys`) with fixed keys | The board's and strip's keys become ordinary bindings: shown in the shortcut editor, rebindable, checked for conflicts |
| `cmd` and `ctrl` apart: ⌘ on macOS, Ctrl elsewhere; the Mac Control key bindable; labels `⇧⌘Z` on macOS | `ctrl` = egui's `command`; the Mac Control key cannot be bound; labels say Ctrl | A proper Mac keymap |
| Reserved chords per platform (Alt+F4, ⌘Q, ⌘Tab) cannot be bound | Not checked | No broken bindings |
| Editing policy Steal / Keep / Refuse; `conflicts()` lists every clash | `conflict()` for one binding | The editor can offer "take it from X" |
| Named shortcut sets (built-in and the user's), export/import as JSON, import of another program's set through a reader we write | One keymap plus the user's overrides file | E.g. a built-in "Guitar Pro" set for users switching over, and sets to share |
| Layouts: letters as typed on Latin layouts, **digits as typed, else by key position** (AZERTY's `&é"` row), punctuation as typed without the Shift it needs | Typed character only (AGENTS §7): on AZERTY a fret needs Shift or the numpad | Fret entry without Shift on AZERTY. This bends §7's rule for digits only; the maintainer decides |
| Overrides stored in the settings (`craft-settings`) | Our own `<key> = <action>` file | One settings file |
| Hostile input capped, loading never fails, `problems()` | Same idea (errors listed, default keymap) | – |

What stays ours: the command catalog (ids, labels, defaults), the shortcut editor's look
(their dialog is in `craft-menu`, on the fork), the step-entry keys. **Adopt, together with
`craft-settings`.**

**The rest, the same way:**

| Crate | What we have today | Gain | Verdict |
| --- | --- | --- | --- |
| `craft-quit` | Our own close guard in `files.rs` (`handle_close_request`: `CancelClose`, then one question per dirty tab), run from `ui`; the window closes with `ViewportCommand::Close` everywhere; our own `beforeunload` in the browser | **On macOS an eframe app must not leave by closing its window**: AppKit's Touch Bar code then raises an uncaught exception and the app crashes at exit; `quit()` ends it through `terminate:` (and `on_exit` still runs). The check belongs in `eframe::App::logic`, which also runs while the window is minimized or hidden; ours is in `ui`, which does not, so a close then (logging out, the taskbar's Close) is not held. `CloseGuard`: one question per document with "Apply to All", a failed save asked again, a cancelled Save As stopping the quit, Revert. `web::hold_leave` for the browser. No dependency beyond egui (optional) and the macOS AppKit crates eframe already has | **Adopt** (with point 1); our question dialog stays, the guard's steps drive it |
| `craft-atomic` | `gscore-session::save` and `save_json`: temp file + rename + fsync, `.bak` once | Windows rename retry when an antivirus or indexer holds the file (ours fails the save; `save_json` even deletes the old settings file before a second rename); `F_FULLFSYNC` on macOS (our `sync_all` is a plain `fsync` there); a symlinked song is written through, not replaced by a plain file (ours replaces the link); the file's permissions kept; stale temporary files swept after a crash (ours stay); a fault-injection trait for tests | **Adopt** under our safe save (the read-back and loss check stay ours) |
| `craft-testkit` | `truncated_and_mutated_files_never_panic`: truncations and single byte flips | `hostile::hammer`: bit flips, extreme values in both byte orders, deletions, truncations, reproducible labels, and a **time limit per case** that catches hangs (ours only catches panics); `deadline` for tests that could hang | **Adopt** as a dev-dependency for the readers |
| `craft-xtask` | Our `xtask` (2,531 lines) including a hand-written SHA-256 (173 lines) and the layer check (303) | `fetch::sha256_hex` and `pins`; `layers` takes a policy table (ours has extra rules: restricted crates, no `std::fs` in the core) | **Partly:** replace our SHA-256; the layer check only if its policy covers our rules |
| `craft-midi` | We write MIDI; we cannot open a `.mid` | A hostile-input SMF reader (formats 0, 1, 2; lenient mode for damaged files) | **Adopt: MIDI import is wanted** (maintainer, 2026-12-03: Guitar Pro opens MIDI files too). The mapping from notes to tracks, strings and frets stays ours |
| `craft-mcp-server` | `gscore-cli mcp`, tools only | Resources, prompts, argument checks against the tool schemas | **Adopt** when the MCP server grows; removes our protocol code |
| `craft-update` | `update.rs`: asks GitHub for the latest release and links to it | Signed release catalogs (ed25519), download, install, self-update, portable and MSI installs | **Not now:** it fits once releases are signed and installers exist |
| `craft-i18n` | No translations | Catalogs, plurals, numbers and dates per locale; comes with `craft-platform` | **Base for translations later** |

**Toolkit-free, but ours is as good or better:**

| Crate | Verdict |
| --- | --- |
| `craft-control`, `craft-control-protocol` | The same JSON-lines wire, token and loopback server as `gscore-automation`, with more client machinery (waits, cancel, "busy" retries). Swapping would change nothing an agent sees. **Keep ours**; take `owner_only` (above) for Windows. |
| `craft-sf2` | An SF2 reader that ignores modulators, filters and LFOs; `rustysynth` (vendored) plays SoundFonts fully. **Not needed.** |
| `craft-zip`, `craft-xml` | Well made, and not worse than ours, but they guard against what our reader already refuses. Checked 2026-12-03 with hostile files built for the cases they name, run through `gscore-cli info` (release) under a 3 GB memory limit; each was refused at once with an error, no crash, no large allocation: a ZIP64 end record declaring 2^40 entries (`zip` 9 refuses "inconsistent number of files"), a `score.gpif` nested 1,000,000 elements deep, and one nested 200,000 deep inside a known element (we read GPIF with a streaming reader and serde into fixed structs, so the nesting is skipped, not recursed). Our writer is already deterministic (1980 dates). Entry reads are capped (`take`), input 64 MiB, unpacked 128 MiB. What `craft-zip` has that we lack: telling a ZIP with two entries of the same name (`has_duplicate_names`; `zip` keeps one silently) and a strict preflight. `craft-xml` is a tree API; moving GPIF reading to it would rewrite the importer for no gain. **`craft-zip`: adopt** (maintainer, 2026-12-03: code others maintain is code we do not). It wraps the same `zip` 9 we use, so nothing is built twice. It replaces our own bounded reads and writer in `gscore-gp` (GP7, GPX parts, TuxGuitar, the fingerprint, the backing-track asset) and brings the duplicate-name check and the preflight with it. **`craft-xml`: not adopted.** The code we maintain there is the GPIF mapping (serde structs), not the XML parsing, which `quick-xml` already does for us. `craft-xml` has no serde, so the switch would mean walking a tree by hand for every field: more code of our own, not less. |
| `craft-gzip`, `craft-png`, `craft-svg`, `craft-pdf`, `craft-pages` (no `ui`) | Our PDF/SVG export works, and we read no PDF or SVG. **Not needed.** |
| `craft-score` | 485 lines: MusicXML and SVG writers for a plain notes model without tablature. **Not useful.** |
| `craft-time`, `craft-timeline` (no `ui`) | Video media time (frames, timecode). Our time is ticks and microseconds. **Not needed.** |

**Toolkit-free, and new sounds for the chains:**

| Crate | What it gives | Verdict |
| --- | --- | --- |
| `craft-audio-dsp` | No dependencies, wasm, no `unsafe`; `process` does not allocate and does not depend on the block size; every effect has parameter specs (range, unit, default) and an id saved in files. 55 effects. Our chain blocks are Amp, Drive, Compressor, EQ, Chorus, Delay, Reverb, Room and Impulse (convolution), Spectrum and plugins. Theirs that we lack and a guitar or bass player uses: **noise gate** (`gate`, with hold), **tremolo**, **phaser** (2 to 12 all-pass stages, feedback), **flanger**, **vibrato**, **analog delay**, **multitap delay**, graphic EQ (10/20/30 bands), limiter, tube compressor, ring modulator, bitcrusher, distortion. Also: a BS.1770 meter (we have one), WSOLA stretch (we have one), `sync::find_offset` (the lag between two recordings of one event, with a confidence figure). | **Candidate for new blocks** (same repository as `craft-audio`, same pin). Their parameter specs let one generic block show any of them with knobs. Whether they sound good enough next to our tuned amp and drive models is for the maintainer to judge in the app; start with gate, tremolo, phaser and flanger. `find_offset` to try as a cross-check for M27's first-bar placement. |

**Need the egui fork (constraint 1):**

| Crate | What it gives | Verdict |
| --- | --- | --- |
| `craft-automation` (`ui`) | On top of what we have: synthetic input (`ui.click`, `ui.move`, `ui.drag`, `ui.wheel`, `ui.key`, `ui.ime`), `ui.find` and clicks by accessible name over the window's access tree, recorded actions with playback and an Actions panel, a per-frame profiler and gesture traces. The server side needs `craft-ui`'s `WindowHost`. | **Not adopted** while we are on crates.io egui. The parts we want (synthetic keys and clicks, finding a control by its accessible name) can be built on eframe's `raw_input_hook` and egui's AccessKit output, which we already enable. Their wire shapes can be copied so an agent knows them (MIT/Apache, attributed). |
| `craft-ui`, `craft-menu`, `craft-window`, `craft-theme`, `craft-dialogs/ui`, `craft-print/ui`, `craft-pages/ui` | A whole design system and app shell. | **Not adopted.** It would restyle the app and bring the fork. (`craft-keymap` is adopted without its UI, see above.) |

## Proposal for M26

Accepted by the maintainer on 2026-12-03, all points. Order: `craft-settings` (with
`craft-atomic`) first, then `craft-keymap`, then the rest. Agents and tests get a settings
folder of their own.

**Done:** `craft-settings` (2026-12-03, `crates/gscore-app/src/settings_file.rs`):
`config.toml`, the old `settings.json` imported value by value on the first start and left
in place, `GUITARSCORE_CONFIG_DIR` for the whole settings folder (keymap and connection file
included). craft-libs pinned at `092a2c6` for every crate (the same as `craft-audio`);
ICU went down from 2.4 to 2.3 in the lockfile, the version `craft-i18n` pins.

**Done:** `craft-dialogs` (2026-12-03, `crates/gscore-app/src/tasks.rs`): every native
file and folder dialog is queued and shown at the end of the frame on the main thread with
the window as parent; the answer becomes the same `Event` as before, so the app's handling
did not change. A dialog that cannot be shown (no portal, a panic in rfd) is an error, no
longer a Cancel. Our one-dialog lock stays. rfd is now only theirs (XDG portal, no GTK
fallback). Not used yet: `SaveFlow` and message boxes.

**Done:** `craft-quit` (2026-12-03): on macOS the app ends through `quit()`
(`NSApplication terminate:`) once the unsaved changes were asked about, after the exit work,
which now runs once; elsewhere the window closes as before. The close check moved from `ui`
to `App::logic`, so a close while the window is minimized or hidden is held too, and the
window is brought back for the question (before, such a close went through and the
recovery folders were removed). Without the `ui` feature (it needs craft-libs' egui), so
our question dialog stays and `CloseGuard` is not used; the browser keeps our
`beforeunload`. macOS-only dependency; not tried on a Mac.

**Done:** the app log (2026-12-03, `craft-platform`'s `logs`, installed in
`crates/gscore-app/src/main.rs`): `gscore.log` beside the crash reports, two older runs
kept, `RUST_LOG` filters, attached after the arguments are read; a start failure is logged
too. In the folder of `GUITARSCORE_CONFIG_DIR` when that is set, so an agent's run never
rotates the user's log away. Our crash reports stay. `TempDir`: no gain outside tests
(all our temporary folders are in tests), so it goes with the `craft-testkit` step; the
clipboard goes with synthetic input.

**Done:** `owner_only` for the control connection file on Windows (2026-12-03,
`crates/gscore-automation/src/connection.rs`): created with an access list of the user and
SYSTEM only, refused when another account could read it.

**Done:** a score page "like the system" (2026-12-03, `craft-platform` feature
`appearance`): a third theme choice (`ThemeChoice::System`, in the View menu and the
settings). On Linux and the BSDs the portal watcher answers (started only once the choice is
made); at this rev the watcher knows no theme on Windows and macOS, where winit reports it
to egui (`Context::system_theme`), so that is used there and in the browser. Light when
nothing is known. The chrome stays dark.

**Done:** "changed on disk" before Save (2026-12-03, `craft-platform`'s `FileStamp`, the
check PhotoCraft does): each tab keeps its file's stamp (length, times, inode) from before
it was read and from its last save; Save compares it and, when another program changed the
file, asks: Replace, Save as…, or Cancel. No watcher thread; a metadata-only change (Finder
tags, permissions) does not count, and a missing file is simply written again.

**Done:** `craft-keymap` (2026-12-03, `crates/gscore-edit/src/keymap.rs`, without its
`egui` feature; `crates/gscore-app/src/keys.rs` reads egui's events into its `KeyInput`):
chords in its text form (`Cmd+Z`, `Shift+G`), labels per platform (`⇧⌘Z` on macOS), the
system's reserved chords refused, step entry as a context, digits by key position
(AZERTY's unshifted row enters frets; Shift+digit still does), the user's changes as
`shortcuts` overrides in `config.toml`. The old `keymap.txt` (or the file the settings
named) and the old `shortcut_overrides` are imported once with `settings.json`. Not used
yet: shortcut sets, the board and the strip as scopes (their keys stay fixed), double
presses. Upstream note: `Layout::adjust` takes the keys at the US bracket positions as `[`
and `]` until a bracket is typed, and German `+` is one of them; the switch its docs name
(`with_position_fallback`) is not public at `092a2c6`, so we do not call `adjust`.

**Done:** `craft-atomic` under the safe save (2026-12-03, `crates/gscore-session/src/save.rs`,
`config.rs` and `export.rs`, and `crates/gscore-app/src/tasks.rs`): the song save, the JSON
writer, the exports and the app's own export writer go through `craft_atomic::atomic_write`.
Ours stay the read-back, the loss check and the `.bak` of the first overwrite (taken before
the write). Gained: the Windows rename retry when a scanner or indexer holds the file (`save_json`
used to delete the old file before a second rename; exports just failed), `F_FULLFSYNC` on
macOS, writing through a symbolic link instead of replacing it, the file's permissions and
macOS attributes kept, the directory flush. The connection file (`gscore-automation`) uses
it on Unix with the 0600 mode re-applied after replacing a file someone left readable; on
Windows its owner-only stage stays ours and only the rename is retried. Not done: sweeping
stale `.craft_tmp` files at startup (we have no folder every save lands in, and the recovery
journal has its own checksummed writer). Tests: `an_overwrite_keeps_the_files_permissions`,
`a_save_through_a_symbolic_link_keeps_the_link`, `a_rewrite_makes_a_readable_file_private_again`.

**Done:** `craft-zip` in `gscore-gp` (2026-12-03, `crates/gscore-gp/src/io/archive.rs` (new),
`gpx/mod.rs`, `gpx/write.rs`, `tg/mod.rs`, `gpif/fingerprint.rs`): GP7 and TuxGuitar
containers open through its preflight and bounded reads, with one 128 MiB total per file
(as strict as the old per-entry caps), at most 4096 entries, 8 MiB of central directory and
1024-byte names; an archive with two entries of one name is refused (`zip` kept one
silently). Writes use its deterministic writer (1980-01-01, deflate 6), which refuses
duplicate names; a song still saves to the same bytes. `zip` remains a test dependency.
`cargo xtask corpus`: 0 new losses on the 6 GP7 files in `testdata/`. Test:
`an_archive_with_two_entries_of_one_name_is_refused` (the duplicate is patched in, because
`zip` refuses to write one).

**Done:** `craft-testkit` (2026-12-03, `crates/gscore-io/tests/test_testdata.rs`): the
readers' damaged-file test now uses `hostile::hammer` — every truncation of the three DADGAD
exports, then 400 rounds per file of flips, extreme values and deletions, each case with a
time limit, so a hang fails the test; the caught-panic check stays. The full sweep is 58 s,
so `cargo xtask ci`'s runner sets `CRAFT_HOSTILE_DIVISOR=10` (5.7 s); GitHub's plain
`cargo test` sweeps all, and `CRAFT_HOSTILE_DIVISOR=1 cargo test -p gscore-io --test
test_testdata` does locally. Dev-dependency only. `TempDir`: still no production use.

**Done:** `craft-xtask`'s SHA-256 (2026-12-03, `xtask/Cargo.toml`,
`xtask/src/web/soundfont.rs`): `fetch::sha256_hex` replaces `xtask/src/sha256.rs` (deleted).
`xtask` gains the `fetch` feature's crates (craft-atomic, flate2, sha2, tar,
unicode-normalization), a build tool's cost only. Its layer check is not taken (no policy
table for our restricted crates, core `std::fs` ban or wasm list).

**Browser file service: not adopted as offered (2026-12-03).** Measured first:
force-linking `craft-platform`'s `browser`/`browser_files` grew the wasm by 17 KB (14.23 →
14.24 MiB raw; craft-i18n and ICU are in the tree but the linker drops what is unreachable),
so the bundle was not the obstacle. Two others were: `Files::save` takes the bytes when the
picker opens, so it must run inside the person's gesture, while our save computes the bytes
in the background (pick-now/write-later had to be written anyway: `src/browser_save.rs`,
`showSaveFilePicker` → `createWritable`, with the download as the fallback), and its picker
reads files through rfd's web `read`, which panics on a failed read and would abort the wasm
instance — the panic our `read_web_file` exists for. Our picker and download stay. Exports
still download.

**Done (partly):** synthetic input on our own (2026-12-03, `crates/gscore-app/src/app/control/input.rs`,
`control.rs`, `app/mod.rs`, `docs/automation.md`): `ui.click`, `ui.key` and `ui.drag` build
egui's events and hand them to the next frame in `eframe::App::raw_input_hook`; the reply
comes after that frame. `ui.find` stays out: egui 0.37 exposes the access tree only to the
platform adapter (a fork patch), so a name lookup needs the fork decision. `egui_kittest`
0.37 does not run the hook either, so the app's frame cannot be driven in a test.

**Done (2026-12-03, after the note below): `ui.find`** and `ui.click` by name, on crates.io
egui. egui keeps each pass's AccessKit nodes where the app can read them
(`ctx.viewport(|v| v.this_pass.accesskit_state)`); `app/control/access.rs` snapshots them at
the end of each frame. The fork is not needed for it. `craft-platform`'s clipboard was not
taken (it replaces egui's and adds arboard, wl-clipboard and x11rb); its fence is ours: a
copy during synthetic input stays off the system clipboard.

**Done (2026-12-03): browser exports** use the same save dialog as Save (`browser_save::ask`
in the gesture, the handle kept under the export's path, a download when refused).

**Decided (2026-12-03): stay on crates.io egui** (point 8 below). **⌘Q on macOS** left as a
known gap.

**Built (2026-12-03, after the note below): gate, tremolo, phaser, flanger** per sample in
`gscore-guitar`, `craft-audio-dsp` only as the reference. Awaiting the maintainer's ears.

**Not built: `craft-audio-dsp` blocks (2026-12-03).** Its effects are block-based
(`AudioEffect::process` over planar blocks with `set_param`); our chain is per-sample and a
block inside it would buffer and add uncompensated latency. The four effects named for the
start (gate, tremolo, phaser, flanger) are small enough to write per sample in
`gscore-guitar`, with theirs as the reference; that is a sound milestone of its own, with the
maintainer listening (see `docs/milestones/m26-handoff-craft-libs.md`, item 3).

**Done:** MIDI import (2026-12-03, `crates/gscore-gp/src/io/smf.rs` (new), `gscore-io`'s
format and import): `craft-midi` reads `.mid`/`.midi` (strict reader, hostile-input safe) and
our mapping makes a song of it: one track per MIDI track (channel 10 becomes a percussion
track), tempo and time signatures into the headers, notes on a standard-tuned guitar (lowest
fret on a free string, chords across strings, octave shifts into range) or the drum kit,
quantized to a 16th grid, with ties over beats and barlines. `FileFormat::Midi` is read only.
Tests: hand-built files in `smf.rs`, the CLI on `testdata/basic/*.mid`.

M26 is done (2026-12-03); the list below is the plan as it stood. Its "done when" (an agent opens a song, plays bars 11–12 and gets the
audio and a screenshot back) is met by steps 1–3. What it still lacks for daily use:

1. **`craft-dialogs` + `craft-platform`** (needs the maintainer's yes for the dependencies,
   about 25 new crates, mostly ICU):
   - file dialogs on the main thread through the queue, which fixes macOS Open… and removes
     the abort risk;
   - `Unavailable` reported as an error, not as a Cancel;
   - "the file changed on disk since you opened it" before a Save overwrites it (`FileWatch`
     + `SaveFlow`);
   - the control token file owner-only on Windows (`owner_only`);
   - *Follow the system* for the page's light/dark (feature `appearance`, which adds
     `craft-theme`).

   The browser keeps its own picker and download path.
2. **Synthetic input and named controls in our automation channel**:
   - methods `ui.click`, `ui.key`, `ui.drag` and `ui.find` with craft-automation's parameter
     shapes, built on `raw_input_hook` and the AccessKit tree;
   - with them, an agent can test a UI change end to end (press keys on the sync strip,
     open a dialog) instead of only reading state and screenshots.
3. **New chain blocks from `craft-audio-dsp`** (gate, tremolo, phaser, flanger first), shown
   by one generic block over its parameter specs, kept only if they sound right in the app.
   This could also become its own milestone with the sound work.
4. With point 1: the app log (`logs`), the browser's file service (`browser`,
   `browser_files`) and `TempDir` from `craft-platform`; its clipboard with point 2.
5. **`craft-settings` + `craft-keymap`**: settings that survive a bad value, a newer build
   and a second instance, an isolated profile for agents and tests, and a keymap with
   scopes (the board and the strip rebindable), a real macOS layout, reserved chords and
   shortcut sets. Moves `settings.json` and the keymap file to `config.toml` (imported on
   first start). Digits by key position on AZERTY: yes (maintainer, 2026-12-03).
6. **MIDI import** with `craft-midi`'s reader: open a `.mid` as a song (tracks, tempo,
   time signatures, notes placed on strings and frets).
7. **Small ones:** done — `craft-testkit` for the readers' hostile-input tests, `craft-xtask`'s
   SHA-256 in place of ours, `craft-atomic` under the safe save (above).
8. **Decision, not work:** whether GuitarScore should move to craft-libs' egui fork to use
   `craft-automation` and `craft-ui` directly. Before deciding, build GuitarScore on the fork
   on a branch and run the snapshot tests, to see what the 28 patches change.

The first note's "What to revisit" items are folded in above: `craft-print` stays for
printing, the dialogs follow-up is point 1, and `craft-atomic`'s ideas are part of it.

No craft-libs dependency was added by this note.
