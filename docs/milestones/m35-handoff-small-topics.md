# M35 handover: four small topics

For another agent or contributor. Each topic stands alone; do them in this order, one commit
each, on this branch (`m35-handoff-small-topics`, off `main`). Read `AGENTS.md` and `CLAUDE.md`
first.

## Rules that are easy to miss

- Do not push, open pull requests or merge. Do not change versions.
- **Build into a target folder of your own worktree.** Do not set `CARGO_TARGET_DIR` to the main
  folder's: the two builds then use each other's libraries.
- The layout arranger (M34) is being built on the branch `layout-arranger`. Stay out of
  `crates/gscore-model`, `crates/gscore-edit`, `crates/gscore-gp`, `crates/gscore-layout` (but
  `svg.rs`), and in the app out of `app/page.rs` (but the one line topic 1 needs),
  `app/design.rs`, `app/score_view.rs`, `app/edit_staff*.rs` and `app/edit_palette.rs`.
- Nothing about file formats: no new field in a song and nothing new in a saved file.
- Code outside tests may not index, unwrap or do unchecked integer arithmetic (clippy denies it).
- Use the widgets and wording the app has already (`app/style.rs`, `app/icons.rs`); no new look.
  Icons are flat, plain and with few details.
- Every new entry goes into the command palette too (`app/command_windows.rs`,
  `app/command_values.rs`). A shortcut shown anywhere comes from the keymap.
- A setting applies at once; there is no Apply button.
- Tests make no sound and open no window. Use only files from `testdata/`.
- **No new or changed snapshot pictures** (`crates/gscore-app/tests/snapshots`). If one of the
  existing pictures changes, stop and say so.
- Only what is written here. A fault found on the way: write it down in your report, or fix it in a
  commit of its own if it is small. Where the behaviour is not written here, ask; do not guess.
- Before a commit: `cargo fmt --all`, `cargo clippy -p <crate> --all-targets` without warnings, the
  tests of the crates you touched, `cargo xtask layers`. After the last topic
  `cargo xtask web --smoke`. Add a short entry at the end of `docs/devlog.md` and tick the topic in
  `docs/milestones/m35-guitar-pro-8-parity.md`.

## 1. Pinned recent files

`Settings::recent_files` (`crates/gscore-app/src/settings.rs`) feeds File › Open Recent
(`app/bars.rs`), the start screen's table (`app/recent.rs`), the practice view and the command
palette.

- A pin at the end of a row in the start screen's table keeps the file at the top, in the order
  pinned; the others follow, newest first. A click on a pinned one's pin lets it go. The pin of a
  row that is not pinned shows on hover only.
- The same in Open Recent: pinned files first, then a separator. Pinning is done on the start
  screen and in the row's right-click menu ("Pin" / "Unpin"), not in the File menu.
- Pinned files do not count towards `MAX_RECENT_FILES` and stay on "Clear recent files". At most 20.
- Where files that no longer exist leave the recent ones at start (`app/mod.rs`), a pinned one stays
  in the list; opening it fails with the usual message.
- The settings file merges `recent_files` of two running apps (`settings_file.rs`); the pinned ones
  need a rule as well. A settings file without them opens as before.
- Tests: order, clearing, the limit, a settings file from before, two apps at once.

## 2. SVG from the app

File › Export has "Images (PNG)", a file per page. Beside it: "Images (SVG)".

- `crates/gscore-layout/src/svg.rs` writes a whole layout (`to_svg_with_music`). Add a function for
  one page, as `page_to_png` in `png.rs` has it. `to_svg` and its goldens do not change.
- The app's part follows `ExportFormat::Png` everywhere (`export.rs`, `tasks.rs`,
  `app/files.rs`, `tasks/pickers.rs`): the same file names per page, the same question before
  overwriting, the same message. In the browser as PNG does it there.
- Tests: as many files as pages; each has its page's size in millimetres and nothing from another
  page; the entry is in the menu and the command palette.
- Docs: `docs/usage.md`.

## 3. The metronome icon blinks on the beat

Guitar Pro 8 flashes on the beat. Ours is gentle (maintainer, 2026-12-29): a small sign, nothing
over the score.

- While the song plays, the toolbar's metronome icon gets a little brighter on every beat and fades
  back softly within the beat, a little stronger on the first beat of a bar. No other colour, no
  change of size, nothing else on the screen moves. It does so whether the click is on or off.
- During a count-in the count-in icon does the same instead.
- A switch "Blink on the beat" in the menu of the slim arrow beside the count-in
  (`count_in_options` in `app/toolbar.rs`), on by default and kept in the settings.
- It follows the time that is heard, as the playback cursor does, not the time that is rendered:
  find where the cursor gets it from. Changes of the time signature and of the speed count.
- An idle app must not repaint, and playback must not repaint more often than it does now.
- Nothing in the practice view.
- Tests: the brightness at known positions (4/4, 6/8, a change of signature, half speed), none when
  stopped or switched off; the switch is kept.

## 4. Fixed tempo

The speed control (`speed_control` in `app/toolbar.rs`, `Playback::set_speed`) scales the written
tempo. New is one tempo for the whole song.

- In the speed control's menu: a switch "Fixed tempo" and a number in BPM (quarters, 20 to 400,
  whole), proposed as the song's tempo at the cursor. While it is on, every tempo change of the song
  is left aside, the gradual ones too. The speed in percent stays and applies on top; the readout
  shows the tempo that is heard.
- It belongs to the open song's tab, is not saved, and is no edit: no undo step, no unsaved mark.
- Heard at once while playing, going on from the same beat.
- Off and grey, with a hover text that says why, while a recording or video is played in sync: that
  one sets the tempo.
- Exports, the MIDI file and the time shown for the song follow the written tempo as before.
- The place for it is the tempo map (`crates/gscore-play/src/tempo.rs`). Fermatas keep their pause.
- If the change grows beyond the player and the toolbar, stop and report what it would need.
- Tests: a song with a jump and a gradual change plays in even time; switching while playing keeps
  the beat; off is the written tempo again; an export is the same with it on.
