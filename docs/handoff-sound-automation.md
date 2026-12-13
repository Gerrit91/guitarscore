# Plan: sound automation (several sounds per track, switched in the song)

Branch `sound-automation` (off `gp5-check`, 2026-12-13). This is the plan only; nothing is
built yet.

## Goal

As in Guitar Pro: a track has several sounds, and the song switches between them at chosen
places ("bar 7, beat 2: Distortion Guitar"). One guitar track can play its clean verse and
its distorted chorus, so a song needs fewer tracks. The switch is shown in the score like
a beat text.

## Decisions (owner, 2026-12-13)

- A sound is a **whole track sound**, as in Guitar Pro: what plays it (engine), its General
  MIDI program, its tone and chain, its plugin instrument with its settings, its trim.
- **No plugin is loaded while playing.** Every sound's plugins are loaded beforehand (when
  the song opens, or when a sound is added or changed), so a switch only changes which
  of the already running instruments and chains gets the notes.
- **A** opens the Sound automation window, as in Guitar Pro. The accent moves to another
  key (open question 1).
- The **+** (add a sound) and **A** (the window) icons sit in the track panel's Sound
  section. The grid header shows an **A** icon too, when there is room.

## What exists today

- GP7/GP8 files keep their sound changes: each bar's `Sound` automations are read into
  `Measure::sound_changes` (`gscore-gp/src/model/measure.rs`: a position as a fraction of
  the bar and the RSE sound path as written) and saved again. They move with their bars.
  Nothing plays them, shows them or edits them.
- A track's own sound lives in `TrackSound` (`gscore-app/src/app/song_state/mod.rs`):
  engine, MIDI-out route, plugin instrument, tone, compressor send, drum parts, transpose,
  trim, drum room. It travels in the song's notes block; the program, volume and pan are
  Guitar Pro's own (`gscore-model` `TrackSound`).
- GP3-5 files have mix-table changes on beats, among them an instrument (program) change.

## Model

- A track keeps a list of **sounds**: sound 1 is the track's sound as today (the existing
  fields, so every song keeps working unchanged); further sounds each have a name and their
  own `TrackSound` plus program. Stored in the notes block next to the track's sound.
- A **switch** says: at this bar and beat, this track plays sound N. Stored on the bar
  (like `sound_changes`) so inserting, moving and deleting bars carries it along; the beat
  is kept as the beat's place in the bar (Guitar Pro's fraction) so it survives voice edits.
- Commands (one undo step each, journal lines, `gscore-cli edit` grammar, as every edit):
  add a sound (a copy of the current one), rename, delete (its switches go too), set or
  remove a switch, change a sound's settings (the Sound section edits the sound the cursor
  is in, or a chosen one).

## Playback

- The performance gets, per track, the ticks where its sound changes.
- **SoundFont and MIDI out:** a program change (and the sound's volume, pan, sends) at the
  tick, on the track's channel.
- **Modelled strings:** every sound's tone and chain is built when the sound is synced, not
  at the switch; at the tick the track's notes go to the next chain. A note keeps sounding
  through the chain it started on (no click, no cut tail), unless open question 2 says
  otherwise.
- **Plugin instruments:** one instance per sound, loaded and given its settings before
  playback. At the tick notes go to that instance. Plugins off or missing: that sound
  falls back to the SoundFont, as a track does today.
- **Engine change between sounds** (a modelled guitar to a plugin, say): both engines are
  set up before; the switch only routes the notes.
- Seeking and starting mid-song: the sound in force at the start tick plays from the
  first note.

## Score

- Each switch shows its sound's name above the staff, in the beat-text lane, looking like
  a beat text (perhaps in italics, to tell them apart; to look at in the first build).
- Clicking it opens the Sound automation window on that switch.

## The Sound automation window (A)

- Lists the track's switches in order: bar, beat, sound. Add (at the cursor, or bar and
  beat typed in), change the sound, delete.
- The sounds can be added, renamed and deleted there too, and in the track panel's Sound
  section (+).
- The shortcut comes from the keymap when it is drawn (decision 7 of AGENTS.md section 5).

## Files

- **GP7/GP8:** the track's sounds as Guitar Pro's `<Sounds>` (name, path, role, MIDI program
  and bank, RSE chain where we have one) and the switches as `Sound` automations. Reading a
  GP7 file turns each of its sounds into a track sound (the program from its MIDI settings,
  the tone from the tone library's RSE mapping as for a track's first sound today). To
  check in Guitar Pro 7: a saved song shows its sounds and switches there.
- **GPX (GP6):** the same structure as GP7, if the reader allows; else as GP5.
- **GP5/GP4/GP3:** only a program change fits (a mix-table instrument change on the beat).
  The tone, chain and plugin are lost; Save lists that, as it does for other losses.
  Reading such a file turns its instrument changes into sounds named after the program.
- **Share links:** the sounds and switches travel; plugins and local paths are stripped,
  as for a track's own sound today.

## Steps

1. Model, commands, notes block, journal and CLI; tests that a sound and a switch survive
   undo, bar edits, save and reopen.
2. GP7 read and write of sounds and switches; round trip of the test files; owner check in
   Guitar Pro 7.
3. Playback on the SoundFont and MIDI out (program changes at the tick).
4. Modelled tone switching (chains prepared before, notes routed at the tick).
5. Plugin instruments: one per sound, loaded beforehand; the fallback when missing.
6. The score label.
7. The window, the track panel's + and A, the grid's A icon, the A key (the accent moved).
8. GP5/GP4/GP3 instrument changes, read and written.

Each step ends with `cargo xtask ci` green; the look of 6 and 7 is checked by the owner
before snapshots.

## Open questions for the owner

1. Which key does the accent get, now that A opens the window (and what happens to
   Shift+A, the heavy accent, and A in step entry, which enters the note A)?
2. A note still ringing at a switch: does it ring on in the old sound (Guitar Pro's way, as
   far as we know) or change with it?
3. Should the Sound section of the track panel edit the sound under the cursor, or always
   the one chosen in a list there?
4. Is there a limit to the sounds per track (Guitar Pro allows several; plugins cost memory
   and CPU for every sound loaded)?
