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

- MIDI files do not say which strings were used, so a window asks for instrument and tuning first.
- **Stems (WAV)…** writes one audio file per track.
- **Selected bars (PNG)** makes a picture of just those bars.
- **Tools › Convert files…** converts a whole folder. *(Desktop)*
- **File › Save as template…** keeps tracks and sounds for new songs. *(Desktop)*

## Share a link

**File › Export › Share Link…** puts the whole song into a link that opens in any browser. Choose
fewer tracks for a shorter link; the window shows which messengers accept it. Recordings and
plugins are not included.

## Saving is careful

- Every save is checked and read back.
- A file last written by another program is kept as `.bak`.
- After a crash, GuitarScore offers to restore unsaved work.

## Compare two versions

**File › Compare with…** shows what changed between two songs. Merging and Git or Subversion setup:
[Comparing and merging](../diff.md).
