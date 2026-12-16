# Diffing Guitar Pro songs

GuitarScore compares two songs by their music and sound instead of treating a `.gp` file as
an opaque zip archive. `gscore-cli diff` prints readable changes and small ASCII tablature
for the changed bars; `gscore-cli diff-text` prints one song as stable text for tools that
work line by line. Git and Subversion can call both.

## What the diff shows

- **Bars are aligned** before anything is compared: inserted and deleted bars are reported
  as inserted/removed instead of shifting every later bar, and moved bars read as removed
  plus inserted.
- **Music in words:** song information (title, artist, tempo, notes, lyrics), bar headers
  (section, tempo change, signatures, repeat/endings, directions, feel, fermata, free time,
  double bar), track fields (instrument, tuning, capo, strings, program, volume, pan,
  sends), and per bar/voice/beat/note changes: fret changes, added or removed notes and
  beats, durations, rests, text, chords, octaves, strokes and note effects such as bends,
  slides, palm mute, let ring, harmonics, vibrato, dead/ghost notes, accents and dynamics.
- **Changed bars in mini ASCII tab:** the bar before and after, side by side when they fit
  in the width (default 100 columns, `--width N`), otherwise one above the other.
- **Sound:** Guitar Pro's sound fields (program/instrument, volume, pan, sends, tunings,
  sounds and sound switches along the bars) and GuitarScore's own sound block decoded block
  by block: engine, MIDI-out route, plugin instrument, tone, string model knobs, chain
  blocks and every knob with the label the Sound chain window shows, output level, drum
  parts, compressor send, transpose, mixer buses and the master chain. A block is shown as
  added, removed, replaced or changed ("slot 3: Delay added (…)", "Amp Gain 4.5 → 6.0").
  An added or removed track is one line with its name, instrument and tone.
- **One-line summaries:** layout (page setup, line breaks, bars per line, multi-track line
  starts, bar widths), score views, linked recording/video and embedded audio with sync
  points (moved/added/removed counts), and file metadata Guitar Pro writes itself.

A file that is not a Guitar Pro/TuxGuitar/MIDI song falls back to a normal unified text
diff (`diffy`). Binary files (a NUL in the first 8 kB) print
`Binary files OLD and NEW differ`, as GNU diff. A file detected as a song but damaged is an
error with exit code 2 rather than a text diff of zip bytes.

Exit codes follow GNU diff: **0** equal, **1** different, **2** error. In git's external
diff form the command exits 0 by default, because git treats a non-zero exit as an error
unless `diff.<driver>.trustExitCode` is set. Set `GIT_EXTERNAL_DIFF_TRUST_EXIT_CODE=true`
if you want the git form to use GNU diff's exit codes (and set
`diff.gscore.trustExitCode true` in git).

Colour is off by default when not writing to a terminal; use `--color always` or
`--color never` to force it. The Subversion and git forms never colour unless `always`.

## Using it directly

```sh
gscore-cli diff old.gp new.gp
gscore-cli diff -L before -L after old.gp new.gp
gscore-cli diff old.gp new.gp --width 80 --color always
gscore-cli diff old.gp new.gp --tab-only   # header, summary, bar labels and old/new ASCII tab only
gscore-cli diff-text song.gp
```

## Showing only the changed bars' ASCII tab (`--tab-only`)

For larger changes, `--tab-only` keeps the `---`/`+++` header, the one-line summary and
the track/bar labels, but shows only the old/new mini ASCII tab of changed, inserted and
removed bars (no beats in words, sound changes, headers or other summaries):

```sh
gscore-cli diff --tab-only old.gp new.gp
```

For **git**, put the option in the external diff command. Temporarily for one command:

```sh
git -c diff.gscore.command="gscore-cli diff --tab-only" diff -- song.gp
```

or persistently (all full diffs use tab-only until changed back to `gscore-cli diff`):

```sh
git config diff.gscore.command "gscore-cli diff --tab-only"
```

For **Subversion**, pass diff options through `-x` / `--extensions`; Subversion hands them
straight to `gscore-cli`:

```sh
svn diff --force --diff-cmd gscore-cli -x "--tab-only" song.gp
svn diff --force -x "--tab-only" song.gp      # with diff-cmd set in the config file
```

Other options can be combined in the same `-x` string, for example
`-x "--tab-only --width 80"`.

## Subversion

Subversion's `diff-cmd` runs a command with GNU-diff-style arguments (`-u`, `-L label`
pairs, then the two files). `gscore-cli` accepts those arguments directly and shows the
labels in the header. Point Subversion at it in `~/.subversion/config`:

```ini
[helpers]
diff-cmd = /path/to/gscore-cli
```

or per call:

```sh
svn diff --diff-cmd gscore-cli song.gp
```

Subversion marks `.gp` zip archives with a binary `svn:mime-type`, so it normally refuses to
show their diff at all. Ask it to force the diff (the fallback still handles any plain text
files in the same repository normally):

```sh
svn diff --force --diff-cmd gscore-cli song.gp
svn diff --force song.gp                 # with diff-cmd set in the config file
```

For `svn log --diff` (which has no `--force` switch), either remove the binary property
(`svn propdel svn:mime-type song.gp`) or set it to `text/plain` on the `.gp` file once.

TortoiseSVN integration comes with step 2 (the diff window).

## Git

Tell git that `.gp` files use the `gscore` driver in `.gitattributes`:

```gitattributes
*.gp diff=gscore
```

Then configure the full diff and/or the textconv command:

```sh
git config diff.gscore.command "gscore-cli diff"
git config diff.gscore.textconv "gscore-cli diff-text"
```

`git diff`, `git show` and `git log -p` use the readable diff. `diff-text` (textconv) gives
git blame, `gitk`, IDEs and other line-based tools a stable line diff of the song: one block
per bar and track (bar header, beats in words, ASCII tab), the decoded sound block as
sorted `key = value` lines, and summaries last; the same song always gives the same text,
and editing one bar changes only that bar's block. Forge web views (GitHub and similar)
show neither the driver output nor the textconv.

## What is not in step 1

The app's diff window and TortoiseSVN Diff Viewer, and the three-way merge, are steps 2 and
3 in `docs/milestones/m29-tab-diff.md`.
