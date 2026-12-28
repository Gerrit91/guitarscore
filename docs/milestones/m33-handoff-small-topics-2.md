# M33 handover 2: five small topics

For another agent or contributor. Each topic stands alone; do them in this order, one commit
each, on this branch (`m33-handoff-small-topics-2`, off `main`). Read `AGENTS.md` and `CLAUDE.md`
first.

## Rules that are easy to miss

- Do not push, open pull requests or merge. Do not change versions.
- **Build into a target folder of your own worktree.** Do not set `CARGO_TARGET_DIR` to the main
  folder's: the two builds then use each other's libraries.
- Copy and paste with several cursors is being worked on, on the branch `multi-cursor-paste`.
  Stay out of `crates/gscore-edit`, `app/page.rs`, `app/editing.rs`, `app/edit_palette.rs` and `app/edit_effects*`.
- Code outside tests may not index, unwrap or do unchecked integer arithmetic (clippy denies it).
- Use the widgets and wording the app has already (`app/style.rs`, `app/icons.rs`); no new look.
- New windows and commands go into the command palette too (`app/command_windows.rs`).
- Tests make no sound and open no window. Use only files from `testdata/`.
- **No new or changed snapshot pictures** (`crates/gscore-app/tests/snapshots`). If one of the
  existing pictures changes, stop and say so.
- Only what is written here. A fault found on the way: write it down in your report, or fix it in a
  commit of its own if it is small. Where the behaviour is not written here, ask; do not guess.
- Before a commit: `cargo fmt`, `cargo clippy -p <crate> --all-targets` without warnings, the tests
  of the crates you touched, `cargo xtask layers`. Add a short entry at the end of
  `docs/devlog.md`.

## 1. `convert-all`: what it leaves out

`crates/gscore-cli/src/convert.rs`, `find_inputs`:

- A subfolder that cannot be read stops the whole run before anything is converted. It must count
  as one failure with its reason, and the other files are converted. The input folder itself not
  being readable stays an error at once.
- A link to a file is left out without a word. Convert it like a file. Links to folders are still
  not followed, and a link that leads nowhere is a failure with its reason.
- Tests (unix only): a folder without read permission beside good files (skip the test when run as
  root), a link to a song, a broken link.

## 2. Transparent PNG: no patches of paper

With `render --transparent`, fret numbers and grace fret numbers still have a rectangle in the
paper's colour behind them, which hides the string's line (`ColorToken::Paper` in
`measure/graces.rs` and `ornaments/notes.rs`). On a coloured background these patches show.

- On a transparent page such a rectangle must take away what was drawn under it, so the background
  shows through there. The change belongs in `crates/gscore-layout/src/png.rs` alone: the drawing
  operations, SVG, PDF, the screen and a PNG with paper stay exactly as they are (goldens unchanged).
- Tests: on a transparent page a dot beside a fret number, inside its patch, has alpha 0, and the
  string's line beside the patch has not; with paper, both forms of the page draw the same as before.
- Say so in `docs/usage.md` if it describes the patches, and in the devlog.

## 3. Own tunings in the MIDI import window

The import window offers each track the common tunings (`tuning_rows` in
`crates/gscore-app/src/app/midi_import.rs`). The user's own saved ones (`Settings::tunings`) are
missing.

- They come after the proposed tuning and before the common ones, with the names they were saved
  under. A tuning with the same notes appears once, and then with the user's name.
- Only those that fit: a bass gets bass tunings, a guitar the others. Decide it as the Tuning
  window's list does (`app/track_panel/tuning.rs`); if it does not decide it, by the string count
  the window allows for that instrument.
- The proposal and the automatic choice do not change.
- Tests: an own tuning is in the list and is used by the import; one equal to a common one is there
  once.

## 4. Drum presets to and from a file

A guitar tone can be saved to a file and read from one (`crates/gscore-app/src/tone_file.rs`,
`tasks/audio_pickers.rs`, and where the tone list calls them). A drum preset (`DrumPreset`) cannot.

- The same two entries at the same place in the drum track's preset list, with the same wording.
- The same kind of file with a mark that says it is a drum preset. Opening the wrong kind gives a
  clear message ("This is a drum preset; open it on a drum track", and the other way round) and
  changes nothing. Files saved until now still open.
- A kit this version does not know is kept in the preset and said so in the message.
- A name that is taken: do what the guitar tones do.
- Tests: write and read gives the same preset; the wrong kind; a damaged and an unknown file.

## 5. Batch converter window

Tools › "Convert files…" converts a folder, as `gscore-cli convert-all` does. Not in the browser:
the entry is not there.

- Move the walk and the loop out of the command line into `crates/gscore-session` first, so both
  use the same code: it takes a callback for each finished file and a way to stop. The command line's
  output and tests stay as they are.
- The window: the folder to read and the folder to write (each a button that opens the folder
  dialog and the path beside it), the format, "Include subfolders" (on), "Convert even when the
  format cannot keep everything" (off). The button "Convert" is off until both folders are chosen.
- It runs in the background like an export (`crates/gscore-app/src/tasks.rs`), with progress ("12 of
  80") and Cancel; the file being written is finished first.
- Then the counts and the list of what was skipped or failed, with the reasons, in a list that
  scrolls. Nothing is ever overwritten.
- Escape closes the window. While it converts, closing it cancels.
- Tests: the shared code in `gscore-session` with cancel after the first file; the window through its
  labels with folders set directly.
- Docs: `docs/usage.md`; tick "Batch converter" in `docs/milestones/m33-guitar-pro-7-parity.md` and
  correct its row in `docs/parity.md`.
