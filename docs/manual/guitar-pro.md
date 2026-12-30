# Coming from Guitar Pro

GuitarScore opens Guitar Pro songs and saves them so that Guitar Pro 7 and newer can open them.

## Files

| Guitar Pro version | Open | Write |
|---|---|---|
| 7 and 8 (`.gp`) | yes | **Save** (as Guitar Pro 7) |
| 6 (`.gpx`) | yes | **File › Export** |
| 3, 4, 5 (`.gp3` `.gp4` `.gp5`) | yes | **File › Export** |
| 1 and 2 (`.gtp`) | **no** | no |

| Other programs | Open | Write |
|---|---|---|
| TuxGuitar (`.tg`) | yes | no |
| MIDI, MusicXML | yes | **File › Export** |
| PowerTab (`.ptb`) | **no**: open it in TuxGuitar and save it as `.tg` | no |
| TablEdit (`.tef`) | **no** | no |

- Before an export, GuitarScore lists what the older format cannot keep.
- When you save over a file from Guitar Pro, the original stays beside it as `.bak`.

## Features

| Area | |
|---|---|
| Notation and tablature, up to four voices | ✓ |
| Bends, slides, harmonics, whammy bar and other effects | ✓ |
| Repeats, endings, codas and jumps | ✓ |
| Chord diagrams, lyrics, fingerings | ✓ |
| Tunings, capo, concert tone, transposing instruments | ✓ |
| Volume, pan, tempo and sound changes in a song | ✓ |
| Design mode, page setup, header and footer, PDF | ✓ |
| [Synced recordings and YouTube videos](recordings.md) | ✓ |
| Scale tool, Fretlight guitars | ✗ not planned |
| mySongBook, or any other song shop | ✗ not planned |

## What is different

| In Guitar Pro | In GuitarScore |
|---|---|
| RSE sounds | Its own guitars, amps and drum kits, so a song **sounds different**. The RSE settings stay in the file. |
| Line breaks | A **layout manager** with rules for each section. [Why?](page.md#why-not-line-breaks) |
| Not in Guitar Pro | [Plugins](sound.md#plugins), [comparing and merging](version-control.md), songs as links |

## Strange text in the notices

Open a song from GuitarScore in Guitar Pro, and its **Notices** may end with lines like this:

```
::GS1:1/2:8f3a1c02:eyJ0cmFja3MiOlt7InRyYWNrIjow…
```

**This is normal.** Guitar Pro has no place for some of GuitarScore's settings, so they travel in the
notices: your sounds and effects, mixer buses, layout rules, moved signs and linked recordings or
videos.

| | |
|---|---|
| **In Guitar Pro** | The lines do nothing. Guitar Pro keeps them when it saves the song. |
| **In GuitarScore** | You don't see them, only your own notes. |
| **If you delete or change them** | The notes of the song stay, but these settings are lost. |

## What is missing

- Partial capo: kept in the file, but not shown or played
- Changes of chorus, reverb, phaser, tremolo and wah settings during a song
- Your own drum maps
- From Guitar Pro 8: tuplets inside tuplets (such bars may open with wrong note lengths), and tempos
  with decimals (120.5 loses its fraction)

More in [Known limitations](limitations.md).
