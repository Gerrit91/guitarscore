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

For TortoiseSVN's Diff Viewer setup, see **TortoiseSVN Diff Viewer on Windows** below.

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

## Diff in the app

The desktop app has a read-only diff view:

```sh
guitarscore --diff old.gp new.gp
guitarscore --diff old.gp new.gp --labels before after
guitarscore old.gp new.gp --labels before after   # --diff may be left out
```

Two files with or without `--diff` open a diff tab; one file still opens a song as
before, and `--labels` needs two files to compare. The tab is named from the two labels
(default: the file names). Both songs are read and compared off the UI thread; a file
that cannot be read shows a notice and opens no tab. A diff tab is never a recent file,
never enters the recovery journal, and closing it never asks about unsaved changes.

The diff tab is read-only: edits, saving, playback and recovery ignore or refuse it, and
closing it leaves both songs unchanged. Its header shows the labels, a summary of changed,
inserted and removed bars, tracks and sound, a read-only badge, and Previous change / Next
change buttons. By default those buttons are `Shift+F8` / `F8`; like every shortcut they
are looked up from the keymap, so a rebinding in Settings › Editor shows at once.

- **Song grid:** columns are the aligned bars of the diff; each matched track has an old
  row and a new row, an added track only a new row and a removed track only an old row.
  An inserted or removed bar is a gap on the missing side. Cells are coloured by status
  (same, changed, inserted/added, removed); the ruler names bars by the new number with
  the old in brackets when different. Clicking a column selects the bar, clicking a row
  selects the track.
- **Chosen bar:** the selected track's bar is shown old above new, laid out like the
  score page; a missing side says it is not in that version. Changed beats are highlighted
  amber, and the bar's beat and note changes and any bar-header changes are listed in
  words below.
- **Sound panel:** a right-hand panel lists the sound differences per track (simple
  fields, chain blocks with slot and knob changes, added/removed tracks with their tone),
  the song's buses and master chain, and each track's Guitar Pro fields such as tuning or
  pan. A sound block that cannot be read is reported as unreadable, not as a failure.

## TortoiseSVN Diff Viewer on Windows

TortoiseSVN can run the app's diff view for `.gp` files. In Windows Explorer, right-click
a folder and open **TortoiseSVN → Settings**, then **External Programs → Diff Viewer**.

To change only `.gp` files (recommended):

1. On the Diff Viewer page, click **Advanced…** (under *Configure the program used for
   comparing different revisions of files*). In the **Advanced diff settings** window,
   click **Add…**.
2. In **Add extension specific diff program**, set **Filename, extension or mime-type** to
   `.gp` (a leading `*` is stripped, so `*.gp` also works) and **External Program** to
   (with the path where GuitarScore is installed):

   ```text
   "C:\Program Files\GuitarScore\guitarscore.exe" %base %mine --labels %bname %yname
   ```

   `--diff` before `%base` is accepted too:
   `"C:\Program Files\GuitarScore\guitarscore.exe" --diff %base %mine --labels %bname %yname`.
   `%bname` and `%yname` already include their own double quotes; do not wrap them in
   quotes again. Use `%nqbname` / `%nqyname` (unquoted) if you want to quote the labels
   yourself.
3. Click **OK**, then **OK** / **Apply** on the settings dialog.

To use GuitarScore for every file type instead of only `.gp`, select **External** in the
*Configure the program used for comparing different revisions of files* group and enter
the same command in the field. Other files then use GuitarScore's unified line-diff
fallback (the same fallback `gscore-cli diff` uses), so plain text still diffs normally.

TortoiseSVN stores this in the current user's registry: per-extension tools are string
values under `HKCU\Software\TortoiseSVN\DiffTools\` named by the lower-case extension
(here `HKCU\Software\TortoiseSVN\DiffTools\.gp`), and the generic External entry is
`HKCU\Software\TortoiseSVN\Diff` (a leading `#` comments it out). The settings dialog
writes these values; editing the registry by hand is not needed.

On a modified `.gp` file, **TortoiseSVN → Diff** compares the working copy with BASE;
**Diff with previous version** and comparing revisions in the log dialog also use the
configured tool, and selecting two `.gp` files in Explorer and choosing **Diff** diffs
those two files directly. TortoiseSVN passes the two full paths for `%base` and `%mine`
(`%mine` is the working-copy file; `%base` is the exported BASE, a temporary read-only
copy in the user's `%TEMP%` folder keeping the `.gp` extension, unless *Convert files when
diffing against BASE* is off, in which case it is the pristine file). The window titles
supplied as `%bname` / `%yname` look like `song.gp : Working Base, Revision 123` and
`song.gp : Working Copy`. For a diff against BASE, TortoiseSVN waits up to 10 seconds for
the tool to become responsive (`WaitForInputIdle`), then returns; the diff window can
stay open.

**User and console notes.** TortoiseSVN starts the configured program with
`CreateProcess` in the same user session and integrity level as `TortoiseProc.exe` (the
Explorer process); it does not run a separate ownership check. The temporary `%base` file
is created by TortoiseProc in your `%TEMP%` as you, so GuitarScore can read it when it
runs as the same user. Do not mark `guitarscore.exe` as *Run this program as an
administrator*: mixing integrity levels is unsupported by Windows, and a working copy
checked out by another account or elevated (where Windows may make Administrators the
owner) may be unreadable to your user; the app then shows an error notice and opens no
diff tab.

Release builds of `guitarscore.exe` are Windows GUI-subsystem programs
(`windows_subsystem = "windows"`), so TortoiseSVN starts them with no console window.
Debug builds are console programs and open a console window when launched from
TortoiseSVN. `gscore-win-console::attach_parent_console()` only borrows an existing parent
terminal (when started from `cmd` or PowerShell) if standard output and error go nowhere;
`TortoiseProc.exe` has no console, and its `CreateProcess` creates neither a console nor
inherited handles, so the call fails harmlessly and does not open a console window.

## `git difftool`

`git diff` with the `gscore` driver (above) prints the readable diff in the terminal.
`git difftool` instead starts a per-file tool for each changed file and passes it two
files in the `LOCAL` (old) and `REMOTE` (new) environment variables. Git's `difftool` does
not call the seven-argument external-diff form; give the command `$LOCAL` and `$REMOTE`
explicitly. `$MERGED` is the path name from the diff (for example `song.gp`) and can be
used in labels. Temporary files without a `.gp` extension still open because the format
is detected from the content.

### The app's diff view

```sh
git config difftool.prompt false
git config diff.tool gscore
git config difftool.gscore.cmd 'guitarscore --diff "$LOCAL" "$REMOTE" --labels "$MERGED (old)" "$MERGED (new)"'
git difftool -- song.gp
```

`git difftool -t gscore -- song.gp` selects the tool for one run without setting
`diff.tool`. `--labels` is optional; without it the tab shows the two temporary file
names, and fixed labels (`--labels old new`) work too. If `guitarscore` is not on `PATH`,
use its full path in quotes (Windows: forward slashes or doubled backslashes). The same
settings in `.gitconfig`:

```ini
[diff]
    tool = gscore
[difftool]
    prompt = false
[difftool "gscore"]
    cmd = guitarscore --diff \"$LOCAL\" \"$REMOTE\" --labels \"$MERGED (old)\" \"$MERGED (new)\"
```

(In `.gitconfig` the quotes inside the value are escaped; `git config` writes the same
entry for you.)

Git waits for the command to exit, so close the diff window before `git difftool` starts
on the next changed file.

`difftool.trustExitCode` is false by default, so a non-zero exit from the app (for
example a failed start) is ignored and git continues. Set
`git config difftool.trustExitCode true` (or pass `git difftool --trust-exit-code`) if you
want git to stop and forward the exit code.

### Text diff in the terminal

```sh
git config difftool.prompt false
git config difftool.gscore-text.cmd 'gscore-cli diff -L "$MERGED (old)" -L "$MERGED (new)" "$LOCAL" "$REMOTE"'
git difftool -t gscore-text -- song.gp
```

Here `gscore-cli diff` receives two ordinary file paths, not git's seven-argument form,
so it uses GNU diff's exit codes: 0 equal, 1 different, 2 error. Because every file git
offers to a difftool has differences, exit 1 is normal. Leave `difftool.trustExitCode`
false (the default) so git difftool continues to the next file; with
`difftool.trustExitCode true` or `--trust-exit-code`, `git difftool` stops after the first
file with status 1. If you want trusted exit codes in a script, wrap the command so a
difference returns 0.

### `trustExitCode` and `git diff`

`difftool.trustExitCode` / `--trust-exit-code` (whether `git difftool` stops on a
non-zero tool exit) is separate from the `git diff` external-diff driver settings. In
git's external-diff form (seven arguments, `diff.gscore.command`), `gscore-cli diff` exits
0 by default even when files differ; it returns 1 for differences only when
`GIT_EXTERNAL_DIFF_TRUST_EXIT_CODE=true` is exported in the environment. Git accepts exit
code 1 as "different" only when `diff.gscore.trustExitCode true` is set too (or
`diff.trustExitCode true` for `diff.external` / `GIT_EXTERNAL_DIFF`), and git does not set
the environment variable for an attribute driver itself. Without both, leave the default:
`git diff`, `git show` and `git log -p` show the diff normally, but `git diff --quiet` and
`--exit-code` cannot tell an empty change from a real one.

### Notes on `git difftool -d`

`git difftool -d` / `--dir-diff` invokes the command once with two temporary
**directories** (not files) in `$LOCAL` and `$REMOTE`, and `$MERGED` empty, for tools
that compare directory trees. Neither `gscore-cli diff` nor `guitarscore --diff` compares
directories, so `-d` does not work with them: it receives two directory paths and fails
to read them as songs. Use per-file `git difftool` or `git diff` with the `gscore` driver
instead. `git difftool -y` is the one-shot equivalent of `difftool.prompt false`.

## What is not in step 1

Step 1 is the headless text diff. The app's diff view, TortoiseSVN Diff Viewer and
`git difftool` are step 2 and documented above; the three-way merge is step 3 in
`docs/milestones/m29-tab-diff.md`.
