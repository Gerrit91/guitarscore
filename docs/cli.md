# Command line

`gscore-cli` is a powerful companion to the app: it edits, converts, exports, plays, compares and
merges songs without opening a window. Use it for scripts, whole folders of songs and version control.
It comes with the desktop app.
`gscore-cli --help` lists every command, `gscore-cli COMMAND --help` its options.

From the source code, write `cargo run -p gscore-cli --` instead of `gscore-cli`.

[Look](#look-at-a-song) · [Convert](#convert) · [Export](#export) · [Edit](#edit) ·
[Compare and merge](#compare-and-merge) · [Play](#play) · [Audio devices](#audio-devices-and-plugins) ·
[App](#the-app) · [Development](#for-development) · [Exit codes](#exit-codes)

## Look at a song

| Command | Does |
|---|---|
| `info song.gp` | Title, tracks, tunings and problems |
| `dump song.gp` | The tablature as text; `--track 2` for one track |
| `legend` | What the signs in that tablature mean |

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

## Convert

| Command | Does |
|---|---|
| `convert song.gp5 -o song.gp` | Another Guitar Pro version |
| `convert-all FOLDER --to gp -o OUT --recursive` | A whole folder |
| `midi-tracks song.mid` | The tracks of a MIDI or MusicXML file, and how they would be imported |
| `convert song.mid -o song.gp --midi-track "track=2 instrument=bass"` | MIDI, with a choice for a track |

- If a format cannot keep everything, `convert` lists what would be lost and writes nothing without
  `--allow-losses`.
- `convert` keeps an overwritten file as `.bak`. `convert-all` never overwrites.

## Export

| Command | Does |
|---|---|
| `render song.gp -o song.pdf` | The score as `.pdf`, `.svg` or `.png`; `--all-tracks` for the full score |
| `wav song.gp -o song.mp3` | Audio, as `.wav`, `.flac`, `.mp3`, `.ogg` or `.m4a` |
| `wav song.gp --stems DIR` | One audio file per track |
| `wav song.gp --stems DIR --sample-rate 48000 --bit-depth 24` | The same, for a DAW |
| `midi song.gp -o song.mid` | MIDI |
| `musicxml song.gp -o song.musicxml` | MusicXML, for other notation programs |

- Stems also take `--mono`, `--no-mixer` (without the mixer's volume and pan) and
  `--names "{number} {track}"`.

## Edit

| Command | Does |
|---|---|
| `edit song.gp -o edited.gp -c "..."` | Changes a song; `-c` can be repeated |
| `edit song.gp -o edited.gp --script edits.txt` | The same from a file, one command per line |
| `commands` | Every editing command with its parameters |

```bash
gscore-cli edit song.gp -o edited.gp \
  -c "set_fret track=1 measure=1 beat=1 string=6 fret=7" \
  -c "set_duration measure=1 beat=1 duration=1/8"
```

There are more than 100 editing commands. Some of them:

| Topic | Commands |
|---|---|
| Notes | `set_fret` `clear_note` `move_note` `set_duration` `set_tie` `set_note_effect` `set_beat_effect` |
| Bars | `insert_measure` `delete_measure` `move_measures` `set_time_signature` `set_repeat` `set_section` |
| Tracks | `insert_track` `duplicate_track` `rename_track` `set_track_capo` `set_track_string_pitch` |
| Sound | `set_track_program` `set_track_volume` `set_track_pan` `set_tempo` |
| Whole song | `transpose_notes` `transpose_tunings` `refinger` `set_song_text` `set_page_setup` |

- Positions count from 1.
- In a script, `#` starts a comment.
- A text with spaces starts with `%%`, and each space is `%20`:
  `set_song_text field=title text=%%My%20Song`

## Compare and merge

| Command | Does |
|---|---|
| `diff old.gp new.gp` | What changed in music and sound; `--tab-only` for the tab alone |
| `merge base.gp mine.gp theirs.gp -o merged.gp` | Combines two versions of the same song |
| `diff-text song.gp` | The song as text, for `git diff` |

Pictures and the setup for Git, Subversion and TortoiseSVN: [Version control](manual/version-control.md).

## Play

| Command | Does |
|---|---|
| `play song.gp --from 5 --speed 0.8` | Plays from bar 5 at 80 % speed |
| `play song.gp --soundfont my.sf2` | With this SoundFont |
| `play song.gp --port FLUID` | On a MIDI port |
| `ports` | The MIDI ports |
| `sync song.gp recording.mp3 --pin 5=12.3` | Where each bar is in a recording; `--steady` for a band on a click |

## Audio devices and plugins

| Command | Does |
|---|---|
| `audio-inputs` | The audio inputs |
| `audio-loop` | The outputs and inputs with their channels; can measure the delay of a cable between them |
| `plugins` | The installed CLAP and VST3 plugins; `--check` also tries each one |

## The app

| Command | Does |
|---|---|
| `gui song.gp` | Starts the app with this song |
| `keymap` | Every keyboard shortcut |

## For development

| Command | Does |
|---|---|
| `audit FOLDER` | What Guitar Pro 7 files would lose when saved again |
| `bench song.gp` | How fast a song opens and edits |
| `control METHOD` | Calls a running development build, see [automation](automation.md) |
| `mcp` | The same for AI agents, as an MCP server |
| `update JOURNAL` | Used by the app to install its own updates; not for calling by hand |

## Exit codes

| Command | 0 | 1 | 2 |
|---|---|---|---|
| `diff` | equal | different | error |
| `merge` | clean | conflicts, yours kept | error |
| all others | success | failed | wrong usage |

## Environment variables

| Variable | Does |
|---|---|
| `GSCORE_SOUNDFONT` | The SoundFont to use, before any other found |
| `GUITARSCORE_CONFIG_DIR` | Another folder for settings and logs |
| `RUST_LOG` | What is logged, such as `debug` (default `warn,gscore*=info`) |

Without `GSCORE_SOUNDFONT`, a SoundFont is looked for in `~/.local/share/soundfonts/`, beside the
program, in `/usr/share/soundfonts/` and `/usr/share/sounds/sf2/`, then in the source checkout.
