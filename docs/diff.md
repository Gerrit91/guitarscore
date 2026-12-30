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
- **Sync markers:** each marker placed by hand that changed, with its bar and time before
  and after; those of the automatic sync as a count and how far they moved. A marker that
  only went along with its bar is no change.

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
svn diff --force --diff-cmd guitarscore song.gp   # Subversion opens it
```

Subversion's arguments (`-u -L OLD -L NEW OLD NEW`) are read as two files with labels.

Two files with or without `--diff` open a diff tab; one file still opens a song as
before, and `--labels` needs two files to compare. The tab is named from the two labels
(default: the file names). Both songs are read and compared off the UI thread; a file
that cannot be read shows a notice and opens no tab. A diff tab is never a recent file,
never enters the recovery journal, and closing it never asks about unsaved changes.

The tab opens on the first changed bar, or on the first other change (a sync marker, a
sound) when no bar changed. The songs' linked video and recording do not play in it, so
the Video window stays away.

The diff tab is read-only: edits, saving, playback and recovery ignore or refuse it, and
closing it leaves both songs unchanged. Its header shows the labels, a read-only badge, the
staff switches of the bar preview, and on the right the GitHub-style counts of the change
lines (`+N` green, `−M` red: an added line +1, a removed line −1, a changed line both; every
line of a changed bar counts; an inserted bar is one added line, a removed bar one removed
line) and Previous change /
Next change buttons; below, a summary (how many bars, tracks changed or added, layout and
sound). By default the buttons are `Shift+F8` / `F8`;
like every shortcut they are looked up from the keymap, so a rebinding in Settings ›
Editor shows at once.

**Merge…** in the header merges the diff's two songs into one: the new side is "mine",
the old side "theirs". It asks how:

- **Two versions only** (no version control needed): every difference between the two
  songs is a choice, a bar or track only one of them has included.
- **With the original version…**: choose the file both started from. A change only one
  side made is taken by itself; only places both changed are choices (as svn's merge).

The merge view opens at once. Where the result goes is decided at the first save: Save
asks for a file, suggesting the new side's. (A merge started by svn or `--merge` saves to
the output file it was given.)

The same read-only diff tab opens from the app's **File › Compare with…**: choose a song
file, and it is compared (as the old side) with the open tab's song as it is now (the new
side, unsaved edits included). The switch button after the diff's title swaps the sides.

- **Song grid:** columns are the aligned bars of the diff; each matched track has an old
  row and a new row, an added track only a new row and a removed track only an old row.
  An inserted or removed bar is a gap on the missing side. Unchanged bars are dimmed
  (their track colours blended into the grid background) while changes are bright, as in a
  code diff: a changed bar is red on its old row and green on its new row, an inserted bar
  green, a removed one red. A track's bar is marked only when that track changed in it; what
  a bar changes for every track (a section, a tempo, a double bar) is marked in the ruler
  alone. The ruler names bars by the new number with the old below when
  different (an inserted bar's number green, a removed one's red; a changed bar's mark half
  red, half green). Clicking a cell selects the bar and the track. Clicking a track's name
  shows what changed of the track itself, a second click what changed of its sound; a track
  without such changes shows the chosen bar. A
  bar chosen elsewhere (Changes panel, Next change) scrolls into view.
- **The chosen bar:** its section, tempo and other header changes stand under its title,
  then the bar old and new, then the beat and note changes of the track shown. What
  changed of the track itself (its color, pan, sounds) is shown by its row in the Changes
  panel, not with every bar. Every sign that was added is framed green where it is drawn, a
  removed one red, a changed one dark red (old) and dark green (new): sections, tempos, time
  and key signatures, repeats, endings, double bars, jumps, fermatas, feel, sound switches.
  A beat or note that only gained something (a text, a palm mute) is framed on the new side
  alone. The same change at several beats or strings is one line ("Beats 1–12, strings 1–2:
  dynamic: mf -> f"); the `+N −M` still counts every note.
- **Changes panel:** the right-hand panel is a table of every change in groups that a click
  on their title closes and opens (Bars, Song, Layout and media, Tracks, Sound), one row each: kind
  (Bar, Song, Layout, Media, Track, Sound), what, and its `+N −M`. Rows: each changed bar, the
  song's info, each layout/media summary, each changed track, each track's sound, the
  mixer buses, the master chain. The chosen row is selected as in the app's other tables
  (accent fill and bar). A bar row's arrow folds out its per-track beat/note and header
  changes (a bar repeat sign included); an inserted or removed bar is the one line **Bar
  added** / **Bar removed**, and the preview frames the whole bar green or red. **Up/Down** step through the rows, **Right/Left** unfold/fold the chosen bar and **Space** toggles it too;
  **Previous/Next change** step through the same rows (wrapping) and scroll to them.
- **Other changes in the centre:** choosing a non-bar row shows it old and new in the
  centre: a table (what, old, new; changed values red and green; a layout summary split
  into its parts). A layout change shows the page where the two versions' lines first
  differ, old and new side by side as each prints; when only one track's own line layout
  changed, that track is shown alone, at its changed break (else all tracks are shown),
  with the differing line framed across every track, reaching as far as its notes
  (beams and high or low notes included). A drum kit's sound row shows each
  part that changed (kick, snare, ...) with its own values and chain, the changed blocks' knobs
  folded under it; the merge shows them the same way. A sound row shows the settings outside the chain as a table, then the
  Sound chain board old and new (read-only, changed places outlined red/green), then one
  group per changed place in chain order ("Strings · Strike", "Place 2 · Delay changed"):
  its knobs old and new, a turned knob ringed red (old) or green (new), an added, removed
  or replaced block framed in its colour. Values no knob shows (a plugin's parameters, the
  output level) stay a table. The master chain shows the same way.
- **Bottom bar:** the two sides' labels, and the zoom (the app's score zoom and keys),
  which scales the old/new bar previews and the layout change's page previews (which take
  half the centre each at 100%, and scroll in both directions when zoomed larger).
- **Chosen bar:** the selected track's bar is shown old above new with two bars before and
  after as context (at an inserted or removed bar, two bars either side of the gap on the
  side that lacks it), numbered as each version numbers them, tablature by default; the header's staff tiles (the track panel's)
  switch standard notation, tablature and slash notation on and off, at least one stays
  on. The preview is as tall as everything drawn (notes on ledger lines included). A
  changed note is boxed on its tab string, and its whole beat is framed over every staff
  shown, reaching exactly as far as the beat's own notes and stems; a beat text change
  frames the text above the staves instead; frames reach the notes' beams too. A bar missing on one
  side shows the surrounding context and a note saying so. Changes are coloured like a code diff: additions green,
  removals red, the old value of a modification darker red and the new value darker green;
  the selected bar is outlined. The bar's beat and note changes and any bar-header changes
  are listed in words below.
- Each side's play button plays the bars that side shows, once straight through (repeat
  signs and jumps in them are not taken), with that side's sound: the old side with the
  old song's tones and mix. While a side plays, a playback cursor follows its beat through
  that side's preview (the bar lightly tinted, the beat column moving with the beat), and
  clicking a beat there moves playback to it. Only
  the shown track plays; the band toggle beside the play button plays every track and
  shows up to three instrument symbols of that side's score in one button. The bars are
  drawn larger than the score's zoom when both sides still fit on one line that way.
  While a side plays its button stops it; the song's own Play and Stop end it too.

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

Git prefers `diff.gscore.command` to the difftool, so `git difftool` prints the text diff while that is
set. Use `diff.gscore.textconv` alone for the terminal: `git config --unset diff.gscore.command`.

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

## Three-way merge

Two people who changed the same song from a common version can merge their changes with
`gscore-cli merge` or the app's merge view. Music is merged beat by beat: changes to
different bars or beats combine, inserted and removed bars and tracks are carried over.
Where both sides changed the same beat differently, or a bar's rhythm changed on one side
and anything changed on the other, that bar is a conflict and mine is kept (the beat's
other side is one choice). Song-wide fields and bar headers merge field by field; a track
removed on one side and changed on the other is a conflict. GuitarScore's sound block
merges per track in blocks: the strings (with the preset), each place of the effect
chain, the chain's output level, and the track's other sound settings (engine, MIDI
route, transposition, ...) each by themselves, so one side's delay and the other side's
reverb combine. When a side has no tone of its own or the string kinds differ, the tone
is one unit. Each mixer bus (reverb, compressor, chorus) is one question, the master chain one
per place and one for its output level, as a track's chain. Linked media and views merge as units.

```sh
gscore-cli merge BASE MINE THEIRS [-o OUT] [--path PATH]
```

The merged song is written to `OUT` (default: `MINE`), using the same safe save as
GuitarScore: a `.bak` of the file being replaced (if it exists), atomic replace, a
write/read-back comparison, and nothing replaced on a loss or error. Exit codes: **0**
merged without conflicts, **1** merged with conflicts (mine kept in `OUT`, conflicts
listed on stdout), **2** error (unreadable input, invalid merge, save failure). `--path`
names the file in conflict messages for git's driver (`%P`). A merge never overwrites a
file without a `.bak`; a panic is contained and leaves the file untouched.

### App merge view

```sh
guitarscore --merge BASE MINE THEIRS [-o OUT]
guitarscore --merge-tool BASE THEIRS MINE MERGED     # TortoiseSVN Merge Tool order
```

The desktop app opens a merge tab. The right panel is a table of the conflicts (kind,
where, the side taken), styled like the diff's Changes table and in the same groups, the
changes merged by themselves too. A bar's differing beats of one track are one row ("Bar 70,
beats 1-24"), decided together; a click on a beat in the picture decides that beat alone. **Up/Down** move the selection between rows (past closed
groups), **Right/Left** open and close the chosen row's details as in the diff, and
**Ctrl+Left** takes mine, **Ctrl+Right** theirs (**Cmd** on macOS). A click on a track's name
in the grid goes to what there is about the track itself, another click to the next. F8 and Shift+F8 go to the
next and previous conflict. A conflict row's fold arrow at its left opens its details
beneath it, one row per change; for a value conflict (stored Guitar Pro data, a nested
setting, lyrics) it lists only the lines each side has that the other does not.
**Space** opens or closes the chosen row's details too. The centre shows the chosen conflict:

- **Colors:** as in the diff, green what a side added or changed and red what the other side
  dropped. With two versions only, mine is green and theirs red. The side taken is outlined blue.
- **Values:** a color shows as its color, volume, pan, reverb and chorus as small meters. Sound
  boards and knobs of the two sides stand next to each other, drawn smaller where space is tight.
- **A sign of the bar** (a section, a tempo, a double bar) is framed where it is drawn; a
  change merged by itself is framed as in the diff, green where it was added.
- **A conflict in a bar:** the bar as mine and theirs have it, side by side with a bar
  of context either side, every conflict of the bar framed (the side taken solid in the
  accent colour, the other faint). The checkbox comes first in each heading, with the
  play and **With band** buttons right-aligned. A click on a framed beat takes that side;
  so do the box, and the Left and Right keys (mine is on the left); a ticked box is filled
  blue. Below: the merged result with a bar of context either side (the conflicts framed
  orange). A side that removed the bar shows that in a short red box saying so. The conflict row's fold-out
  shows what each side changed in the bar in words (only the beat's own change for a beat
  decision); for a conflict the bar's notes do not show (a song or track value, a line
  break) it shows each side's value. A bar header conflict (section, tempo, fermata …) is
  chosen from the rendered bars, without cryptic raw values. A beat text change frames
  the beat text instead of the notes; a lyrics conflict frames the lyrics in every bar
  shown instead of the whole bar.
- **Layout** (multi-track layout, line or page break, bars per line, page setup; marked
  **Layout** in the conflicts table and heading, like the diff view): each side's values
  in words, then each side's page where it shows, not bars (which would look alike): for
  a break the page with its bar, for bars per line or a whole-score layout the page where
  the two sides' lines part, the bar or line framed orange across every track and
  reaching as far as its notes. The file's own stored line layout text is no question: it
  follows the bars' breaks.
- **Lyrics** of each track are one decision (every track has its own, as in GP7): its
  lines and the syllables on its beats (the beats are compared without them). The values
  are shown above each side's bars at the first bar where the two sides' syllables differ,
  with a few bars of context so a line that spans bars is not cut off.
- **Anything else** (a song or track field, a whole track, a track's sound): mine's and
  theirs' value side by side, each under its checkbox, in full: lyrics line by line, a MIDI program with its
  instrument, a track as its name, tuning, program and bars with notes, stored Guitar Pro
  data as its names and texts. Lines one side has and the other not stand out in yellow.
  A conflict in a chain place or in the strings shows mine's and theirs' board, the
  checkbox in each heading with that side's values, and under each the block's knobs (or
  the strings' knob tabs) with every knob either side turned ringed, so both show the same
  knobs.

A conflict that belongs to no track (a tempo, section or other song-wide value, a bar
header field) previews the first track that has a note in that bar (else the first
track), so a resting vocal track is skipped.

The pencil after **Result** (for a conflict in one bar of one track) writes your own version instead of
mine or theirs: the merge tab holds that bar alone in the normal editor, under a banner
with mine's and theirs' bar for reference. **Save** (or the Save key) keeps the edited bar
as the conflict's choice ("Own" in the table, **Own version** in the view) and returns to
the merge; **Discard** returns without it. The own version stays in the result through
other choices until mine or theirs is taken for that bar again. Only the bar's music is
kept: changes to its tempo or time signature are not. The tab strip (whose Save and tab
switching would compete with the banner) and the track panel (song title, track sounds)
are not shown during the edit; the banner's Save/Discard are the only way out. Closing the
tab or quitting during an edit keeps the edit, then asks about the merge as usual.

The header switches the staves shown (as in the diff) and the small grid of the merged
song at the bottom (bars with conflicts marked: orange while open, green once decided).
A choice re-merges at once.

Every conflict starts **open** ("Open" in the table; the result shows mine there until
it is decided). **Save merged file** stays disabled until each one is decided: a side
taken or an own version written. **Mine for the rest** / **Theirs for the rest** in the
header decide every open one at once. **Undo** and **Redo** (the app's keys for them,
also as buttons in the header) take back decisions and own versions one at a time. A
decision belongs to its conflict, not to its place in the list: taking or dropping a bar
before it keeps it.

Below the conflicts, **Merged by themselves** lists every change the merge took without
a question (only with the original version): what mine or theirs changed where the other
side left the original alone, or what both changed the same way. Each row says where
(song field, layout, media or file metadata summary, track, bar header, a bar's notes or
rhythm, an added or removed bar or track) and which side it came from (Mine, Theirs,
Both). Choosing one shows that bar as mine, theirs and the result have it, and what each
side changed; there is nothing to decide. The grid marks those bars blue in its ruler. Sound changes are listed per track
(its sound settings, each changed chain place), with the mixer buses and the master
chain.

A sound conflict shows mine's and theirs' values with a box each; one about a chain
place or the strings also shows both sides' Sound chain board (read-only), the place
outlined, in the accent colour on the side taken.

**Play** (and **Stop**) beside Mine, Theirs and Result plays the bars that side shows,
with that side's own sound: mine's and theirs' bar, the result's bar with one either
side. While a side plays, a playback cursor follows its beat in that side's preview and
clicking a beat there moves playback to it. **With band** plays every track there, not
only the one shown; its icon groups up to three instrument symbols of that side's song.

After saving a merge started by version control (`--merge`, `--merge-tool`), the status
line reminds you to mark the file resolved there (`svn resolve --accept=working` or
`git add`); the app does not run either.

**Save merged file** (or Ctrl+S) writes the result to the merge
output path like any save in the app (in the background, read back and checked; a `.bak`
only of a file another program wrote last). Until it is saved, and again after each new
choice, the tab counts as unsaved: closing it or quitting asks first. The normal editing
keys do not modify a merge tab, and auto save leaves it alone.

### git merge driver and `git mergetool`

Enable the `.gp` merge driver in `.gitattributes` and configure it:

```gitattributes
*.gp diff=gscore merge=gscore
```

```sh
git config merge.gscore.name "GuitarScore merge driver"
git config merge.gscore.driver "gscore-cli merge %O %A %B -o %A --path %P --no-backup"
```

`--no-backup`: git hands the driver temporary files in the working copy and keeps every
version itself, so a `.bak` beside its temporary file would only stay behind as an
untracked file.

A clean merge succeeds in git; a conflict exits 1 (git reports the file as conflicted)
and leaves a valid `.gp` file with mine's side in the working copy. Open it in the app
merge view to choose the other side and save, then `git add` the file.

To resolve conflicts interactively with the app, configure `git mergetool` (git calls
`BASE` the common base, `LOCAL` mine, `REMOTE` theirs and `MERGED` the output):

```sh
git config merge.tool gscore
git config mergetool.prompt false
git config mergetool.gscore.cmd 'guitarscore --merge-tool "$BASE" "$REMOTE" "$LOCAL" "$MERGED"'
git mergetool -- song.gp
```

Resolve the conflicts, click **Save merged file**, close the merge window, then
`git add song.gp` once you are happy with it.

### Subversion and TortoiseSVN merge conflicts

Subversion conflict files are `song.gp.rOLD` (base), `song.gp.rNEW` (theirs) and
`song.gp.mine` (mine), with the working `song.gp` as the merged output:

```sh
guitarscore --merge-tool song.gp.rOLD song.gp.rNEW song.gp.mine song.gp
```

(TortoiseSVN's Merge Tool passes the same four placeholders in the order
`%base %theirs %mine %merged`; configure the external merge tool with
`"C:\Program Files\GuitarScore\guitarscore.exe" --merge-tool %base %theirs %mine %merged`.)
For Subversion's `merge-tool-cmd` (called with base, theirs, mine, merged, and the
working-copy path as a fifth argument), a tiny wrapper passes the first four on:

```sh
#!/bin/sh
exec guitarscore --merge-tool "$1" "$2" "$3" "$4"
```

After saving the merged file, run `svn resolve --accept=working song.gp` (or choose
Resolved in TortoiseSVN); resolving is the user's step.

## What is not in step 1

Step 1 is the headless text diff. The app's diff view, TortoiseSVN Diff Viewer and
`git difftool` are step 2; the three-way merge (CLI and app merge view, git/SVN/
TortoiseSVN integration) is step 3 and is documented above.
