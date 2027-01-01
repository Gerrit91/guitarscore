# M30: Automation (a track's sounds, volume, pan and the tempo changing in the song)

**Status:** the sounds about 90 % (2026-12-16, the maintainer's answers); volume, pan and
tempo are edited in lanes of the track grid since 2026-12-26 ("Volume, pan and tempo" below),
the Guitar Pro 7 checks and a listening check are open. The sounds were built and merged into `main` on 2026-12-13 (`2cce75cd`), before they
had a milestone number; numbered M30 on 2026-12-15. What was built:
`docs/devlog.md`, "2026-12-13 — Sound automation (several sounds per track)".

## What is missing

- [x] A sound's own volume and pan: not wanted (maintainer, 2026-12-31). Guitar Pro's sounds have
      none, and the volume and pan lanes do it. All sounds of a track share its mixer strip.
- [ ] The maintainer's check in Guitar Pro 7 that a saved song shows its sounds and switches
      (step 2; one file per fresh Guitar Pro start).
- [ ] The checks of volume, pan and tempo (next section).

## Volume, pan and tempo (added 2026-12-25, maintainer)

Volume, pan and tempo changes, sudden or gradual, are read from every format, played, edited,
exported, compared, merged, shared and saved.

- [x] Edited in **lanes** under the track, or under the Master row for the master volume, pan
      and the tempo (2026-12-26): opened by a right click, one row high, unfolded in place.
      Every change is one undo step and has a `gscore-cli edit` command.
- [x] Each lane has a switch. Volume and pan use Guitar Pro's own; the tempo's is
      GuitarScore's (`tempo_off` in the media state), as Guitar Pro has none: it always plays
      the tempo changes.
- [x] The tempo lane is grey while the audio or video sync is on. The score still follows the
      sync points only while the audio or video is heard or shown.
- [x] The paste window's **Automations**; tempo changes go with its **Tempo**.
- [x] Diffs name them; merges take volume and pan apart, bar by bar.
- [ ] Guitar Pro 7 reads the saved tempo and master points and the switches of both volume and
      pan.
- [ ] What Guitar Pro does with **Snap to grid** off. It stores a point's place as a share of
      its bar. GuitarScore keeps any place: the command key while dragging, or typed.
- [ ] Listening: lanes, the tempo switch, exports.
- [ ] Volume and pan changes in the score: not drawn; whether and how, to be decided.
- [x] After a repeat or a jump (maintainer, 2026-12-31): the latest change of the **tempo, volume
      and pan** (the master's too) holds until the next one that is played; a repeat brings no
      earlier value back (`Line::held` in `gscore-play/src/line.rs`, one rule for all). Only the
      song's first bar has the song's own values again. A gradual change that goes over the bar is
      heard as written.
- [x] A track's **sound** is the exception (2026-12-25, `track_sound_plan` in
      `gscore-play/src/build.rs`): a bar that is jumped back to begins with the sound it had the
      first time.
- [ ] What Guitar Pro 7 does in these cases: 120 BPM, a repeated riff, 140 and another volume and
      sound in the first ending. Is the riff at 120 again? If it resets, change them together.

## Settled 2026-12-16 (maintainer)

- [x] The Sound automation window and the score label: looked at, fine.
- [x] GP5 RSE effect changes beyond the program (`docs/gaps.md` item 34): to
      `docs/milestones/backlog.md`.

## The plan

As written on branch `sound-automation` (off `gp5-check`, 2026-12-13), before it was built.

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
- **A** opens the Sound automation window, as in Guitar Pro. The accent moves to
  **Shift+A**, the heavy accent to **Alt+Shift+A**; in step entry **A** still enters the
  note A (and Shift+A a chord note).
- A note still ringing at a switch **rings on in the old sound** (spill-over). A sound
  costs no more than a track of its own does today: a song with one guitar track and
  three sounds needs what a song with three guitar tracks needs now.
- The track panel's Sound section edits the **selected (focused) sound** of the track.
- **No cap** on the number of sounds per track.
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
  remove a switch, change a sound's settings.
- The track panel's Sound section shows the track's sounds as a list; the selected one is
  the one its controls edit (sound 1 when nothing else is chosen). Selecting a sound does
  not change what plays where.

## Playback

- The performance gets, per track, the ticks where its sound changes.
- **SoundFont and MIDI out:** a program change (and the sound's volume, pan, sends) at the
  tick, on the track's channel.
- **Modelled strings:** every sound's tone and chain is built when the sound is synced, not
  at the switch; at the tick the track's notes go to the next chain. A note keeps sounding
  through the chain it started on (spill-over: no click, no cut tail). Each sound is set up
  like a track of its own today (its own voices and chain), so the cost is that of the
  tracks it saves.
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

## MIDI messages to the player's own device (2027-01-01)

- Each sound has a list of messages (program and control changes, at most 16), and a point
  can be "MIDI only": it sends its messages and leaves the sound alone.
- Each message has its channel (1 to 16, or all). They go to one port, chosen in the app's
  settings, not in the song.
- Playback that starts or jumps anywhere first sends the last message of each kind before
  that place. A repeated bar begins with what it began with the first time. A muted track
  sends too. Messages wait for the audio output's latency.
- Guitar Pro has no place for them: they are in the song's own block in the notes, and a
  share link that leaves the sound out leaves them out.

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

## Answered (owner, 2026-12-13)

- Accent: Shift+A; heavy accent: Alt+Shift+A; A stays the note A in step entry.
- A note ringing at a switch rings on in the old sound (spill-over), at no more cost than
  separate tracks.
- The Sound section edits the selected (focused) sound.
- No cap on sounds per track.
