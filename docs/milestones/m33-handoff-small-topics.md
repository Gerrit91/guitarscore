# M33 handover: three small topics

For another agent or contributor. Each topic stands alone; do them in this order, one commit
each, on one new branch off the branch or commit you were given. Read `AGENTS.md` and
`CLAUDE.md` first.

## Rules that are easy to miss

- Do not push, open pull requests or merge. Do not change versions.
- Code outside tests may not index, unwrap or do unchecked integer arithmetic (clippy denies it).
- Use the widgets and wording the app has already (`app/style.rs`, `app/icons.rs`); no new look.
- New windows and commands go into the command palette too (`app/command_windows.rs`).
- Tests make no sound and open no window. Use only files from `testdata/`.
- **No new or changed snapshot pictures** (`crates/gscore-app/tests/snapshots`): they make the
  repository large. Test behaviour through labels and the song instead. If one of the existing
  pictures changes, stop and say so.
- Where the behaviour is not written here, ask; do not guess.
- Before a commit: `cargo fmt`, `cargo clippy -p <crate> --all-targets` without warnings, the tests
  of the crates you touched, `cargo xtask layers`.

## 1. Convert many files at once (`gscore-cli`)

`gscore-cli convert FILE -o OUTPUT` converts one file (`crates/gscore-cli/src/`). Add
`gscore-cli convert-all FOLDER --to FORMAT -o OUTPUT_FOLDER`:

- Takes every file in `FOLDER` that `convert` can read; subfolders only with `--recursive`, and
  then with the same subfolders in the output. Links to folders are not followed.
- Writes `name.<extension>` and calls the same code as `convert`, so losses are refused unless
  `--allow-losses` is given. No second conversion path.
- Never overwrites: an existing output file is skipped and reported. Two inputs with one output
  name (`a.gp4`, `a.gp5`): the second is skipped and reported.
- One bad file does not stop the others. At the end: how many were converted, skipped and failed,
  with the reason for each. The exit code is an error if any failed.
- Tests: a folder with a good, a broken and a foreign file; the name clash; an existing output;
  subfolders with and without `--recursive`; the inputs are unchanged.
- Docs: `docs/usage.md` (Command line), the box "Batch converter" in
  `docs/milestones/m33-guitar-pro-7-parity.md`: say that the command line has it, leave it open for
  the app.

## 2. PNG options on the command line

`gscore-cli render song.gp -o page.png --page N` draws a page (`crates/gscore-cli/src/render.rs`,
`crates/gscore-layout/src/png.rs`). Add:

- `--dpi N` (36 to 1200, 300 by default).
- `--transparent`: no paper behind the notes. Some signs may be drawn on a patch of paper colour;
  find those (`ColorToken` in `crates/gscore-layout`) and list them. If there are any, say what they
  look like on a transparent page before you change how they are drawn.
- Both are refused with a clear message for SVG and PDF, as `--page` is.
- Tests: the image's size at 72 dpi; the corner's alpha is 0 with `--transparent`, 255 without.

## 3. Left-handed neck in the two other windows

The fretboard tool can be turned for left-handed players (`Settings::fretboard_left_handed`, `Board`
in `crates/gscore-app/src/app/note_tools.rs`). The fretboard in Tools › Palm mutes and let ring and
in Tools › Fingering is drawn by `palm_mutes::fretboard` and still has its nut at the left.

- It follows the same setting. No second switch.
- Only left and right turn: string 1 stays on top, the strings' names stay at the left. The open
  strings' column is at the nut, so at the right.
- Clicks and drags must hit what is drawn: put the position-to-fret arithmetic into a small type
  as `Board` is, with a test that finds every fret again for both hands.
- Tests: the unit test above, and an app test that drags over frets with the setting on and reads
  the frets chosen.
