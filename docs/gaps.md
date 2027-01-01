# Known Gaps

> Working notes for development. The readable version is
> [Known limitations](manual/limitations.md); keep it up to date with this file.

Known shortfalls of the current state, most important first. Rewritten 2026-11-06 after
the v0.1.0 release, sound section updated 2026-11-13 for v0.2.0 (items 2, 4, the
benchmark and the browser's crashes and updates again later that day); the history behind each item is in `docs/devlog.md`. Planned work is
in `docs/milestones/README.md`.

**Recovery (2026-12-29).** When a snapshot supplies the missing part of the
journal, undo history starts at that snapshot. A clean cut after the most
recent snapshot can still lose later edits without a detectable partial line.
Recovery skips an inaccessible lock and leaves the folder for a later start.

**MusicXML (2026-12-29).** A part that changes to an instrument in another key
sounds right, but all of it is written for the first instrument, and chord names
after the change stay as the file writes them. At most four
sounding voices per staff and measure are kept. Extra notes count as dropped.

**Bars pasted at the start of a song (2026-12-29).** A song starts with the
mixer's volume and pan. Bars pasted before the first one whose volume or pan is
moving already therefore begin at the mixer's value, not at the copied one.

**Small overlaps in print (2026-12-31).** `SEEDS=100` in `test_print_sessions.rs` finds 27
in about 1100 random sessions. Signs that touch: a tempo and a feel (or two tempos) that
meet at the page's right edge, a beat's text and the H of a hammer-on, "sl." and a two-digit
fret, "let ring" or a dynamic and a line, a slur and a bend's "full", a flag or beam of one
voice and a rest of another, whole notes a step apart in two voices, a bar repeat sign and
a parenthesis. On A5 at 200 % with 5 mm margins the upright track names are cut off.

**Batch conversion (2026-12-29).** Existing output names, including dangling
symlinks, are skipped. A concurrent change between the check and the write
can still replace a destination. Parent directory links are followed.

**Backup paths (M31, 2026-12-24).** When a backup is required, the desktop
and CLI reject directories and symlinks at the generated backup path. The
check happens before writing. A concurrent replacement of that path between
the check and the write remains possible.

**Command palette (2026-12-26).** Search covers keymap actions and dynamics.
Actions with options use their existing dialogs. Inline bar counts, stroke
patterns and translated aliases from GP8 are still missing.

**Instrument types (2026-12-31).** New tracks and Track properties store Guitar Pro's
instrument type. Guitar Pro has fewer types than sounds (a music box is a vibraphone there),
and those no test file has are not checked in Guitar Pro 7. Tracks made before that, and GP3-5
tracks with a piano's sound, stay string instruments until an instrument is chosen.

**Bends in MIDI files (2026-12-31).** A random session (`test_midi_sessions.rs`) found a note
of a MIDI export that is still bent when read again: a tie, a slide into the note and a
passage transposed by three semitones, in `advanced_ornaments.gp`.

**Instrument symbols (2026-12-31).** For a track without a stored symbol, the app uses
the sound and string count. Those cannot distinguish a six-string baritone guitar
from a clean guitar with the same program. New Track saves the chosen symbol in GP7.

## Sound and playback

**Browser drum kits (2026-12-29).** A damaged kit falls back to the SoundFont
and can be requested again. Decoding still allocates in the audio worklet.
Moving that work off the render thread needs a design for transferring samples.

**External sends (M32, 2026-12-24).** The Send block's External tab plays through a
hardware effect, tested on virtual interfaces only: no pedal, no Windows, no macOS yet.
The live monitor and exports pass the sound without the effect. Four loops at most, in
tracks' own chains (not drum parts, not the master). The delay is kept per loop, not per
buffer size; where a system's delay changes from start to start (seen on virtual
interfaces, up to 9 ms) the return is off by that much until it is measured again. The
app makes up for 340 ms at 48 kHz and 170 ms at 96 kHz. On Linux an interface with more
than two outputs needs its Pro Audio profile (or a four channel one).

**Live input (M28, 2026-12-22).** The desktop tuner opens the selected input automatically
and can play it through a monitored track. The maintainer reported good results
tuning through an interface and near-direct monitoring with a smaller output
buffer. The Input fader now offers up to 12 dB of boost. Mirrored bus effects
need hardware checks at small buffer sizes, especially with plugins. Bus meters
show playback only. Settings has a level test.
Real-device checks of permission prompts, unplugging, latency, clock drift and
pitch accuracy as strings fade remain. A lost input is reopened every two seconds
(the same device only), and so is the Settings level test's. The input can be
monitored through a stringed track's sound chain, plugins included; latency and
clock drift on real hardware need loopback testing. Settings shows the monitor
estimate and input and monitor output callback durations. Live impulse responses
now avoid the 64-sample playback delay. Loopback measurements with real cabinets,
rooms and plugins are still pending. Drivers can override
the requested sizes. The browser tuner listens through the input chosen in Settings
(`getUserMedia` into an `AnalyserNode`, read on the UI thread about every 32 ms); it
has no monitoring (out of M28 scope, 2026-12-21), and the browser may give fewer
channels than an interface has (the tuner then mixes them). String offsets are shared by instruments with identical
open-string tunings. Separate guitar presets are unavailable.

1. **Modelled guitars and basses** (M22, done 2026-12-15: good enough to compose with, the
   maintainer's verdict). Guitar and bass tracks play by default through physically
   modelled strings and an effect chain, drums through recorded kits (since 2026-12-28); every
   other instrument and every track set to the MIDI synth still play through a SoundFont (`rustysynth`; release archives
   bundle FluidR3 GM, the browser GeneralUser GS 2.0.3). Design:
   `docs/milestones/m22-design-guitar-modelling.md`.
   - Steel and electric still have audible pitch, buzz, string balance and fret
     transition problems. [M22.2](milestones/m22.2-guitar-synthesis.md) plans a
     comparison of synthesis approaches with limited recording time (2026-12-18).
   - The built-in tones: one per guitar and bass program, under fixed names, 16 in all,
     each with its own settings.
   - Guitar Pro's RSE sounds: no mapping table ships (`cargo xtask tones rse` can make one);
     a track starts on the tone of the program its RSE sound's instrument stands for
     (`rse_program`), else on its own program's.
   - No impulse responses are bundled (computed cabinets are enough, maintainer
     2026-12-15). The Cab block has three computed cabinets (Rock,
     Acoustic, Classical); a room or a cabinet from a WAV file is stored by its path on
     this machine and skipped on another.
   - `cargo xtask bench` times the strings (16 tracks × 6 strings ringing, with vibrato:
     about 287 ms of its 325 ms budget for a second of audio, 2026-12-24) and the whole engine (15
     modelled tracks through compressor, amp, cabinet and EQ, the three buses, a drum
     track with six part chains and a master chain: about 403 ms of 500), both on the
     maintainer's machine (2026-11-13). CI does not run it. The amp (4× oversampled, about a
     third of the engine's chain time) is the next thing to make cheaper; a computed
     reverb on every track adds about 14 ms each.
   - The browser build has its own list of gaps below ("Browser build").
2. **Pitched tracks without strings are kept as string and fret.** GP7 stores a voice's,
   synth's or piano's note as its pitch (`Midi`, `ConcertPitch`) and as a string and fret
   on a stand-in guitar tuning, the fret often negative. We keep the string and fret, which
   give the same pitch (checked on all 26 band files, 2026-11-13: every first-staff note
   agrees with its `Midi`): such tracks play every note and show standard notation only,
   as Guitar Pro does (fixed 2026-11-06; this entry was older). Still open: notes are
   entered on those stand-in strings (a voice track's tab, if switched on, shows a note
   below its string as a negative number, such as -7). MIDI import makes such a track for every non-guitar,
   non-bass program (2026-12-03), with tablature off and the pitches exact.
3. **Playback controls.** Fermatas and D.C./D.S./coda are played now, and a speed
   dropdown (25-150 %, any value typed) with a speed trainer, WAV export and count-in navigation are in
   place. Audio export renders the modelled tracks, their chains and the buses as playback
   does, and shows its progress with a Cancel (2026-12-23). Previous/next bar during a count-in counts
   in again (fixed 2026-11-06).
4. **Player limits.** As of 2026-12-23, per-sound Sends work on modelled strings,
   plugin instruments and single-sound SoundFont tracks. A drum kit has a
   Send for the whole kit, not for single parts (those have the kit's room). Multiple
   SoundFont sounds share one stream.
   Resuming after a pause strikes the held notes again (2026-12-23), but starting or
   seeking into the middle of a note does not, and a track unmuted while playing comes in with
   its next note. A bent note on the SoundFont can end early when another track is muted (its
   lent MIDI channel may change), and with more than 15 melodic tracks a plain one too
   (2026-12-24). Stopping `gscore-cli play --port` with Ctrl+C can leave notes hanging in an external
   synth. The output device can be chosen since 2026-11-26 (on Linux from PulseAudio's
   list, or a filtered ALSA list without a PulseAudio or PipeWire server); switching it
   while playing stops playback until the next play; `.sf3` SoundFonts are not
   supported; a source build has no SoundFont of its own. A Play pressed while the
   SoundFont is still loading is queued and starts once it is ready, instead of reporting
   "the synthesizer is not keeping up" (2026-12-07); a real keep-up message is repeated at
   most every 5 seconds. External MIDI synths play their
   own sound for the metronome (GM keys 33/34), which a GM1-only synth may not have.
   A per-track MIDI-out route lives in the open tab, not in the song, and the hardware's
   audio never returns: its strip shows note activity, and its chain and bus sends do not
   apply (volume, pan, program and reverb/chorus CCs are sent to the device). An over-loud
   mix is held at -0.5 dBFS by a safety limiter at the very end (instant, held 10 ms,
   released over 150 ms; it never touches a mix below that, 2026-11-13); the master strip's
   meter shows the overs, nothing shows how far the limiter works, and there is no limiter
   block to put in a chain yet. The kit's built-in part tones are empty until the maintainer
   designs them (2026-11-07).
- **Plugins (M24, done 2026-12-16).** Desktop only. VST3 editors open on Linux (X11), Windows
  (Win32) and macOS (Cocoa); plugins were checked on Windows (2026-12-10), macOS was not
  tried (no Mac). Known limits: instruments without per-note tuning bend
  through the pitch wheel, which moves every note sounding on the track and assumes the
  plugin's range is MIDI's ±2 semitones. Notes start on 64-frame blocks. With a device
  buffer above 4096 frames part of a plugin's sound is lost. More than 256 knobs turned at
  once are cut. Drum-part plugin
  latency is made up for up to four kits.
- **Play along with media (M27, 2026-12-05; updated 2026-12-07).** Recording playback,
  the sync strip, GP8 backing-track sync, automatic sync and the browser's YouTube player
  are built (`docs/play-along.md`). A video is an optional layer over a recording: its time
  is the recording's plus one offset, set by pinning; the video never drives the score. The
  video is free whenever the score is not playing (stopped or paused), so it can be searched
  on its own, and **Sync Video Here** pins that frame at the score's bar without moving it
  (in the pane, and in the waveform's right-click menu). The pane docks at the right of the
  grid panel; the strip is audio-only and its show/hide eye is in the grid header. Since
  2026-12-07 a hand-set marker drags like an automatic one (the automatic points after it
  follow, keeping their spacing, so a dense automatic sync no longer blocks the drag); the
  Add sync point icon opens a
  dialogue (bar, beat, time) in both modes; a pin moves only the automatic points it would
  cross (hand points are never moved, and a crossing pin is refused); a recording's path
  can be stored relative to the song; a manual Sync Automatically is quiet (only the first
  automatic sync after linking tells); and disabling the audio dims the waveform and leaves
  it visible instead of hiding it. Inserting and deleting bars leaves the markers at their
  times (M31); deleting the song's last bar takes its marker along, so with few markers the
  bars since the one before follow the tempo again. A marker inside a bar follows
  its note on the first track; if the note goes, the marker keeps its time in the bar. The Audio and Video rows sit between the song's tracks
  and Master and are the playback controls: mute, solo (only that source; the score is
  silent), volume and a mixer strip. The Master row is the score's own source: its mute
  silences its notes (each track keeps its own mute and solo) and its solo silences both
  media rows; the strip's disc/camera/notes toggles mirror the three. While the score is
  silent its tracks look like muted tracks, stay editable, and their hover text says why.
  A muted row cannot stay soloed, so muting both media rows brings the score back. The
  recording's waveform moved to the Audio row; a newly
  linked recording or video is heard alone so the same take does not double, and the others
  are one click away. The panel's opening height and maximum include the media rows, while a
  dragged height stays with its track count. A song can list
  several YouTube links, each with its own offset and (once the player reports it) title, and
  a share link carries them all. The Video row's matrix row shows the title and offset; a
  double click opens the link dialogue. A window
  over the video parks its picture instead of unloading it, so the video keeps playing and
  resumes without a stutter (2026-12-07). Desktop video
  on Linux is built: the GTK 4 +
  WebKitGTK 6.0 window lays YouTube's own player over the egui Video window
  (`docs/milestones/m27-handoff-gtk-video.md`). The Linux release ships `libgscore_gtk.so` beside the
  binary (tarball and AppImage) and uses the host's GTK/WebKitGTK stack, never a bundled
  copy; CI installs the development files and builds the host. Windows and macOS host the
  same page in their system web view (WebView2/WKWebView) through `wry`, target-gated so
  Linux never builds it; a Windows without the WebView2 Runtime keeps the link, says a web
  view is needed, and plays the recording or the song. The real-machine checks on both are
  open. Recordings decode with craft-audio (WAV, AIFF, FLAC, MP3, Ogg, Opus, M4A, at most
  30 minutes).

## Files

**Mixer values of GP3-5 songs (M31, 2026-12-24).** A `.gp` file GuitarScore saved from a
GP3-5 song before 2026-12-24 holds an eighth of the volumes and pans far to the left; it
cannot be told from a song mixed that way, so nothing corrects it (open the original again,
or set the mixer). Volume and pan changes within a song, a track's and
the master's, are played and saved since 2026-12-24, and edited in the track grid's lanes since
2026-12-26, but not shown in the score (M30). The older formats have none for the master (an export says
so); for tracks they round them to steps of 8
and to the nearest beat. Guitar Pro 7 stores a track's starting volume twice (the strip's
parameter and its first automation); where they differ, GuitarScore takes the parameter,
which is not checked against Guitar Pro; the same holds for the master volume. Changes
of chorus, reverb, phaser, tremolo and wah within a song are not played. A tempo counted in dotted quarters or
another note is played, drawn and saved so since 2026-12-25, until it is edited (the app
edits quarter notes a minute, and its toolbar and metronome show them). Guitar Pro 5 has only
quarters (an export says so), and so has a change where no beat starts. The end of a gradual
tempo change is not drawn when no beat starts there. Header and footer lines are
drawn with the file's texts and alignment since 2026-12-25, in GuitarScore's own fonts and
sizes; they are not edited. Separate lines for even pages and a copyright on later pages are
kept and not drawn; Guitar Pro 5 has no tab author line, running header or alignments (an
export says so).

5. **Second staves are drawn and edited** since 2026-11-13 (read and played since
   2026-11-13). A GP6/GP7 track with two staves (a piano's or synth's treble and bass)
   stacks them in the score, one row per staff, in their own clefs, joined by a brace and
   one barline and named once; each shows the kinds chosen for the track (since 2026-12-31).
   Positions, the cursor (Up/Down cross from one staff to the next), clicks, undo, the
   recovery journal (`staff=`), copy/paste and issues all address a staff. Still open: the
   tuning dialog edits the first staff only (the panel lists every staff's tuning);
   `gscore-cli dump` shows the first staff only. A track is put on a grand staff and back since 2026-12-31. GP3-5 exports leave further staves out and say so.
6. **Lyrics and fingerings** can be shown and edited: five lyric lines under the tab, per
   syllable on the beats, below or above the staff, and left/right-hand fingerings in the
   notation (1 to 5 without strings). Chord diagrams
   can be created, shown in the score, edited and removed. Still open: lyric editing is
   per line for the whole song (not per syllable), and a chord diagram has no drag-and-drop
   grid yet (the dialog sets each string).
7. **Older formats lose detail.** File › Export writes GP6, GP5, GP4 and GP3 and reports
   what each drops, but GP3-5 cannot store every duration (a double-dotted 7/16, some
   tuplets), artificial-harmonic frets, GuitarScore's brush and arpeggio timing (kept in
   GP7 properties only), fermatas and more. Saving (as opposed to exporting) is GP7 only.
   Whether Guitar Pro opens every file we write is checked by hand, not by a test.
7a. **Save fidelity checked against alphaTab's test corpus (2026-11-28).** All 226 files
    (GP3-8) open and save as GP7 with no song difference; the 50 GP7 and 50 GP8 files also
    keep every `score.gpif` element (`gscore-cli audit`: 0 losses). What remains: GPIF has
    only three points for a bend or whammy, so a GP3-5 many-point shape and the GP3-5 bend
    kind live in `GuitarScoreBend`/`GuitarScoreWhammy` properties — our own save keeps
    them, Guitar Pro sees the three-point approximation. A section title written on its own
    CDATA lines loses the spaces around it (formatting); inline text keeps them. A GP3-5
    rest stored as a note is read as a rest (it would otherwise sound). GP8's backing-track
    audio file is written back (the first asset; a song with several audio assets keeps
    only its XML for the others), and the audio itself cannot be edited.
    **2026-12-07:** a track inserted or duplicated after another kept its neighbour's MIDI
    port while taking the next channel slot, so on read-back its pan, reverb, volume and
    chorus came from another channel (the "pan 64 became 105" save message); a 10th
    non-drum track could land on channel 9 and read back as a kit. Both are fixed, with
    tests saving and rereading every `TrackSound` field and 20-track multi-port songs.
8. **GP6 instruments.** GP6 stores only an instrument id, so its tracks count as string
   instruments unless they are percussion. GP6 drum notes (kit element and variation)
   are read since 2026-11-13 and play as the GP7 file does; exporting to GP6 writes drum
   notes the GP7 way (fret and string), which Guitar Pro 6 may not read.
9. **Complex bends are simplified outside playback.** Playback and the bend editor use
   every point; `dump` and the save comparison still use the highest point, so they cannot
   tell a bend-and-release from a bend.
10. **`gscore-gp` public items are mostly undocumented** (inherited from `guitarpro`); the
    crate follows the workspace lints, and `gscore-io` keeps `catch_unwind` around it.

GP7 saves lose nothing that `gscore-cli audit` can see (2026-11-24), but a few written
structures still want a check in Guitar Pro 7: the `<Staves><Staff>` block is written for
every track beside the track-level properties; chord diagrams stay numbered in the
track-level `<DiagramCollection>` while the staff keeps its own library; a tempo change at
the very end of a bar is written beside the next bar's; `<ScoreViews>` is kept verbatim,
so its ids can go stale when tracks are deleted.

## Score and layout

**Crowded notation (2026-12-21).** The collision check passes the fixture scores.
The synthetic stress set still reports 101 overlaps, including new conflicts
between release amounts and other marks. Beat text uses at most two rows.

**Printing (2026-12-25).** With many random edits (`SEEDS=60`, `test_print_sessions.rs`) and
in some real songs marks still meet in rare spots: a bar closed up to fit the page is
crowded, beams and flags of one voice cross the other voice's notes, "P" and "H" of two
voices, "8va" and a "P" over a tab without notation, a dot under a tab's second beam, a bend
amount on a dynamic, two long tempo marks at the right margin.

11. **Missing in the score:** lyrics, rhythm under
    the tab (shown in the notation instead), direct printing on Windows (print from the PDF). A system taller than a page goes on over the
    next pages, split between tracks (2026-11-15); a single track taller than a page still
    runs over. Beat text can collide with high notes in the
    notation ("Bend", "Slides" in `ornaments.gp`). Text widths are estimated for
    non-digits.
11a. **Design mode (2026-11-14).** Bar widths and moved beat columns are live
    (`set_measure_scale`, `set_beat_spacing`, the Staff row's design tile). Not yet: what
    Guitar Pro 8 stores for a moved beat. No GP8 licence is available to probe it (the
    trial has expired) and alphaTab's GPIF reader knows no beat-level x offset either, so
    GuitarScore keeps its own `GuitarScoreSpacing` beat property until a GP8 file saved
    with a moved beat turns up. Everything GP8 writes on a bar, master bar or beat as
    `<XProperty>` is kept verbatim and written back, so such a file's own layout data
    survives a save either way. Only horizontal moving (as in Guitar Pro); saving to GP3-5
    reports the widths and offsets it cannot keep; `-` narrows a full line's bars by 10 %
    per press until one more fits (Guitar Pro may use its own step); dragging a barline
    with several tracks shown edits the song's width, not one track's.

35. **How Guitar Pro plays a crescendo or decrescendo is not checked.** Ours moves how hard
    notes are struck and, on the modelled strings, the level behind the tone (2 dB from one
    dynamic to the next, `gscore-play/src/dynamics.rs`), so a held note grows there too. On
    a SoundFont only the strike changes. A hairpin that ends at no louder (or softer) dynamic
    goes three steps, and the notes after it are back at what they say. GP3-5 have no hairpins, so a save there loses them.

## Editing and the app

12. **Editing limits.** A beat selection stays in one track and voice (it may cross bars
    and systems). As of 2026-12-23, a multi-bar pickup starts at the destination
    cursor. Partial final bars replace beats by count, so different rhythms can still
    leave a bar short or long. Select the exact destination range to override this.
    Pasting keeps imported bend and whammy points at the same position, including
    different pitches, and preserves endpoints before middle points. The
    point editor still requires increasing positions.
    Since 2026-12-23 the score menu adds sound automation at a beat on a track
    with at least two sounds. Positions use thousandths of the written bar.
    Sound changes have their own row above beat text. Dense changes can leave
    room for just the waveform. Open the badge for the full list of names.
    The optional performer (2026-12-23) is GuitarScore metadata. Other editors
    see the original track names.
    A copied voice in one bar is limited to 4,096 beats and 2 MiB of journal data
    before and after compression. The GP7 instrument name is shown but not editable; the program list
    has no search field and a per-track SoundFont bank beyond the program is not stored.
    The undo history is kept across a crash (journal) but not across a normal close. Step entry (M23, 2026-11-20):
    palette effects act on the cursor's beat, which is the next one after a note entered
    by name or from MIDI, not on the note just entered; MIDI input is desktop only (no Web
    MIDI), and a track played by a hardware MIDI out is monitored on the built-in
    synthesizer; no real-time recording against the metronome yet.
13. **Platforms.** File dialogs run on the main thread through `craft-dialogs` since M26
    (macOS Open… was broken before); not yet tried on a Mac. On Windows, egui turns
    Ctrl+Insert into Copy, so `insert_measure` needs another key. On Wayland the compositor
    may ignore a requested window position. The app snapshot tests need a GPU or software
    Vulkan. Releases are not signed (Gatekeeper, SmartScreen warnings). Opening a link
    goes through `webbrowser` (xdg-open, open, ShellExecute): a Linux box with no
    xdg-utils and no desktop handler opens nothing, and the app cannot tell.
14. **Recovery.** Desktop recovery covers new songs from the first edit (2026-12-19).
    Since 2026-12-24 a pending save blocks closing its tab, batch closes and
    window exit even if Undo matches the old file. Retry after the save finishes.
    A crash before the writer syncs can lose queued edits, including while it prepares
    the initial score. A full writer queue retries on idle frames. If the waiting text
    exceeds 16 MiB, recovery stops at the last complete entry and warns the user to
    save and reopen the song. Closing with the window's X, the app's own close button or Quit asks about
    every changed tab, and only an exit
    where those questions were answered deletes the journals; an exit that bypassed them
    (a missed backend close, a signal, a destroyed window) keeps them and writes a snapshot,
    so the next start offers the work. A restored session is never opened twice: its path is
    dropped from the startup list, and a recovery for an already-open file replaces its tab
    (2026-12-07). The cursor, shown track and selection are journaled (2026-11-26, at most
    once a second, so a crash can lose the last second of moving); a playing or paused
    position is not, since a restarted app plays from the cursor anyway. SIGTERM and
    shutdown rely on the journal, not a final snapshot. Commands, layout and drawing are
    panic-tested with injection.

## Updates

- **Self-update is Linux-tested only.** The code for Windows (helper, locked image) and
  macOS (bundle replacement, Gatekeeper) compiles and is cfg-gated, but has not run on
  those machines. Manual checks: a `%LOCALAPPDATA%` zip install, a path with spaces and
  non-ASCII characters, antivirus holding a file; `~/Applications` and `/Applications`,
  the Dock pin and the first launch after replacement (docs/milestones/m20-plan-self-update.md).
- The apps are not code-signed (not now, maintainer 2026-12-15; in the backlog). The updater
  does not claim to remove Gatekeeper or SmartScreen warnings; an unsigned build may still be
  flagged.
- No delta/zsync updates, no MSI/Inno installer, no `.deb`/Flatpak/Snap integration, and no
  "download now, install later" policy. A package-managed or read-only copy only links to
  the release page.
- The Linux `.tar.gz` path is covered by unit tests but not by a real release yet; an
  update test (`GSCORE_UPDATE_TEST_VERSION`, docs/development.md) covers it with the latest
  release's own files.

## Tests

15. **Little test data.** Six songs in `testdata/basic` (`steel_guitar_dadgad`,
    `note_lengths`, `ornaments`, `advanced_ornaments`, `staff`, `multi_staff`), most as
    GP7, GPX and GP5 with Guitar Pro's PDF and MIDI export; only `multi_staff` has several
    tracks; no GP3/GP4 files and no two-staff track (a test builds one); no fuzzer
    (`cargo-fuzz` is in the backlog).

## Browser build

Collected 2026-11-13 for later work; `docs/web.md` describes how the build is put
together. Everything here was found in the code (`cfg(target_arch = "wasm32")`) or while
testing the built site in headless Chromium; what could only be judged by ear is marked.

### Sound

16. **The playing position comes about ten times a second.** The desktop player carries
    the position on between audio callbacks (`gscore-audio/src/clock.rs`,
    `Player::display_position`); the browser player has no such clock and returns what the
    worklet last reported (`web/worklet.js`, every 32 blocks). The cursor glides all the
    same (maintainer, 2026-11-13); whether it is as even as on the desktop at fast tempos is
    not checked.
17. **The mixer's meters are estimates, and there is no CPU bar.** `Playback::meters()`
    and `audio_load()` are `None` in the browser, so the strips show levels estimated from
    the notes being played (as for MIDI output): a track's from its notes and fader, a
    bus's from the loudest send into it. They do not follow the real signal: a chain's
    gain, a drive or a compressor does not show. A drum track's part meters and the
    gain-reduction needles stay empty, and the load bar is missing. The engine measures
    all of it in the worklet (`SynthEngine::meters`); it is not posted to the page.
18. **A chain is prepared on the audio thread.** The worklet has no other thread, so
    `SynthEngine::apply_sound` builds a chain (resampling and transforming its impulse
    responses) inside a message handler between audio blocks. Choosing a tone or changing
    a block while playing can click or drop out; a long room is the worst case. A second
    worker that prepares chains and hands them over would fix it.
19. **No impulse responses from files.** A cabinet, room, bus or master response is chosen
    through a native file dialog; in the browser the buttons report "not available in the
    browser build yet" (`tasks.rs`, `pick_impulse` and its siblings). A tone that names a
    WAV by its path on another machine plays without that block. The built-in cabinets
    (Rock, Acoustic, Classical) work. The wire already carries a response as samples, so
    what is missing is reading a file the user picks (`<input type=file>`) and keeping it
    (IndexedDB).
20. **Tones and the mixer are only checked by measurement.** That the string models,
    track chains, buses, master chain, drum parts and comp sends reach the worklet is
    covered by a round-trip test and one measured case (a driven tone on one track). Not
    checked: a song with many tracks and drum parts, the buses by ear, whether the audio
    thread keeps up with several amp chains (the desktop strings benchmark is already over
    budget, and wasm is slower).
21. **Live mixer moves made before the SoundFont has loaded are lost.** The worklet
    keeps the last sound message per track, bus and part, the song, the position and the
    tempo, and gives them to the engine once the SoundFont arrives. A MIDI event sent
    live in that time (a fader or pan moved) is dropped.
    A recorded drum kit (7 or 11 MB) is fetched when a song first plays with it; until it is
    read, some seconds, the SoundFont plays its drums.
22. **No SoundFont picker.** The site's bundled GeneralUser GS is the only one ("choosing
    a SoundFont is not available in the browser build yet"); `.sf3` is not supported
    anywhere. The 31 MB download is cached by the service worker after the first visit.
23. **No MIDI out or in.** A browser has no MIDI ports here (Web MIDI is not used): the
    "MIDI out" choice is hidden and a track saved with it falls back to the SoundFont, and
    there is no MIDI input for step entry.
24. **No sample-rate choice.** The AudioContext's rate is used; the setting has no effect.
25. **Audio starts only after a user gesture** (the browser's rule): the first Play
    resumes the context. Not a defect, but a count-in or an auditioned note before any
    click is silent.
26. **Only Bravura in the browser.** Petaluma and Leland ship with the desktop builds
    (`extra-music-fonts`) so the download stays small; a settings file that names one
    falls back to Bravura there. Deliberate for now; the fonts are each under 400 KB, so
    they could be added after a size check.

### Files

26. **Recovery is a copy, not a journal** (2026-11-25). Every song with unsaved edits is
    kept in IndexedDB as of the last second-long pause in editing, and the next visit
    offers to restore it (`docs/web.md`, "Recovery"). Unlike the desktop journal it has no
    undo history and can lose the last second of edits; a storage quota that refuses the
    copy is not reported.
27. **No audio export.** PDF, MIDI and every Guitar Pro format export as downloads
    (2026-11-25), but they run on the UI thread, so a long song's PDF holds the page for a
    moment. WAV and stems are not offered in the browser: the SoundFont and the engine live
    in the audio worklet, and an offline render there would need its own path.
28. **Saving is a download.** There is no file handle to write back to: every save
    downloads a new file (the File System Access API is not used), and the `.bak` copy and
    the read-back check of the desktop save do not apply.
29. **Opening runs on the UI thread** after the bytes arrive (no wasm threads): fine for
    the tested files, a very large one freezes the page while it imports. A file that was
    open cannot be reopened from the recent list ("in the browser, choose the file
    again").

### App

30. **A panic still ends the page.** The wasm build aborts on panic; the desktop's
    containment (`catch_unwind` around commands, layout and drawing) does not exist there.
    Since 2026-11-13 the page shows a crash screen instead of a frozen canvas and offers
    every song with unsaved edits for download, as of the last second-long pause in editing
    (`docs/web.md`, "Crashes"); the editor itself is gone until a reload. Found on
    2026-11-13: `SystemTime::now()` in the edit history crashed the page on every edit; a
    test now keeps the `std` clocks out of the app. Other `std` calls that panic or fail on
    wasm (threads, `std::fs`) are gated by hand, not by a check: `cargo xtask layers` scans
    only the core crates.
31. ~~An old build stays cached.~~ Fixed 2026-11-13: the shell is fetched past the HTTP
    cache, and the page reloads into a new build when its worker takes over, so the visit
    after a deploy runs it (`docs/web.md`, "Updates"; the smoke test plays a deploy). The
    reload happens a moment after the page opened, before most edits; with unsaved edits
    the browser asks first. **2026-12-07:** the page now fetches `sw.js` past the HTTP cache
    and calls `registration.update()` on load and on visibility, a waiting worker shows its
    "new version ready" bar immediately even on a used page, Help/About has **Clear cached
    app files** as a last resort, and About shows the build stamp. The smoke test serves
    `sw.js` with GitHub Pages' 10-minute lifetime and proves that an old worker updates
    without a manual cache clear. The real Windows/Edge check is still open.
32. **Little automated browser testing of editing and the mixer.** The smoke test
    (`docs/web.md`) drops a song, types one fret, and plays it with Space (2026-11-25): a
    probe injected before the page's scripts records what is posted to the worklet and
    its status replies, and an analyser beside the speakers must hear sound. Since
    2026-12-07 it also opens Settings › Page layout and checks that the preview laid out
    pages and draw operations (a screenshot), and plays the tuner's A4 reference tone and
    checks its frequency before stopping it. Since 2026-12-24 it also opens a downloaded
    edit in a page with an empty storage and mutes each of two tracks. Not tested: choosing
    a tone, the mixer's other controls, menus (egui draws them on the canvas, with no
    keyboard route the test could use reliably) and drum parts.
33. **Not looked at in the browser:** the Sound chain window, the string sound tabs, the
    mixer's bus windows, drag and drop of a file, keyboard shortcuts the browser takes for
    itself (Ctrl+S, Ctrl+O, Ctrl+N, F11), touch input and small screens. The tuner now plays
    a reference tone (an `OscillatorNode`; no microphone) and is smoke-tested; on a real
    phone it starts (checked on an iPhone, 2026-12-16).
34. **A GP5 file's RSE effect changes (beyond the program) are still lost on the way to
    GP7.** Guitar Pro 7's own conversion of `megadeth-a_tout_le_monde_5.gp5` gives Guitar 2
    two `<Sound>` presets (Clean Guitar and Distortion Guitar) and three `Sound`
    automations (Clean, Distortion, Clean). Since 2026-12-13 the GP5 reader turns each
    mix-table instrument change into a sound named after its program and a switch, and
    writes one back as the nearest beat's instrument change; the RSE *effect* (the tone and
    its G-EQ) is still not read, so a track converted from GP5 sounds as its program rather
    than the original RSE preset. Found 2026-12-09 while comparing `tout.gp` with the
    original; narrowed 2026-12-13.
35. **Effect changes within a GP3-5 song are not played** (backlog, 2027-01-01). A mix table
    may change a track's reverb, chorus, phaser, tremolo or wah on a beat. The reader keeps
    these changes and GP3-5 files get them back, but playback ignores them, and a `.gp` file
    has no place for them (saving says so). About 5 % of a large set of old songs have one:
    reverb 3.7 %, chorus 3.2 %, phaser 1.0 %, tremolo 0.8 %, wah 0.06 %. The plan, should it
    be wanted: on import each becomes a sound change, as instrument changes do, the sound
    having its own Sends (equal settings share one sound, their number capped); reverb and
    chorus first, phaser and tremolo as blocks, no wah and no automation lanes of their own.
