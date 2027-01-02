# Writing music

[Tablature](#tablature) · [Standard notation](#standard-notation) ·
[Step entry](#step-entry) · [Selecting](#selecting) · [Command palette](#command-palette) ·
[Chords](#chords) · [Voices](#voices) · [Fingering](#fingering) · [Bars](#bars) · [Text](#text) ·
[Highlights](#highlights) · [History](#history)

## Tablature

<img src="../media/manual/palette.png" width="150" align="right" alt="The edit palette with all its sections">

Guitars, basses and other fretted instruments get tablature by default: a line for each string, with the
number of the fret on it. Click a string to put the cursor there.

| To | Do |
|---|---|
| Enter a note | Type its fret; `1` `2` quickly is fret 12 |
| Go to another string | `↑` `↓` |
| Go to another beat | `←` `→` |
| Change a note's length | `+` shorter, `-` longer |
| Move the note to the next string, same fret | `Alt+↑` `Alt+↓` |
| Move the note to the next string, same pitch | `Ctrl+Shift+↑` `Ctrl+Shift+↓` |
| Add an effect | Click its tile, or press its key (shown in the tooltip) |
| Remove a note | `Delete` |
| Remove a bar | `Ctrl+Delete` |

An effect goes on the note under the cursor, so a chord can hold a bass note and a harmonic. Select
the beat (`Shift+↑`) to put it on the whole chord.

**Tools** also shows a fretboard, a keyboard and a drum map to click notes on.

## Standard notation

Every track can also be shown in standard notation. Keyboards, bowed strings, winds and voices get it by
default instead of tablature; guitars and basses get both.

The tiles under **Appearance** in the track panel show and hide each staff:

| Tile | Shows |
|---|---|
| **Standard notation** | Notes on five lines |
| **Tablature** | Strings and frets |
| **Slash notation** | Only the rhythm |
| **Grand staff** | A second staff for the notes below middle C, as for a piano |

Both staves show the same music. Click the standard notation, and the keyboard writes there:

| To | Do |
|---|---|
| Enter a note | Click its line or space, then `Enter` |
| Move the note up or down in the key | `↑` `↓` |
| Move only the cursor | `Ctrl+Alt+↑` `Ctrl+Alt+↓` |
| Add a note to a chord | Move only the cursor to its line, then `Enter` |

The app chooses the string and fret for you. Lengths, effects and `Delete` work as on the tablature.
To type frets again, click the tablature.

## Step entry

`Shift+N`, or its tile at the top of the edit palette, turns step entry on and off; `Escape` ends it
too. While it is on, a note from the keyboard or MIDI moves the cursor on to the next beat:

| Key | Does |
|---|---|
| `0` to `9` | Fret, on the tablature |
| `Enter` | The note of the cursor's line, on standard notation |
| `A` to `G` | Note by name |
| `Shift+A` to `Shift+G` | Adds a note to the chord just entered |
| `R` | Rest |
| `Alt+↑` `Alt+↓` | The note just entered, a semitone up / down |

The mouse writes too. The note to be written shows under the pointer, and the cursor stays on the beat
you click:

| On | Do | Result |
|---|---|---|
| Tablature | Click a string | The last fret; at first `0` |
| Tablature | Press, **drag up or down**, let go | Another fret; `Escape` cancels |
| Standard notation | Click a line or space | That note |
| A beat with notes | Click beside them | One more note in the chord |
| A note | Click it | Takes it out |

Dragging does not select beats here: use `Shift` + arrows, or turn step entry off.

## Selecting

| To select | Do |
|---|---|
| Beats | Drag, or `Shift` + arrows |
| A bar | Double-click, or drag over its beats up to the barline; with `Shift` and the arrow keys, one press after its last beat |
| The track | Triple-click |
| Single notes anywhere | `Ctrl`+click each: a cursor for every one |

Selected bars can be dragged onto others. If only one track's bars are selected, only that
track changes.

| Drop them | Result |
|---|---|
| Just so | They swap places with the bars there |
| With `Ctrl` | A copy replaces the bars there |
| With `Ctrl+Shift` | A copy goes in between; the song gets longer |
| After `Escape` | Nothing changes |

`Ctrl+Shift+V` pastes with options. On a track with other strings, **Keep the pitch** gives the
notes new frets so that they sound the same. Notes too low for the strings get a negative number.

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
- **Show this chord's diagram** off shows the chord's name alone.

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

The page layout puts lyrics **Below staff** or **Above staff**, or hides them.

**Beat text** is the tile beside it.

## Highlights

Colors behind the notes, for practice, teaching or your own marks. They are printed and exported too.
Other programs do not show them.

| To | Do |
|---|---|
| Mark one note | Put the cursor on it and choose a color from the palette under **Notation** |
| Mark beats or bars | Select them and choose a color |
| Take a color away | Choose it again, or the crossed-out tile |
| Hide all highlights, also in print | **Show highlights** under the colors |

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
