# Command line

`gscore-cli` is for scripts, version control and testing. It comes with the desktop app.
`gscore-cli --help` lists every command, `gscore-cli COMMAND --help` its options.

From the source code, write `cargo run -p gscore-cli --` instead of `gscore-cli`.

## Look at a song

| Command | Does |
|---|---|
| `info song.gp` | Title, tracks, tunings and problems |
| `dump song.gp` | The tablature as text |
| `midi-tracks song.mid` | The tracks of a MIDI or MusicXML file, as imported |

```
$ gscore-cli dump testdata/basic/steel_guitar_dadgad.gp
track 1: Steel Guitar (DADGAD)

D |-----------------0----------||
A |--------------0-------------||
G |-----------0----------------||
D |--------0-------------------||
A |-----0----------------------||
D |--0-------------------------||
```

## Convert and export

| Command | Does |
|---|---|
| `convert song.gp5 -o song.gp` | Another Guitar Pro version |
| `convert song.mid -o song.gp --midi-track "track=2 instrument=bass"` | MIDI, with a choice for a track |
| `convert-all FOLDER --to gp -o OUT --recursive` | A whole folder |
| `render song.gp -o song.svg` | The score as `.svg`, `.pdf` or `.png` |
| `wav song.gp -o song.mp3` | Audio, in the format of the file's extension |
| `wav song.gp --stems DIR` | One audio file per track |
| `midi song.gp -o song.mid` | MIDI |
| `musicxml song.gp -o song.musicxml` | MusicXML |

- If a format cannot keep everything, `convert` lists what would be lost and writes nothing without
  `--allow-losses`.
- `convert` keeps an overwritten file as `.bak`. `convert-all` never overwrites.

## Edit

```bash
gscore-cli edit song.gp -o edited.gp \
  -c "set_fret track=1 measure=1 beat=1 string=6 fret=7" \
  -c "set_duration measure=1 beat=1 duration=1/8"
gscore-cli edit song.gp -o edited.gp --script edits.txt
```

A script has one command per line; `#` starts a comment. Positions count from 1.
`gscore-cli commands` lists every command, `gscore-cli keymap` the keys.

## Compare and merge

| Command | Does |
|---|---|
| `diff old.gp new.gp` | What changed in music and sound; `--tab-only` for the tab alone |
| `diff-text song.gp` | Stable text for git's textconv |
| `merge base.gp mine.gp theirs.gp -o merged.gp` | A three-way merge |

The app shows both in a window: `guitarscore --diff OLD NEW` and
`guitarscore --merge BASE MINE THEIRS -o OUT`. Setup for Git, Subversion and TortoiseSVN is in
[Comparing and merging](diff.md).

## Play and sync

| Command | Does |
|---|---|
| `play song.gp --from 5` | Plays from bar 5 |
| `play song.gp --soundfont my.sf2` | With this SoundFont |
| `play song.gp --port FLUID` | On a MIDI port; `ports` lists them |
| `sync song.gp recording.mp3 --pin 5=12.3` | Where each bar is in a recording; `--steady` for a band on a click |
| `audio-inputs` | The audio inputs |
| `audio-loop` | Outputs and inputs with their channels; can measure a cable between them |
| `plugins --check` | Lists and tries every installed plugin |

## Exit codes

| Command | 0 | 1 | 2 |
|---|---|---|---|
| `diff` | equal | different | error |
| `merge` | clean | conflicts, yours kept | error |
| all others | success | failed | wrong usage |

## Trying an update

Start a copy with `GSCORE_UPDATE_TEST_VERSION` set to an older
version (`GSCORE_UPDATE_TEST_VERSION=v0.5.1 ./guitarscore`): the update check takes that
version as its own, says "(update test)" beside it, and offers GitHub's latest release,
which then replaces the copy. Use a copy in a scratch folder, not your real install, and
`GUITARSCORE_CONFIG_DIR` for a separate settings folder. The new copy started after the
update does not get the variable.

## Environment variables

| Variable | Does |
|---|---|
| `GSCORE_SOUNDFONT` | The SoundFont to use, before any other found |
| `GUITARSCORE_CONFIG_DIR` | Another folder for settings and logs |
| `RUST_LOG` | What is logged, such as `debug` (default `warn,gscore*=info`) |
| `GSCORE_UPDATE_TEST_VERSION` | Pretend to be this version when checking for updates |

Without `GSCORE_SOUNDFONT`, a SoundFont is looked for in `~/.local/share/soundfonts/`, beside the
program, in `/usr/share/soundfonts/` and `/usr/share/sounds/sf2/`, then in the source checkout.
