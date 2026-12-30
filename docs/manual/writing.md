# Writing music

[Notes](#notes) · [Selecting](#selecting) · [Command palette](#command-palette) ·
[Chords](#chords) · [Voices](#voices) · [Fingering](#fingering) · [Bars](#bars) · [Text](#text) ·
[History](#history)

## Notes

<img src="../media/manual/palette.png" width="150" align="right" alt="The edit palette with all its sections">

| To | Do |
|---|---|
| Enter a note | Type its fret; `1` `2` quickly is fret 12 |
| Change its length | `+` shorter, `-` longer |
| Move to the next string, same fret | `Alt+↑` `Alt+↓` |
| Move to the next string, same pitch | `Ctrl+Shift+↑` `Ctrl+Shift+↓` |
| Add an effect | Click its tile, or press its key (shown in the tooltip) |
| Remove a note | `Delete` |
| Remove a bar | `Ctrl+Delete` |

**Tools** also shows a fretboard, a keyboard and a drum map to click notes on.

## Selecting

| To select | Do |
|---|---|
| Beats | Drag, or `Shift` + arrows |
| A bar | Double-click |
| The track | Triple-click |
| Single notes anywhere | `Ctrl`+click each: a cursor for every one |

With several cursors, frets, effects, lengths and copying apply to all of them. `Escape` goes
back to one.

## Command palette

`Ctrl+Shift+P` finds every command and takes values straight away.

<img src="../media/manual/command-palette.png" width="480" alt="The command palette with its groups">

| Type | Result |
|---|---|
| `pm` | Palm mute |
| `bend 1/2` | A half-step bend |
| `chord Am7` | A chord diagram |
| `tempo 140`, `7/8`, `Em` | Tempo, time or key from this bar on |
| `3:2` | A triplet |
| `brush d-du-udu` | A strumming pattern over the bar |
| `@chorus` | Go to the chorus |
| `:45` | Go to bar 45 |
| `?` | List everything |

Most changes to notes show in the score while you choose. `Enter` keeps them, `Escape` does not.

## Chords

**Strokes and beat › Chord diagram…** opens a window with two ways in:

| Tab | Use it when |
|---|---|
| **Name it** | You know the frets and want the name |
| **Build it** | You know the name and want a shape for your tuning |

- **Dots** shows each note's function (`1`, `b3`, `5`) or a suggested finger.
- **Jazz symbols** writes `CΔ` instead of `Cmaj7`.

## Voices

A track can hold four independent lines, such as a bass under a melody.

| To | Do |
|---|---|
| Write in another voice | `Ctrl+Alt+1` to `4` |
| Move notes to a voice | `Alt+1` to `4` |
| Edit all voices together | `Ctrl+M` |
| Find where a voice is used | Click its number under **Notation**, then click it again: the cursor goes to its first note in the track and its beats in that bar are selected |
| Hear one voice alone | The headphones under **Notation** |

## Fingering

**Tools › Fingering…** plays the same notes elsewhere on the neck. Drag over the frets you want, or
choose **Whole neck** for the easiest fingering. The score shows the result before you apply it.

## Bars

| To | Use |
|---|---|
| Start with an upbeat | **Bar › First bar is a pickup (upbeat)** |
| Repair bars that are too short or long | **Tools › Fill bars with rests…** (notes are never changed) |
| Name a section | `Shift+Insert` |
| Change key or time | `Ctrl+K`, `Ctrl+T` |

## Text

**Lyrics** (`Shift+L`):

| Type | For |
|---|---|
| a space | the next syllable |
| `Tab` | a beat without a syllable |
| `in+the` | two words on one beat |
| `[text]` | hidden text |

**Beat text** is the tile beside it.

## History

Every change is one complete step: it is applied as a whole, or the song stays as it was. A change
to many notes at once is also one step, so one undo takes all of it back.

| To | Do |
|---|---|
| Undo | `Ctrl+Z` |
| Redo | `Ctrl+Y` or `Ctrl+Shift+Z` |
| See every step | `Shift+H`, or the clock in the toolbar |

![The History window: each step with its time, what it changed, and whether it is applied or undone](../media/manual/history.png)

- Click the **clock** on a row to bring the song to that point, back or forward.
- Undone steps stay in the list until you make a new change.
- Each step is also written to a **journal** on disk. After a crash, GuitarScore offers to restore the
  unsaved song together with its history. In the browser, only the song comes back.
- Closing a song ends its history. To keep versions for longer, use
  [version control](version-control.md).
