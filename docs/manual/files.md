# Files

## What can be read and written

| Format | Open | Write |
|---|---|---|
| Guitar Pro 7 (`.gp`) | yes | **Save** |
| Guitar Pro 3 to 6 | yes | Export |
| MIDI, MusicXML | Import | Export |
| TuxGuitar (`.tg`) | Import | |
| ASCII tab, PDF, PNG, SVG | | Export |
| WAV, FLAC, MP3, Ogg, M4A | | Export › Audio |

**Good to know**

- A song opened from the file manager is a new tab in the open window. `guitarscore --new-window`
  opens a window of its own. *(Desktop)*
- MIDI files do not say which strings were used, so a window asks for instrument and tuning first.
- **Selected bars (PNG)** makes a picture of just those bars.
- **Tools › Convert files…** converts a whole folder. *(Desktop)*
- **File › Save as template…** keeps tracks and sounds for new songs. *(Desktop)*

## Stems for another program

**File › Export › Stems (WAV)…** writes one audio file per track, to mix the song in a DAW. All
files start at the song's beginning, so they line up.

![The window for the stems](../media/manual/stems.png)

| Setting | Does |
|---|---|
| Tick | Which files are written |
| File name | Follows the pattern below, or type a name of its own; the arrow beside it goes back |
| Channels | Stereo or mono; mono leaves the pan out |
| Shared effects | **Dry**: reverb, compressor and chorus in files of their own. **Wet**: each track has its share |
| Mixer | Off: every track at full volume, in the middle |

A track's own amp and effects are always in its file.

## Share a link

**File › Export › Share Link…** puts the whole song into a link that opens in any browser. Choose
fewer tracks for a shorter link; the window shows which messengers accept it. Recordings and
plugins are not included.

## Saving is careful

- Every save is checked and read back.
- A file last written by another program is kept as `.bak`.
- After a crash, GuitarScore offers to restore unsaved work.

## Compare two versions

**File › Compare with…** shows what changed between two songs. Merging, Git
and Subversion: [Version control](version-control.md).
