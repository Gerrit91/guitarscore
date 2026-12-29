# Using GuitarScore

The keyboard, sound setup and the command-line tool in detail. The [README](../README.md)
has the overview.

## Keyboard

| Key | Does |
|---|---|
| Arrows | Move between beats and strings (click a note to jump there) |
| Left / Right while playing | Go on a bar earlier / later |
| `0`–`9` | Type a fret; two digits typed quickly make one number (`1` `2` is fret 12) |
| `+` / `-` | Shorter / longer note |
| Insert / Delete | Add a beat; Delete removes the note under the cursor (with the notes tied to it), or the whole beat when that string has none; with Ctrl: a bar |
| Alt+Up / Alt+Down | Move the note, or the selected ones, to the higher / lower string on the same fret, for a riff or a power chord in the same shape; effects stay, and notes joined by a tie, hammer-on or slide come along (in note-name entry: a semitone up / down) |
| Ctrl+Shift+Up / Ctrl+Shift+Down | The same at the same pitch, on another fret (in note-name entry: a string up / down) |
| Ctrl+Alt+1 to Ctrl+Alt+4 | Write in voice 1 to 4 |
| Alt+1 to Alt+4 | Move the note, or the selected ones, to voice 1 to 4 (in note-name entry: a fret of a chord) |
| Ctrl+M | Multi-voice editing: all voices, or only the chosen one |
| Shift+Insert | Name the section that starts at the bar (Guitar Pro's Edit Section) |
| Right at the end of a bar | Fill it with rests, then start a new bar |
| Shift+arrows | Select beats |
| `b` / `w` | Bend / whammy bar editor |
| `p`, `h`, `v`, `x`, `g` … | Palm mute, hammer-on, vibrato, dead note, ghost note …; the palette's tooltips show every key |
| Ctrl+Z / Ctrl+Y or Ctrl+Shift+Z | Undo / redo |
| Ctrl+C / Ctrl+X / Ctrl+V | Copy / cut / paste |
| Space | Play / pause |
| Shift+Space | Play from the song's beginning |
| Ctrl+S | Save |
| Ctrl+Shift+S | Save As |
| Ctrl+Alt+S | Save all tabs |
| Ctrl+P | Print |
| Ctrl+N / Ctrl+O | New song / open files (several at once, each in its own tab) |
| Ctrl+Tab / Ctrl+Shift+Tab | Next / previous tab |
| Ctrl+W / Ctrl+Shift+W | Close the tab / close every tab (asking about unsaved changes) |
| Ctrl+, | Settings |
| Ctrl+Shift+P, Ctrl+Space | Command palette |
| Ctrl+Q | Quit (asks about unsaved changes) |
| Shift+H | History |
| Shift+L | Lyrics |
| Ctrl+K / Ctrl+T | The bar's key / time signature |
| F | Fermata |
| Ctrl+Alt+Left / Ctrl+Alt+Right | Previous / next section |
| Ctrl+Up / Ctrl+Down | Previous / next track |
| Alt+Shift+Up / Alt+Shift+Down | The note a semitone up / down |
| Ctrl+Alt+N | Add a track below the cursor's |
| Ctrl+Alt+D | Design mode |
| F11 | Full screen |
| F2 | Practice view for phones and tablets (again for the full interface) |
| F3 | Mixer in the bottom panel (again for the measure grid) |
| F8 / Shift+F8 | In a diff tab: next / previous changed bar (the header shows the keys from the keymap) |

## Design mode

Ctrl+Alt+D, or the tile in the edit panel's Staff group, shows what can be moved on the page: thin
frames around the signs, and handles over the beats and barlines. Drag one, or click it and use the
arrow keys: a pixel at a time, five with Ctrl, ten with Shift. Beats and barlines only go sideways, a bar's width by
at least one percent. Escape or a click elsewhere gives the keys back to the cursor. The back arrow
beside a line resets that line; a right-click on a changed sign resets only that one.

## Hearing a tone before choosing it

While the song plays, rest the pointer on a tone preset, a General MIDI program or a drum kit in any
of the lists: the track plays with it after a moment, and with its own sound again when the pointer
leaves. Only a click changes the song.

## Transposing

The toolbar's transposition (the tuning fork, the number and the small −/+ pair beside the
tuner) moves what the song *sounds* like: 0 to 12 semitones either way, by ear, while the
fret numbers, the tablature and the score stay exactly as they are (as Guitar Pro's track
transpose does). Click the number to type one; the − and + buttons step a semitone; the
tuning fork switches the transposition off and on again, so a part can be compared with the
written pitch (it starts off, and it is only clickable once there is something to switch).
It is kept in the song's notes, so it comes back with the file; Guitar Pro ignores it.

**Tools › Transpose…** opens the window for more: transpose the whole song or only the shown
track, and choose what moves. **Change the tunings** (the default) shifts every instrument's
open strings by the semitones — a guitar goes from E standard to Eb standard — and keeps the
fret numbers and the tablature, so the same fingerings sound lower or higher; tracks without
a real tuning (voice, piano, synth) have their notes moved instead, drum kits stay, and for
the whole song the key signatures move by the same interval so the notation reads in the new
key. Any listening transposition set with the toolbar is switched off at the same time, so
it does not add up. **Change the fingerings** moves the notes themselves on the fretboard,
re-fingered onto the strings, so the tablature shows the new pitches; a note that would leave
the strings (below the lowest open string, above the highest fret) stops that edit unchanged,
with the reason in the window. **Only the sound** does what the toolbar's fork does: the song
plays higher or lower while everything written stays as it is.

**Transpose by** counts semitones or, with **In the key**, steps of the key's scale: a third up in
G major makes B of G and C of A. A note outside the scale stays as far beside it. With bars or beats
selected the window moves **Only the selection**; a right-click on the selection opens it too. In
the key and in a selection only the fingerings can change, because a track has one tuning and one
pitch. **Move the chords too** takes the chord names and diagrams along. In the command palette:
`transpose third up`, `transpose -2`; in `gscore-cli edit`: `transpose_passage`.

### Transposing instruments and concert tone

Some instruments read other notes than the ones that sound: a trumpet in Bb plays a written C
and a Bb sounds. Click the pencil beside the track name and choose **Reads: in Bb** (Eb for an
alto saxophone, F for a horn) and the octave. The staff then shows the instrument's own notes and
key signature, while the tablature and the sound stay. The track panel says "in Bb" for such a
track. A note entered by its letter, and a chosen accidental, mean the note on the staff.

**Concert tone** shows every staff as it sounds, in the song's key; a guitar stays an octave up as
always. The switch is in the key signature window, in the page settings and in the command
palette, and it is saved with the song. The key signature you choose is always the one that sounds.

**Read other tunings and capos as standard** (Settings › Page layout) writes a guitar or bass that is
tuned up or down as a whole, or has a capo, as if it were in standard tuning: you read the frets
you know. The tablature and the sound do not change.

Commands: `set_track_written_pitch track=2 semitones=-2 octave=0` and `set_concert_tone on=true`.

Open **Tools → Tuner** to play a reference tone or tune from an audio input (in a
browser: the microphone, see below). Choose the device in **Settings → Audio I/O → Audio & MIDI input**.
The desktop tuner starts listening to that input when you open it or select **Listen**.
Grant microphone access if prompted. Play one string at a time. **Chromatic** follows
the nearest note. Select a numbered string to keep its open pitch as the target even
when the instrument is more than a semitone away. The scale runs from 50 cents flat
to 50 cents sharp. The number shows the full difference and the tuner marks notes
within three cents as in tune. The display briefly holds the last clear pitch
as a string fades. A new string can replace it immediately.

With a capo on the shown track, **Capo on fret N** raises every numbered string's
target by the capo's frets, for tuning with the capo in place. It starts off: a capo
does not change what an open string sounds like.

If the input is unplugged, busy or stops sending, the tuner shows **Waiting for the
input** and opens the same input again every two seconds until it is back. It never
switches to another device. The monitor stays muted after a reconnect. A refused
microphone permission or settings the input cannot use wait for **Retry**.

For a compensated fretboard, expand **String offsets** in **Listen**. Click a value
to type cents or drag it in tenths of a cent (−50 to +50). Then select a numbered
string. For example, −2.5 makes the meter center 2.5 cents below the usual pitch
and lowers that string’s reference tone by the same amount. **Chromatic** stays
in equal temperament. GuitarScore remembers offsets locally
for every track with the same open-string tuning. **Reset offsets** clears that
tuning. This leaves the score and song playback unchanged.

In **Play a tone**, choose a note from the picker to adjust its reference tone
independently. The cent control follows your selection. With a numbered string
selected it edits that string’s offset instead. **Reset** clears only the selected
note or string. Both use the A4 setting as their starting point.

If the level stays at **Silence**, check the system microphone mute, input gain
and selected channel. A speaker or HDMI monitor source carries playback audio.
Choose a microphone or instrument input instead. **Audio I/O…** closes the tuner
and opens input settings. The level moves even when the tuner has no clear pitch.

To hear your instrument through a track's sound (desktop), click the loudspeaker
in the track grid or above the Mixer strip's mute button. Guitar and bass tracks have one. Your input
then plays through the track's sound chain: amp, cabinet, effects and plugin
effects, with their knobs as you set them. Clicking another track's loudspeaker
moves monitoring there. Clicking the lit one stops it. The first time in a session
the app names the input it will use and asks you to start at low volume and use
headphones with a microphone; **Input settings…** there opens the input page, and
**Settings → Audio I/O → Feedback warning** turns that question off.

The Mixer's **Input** strip (after the metronome) has the input's meter, a trim
before the chain (−24 to +24 dB), the monitor's level, the latency and a mute.
To play louder over a backing track, raise the **Input** fader after the effects.
Try +6 dB (200% in Settings) and double-click the fader to reset to 0 dB (100%).
The boost reaches about +12 dB (400%) before the safety limiter. It leaves the
amp drive and song playback unchanged.

The track's **Reverb**, **Chorus** and **Comp** knobs also send your live sound
to separate copies of the song's effects, even with playback stopped. The bus
levels and mutes control both copies. The live compressor responds only to your
playing. The Mixer bus meters show song playback.

Muting the input closes it: the tuner and the monitor hear nothing. Direct
monitoring on an audio interface bypasses the software chain.

The tuner sits in front of the sound chains. Its **Mute monitor** is on each time
it opens, so tuning is not heard through the chain; switch it off to hear the
monitored track while tuning. With no monitored track nothing is heard.
The input and output must support a common sample rate. The monitor mutes itself
after sustained loud input; click the loudspeaker again after checking the input
gain and output routing. Which track is monitored is not saved. No audio is saved.
In a browser the tuner opens on **Play a tone**; **Listen** asks for your microphone at
once: allow it when the browser asks (the page must be on https). Once it was heard,
the tuner opens on **Listen** until the page is closed. The
browser's voice processing is switched off, so the pitch and level are the
instrument's own. The microphone stays on only while the tuner listens, and there is
no monitoring. **Audio I/O…** in the tuner (Settings → Audio I/O → Audio & MIDI
input) chooses the input and its channel, as on the desktop: **Browser default** or
one of the browser's inputs (it names them only after the site may use the
microphone: **Test input** or **Listen**), and **Mix all channels** or one
channel of an audio interface. The choice is remembered; when that input is not
there, the tuner listens to the browser's default input and says so, and when the
browser gives fewer channels than the one chosen, it mixes them and says so. The practice
view's drawer has the same tuner on its **Tuner** page, with **Play a tone** and
**Listen** but no Close: the back arrow leaves the page and stops the tuner. It leaves
out the channel and the sample rate, which the tuner window shows.
The tuning dialog (Track panel → Tuning) also has a play button beside each string.

To keep a tuning of your own, set the strings there, click the save button beside the list and
give it a name. It is then in the list for every song, above the common ones, and its name is
shown above the score. Saving under the same name changes it; the trash can deletes it, and songs
that use it keep it. The capo is not saved with it.

Change any key in Settings → Editor; the changes are kept in the settings (`config.toml`).
**Change** replaces a command's keys with one new key, **Add key** gives it another besides them.
Letters and punctuation follow your keyboard layout (`+` is `+` wherever the layout puts
it); the digits enter frets by the key's position too, so on AZERTY the digit row works
with and without Shift. On macOS the shortcuts use ⌘. `gscore-cli keymap` prints every
action id with its keys and the built-in keymap. A `keymap.txt` from an older version is
imported once.

### Fingering

**Tools → Fingering…** plays the selection, or the whole track, in other frets at the same
pitch. Choose the frets on the fretboard; the score shows the new fingering before you apply it.
**Whole neck** finds the easiest fingering by itself.

A drag on the fretboard chooses the frets and the strings it spans; over the strings' names it
chooses strings alone. A click switches a string on or off. Two strings along the whole neck turn a scale into a line that climbs on them.

In the score, blue notes moved into the part chosen, orange ones moved nearer but are still
outside, and red ones stay outside where they are. Notes that were there already have no mark.

- Notes that are not in these frets on the strings chosen go as near as they can, or
  stay. No note moves further away, and the hand does not jump for a single chord.
- Notes joined by a tie, hammer-on or slide stay on one string, and chords stay within a hand's
  span. Effects are kept.
- In the command palette, `frets 5-9` or `frets 0-24 strings 1-2` does the same for the
  selection or the cursor's bar.

### Palm mutes and let ring

**Tools → Palm mutes and let ring…** puts one of the two on many notes at once: in the selection,
or in the whole track. Choose which at the top, then the strings and frets; the score marks the
notes it would change.

### Selecting with the mouse

A drag over the score selects beats. Drag the left or right end of a selection to make it longer or
shorter. A double-click selects the bar in its track, a triple-click
the whole track.

### Several cursors

Ctrl+click (⌘+click on a Mac) on a string of another beat adds a cursor there; the same click on a
cursor takes it away. All are in one track, and may be in different bars and lines. Then:

- A fret typed goes in at every cursor, on its own string.
- Delete takes the notes under the cursors and leaves the rest of their chords.
- Effects, note lengths, ties and dynamics go to every note or beat with a cursor.
- The arrow keys move all of them together. Up and Down go on until every cursor is on the highest
  or lowest string; two that meet in a beat become one.
- Alt+Up and Alt+Down move their notes to the string beside on the same fret, Ctrl+Shift+Up and
  Ctrl+Shift+Down at the same pitch. One that cannot go further waits while the others go on.
- Copy, cut and paste take the notes under the cursors, with their lengths. *Move to voice …* takes
  them to another voice: pick the bass notes of a riff and move them together.
- Shift+Up or Shift+Down takes the whole beats: Delete then clears them, and the next fret goes in
  at every cursor.

Each of these is one undo step, and undoing it brings the cursors back. Escape or a plain click
goes back to one cursor; so do starting playback and selecting.

### Fretboard

The fretboard (**Tools → Fretboard**) shows the notes of the cursor's beat, and enters a note with
a click. *Next beat* and *Whole bar* show those notes too, as outlines. *Left-handed* turns the
neck round; string 1 stays on top.

### Templates

**File → Save as template…** keeps a song's tracks, tunings, sounds, mix and page without its
notes. **New song** then lists it under *Start with*. The templates are `.gp` files in the folder
`templates` beside the settings, so they can be copied to another computer. (Desktop only.)

### Batch converter

**Tools → Convert files…** converts every readable file in a folder (Guitar Pro, TuxGuitar,
MIDI and MusicXML) to one Guitar Pro format, as `gscore-cli convert-all` does. Choose the
folder to read and the folder to write with their buttons, the format (Guitar Pro 7, 6, 5, 4
or 3), and whether to include subfolders (on by default) and convert even when the format
cannot keep everything (off by default). **Convert** is off until both folders are chosen.
The conversion runs in the background with a progress count and **Cancel**; a cancelling
conversion finishes the file being written first. Afterwards the window shows how many
files were converted, skipped and failed, and lists what was skipped or failed with the
reason in a scrolling list. Existing files are never overwritten. Escape closes the window
(and cancels a running conversion). Not in the browser.

### Header and footer

**File → Settings → Page layout → Header and footer** sets each line around the music: its text,
left, centered or right, its size and bold. Names between percent signs are filled in, such as
`%TITLE%`, `%ARTIST%`, `%PAGE%` and `%PAGES%`; an empty field is Guitar Pro's own text. Guitar
Pro 5 and 7 files keep the texts, only Guitar Pro 7 files the rest.

### Voices

A track can hold up to four independent lines, such as a bass line under a melody. Choose the
one to write in with the buttons 1 to 4 under *Notation*. Once a track has more than one voice,
the chosen voice is black, its color is on the cursor and its button, and the others are gray: a
click does not reach them. *Multi-voice editing* (the button beside them) shows every voice black, and
a click takes the note it is on; Guitar Pro calls it multivoice, and it is saved with the song.
The dynamics and crescendos shown are the chosen voice's; with multi-voice editing and in print,
the first voice's. The colors and the gray are not printed.

*Hear only this voice* (the headphones) plays the chosen voice of the track alone; choosing
another one changes what is heard, also during playback. The other tracks play as usual, so solo
the track to hear nothing else. It is not saved, and exports have every voice.

The tiles 1→2 and 1⇄2 at the end of *Notation*, *Voices* in the score's right-click menu, the command palette
and the keys above:

- *Move to voice …* takes the note or the selected notes to another voice, at the same time and
  with the same length. Rests take their places. Tied, hammered and slid notes come along. Where
  the other voice has a beat of the same length at that time, the notes join it as a chord. Where
  it has another rhythm, other effects or a note on the same string, nothing moves, and a message
  says why.
- *Swap with voice …* swaps two voices in the cursor's bar or the selected bars. Where a
  tie, a hammer-on or a slide reaches into the next bar, that bar is swapped too.

To put a part from another track beside the notes of this one, copy its bars in the song grid,
select the bars here and choose *Paste before or after…*: with *Into voice* 1 to 4 the notes go
into that voice of the selected bars and the other voices stay. Ctrl+V replaces the whole bars.
Beats copied in the score go into the chosen voice.

### Fill bars with rests

After writing, pasting or importing, a bar can have too few or too many beats for its time
signature: a 4/4 bar with three quarter notes, say. **Tools → Fill bars with rests…** lists such
bars in the selection, the track or the whole song, and says for each what would be done. Click
one to go there. The button adds the missing rests at the end of the bars that are too short, and
removes surplus rests from the end of those that are too long. Notes are never changed: a bar
whose notes alone are too long (red) is yours to shorten.

### Pickup bar

A song often starts with a few notes before its first full bar: a pickup, also called an upbeat
or anacrusis. Write them in bar 1, without rests before them, and choose **Bar → First bar is a
pickup (upbeat)**, also in the score's right-click menu and in **File → Settings → Song**. The bar then lasts only as long as its
notes, the next bar follows at once, and the metronome counts up to it. Its length follows the
notes when you change them. Guitar Pro 7 files keep the switch.

### Notation signs

The palette's **Strokes and beat** and **Notation** sections change how the selected notes and
beats are written:

- **Barre…** asks for the fret and whether it is a half barre; beats next to each other with
  the same barre share one line, which ends at the last of them.
- **Rasgueado…** offers Guitar Pro's 18 patterns, drawn with their rhythm, fingers and directions;
  **Listen** plays the beat with the chosen one. The strokes share the beat's length. In the
  command palette: `rasgueado amii`.
- **Stem up**, **Stem down**, **Join beam** and **Break beam** replace the automatic ones; click
  the lit tile to go back to automatic. Stems turn in standard notation only; a tab's are placed by voice
  (see below).
- A tab shows stems and beams only where no standard or slash notation does. To have them beside
  standard notation too, switch on **Tablature stems with standard notation** in the page settings.
- **Tablature stems** in the page settings places each voice's stems above the tablature, below it or
  nowhere: voice 1 above and voice 2 below shows both. The command palette does it for the voice you
  are in.
  It is saved with the song.
- The page settings also say which bars are numbered (every bar, the first of each line, or none) and
  whether dynamics and the "sl." of slides are written. Songs from Guitar Pro keep their own choice;
  its Rock and Jazz styles hide dynamics, which are played all the same.
- **Change accidental** goes through the ways to write the note (F sharp, G flat); the five
  signs pick one. The pitch never changes, so signs that do not fit it are greyed out.
- **Move to the higher string** and **Move to the lower string** keep the pitch and the effects;
  notes joined by a tie, hammer-on or slide come along.
- **Slash** writes the beat as a slash; its notes still sound.
- **Timer** writes the time at which the beat is first played. It follows the tempo.
- The mordents and turns are played too; golpe signs are not.
- **Sustain pedal** (beside let ring, under **Techniques**) holds the pedal from the first selected beat to the end of the last one.
  Notes ring until it comes up. With the pedal down over the whole selection, it is lifted there.

### Command palette

Open **Tools → Command palette** (Ctrl+Shift+P or Ctrl+Space; on macOS ⇧⌘P or ⌃Space). Type part of a name,
an id or a shortcut. Letters may be missing (`plm mt` finds palm mute), first letters
work (`pm`), and so do other names (`hairpin` finds the crescendo). Use the up and down
arrows to choose a row, Tab to complete its name, Enter or a click to run it, and
Escape to cancel.

The empty field shows the six commands you used last, also after a restart, then the
groups. Type a group and a colon
to see only its rows, and go on typing to search in it:

| Type | What it lists |
|---|---|
| `go:` | Sections, tracks, songs, cursor moves |
| `note effect:`, `beat effect:` | Every effect; `note effect: sl` narrows it to slides |
| `note:`, `bar:`, `track:`, `edit:` | What changes the score |
| `play:`, `file:`, `view:`, `tool:` | Playback, songs and exports, panels, windows and settings |
| `command:` | Every command of `gscore-cli edit` |

The first letters of a group are enough (`beat:`).

These signs start a search of their own:

| Type | What it does |
|---|---|
| `@chorus`, `@bass` | Go to a section, track, tempo or time change, or text. The score shows each place while you move through the list; Escape takes you back |
| `:45`, `:+8`, `:-4` | Go to a bar, or that many bars on or back |
| `?` | List everything |

Type part of a song's title or file name to switch to its tab, or to open it if it is a
recent song.

The score shows a value, an effect, a note length or a tie while you choose it, without sound:
type it or go through the list with the arrow keys. Enter makes the edit, Escape leaves the song
as it was. Other commands, and what only changes the sound, are not shown before; nor is
anything while the song plays.

The palette also opens the windows of the menus and tiles: tuner, transpose, updates,
exports, mixer buses, settings. It has the switches of the toolbar and the grid as well: loop,
Return on Stop, metronome, count-in, the video window, mute, solo, the automation lanes.
**Tone preset…** lists the sounds for the track; a preset is also found by its name
alone. A command that has a window of its own offers it under
its values, so `bend` lists full, 1/2 and 1/4 and then the editor to draw the bend in.

A grey row cannot run now and says why, such as "Needs a note". An effect marked
**(on)** is already active. Undo works as usual.

Commands take a value right after their name and act on the cursor or the
selection. The row says what will happen before you press Enter.

A row that ends in "…" asks for its value next: choose one from the list or type
your own. Backspace in the empty field goes back. You can also type it all at once:

| Type | What it does |
|---|---|
| `bar 12`, `bar chorus` | Go to a bar, or to the next section of that name |
| `track 2`, `track bass` | Go to a track |
| `select 5-12` | Select bars |
| `repeat 10`, `repeat off` | Repeat signs around the bar or the selected bars, played 10 times |
| `bend full`, `bend 1/4`, `bend 0.25` | Bend the notes; 0.25 is a quarter of a whole step |
| `fret 12` | Put a note on the cursor's string |
| `chord Am7`, `chord G7(b9,b13)`, `chord C/E 2` | A chord's diagram, and its notes on an empty beat; a number takes another of its shapes |
| `tempo 140`, `time 7/8`, `key Em` | From this bar on |
| `section Chorus`, `text let it ring` | Name a section, write over the beat |
| `insert 4` | Empty bars before this one |
| `speed 80` | Playback speed in percent |
| `vibrato wide`, `slide out_downwards`, `palm mute on` | Any note or beat effect; its name alone lists the values |

Bends and the whammy bar also take the shapes of their editors by name, with how far they
go behind it: `prebend 1/2`, `bend-release`, `prebend-release 2`, `dive 1`, `dip`. A bend
is a full one unless you say more, the whammy bar goes two steps.

Some values say enough without a command:

| Type | What it does |
|---|---|
| `7/8` | Time signature from this bar on |
| `1/8` | The note's length |
| `3:2`, `5:4` | Tuplet: so many notes in the time of so many; `tuplet off` takes it away |
| `Em`, `G maj` | Key signature from this bar on |
| `ff` | Dynamic |

A pattern sets one stroke or finger after the other. It goes over the selected beats, or
over the cursor's bar when nothing is selected, and starts again when it runs out:

| Type | What it does |
|---|---|
| `brush d-du -udu` | Strum: `d` down, `u` up, `-` no stroke on that beat |
| `pick du`, `arpeggio ddu` | The same for pick strokes and arpeggios |
| `slap ssp-` | `s` slap, `p` pop, `t` tap |
| `wah oc-c` | `o` open, `c` closed (heard through a Wah block set to Signs) |
| `fingers pima`, `fingers 1234` | A finger for each note, chords from the lowest string up: `p i m a c` for the right hand, `0`–`4` and `T` for the left; `-` leaves a note as it is |

Spaces only make a pattern easier to read. A rest takes a letter too but gets no stroke,
so the hand keeps its movement.

Every command of `gscore-cli edit` works too, by its id. Leave out the places
and they come from the cursor: `set_fret 12`, `set_track_volume 90`,
`set_note_effect ghost on`, or with a place `set_fret 12 string=2 measure=9`.
You can type spaces for the underscores and drop `set` and `track` at the
start (`duration 1/8`, `capo 2`). Values go in order or by name, and
`track=all` transposes or palm mutes every track. The id alone shows what
the command takes; `command:` lists them all.

## Track properties

A new track (Ctrl+Alt+N, or **+** in the song grid) and a track of the song have the same window:
name, short name, performer, symbol, color and written pitch. **Track properties** opens it with
the pencil beside the track name, a double-click on the name in the song grid, the right-click
menu or the command palette. A new track also chooses its sound there; later the sounds are in the
track panel. OK applies everything as one undo step.

## Who plays a track

Click the pencil beside the track name and fill in **Played by**. For a cover
you can keep **Dave Mustaine** as the track name and put **Denis** beside it
in dimmer text. The assignment travels with the song. Clear the field to
remove it. The printed part still uses the track name or short name.

## Sound

To switch sounds during a song, give the track at least two sounds in the track
panel. Right-click a beat in the score, choose **Add automation point**, then
choose the sound to start there. This uses the clicked beat even inside a
selection. If the beat already has a point, choose **Edit sound automation…**
to open the track's list of changes. Each change of sound gets a tinted
waveform badge above any beat text. Click the badge to open the list.

In that window, **Add a sound change** uses the first selected bar or the
cursor's beat. If that position already has a change, it uses the next free
bar start. Hover over the row to check the destination before clicking.

Volume, pan and tempo changes have lanes in the track grid. Right-click a track (or the Master
row, which has the tempo) and choose **Add volume automation**; double-click the lane to unfold
it, then right-click and choose **Add a point here**, and drag points where they belong. Points go
to the beats, or anywhere with Ctrl (⌘ on macOS) held. A double click on a point opens its values.
Two points on one beat make a jump: the value arrives at the first and goes on from the second.
**Edit the points in a table…** lists them all, to type bars, beats and values; Tab goes to the next
cell. A click on the lane goes to its bar. The lane's icons
switch it off, unfold, hide or delete it. The tempo lane is grey while the audio or video sync
is on, whose sync points set the tempo while it plays along. A tempo point can have a label, such
as "rit.", which the score writes before the tempo, or be hidden in the score. Guitar Pro has no switch for the
tempo and always plays its changes.

The built-in synthesizer plays on the default audio device. It needs a General MIDI
SoundFont (`.sf2`; `.sf3` files are not supported) and finds one in this order: the
`GSCORE_SOUNDFONT` variable, `~/.local/share/soundfonts/`, the SoundFont shipped next to
the binary (release archives include FluidR3 GM, so a downloaded build has sound out of the
box), the well-known files in `/usr/share/soundfonts/` and `/usr/share/sounds/sf2/`, then
any `.sf2` there, then `assets/soundfonts/` of the checkout a source build runs from. In the app,
the toolbar's "Output" menu switches between the synthesizer, "Choose SoundFont…" and the
MIDI ports. Play starts at the cursor's note; after a pause it resumes, unless the cursor
was moved meanwhile.

Settings → Audio I/O, "Output device" chooses where the synthesizer and the tuner play:
"System default", or one of this machine's outputs (speakers, headphones, HDMI, a USB
interface, a Bluetooth speaker; on Linux as PulseAudio or PipeWire names them). "Search
again" lists outputs plugged in since. The choice takes effect at the next play; an output
that is not connected then plays through the system default and says so.

On desktop, open **Settings → Audio I/O → Audio & MIDI input** to choose an input
device. This list refreshes automatically. A new selection defaults to **Mix all
channels**. For a multichannel interface you can select the channel your instrument
uses. **Test input** measures the level without playback. Leaving the input page
or changing the configuration ends the test. You can save the sample rate, buffer
size, reference A and monitor level. The tuner uses the chosen A4 for listening
and playing a tone. Changing preferences does not start a stream. **Buffer size**
shows the duration of one requested input buffer when the rate is known. While
the input is open, “now” shows the actual frames per callback and their duration.
**Monitor output buffer** controls the separate output stream for track monitoring.
Choose a size or drag the knob up or down and release to apply. Double-click the
knob to return to **Automatic**. Start at 128 frames and try 64 if the sound is
clean. Raise the size if you hear crackles or gaps. Changing it briefly restarts
the monitor. Song playback and input capture keep their own buffers. While
monitoring, “now” shows the callback size the output driver delivers.

**Monitor latency** estimates the total delay
while monitoring a track, with a breakdown for input, plugins, and buffering
plus output. The estimate depends on driver timestamps and can miss hardware delay.
Live monitoring automatically processes the start of cabinet, body and room
impulse responses immediately. This saves 1.33 ms per response at 48 kHz compared
with song playback. The full response still plays. Recorded pre-delay in a room
response, plugin latency and device buffers still affect what you hear.
The MIDI input controls below them work independently.

The monitored track's sound changes apply to your instrument too: it plays through the
sound the song is at, or while stopped, the one at the cursor. This also works with
the track muted, so you can play its part yourself. A delay set to Sync follows
the song's tempo and the playback speed. The song's volume and pan changes do not reach
the monitor; its level stays where you set it.

### Modelled guitars and basses

Guitar and bass tracks (General MIDI programs 24 to 39) are played by modelled strings
instead of the SoundFont (Settings → Audio I/O, "Modelled guitars and basses (PM
synthesis)", on by default). Every other instrument stays on the SoundFont; drums
have recorded kits (below).

- **Tone.** A tone is the whole sound of a track: the kind of string (nylon, steel,
  electric, bass), the strings' own knobs and the effect chain after them. Each guitar and
  bass program starts on a built-in tone. The track panel on the right lists the built-in
  tones and the ones you saved; clicking one gives it to the track.
- **Sound chain.** The track panel's "Sound chain" button (and the stomp box beside the
  mute and solo buttons of every mixer strip) opens the chain of the track: "Played by" chooses the strings or the SoundFont, the strings'
  tabs set how they are plucked and ring, and up to five blocks follow: Drive, Amp, Cab,
  Room, Reverb, Comp, EQ, Gate, Chorus, Tremolo, Phaser, Flanger, Wah, Pitch and Delay. The Amp plays
  direct; put a Cab block after it for its speaker (a built-in cabinet, or an impulse
  response from a WAV file). A Gate goes first, before a Drive or the Amp, to close the
  pauses on a hissy high-gain sound. A Delay echoes at a note value (Sync) or in
  milliseconds (Free); Stereo gives left and right a time each. Its Ducking holds
  the echoes down while you play, its Dirt saturates them more with every repeat. A Wah
  goes before the Drive or the Amp: its pedal stands still (Fixed), opens with your picking
  (Touch), rocks in time with the song (Tempo) or follows the wah signs in the score
  (Signs: `o` opens it, `+` closes it, and it stays there until the next sign). A new Wah starts on Signs if the
  track has any, else on Tempo. A Pitch block shifts the track by semitones and cents; put it
  before the Amp, so the amp and its speaker keep their character. Its Mix leaves some of the
  dry sound under it (-12 at half is an octave pedal). It stays in time in playback. Smooth is
  the cleanest and best for playback, but comes about 40 ms late when you play through it; Live
  brings pick strokes within about 5 ms and the rest about 8 ms late on a guitar in E standard (the
  track's tuning decides: later with a low B or on a bass), and full chords sound rougher the
  further they are shifted. Tune the track to what you play, so its lowest string is known. "Save
  tone" and "Save as…" keep the sound under a name for other tracks and songs.
  Click an effect to show its controls. Clicking the highlighted effect opens
  the replacement list, including just after adding it.
  Dismiss the list to keep the current settings. Right-click for actions such
  as bypass, remove and copy. Drag an effect to move it.
- **Input trim and meters.** Under the chain's board, the "Input trim" knob sets how hard
  the first block is fed (−24 to +24 dB, starting at −6 dB so the strings do not pin it)
  and the small meter beside it shows that level before the chain (after the trim), left
  and right. The meter beside "Chain output" shows what leaves the chain; turn the
  "Chain output" knob to set it. Turn the trim up to drive an amp or a compressor harder,
  down to clean them up; the track's own level does not change. The trim is saved with the
  song.
- **With the song.** A tone you change on a track is saved with the song (inside the
  Guitar Pro 7 file, in a block of the song's notes that Guitar Pro leaves alone). A track
  you never touched keeps following its program's built-in tone. A bass works the same
  way.
- **Guitar Pro's sounds.** A Guitar Pro 7 file names the RSE sound of each track. Where the
  tone library maps that name to a built-in tone, the track starts on it.

### Drums

A drum track is played by recorded kits ("Samples") or by the SoundFont's kits ("MIDI"): the
switch is in the track panel and in the Sound chain window, each with its own table. A drum the
recorded kit does not have comes from the SoundFont.

- **Kits.** MuldjordKit by DrumGizmo is a rock and metal kit and the usual choice; a track on the
  Jazz program starts on Virtuosity Drums by Versilian Studios and Karoryfer Samples. The drum
  samples of the MuldjordKit are provided by DrumGizmo.org under CC BY 4.0.
- **Presets.** Each kit has a few mixes: every part's effects, level, pan and room, and the
  effects and room of the whole kit. Change them in the Sound chain window (Kit, Kick, Snare, …)
  and keep your own with "Save as…". The "Untreated" ones are the recordings without a mix. A
  changed mix is saved in the song.
- **Humanize.** Three knobs in the track panel and on the page of the drum kit's own box in the
  Sound chain window, for the recorded kits and the SoundFont's. Timing lets each hit land up to so
  many milliseconds late (at most 30), Strength lets hits be harder or softer than written, and
  Hands makes every second hit of a fast repeat weaker, as the other hand's. They start at 0: the
  kit plays exactly as written. A hardware synthesizer always does.
- **Several drum sounds.** A drum track can have several sounds and switch between them, like any
  other track. Each has its own kit, mix, room and Humanize; choose its card in the track panel to
  edit it. After a switch, what still rings of the kit before fades out through its own mix.
- A song whose drums were already mixed on the SoundFont stays there until you choose Samples.

### Mixer

The grid's "Mixer view" shows one strip per track: fader and pan after the track's chain,
sends into the reverb, compressor and chorus buses, mute and solo, and a level meter
measured in the engine. Each drum track can be split into its kit parts with a chain and
a level of their own; the "Room" knob on every part sends it into one short room the whole
kit shares (as a room's overheads glue a kit together), the drum strip's own "Room" knob
sends the whole kit, and "Room" at the end of the Sound chain window's parts
holds that room's size, decay, damping and tone. The kit's own strip is the drum bus. The buses have their
own windows; the master strip has a chain too. There is no limiter yet: a mix that is too
loud clips. Click a strip's decibel readout to type a level (the click selects the number,
so typing replaces it); the readout uses half-decibel steps down to −36 dB, below which it
shows silence (−∞).

### Sharing a reverb between sounds

Leave the track's reverb send at zero to keep the rhythm sound dry. Open the
lead sound's chain, click **+** where you want to take the signal and choose
**Send**. Turn **Reverb** to 25% to feed the mixer's reverb. Put the block
after a delay to include the echoes, or before it to send only the original
signal. The dry signal continues through the rest of the chain.

**Reverb**, **Comp** and **Chorus** each start on **Follow track**. Turning
a knob gives that bus its own level for this sound. Zero keeps it dry even
when the track send is up. Check **Follow track** again to restore the normal
post-chain send, or bypass the block to restore all three. The track fader
and pan still apply.

Each chain can have one Send block, also a whole drum kit's (not its single parts). For independent sends on a track with
several sounds, use modelled strings or plugin instruments. SoundFont sounds
on the same track share a signal.

The block's **External** tab is for a hardware effect on an audio interface with more than
two outputs: **Send only**, **Insert** (the chain goes on with what comes back) or
**Parallel** (a mix of both), the channels and the levels. The tab you choose is the one
that runs. The channels are kept on this computer, not in the song, and outputs 1 and 2 are
never offered, as they play the main mix.

1. Choose the interface under Settings › Audio I/O. On Linux, choose its **Pro Audio**
   profile in the system's sound settings if it shows only two outputs.
2. Connect the pedal: an output from 3 on to its input, its output to an input of the
   interface. Turn direct monitoring off for that input, or it can feed back.
3. Choose both channels in the block. If the song is playing, it stops once.
4. Press **Measure**. Three quiet clicks go through the pedal and set **Delay**, the time
   the sound takes out and back. The other tracks wait for it, so all stay together. You can
   also turn Delay by hand; at 0 ms the effect is heard late.

If the effect cannot play, the tab says why and the sound passes unchanged. One track at a
time can use a pair of channels. An export and the live monitor play without the effect.

### Plugins (desktop)

Settings › Audio I/O › "Plugins (CLAP, VST3)" lets GuitarScore use the CLAP and VST3
plugins installed on this computer (and in the folders added there; "Found plugins…" lists
them). An effect goes into any chain as a Plugin block (a track, a drum part, a bus, the
master); an instrument plays a track: choose "Plugin" under "Played by" in the Sound chain
window, then the instrument. Both show their parameters in the window, open their own
editor ("Open editor"), are kept with the song, and are rendered in a WAV export. Each
plugin runs in a process of its own: one that crashes or hangs is stopped and bypassed,
and "Restart" starts it again. Plugins add a little latency (about 11 ms, more with a
large device buffer), which the mixer makes up. If a plugin does not play in an audio export,
the file is still written and a message names the plugin. `gscore-cli plugins --check` lists and tries every installed plugin.

```bash
gscore-cli play testdata/basic/note_lengths.gp                        # built-in synthesizer
gscore-cli play testdata/basic/note_lengths.gp --soundfont my.sf2    # with this SoundFont
gscore-cli play testdata/basic/note_lengths.gp --from 5               # from measure 5
gscore-cli midi testdata/basic/note_lengths.gp -o note_lengths.mid   # export a MIDI file
gscore-cli musicxml testdata/basic/note_lengths.gp -o note_lengths.musicxml   # for other notation programs
gscore-cli midi-tracks song.mid                           # a MIDI or MusicXML file's tracks, as imported
gscore-cli convert song.mid -o song.gp --midi-track "track=2 instrument=bass"
```

To use an external synthesizer instead, start it and pick its MIDI port (`--port` on the
command line). Without any SoundFont, `play` uses the first MIDI port. With FluidSynth:

```bash
fluidsynth -a pipewire -m alsa_seq -is /usr/share/soundfonts/FluidR3_GM.sf2
gscore-cli ports                                          # list MIDI outputs
gscore-cli audio-inputs                                   # list input names and IDs without capture
gscore-cli audio-loop                                     # list outputs and inputs with their channels
gscore-cli play testdata/basic/note_lengths.gp --port FLUID
```

Bends and slides use a borrowed MIDI channel per note, so a bend does not move the rest of
the chord. What playback does not do yet is in `docs/gaps.md`.

`audio-loop` also measures a cable between an output and an input of one interface
(`--output <ID> --input <ID> --send 3 --return 2`): it plays short quiet clicks on that
output only, ten times by default, and says whether the delay stays the same.

The metronome and the count-in are switched in the toolbar (the switches stay as they were
left for the next start); Settings › Metronome sets the
click's volume and sound, the count-in's length (1 to 4 bars) and whether a loop is counted
in again each time it starts over. The built-in synthesizer plays its own click; a MIDI
output gets General MIDI's metronome notes. Play with a selection plays it; with Loop on,
it repeats the selected bars. Selecting more than one beat turns Loop on; click Loop to
play on past the selection instead.

The speed in the transport plays the song at 25 to 150 % of the written tempo, or at one fixed
tempo of 20 to 400 BPM, which leaves the song's tempo changes aside. Choose one from the arrow's
list or type it, also with its unit: `80 %`, `90 bpm`. A linked recording
or video that plays along sets the tempo itself: mute it for a fixed one. While a song plays, the metronome's button
lights up on every beat (the arrow beside the count-in switches this off). The gauge button left of it is the speed trainer: with Loop on, it
raises the speed by a chosen step every few passes, up to 100, 110 or 120 %.
Previous and next bar during a count-in count in again at the new bar.

File › Link a Recording… plays a recording of the song (WAV, FLAC, MP3, Ogg, M4A and
more) along with it through the built-in synthesizer; the song keeps the file's path, and
File › Unlink the Recording takes it away (both can be undone). The recording follows the
playback position and the practice speed, with its pitch kept. Either the recording or the
song is heard (**Recording** / **Song** in the strip): with the recording, the song's tracks
are silent but keep its time, so the cursor and the score follow along. There is no
count-in while a recording is linked.

The strip has a transposition like the toolbar's (tuning fork, value, −/+) for the recording, in semitones (12 either way) and cents,
for one tuned differently from the tab. The fork switches it off and
on again to compare. It is separate from the toolbar's transposition, which
moves only the score, and is saved with the song. A YouTube video cannot be transposed (its
player has no such control): transpose the score to it with the toolbar instead.

In the browser, the browser decodes the recording (WAV, MP3 and M4A play everywhere; FLAC
and Ogg in most browsers) and keeps a copy of it in the site's own storage, so the song
plays along with it again after a reload without picking the file again. The browser keeps
the six recordings linked last (at most 1.5 GB together). Sync Automatically holds the
page while it listens.

In the browser, File › Play Along › With a YouTube Video… links a video instead: paste its link, and the
song keeps the video's id with its sync points, so the song plays along with the same video
wherever it is opened. YouTube's own player shows it in a Video window that can be moved,
resized and closed (the eye in the strip shows it again). The score follows the video's
clock: Play, Pause, a loop or a click in the score move the video along, the player's own
buttons move the score, and while the video does not play (an ad, buffering) the score
waits. The strip shows the video's timeline with the bars on it (no waveform; Sync
Automatically needs a recording); the bars are pinned to it as for a recording (below). YouTube
plays only the speeds it offers, so the practice speed takes the nearest one. Menus and
popups that open over the video are hidden behind it. In the practice view the video is a
small picture you drag by the grip above it and resize by its edges. It moves aside or
shrinks for the drawer (the tuner, for example), waits hidden when there is no room at
all, and goes back to its place when the drawer is put away. Where no sync points say which bar
plays, a click on the strip moves only the video and the white line there: the Left and Right
arrow keys step it a frame (with Shift, a second), Play plays from there and Pause keeps it
where the video stopped; click the bar in the score, then right-click the white line: Pin
Bar Here. Videos play along in the browser version only: the desktop app opens a song
without its video link.

While a recording is linked, a strip above the song grid shows its waveform with the score's
bars on it, where they play now. Once the recording is read, the song syncs itself to it:
GuitarScore listens for the score's notes in the recording and pins every bar where it is
played (an intro before the song is fine). The moments that cannot be mistaken come
first: where the band comes in after a quieter passage, or plays on after a stop, the tab
and the recording are lined up exactly, and the bars in between are looked for from there
(so a band without a click cannot drift far). **Sync Automatically** does it again; a
bar you placed by hand changes only the bars up to the nearest such moment or other placed
bar on each side, the rest stay where they were. To correct
a bar, zoom in (Ctrl + mouse wheel over the waveform, or +) and drag its marker, or
right-click the waveform to pin the cursor's bar there. It stays between the bars you placed
by hand. Automatic markers in its way move: those up to the next bar you placed by hand
share the time in between, and without one they keep their spacing. Right-click a marker to
remove it. You can still correct the tab: inserting or deleting a bar moves no marker in
the recording, and the bars between two markers share the time there. Sync again after
larger corrections. Bars you place by hand guide the next **Sync Automatically**: they stay
(snapped onto the nearest notes), and the other bars are looked for near them, where the
music puts them (not evenly between them: a band without a click speeds up and slows down).
If the band played to a click, tick **Steady tempo**: the bars between the ones you placed
are then spaced evenly by the written tempo, which is exact for such a recording and is not
thrown off by passages played differently from the tab (`gscore-cli sync --steady` does the
same).
A bar may start before the recording does (a pickup bar whose rests are not recorded): the
strip shows two seconds before the recording's start for it. A click on the waveform puts
the position exactly there (the cursor goes to the nearest beat); Play starts from that
place, and Stop comes back to it. The song grid's Master row shows the recording too: each
bar's column holds the part of the recording that bar plays (its first time through), with
the sync points as lines and the position as a white line; the repeat signs and endings
are in the measure ruler above the tracks. So when the
sync goes wrong, place one or two bars roughly where they are heard and sync again; if a
whole earlier sync is wrong, **Clear Sync Points** first. Muting tracks makes no difference
to the sync. `gscore-cli sync song.gp recording.mp3 [--pin BAR=SECONDS]...` prints
where each bar was found. Bars without notes are placed between their neighbours as written. Between pinned bars the
song speeds up or slows down to stay with the recording. Clicking the waveform plays from
there. Every change can be undone and is saved with the song.

The song keeps to the recording's time only while the recording or the video is heard, or the
Video window is open. When only the score's own sound plays, it has its written tempo. To give
someone a song to practice first, mute the Audio and Video rows before you save it: it opens
with the score alone and the Video window hidden, and follows the video once they show the
window or turn on its sound.

File › Print… (or the printer in the toolbar) prints the tracks shown, on the song's pages
(Settings › Page layout), like the PDF export. On Linux and macOS a window shows a preview
and asks for the printer (the last one is remembered), the copies, the pages, portrait or
landscape (for this print only: the score is laid out again on the turned paper), how many
pages go on a sheet (1, 2 or 4) and the sides. The score is printed in its exact size on its
own paper; "Shrink to fit the paper" prints on the paper the printer is set to and makes
larger pages smaller. The printers are those of CUPS (`lpstat -e` lists them). On Windows the
PDF opens in the default PDF viewer, to print from there; in the browser the browser's own
print dialog opens, and on a phone or tablet the share sheet, where Print is one of the
choices.

File › Export › Images (PNG) writes the same pages as images with 300 dots per inch, numbered
when there are several (`song-1.png`, `song-2.png`). File › Export › Images (SVG) writes them
as SVG documents, one per page (`song-1.svg`, `song-2.svg`), with each page's size in millimetres. Their signs and letters are
outlines, so they need no fonts.

With **Transparent PNG images** in the same menu, the PNG images (these and the selected bars) have
no paper behind the notes, to lay them over a video or a page of another color.

File › Export › Selected bars (PNG), or **Save selected bars as image…** in the score's right-click
menu, writes only the selected bars as one image: cropped, without the title, with their bar numbers.
It takes whole bars, also when only some of their beats are selected; of the track they are selected
in, or of all tracks shown when the selection goes over every track.

File › Export › Audio renders the song with the chosen SoundFont as WAV (16-bit stereo,
44.1 kHz), FLAC (lossless, 24-bit), MP3, Ogg Vorbis or M4A (AAC; the lossy formats at
256 kbit/s, 44.1 or 48 kHz); `gscore-cli wav song.gp -o song.mp3 --soundfont FluidR3_GM.sf2`
does the same without the window, in the format the file's extension names. File › Export › Stems (WAV) writes one file per track (through its
chain, fader and pan) and one per mixer bus (what the tracks send through it) into a
folder, for mixing elsewhere; `gscore-cli wav song.gp --stems DIR` writes the tracks'
files from the command line. While audio is exported, the notifications (the bell) show how
far it is, with a Cancel; a cancelled export leaves an older file of that name as it was, and
stems already finished stay. Exports use all processor cores but two; a song with
plugins on its tracks takes longer, as those are rendered one after the other. File › Export › MusicXML writes every track for
other notation programs (MuseScore, Dorico, Sibelius, ...): a track shown with notation and
tablature gets a staff for each, with the same notes. Tones, volume and pan changes and the page
layout are not in it. File › Export › ASCII tab writes the string tracks as text
tablature, the same as `gscore-cli dump`. File › Import opens a Standard MIDI File, a
MusicXML score or a TuxGuitar file directly (a `.gp`-family file still goes through File › Open).

Opening a MIDI file shows the **Import MIDI** window first, because such a file does not say
which strings and tuning were used. Each track has the instrument, sound and tuning the import
guesses (one tuning for all guitars, dropped if their chords are easier that way), and **Fit** says whether its notes can be played on them, or how many would be moved
by an octave or left out. Change what is wrong, untick tracks you do not want, and choose
**Rhythm** if the notes are written too finely. **Frets** says where on the neck a track is played:
*Automatic* chooses strings as a guitarist would, staying in one position where it can. Enter imports, Escape opens nothing. The
choices are remembered for the file.

A MusicXML score (`.musicxml`, `.xml`, or compressed `.mxl`) with tablature opens straight
away, with its strings, frets, rhythm, voices and signs as written. If a part has no tablature,
the same window opens first: that part needs an instrument, a sound, a tuning and frets, and the
others stay as they are. Both kinds of file open as new songs that Save writes as `.gp`; the
file itself is never changed.

File › Export › Share Link… asks what the link carries: which tracks (with quick choices
for all, no drums, or only the track shown), the linked YouTube video and its sync points,
and GuitarScore's own sound settings (tones, effects, mixer; plugins, impulse-response
files and MIDI ports never travel, as they belong to this computer), and Guitar Pro's own
sound data (its RSE sounds and playback settings, which GuitarScore does not play from;
left out, a Guitar Pro save of the song has Guitar Pro's standard sounds). The window
then shows the
link, its length and a mark per messenger (Instagram, SMS, Discord, Slack, Telegram, email,
WhatsApp) saying whether the link fits in one message there. The song, the video and the
sync points travel; a recording never does. In the browser the link is the page's own
address (`#s=…`), which must be public for the link to open elsewhere; the desktop uses the
released browser version's address. Long links are cut by some messengers: leaving tracks
out makes them shorter, and sending the song as a file (Export › Guitar Pro 7) always works.

The Staff tiles hold Beat text and Lyrics (Shift+L): five lines of syllables, written
under the notation staff (above the tab when both are shown). Spaces separate syllables,
Tab skips a beat, a `+` puts two words on one beat (`in+the`) and `[text]` is hidden.
What is typed shows in the score at once, as one undo step per line; Cancel takes it back.
The L.H. and R.H. tiles open a small fingering window that stays open and always
shows the cursor note's finger: move through the notes with the arrows and press a
finger's key (`0`-`4` and `t` for the left hand, `p i m a c` for the right; Backspace
removes it) or click it. While the window is open those keys set fingers, not frets.
The technique matrix holds the chord diagram; a click on a diagram in the score opens it
again. The window has two tabs around one diagram. *Name it* goes from the frets to the chord,
*Build it* from the chord to the frets. Changing the tab keeps the chord and the diagram. In
both, a click on the diagram moves a finger, *Listen* plays the chord, and the dots say what
each note is in it: `1` for the root, `b3`, `5`, `#11`. One finger over several strings is drawn
as a bar.

*Dots* switches what the dots say: *Functions* or *Fingers*. The window suggests a finger for each
string (`1` to `4`). With *Fingers* on, a click on a dot takes the next one, `T` for the thumb
after `4`; an orange dot is a finger on two frets. Give several strings the same finger on one
fret for a barre. Another shape or fret brings a new suggestion. *Fingers in the score* writes the
numbers under the diagram. Guitar Pro 7 files and MusicXML keep the fingers.

**Name it** opens for a beat that has notes and no diagram yet. It lists what the notes can be
called: the usual name first, then the other chords they make (`Am7` is `C6/A`), those whose
root is left to the bass player, and names that spell the notes out. A click takes one. *Root* reads the
notes on any other root, also one that is not played. The name
follows when a fret changes. A name can also be typed; that moves no finger, and the name stays.

With an arpeggio or a picking pattern selected, the window puts its notes together: the frets
the hand holds, and the name of their chord. It suggests nothing when a string plays two
different frets, or when they are out of a hand's reach. The diagram goes on the first selected note; the notes stay as they are.

*Name the chord from its notes* keeps the name in step with the frets: it is on when the beat
has notes and no diagram yet. Choose another root to read the same notes another way (`Am7` is
`C6/A` on C). The type follows from the notes, and the lowest note is the bass. Notes that are
no common chord are spelled out on the root chosen, such as `Ebmaj7(b5,no3)`. Switched on for a
beat that has a diagram, it starts from the notes the beat or the selection has now. Typing a
name switches it off. The dots say what each note is in the chord: `1` for the root, `b3`, `5`,
`#11`.

The chords the track has already stand at the right of the window, each once. A click puts one on
the beat and closes the window. The panel button at the top hides and
shows them. When the beat's chord is at several places, *Apply* changes
it here only and *Change all … places* changes its diagram everywhere in the track; the notes at
the other places stay.

**File → Settings → Page layout → Chords at the top of the score** lists the chords of the shown
track once each under its tuning, at most four rows; the command palette has the switch, too. It
belongs to the song. Guitar Pro 7 files keep it, and have it on unless it was turned off there.

**Build it** opens for an empty beat and for a diagram that is there. Type a chord (`Am7`,
`D/F#`, `G7(b9,b13)`, `G7alt`) or choose its root, type and bass: the window lists how it can be
played on the track's tuning, the easiest first. A click takes a shape. When the chord changes,
the diagram follows in the shape closest to the one it had; a new root starts from the easiest.

*Notes* shows what the chord is made of. A click on a note goes round:

| Note | Shapes listed |
|---|---|
| filled: always played | only those with it |
| outlined: optional | those with and those without it |
| grey: not played | only those without it |

So any chord can be built, also without its root or fifth. The lists over the shapes narrow them
down:

| List | Shapes |
|---|---|
| Rootless | three or four different notes without the root |
| Shell | root, third and seventh (or sixth) alone |
| Drop 2, Drop 3 | four close notes, the second or third from the top an octave lower |
| From string | the lowest string played |
| On top | the highest note |
| Inversions | another note than the root as the lowest, too |

*Write the notes into the tab* (on for an empty beat) gives the beat the notes of the diagram.
On a beat with notes it reads *Change the notes in the tab, too* and is off: switched on, the
diagram's notes take the place of the beat's, and in a selected arpeggio every note moves to the
diagram's fret on its string. A diagram that shows other notes than the tab plays has an orange
dot in the score (never in print), and the window says what the tab plays and can take it over.
A melody under a chord does not count.

*Jazz symbols* writes the names as lead sheets do: `CΔ` for `Cmaj7`, `C-7` for `Cm7`, `Cø` for
`Cm7b5`, `C°` for `Cdim`. The settings have the same switch. Both ways can always be typed; `^` stands for the triangle.

## Updates (desktop)

Help → Check for updates asks GitHub for the latest release (or ticks "Check daily" at the
first start). The window shows the notes (they scroll when long) and the answers **Skip this version**,
**Open release page**, and **Download and replace** when this copy may replace itself.
Settings → Editor turns "Download and replace" off for good; the window then only links to
the release page. Only full releases
are offered unless Settings → Editor → "Also offer pre-releases" is on; then the newest
release of any kind is (on the desktop).

"Download and replace" works for a Linux AppImage, an extracted Linux folder, a Windows
zip folder in a place you can write, and a macOS app in a folder you own. It downloads the
release's archive, checks it against the release's `SHA256SUMS`, unpacks it into a folder
beside the install, runs the new app and `gscore-cli` with `--version` once, and offers **Restart now**.
All of this runs in the background: the notifications (the bell) open with the download's
progress and a **Cancel**, the bell shows a ring while it runs, and you can keep working.
When it is ready, a notification with **Restart now** opens; quitting without it removes
the downloaded copy. A failure is a notification too, whose **Show** brings the offer
back. Nothing in the install folder changes until you choose Restart now. On restart the files are
swapped (the old ones kept as `.old`); if the new version crashes before its window has
stayed up for five seconds (quitting it normally is fine), the next start restores the
previous version. A second GuitarScore window leaves an update
that another one is preparing or installing alone. Your songs,
settings, keymap, tones and presets live outside the install folder and are not touched.

A copy installed by a distribution package (`.deb`, Flatpak, Snap), a read-only folder, or
a build from source is never replaced by the app: it points at the release page or the
package manager. The apps are not code-signed, so Windows SmartScreen and macOS Gatekeeper
warnings can still appear (README, "Installation").

**Trying an update.** Start a copy with `GSCORE_UPDATE_TEST_VERSION` set to an older
version (`GSCORE_UPDATE_TEST_VERSION=v0.5.1 ./guitarscore`): the update check takes that
version as its own, says "(update test)" beside it, and offers GitHub's latest release,
which then replaces the copy. Use a copy in a scratch folder, not your real install, and
`GUITARSCORE_CONFIG_DIR` for a separate settings folder. The new copy started after the
update does not get the variable.

## Saving (desktop)

Save writes Guitar Pro 7+ (`.gp`) safely: the song is checked before anything is written,
the file is replaced in one step, and the saved file is read back and compared. When the
file being replaced was last written by another program (Guitar Pro, say), it is kept
beside the song as `<name>.bak` first, so that version can still be opened there; a later
edit in that program and another save here refresh the `.bak`. A file GuitarScore wrote
itself gets no `.bak` (its `.gp` archive carries a small `Content/GuitarScore` entry that
says so). The command line's `convert` and `edit` keep a `.bak` the first time they
overwrite any file.

## Messages

The bell left of the settings (Notifications) collects what GuitarScore has to say. Errors and warnings
(a file that cannot be read, a save that failed) open its list by themselves; results (the
bars a sync placed) and a newer release found by the daily check only put a count on the
bell, red when an unread error is among them. What the window showed counts as read once it closes; its Unread tab shows the others, the dot beside a notification marks it read or unread, and its bin removes it. The window keeps the last 50; Clear read and Clear all remove more at once.

## Log and crash reports (desktop)

GuitarScore writes a log, useful to attach to a bug report: `gscore.log` in
`~/.local/state/guitarscore/logs` (Linux), `%LOCALAPPDATA%\guitarscore\logs` (Windows) or
`~/Library/Logs/guitarscore` (macOS). The run before is kept as `gscore.1.log`, the one
before that as `gscore.2.log`. Crash reports are in the `crashes` folder next to it (on
macOS in the same folder). `RUST_LOG` changes what is logged (default
`warn,gscore*=info`; for example `RUST_LOG=debug`). With `GUITARSCORE_CONFIG_DIR` set, the
log is in `logs` inside that folder. Each log file stops at 4 MiB, and the two previous runs
are kept, so the log folder stays around 12 MiB however long the app runs.

**Help › Show app logs…** shows the newest part of the log in a window: choose the current
run or an older one, **Refresh** after the problem happened, and **Copy** to paste the text
into a bug report. The log records where the settings, recovery and log files are found, the
SoundFont and audio output chosen, every file opened or saved (with its format and size),
each edit command at `RUST_LOG=debug`, and the notices the app showed.

## Command line

```bash
cargo run -p gscore-cli -- --help
cargo run -p gscore-cli -- info testdata/basic/steel_guitar_dadgad.gp
```

```
Format:       Guitar Pro 7+ (.gp)
Title:        Steel Guitar DADGAD
Subtitle:     Test Material
Artist:       GuitarScore
...
Tracks:       1
  track 1: Steel Guitar: Steel Guitar, 6 strings, tuned DADGAD (D2 A2 D3 G3 A3 D4)
```

```bash
cargo run -p gscore-cli -- dump testdata/basic/steel_guitar_dadgad.gp
```

```
track 1: Steel Guitar (DADGAD)

D |-----------------0----------||
A |--------------0-------------||
G |-----------0----------------||
D |--------0-------------------||
A |-----0----------------------||
D |--0-------------------------||
```

- **`info`:** song information, tracks, instruments and tunings, and problems such as
  unfilled measures. Reads Guitar Pro 3 to 7+, TuxGuitar 2.x (`.tg`), MusicXML and Standard MIDI
  files (`.mid`, `.midi`; M26: one track per instrument with its volume, pan and sends, notes
on a 24-fret guitar or a five-string bass by the program, tuned down for lower notes, the drum
kit for channel 10; a note still out of range is moved by an octave and the notices say so;
triplets and notes down to a 64th keep their places; bends, slides, vibratos, the whammy bar
and sound changes are read; a keyboard or synth part keeps its own pitches on a notation-only pitched
track).
- **`dump`:** the tablature as ASCII tab.
- **`convert`:** saves a file (Guitar Pro 3 to 7+ or TuxGuitar 2.x) as Guitar Pro 7+
  (`.gp`), or exports it as Guitar Pro 6, 5, 4 or 3 as File › Export does. The song is
  checked before anything is written: what the format cannot keep is listed, and nothing is
  written without `--allow-losses`. A save keeps the previous file as `.bak`; the new file
  replaces it atomically.
- **`convert-all`:** `gscore-cli convert-all FOLDER --to FORMAT -o OUTPUT_FOLDER` converts
  every readable file in `FOLDER` (Guitar Pro, TuxGuitar, MIDI and MusicXML) with the same
  conversion as `convert`, writing `name.<extension>` in the output folder. Subfolders are
  searched with `--recursive` and kept in the output; links to folders are not followed.
  Nothing is overwritten: an existing output or a second input with the same output name
  is skipped and reported. A bad file does not stop the others; the summary gives how many
  were converted, skipped and failed, with each reason, and the exit code is an error if
  any failed.
- **`edit`:** headless editing with every command the app uses (notes, durations,
  effects, bars, tracks, signatures, page setup, ...), from `-c` commands or a script.
  `gscore-cli commands` lists them. Every successful edit still round-trips through the
  GP7 writer.
- **`render`:** a track's score as SVG (`--track N`, repeated for several tracks in one
  score, or `--all-tracks`, with `--hide-empty-staves`; `--theme dark`), using the bundled
  Bravura and Noto Sans fonts by name (see `docs/development.md` for viewing it), or as a
  PDF on pages with the song's page setup and the fonts embedded when the output ends in
  `.pdf`, or one of those pages (`--page N`) as an image when it ends in `.png` (`--dpi N`,
  36 to 1200, 300 by default; `--transparent` leaves out the paper, and the masks behind
  fret numbers clear the line instead of painting paper).
- **`diff` / `diff-text`:** a readable music-and-sound diff of two `.gp` files (aligned
  bars, changed bars in ASCII tab, Guitar Pro sound fields, GuitarScore's decoded sound
  chain, layout/media summaries; non-songs fall back to a unified line diff; `--tab-only`
  shows only the changed bars' old/new ASCII tab), and stable per-bar text for git's
  textconv. Exit codes: 0 equal, 1 different, 2 error. See `docs/diff.md` for git and
  Subversion setup, including `--tab-only`.
- **Desktop app diff:** `guitarscore --diff OLD NEW [--labels A B]` (or two files with
  `--labels`, as TortoiseSVN runs it) opens a read-only diff tab, also available from
  **File › Compare with…** (a chosen song against the open one; a button switches the
  sides): an aligned song grid with old/new rows and inserted/removed
  bars as gaps (dimmed unchanged bars, bright change colours), a right-hand list of every
  change (click a changed bar to jump to it), the chosen bar old above new with context
  bars, coloured additions/removals/modifications and a Tablature / Standard notation /
  Slash notation switch, and the sound differences panel per track. Next/Previous change
  use keys from the keymap (defaults F8 / Shift+F8). See `docs/diff.md` for TortoiseSVN
  Diff Viewer and `git difftool` setup.
- **`merge`:** `gscore-cli merge BASE MINE THEIRS [-o OUT] [--path PATH]` merges two songs
  three ways beat by beat (music and GuitarScore sound settings), keeping mine where both
  sides conflict; exit codes 0 clean, 1 conflicts (mine kept in OUT), 2 error. Saves safely
  with a `.bak` and read-back comparison. The desktop app merge view opens with
  `guitarscore --merge BASE MINE THEIRS [-o OUT]` or `guitarscore --merge-tool BASE THEIRS
  MINE MERGED` (TortoiseSVN's placeholder order), marks conflicts on the grid, lets you
  choose Mine/Theirs per conflict or Take my bar, and saves the merged file. See
  `docs/diff.md` for git merge driver, `git mergetool` and Subversion/TortoiseSVN merge
  setup.

```bash
cargo run -p gscore-cli -- commands
cargo run -p gscore-cli -- edit testdata/basic/steel_guitar_dadgad.gp -o edited.gp \
  -c "set_fret track=1 measure=1 beat=1 string=6 fret=7" \
  -c "set_duration measure=1 beat=1 duration=1/8"
cargo run -p gscore-cli -- edit song.gp -o edited.gp --script edits.txt
cargo run -p gscore-cli -- convert-all old-songs --to gp -o converted --recursive
cargo run -p gscore-cli -- render testdata/basic/note_lengths.gp -o note_lengths.svg
cargo run -p gscore-cli -- render testdata/basic/ornaments.gp -o ornaments.pdf
cargo run -p gscore-cli -- diff old.gp new.gp
cargo run -p gscore-cli -- diff-text song.gp
cargo run -p gscore-cli -- merge base.gp mine.gp theirs.gp -o merged.gp
cargo run -p gscore-app -- --diff old.gp new.gp --labels before after
cargo run -p gscore-app -- --merge base.gp mine.gp theirs.gp -o merged.gp
```

A script has one command per line; blank lines and `#` comments are ignored. Positions are
1-based. The same parser drives scripts and `-c`, so a script is a regression test.

Exit codes: 0 success, 1 the command failed (e.g. unreadable file), 2 wrong usage.
