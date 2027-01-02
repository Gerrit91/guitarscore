# Play along with a recording or a video (M27)

## Model and ownership

A media sync point pins a score position to an absolute time in the recording. GuitarScore's
own points name a measure and a beat (both zero-based in the model, one-based in the UI) and
store media time in microseconds. GP8 `SyncPoint` automations instead use a bar fraction and
an audio frame offset; `gscore-model` exposes those without exposing `gscore-gp` types, and
`gscore-play` converts them to the same tick/media-time anchors. Repeat occurrence zero is the
first played occurrence of a bar.

`gscore_play::MediaSync` turns the anchors into a new `TempoMap` for the sequence. Each segment
between two anchors keeps the written tempo changes and holds, scaled uniformly so the next
anchor is reached at its media time. Rounding leaves at most a few microseconds, put in a hold
at the anchor; anchors therefore do not accumulate drift. After the last anchor the last
segment's scale continues. With no anchor at tick zero, an implicit `(0, 0)` anchor is added;
an anchor at tick zero may instead give the recording a leading offset.

The warped map is used for notes as well as the cursor. Merely moving the cursor would let the
sound drift away from the recording. The ordinary score sequence is built first and receives
this map; only then is it split between the main output and the MIDI-out ports, which so
share it. Points that no longer fit the score (a bar deleted)
leave it at its own tempo and are reported once.

The score follows the points only while media plays along (`app/media_follow.rs`, 2026-12-23):
the recording is heard (or being decoded), the video is heard, or its window is open, muted or
not. Otherwise the points stay in the song and the score plays its written tempo, with the
count-in; while following there is none, as the recording's own time is the start. A change
while playing retimes the song in place. Media that cannot play here (a missing file, no web
view, a removed video) does not count. A song opens with the Video window shown only if its
saved levels let the video be heard, so a song saved with the video muted opens for practice
with the score alone. Turning on the sound of a video that is not loaded shows its window.
Each tab keeps whether its window is shown.

The app's serializable media state is separate from the mixer's sound state. It is an opaque
JSON payload on `gscore_model::Song`, edited transactionally with `Command::SetSongMedia`, and
saved in the existing checksummed GuitarScore notes block, not in a Guitar Pro field. GP8 audio
and sync data already preserved by `gscore-gp` remain in the GP file.

A GP8 file that embeds a backing track opens linked to it (`app/media_gp8.rs`): the source is
the file's own track (`embedded`, decoded from the song's bytes), its sync points become ours
(placed by hand; a point inside a beat moves to the beat's start by the written tempo), and a
`ModifiedTempo` after the last point that differs from the last stretch's becomes one more
point at the last bar. This is part of the file as opened: no edit, nothing to save. Saving
writes our points back as GP8 `SyncPoint` automations (bar fraction, frame at 44,100 Hz plus
the padding, written and modified tempo), so Guitar Pro 8 plays the same sync; the backing
track element and audio stay as read.

A YouTube video is an optional layer over that sync (2026-12-05): its time is the recording's
time plus one offset, `video_time = recording_time + offset`, set by pinning one moment. No
sync points are made against a video alone; a video without a recording has no strip and no
hand-made points. Playback drives the video; the video never moves the score.

What is heard is resolved by `MediaState::heard`: the recording, the video, the song's own
tracks, any of those two together (recording and song, or video and song), or nothing. `Auto`
(the default) takes the video when one is linked, else the recording, else the song's tracks; a
chosen source that is unavailable falls back to the next one instead of silence. This is what
makes a share link useful without the recording file: the link carries the YouTube video and
the sync points, so its recipient can play the video's audio in time without owning the audio
the points were made against.

A recording linked from a file of its own is copied into the song's file only when the person
chose so for the song (`MediaState::in_file`, since 2027-01-02); otherwise Save keeps its link
(path and name) in the notes block, no audio. A share link never holds it. The link can be stored **relative to the song file** (the default
when the audio lies under the song's folder or beside it), so a folder of tabs and takes can
move together or be shared; on open the song's folder is tried first, then the saved
absolute path. A missing recording on another computer raises no notification: the strip
says File not found with the saved path; a click anywhere on the strip (or Find the File…) opens the recording picker,
and the sync points stay. Meanwhile the score plays its own sound, as it does when a linked
video cannot be shown here: a source that cannot play never leaves the song silent. A local
source stores its path/name, never its audio bytes in the JSON. Opening a song that
carries a YouTube video link offers it in the notifications with a Show button (play along is
turned on then if it was off). A share link (<File › Export › Share Link…>)
drops the recording, keeps the video, its offset and the sync points in the notes block, and
also writes the points as GP8 `SyncPoint` automations in the GP XML, so other readers (and
Guitar Pro 8 with the recording) can use them.

## Playback

Desktop decodes the recording with craft-audio in `gscore-audio` (`decode_recording`: WAV, AIFF,
FLAC, MP3, Ogg Vorbis, Opus, AAC/M4A, ALAC; at most 1 GiB and 30 minutes, kept as 16-bit stereo
with a waveform overview). The clip is mixed by the existing `SynthPlayer` callback. A small overlap-add time stretcher keeps
pitch when practice speed changes; it performs no allocation, locking or I/O in the audio
callback. Recording and score transport use the same audio-clock anchor and speed.

The browser uses `HTMLAudioElement` for local files, which gives codec support and the browser's
pitch-preserving `playbackRate`. Its clock is polled, the score clock is corrected if it drifts,
and the inverse media map positions the cursor. YouTube uses only the official IFrame Player
API; no audio or video is downloaded. The recording's time (from the score's sync map) drives
the video, corrected when it drifts; the video never drives the score. The synthesized tracks
are silent while the recording or the video is actually heard, and the chosen source sets the
recording's gain or the video's volume.

Media playback requires the built-in synthesizer for the recording. With MIDI-only output the
recording can be edited, but linked playback reports that the built-in audio output is needed
rather than silently playing unsynchronized audio. A video can still be heard through its own
player.

The recording's effects (`MediaState::chain`) run after its transposition and before its volume and the
mix: a mute silences their tail too. `RecordingVoice` reads ahead by their latency, up to what the
mixer's delay lines make up for. Exports contain neither the recording nor its effects.

## Sync editor and limits

The strip starts hidden; the waveform icon in the grid header (or View › Sync strip) shows it,
and the state is kept in the settings across restarts. While the open song links a recording,
the strip above the song grid shows it. At the left are Enable (power: the song follows the
recording's time), the trash that unlinks the recording and its sync points after asking, the
speaker (which shows or hides the level knob), the three source toggles, and **Link a
video…**. The toggles share one rounded background and are a CD for the recording, a film
camera for the video and beamed notes for the score. They mirror the Audio and Video rows and
the score's own mute: clicking one adds or removes that source (and ends a media solo).
The Audio and Video rows below are the real controls: each has mute, solo (only that source
is heard; the score is silent), volume and a mixer strip. The Master row is the score's own
source: its mute silences the score's notes (the tracks keep their own mute and solo), its
solo silences both media rows, and its level and pan still apply to all tracks. The strip's
notes toggle mirrors that mute. When the score is silent its tracks look exactly like muted
tracks, stay fully editable, and their hover text says why (Master is muted, or Audio/Video is
soloed). Linking a video or a recording hears only the newly linked source; clear its solo
(or click the disc/camera toggle) to mix the others in, and muting a soloed row ends its solo.
The sync tools (Coupled, Add sync point, Sync
Automatically, Steady tempo, Clear Sync Points) sit centered in the row, with the time and
the waveform's zoom at the right. The strip is about the recording only; the video's own
controls live in its pane (below), and its camera button in the grid header beside the sync
strip's icon shows or hides the window. Every control stays in place; one whose media or
state is missing is greyed out with the reason in its tooltip. Show the whole recording (the
long-timeline icon) appears when the song is only part of a long take: on shows all of it,
off only the song's part; when the song already fills the recording it is greyed. The
recording's full path (elided, with the full path in the tooltip) is at the waveform's
bottom-left in light grey over a translucent dark backing, and it hides while the pointer is
on the waveform so the waveform stays free; the bar numbers under it are skipped, and a strip
too narrow for both leaves the name out. The bar numbers have the same backing so they read
over the waveform. The volume knob and mute open directly under the speaker. Disabling the
audio with the power button keeps the waveform, bar numbers, markers and playhead, dimmed and
inert, and greys the media rows, so what is heard and what is not stays visible; only the
power, unlink and link controls stay live. The strip resizes like the grid, with the same
border and separator. Below the controls the waveform, with two seconds before the recording's
start (a pickup's rests are not recorded, so bar 1 may start before it), every played bar's
start as a faint line (each pass of a repeated bar its own), the sync points as flags and the
playhead. The grid's Audio row draws each bar's first pass of the recording in its column,
with the sync points and the position; the Video row in the track column says only **Video**,
and its matrix row has room for the video's title (once the player reports it) and its offset.
The Audio and Video rows sit between the song's tracks and Master, each with mute, solo, volume
and its own mixer strip; the Master row is the score's own source (mute, solo, and the volume
and pan of all tracks). A double click on the Video row opens the link dialogue. The repeat signs and endings are drawn in the measure
ruler. A video without a recording (a share link) has no strip: its window still opens, and its
row chooses its level and mute.

The Video pane docks at the right of the grid panel, beside the bars and the waveform, so
it does not float over the score. Drag its left border to make it wider or narrower. It
shows the picture and one row below it, in the order of the score's transport: back ten
seconds, previous frame (30 fps), Play/Pause, next frame, forward ten seconds, **Sync Video
Here**, the current offset, and **Float the video** (the floating window offers **Dock the
video**). Its camera button sits in the grid header, right of the sync strip's icon (greyed
when no video is linked), and shows or hides the window. Volume and mute are the strip's
speaker (the floating window has its own level and mute). While the score is not playing (stopped or paused, both show Play)
the video is free: search it with YouTube's own controls, the pane's Play/Pause, the frame
buttons, the arrows or `j`/`l`; the score does not move. When the score plays, the video
follows the recording plus the one offset. Pausing the score pauses the video once; starting
the score seeks it to the score's place and plays it; when the song ends, the video stops
with it. The pane's native picture steps aside while an app window or dialog actually covers
it (Settings, a question, the Sound chain), parked off the window instead of being unloaded,
so the page keeps playing; the picture returns without a reload and is seeked only if the
score moved by more than a frame meanwhile. The notifications list does not cover a docked
video, so opening it does not interrupt the picture at all.

**Several videos.** The link dialogue lists the song's YouTube links; each has its own
offset and, once the player reported it, its title. Choosing another keeps the score's sync
points and applies that link's offset (pin it with Sync Video Here first if it has none), and
removing one clamps the choice. The Video row in the track column says only **Video**; a
double click on it opens the link dialogue, and its matrix row shows the title and the
offset. A share link carries all of them, so a recipient can pick the backing track for their
instrument.

**Sync a video by hand.** Audio is synced first. Go to the bar in the score (for example bar
5) and, while the score is not playing, search the video until that frame shows. Click
**Sync Video Here** (in the pane, or the waveform's right-click menu when a video is linked):
it computes `offset = video_time - the score's recording time` and leaves the video exactly
on that frame. Play the score (the main Play or Space) and the video follows from there; Stop
pauses it. The link dialog also shows and edits the offset. This is the only way to place a
video: there is no video timeline and no sync point made against a video alone. The picture
follows the recording, never the other way.

Once a recording is decoded and the song has no sync points, the app syncs by itself
(`gscore_audio::align_recording`: landmarks such as band entries and breaks paired first,
then chroma and onset matching, each bar settled on the recording's onsets) and pins every
bar where it is played, as one undo step. It tells the user only for that first automatic
sync, when the recording is linked; a later press of Sync Automatically shows its result on
the strip without a notification. Points it placed are marked `auto`; a point dragged, pinned
or moved by key is placed by hand. Sync Automatically keeps those and corrects only around
each of them. Steady tempo (a band that played to a click) spaces the bars between placed
ones by the written tempo.

**Editing bars.** Inserting or deleting a bar keeps every other marker on its bar; a new first
bar gets a marker of its own, one written bar before the old one. Moved bars leave the markers
at their times. A marker whose beat or repeat pass is gone is ignored until it is back.

**Adding and moving points.** Add sync point (the single-marker icon) works in both modes and
opens a small dialogue: the bar (the cursor's bar, editable), an optional beat, and the time
(the playhead; the audio cursor in Sync mode, with a button for it), with a summary and a
preview of what will move. The waveform's right-click menu opens the same dialogue at the
clicked time. A new hand point keeps the score in played order: automatic points it would
cross move out of the way (the first to one neighbour gap past it, the others keeping their
spacing; earlier points move before it the same way). Hand-set points never move: a pin that
would cross one is refused, naming the marker to move first.

Corrections, after alphaTab's sync editor:

- Drag a flag, hand-set or automatic: its time in the recording (it stays between its
  neighbours; held at the view's edge the zoomed waveform scrolls on). A hand-set flag
  pushes the automatic flags it crosses; it stops at another hand-set flag, which never
  moves.
- Click the waveform: playback (stopped: the cursor) goes to that exact place, and the
  marker there is chosen. The strip then has the keyboard until a press elsewhere or Escape.
- ← / →: the previous or next marker; Shift + ← / →: the previous or next sync point.
- Alt + ← / →: move the chosen marker 10 ms, with Shift 100 ms; a bar that was no sync point
  becomes one. Moves of one marker in a row are one undo step.
- Enter or a double-click on a marker: make it a sync point where it plays now, or no longer
  one. Delete or Backspace: no longer a sync point.
- Right-click: pin the cursor's bar at that place (the dialogue above), sync the video here
  when one is linked, or remove a sync point.
- Ctrl + wheel or the zoom buttons zoom; Fit shows the whole recording.

Every change is a `SetSongMedia` command: it can be undone and is saved with the song.

The markers show who set them: hand-set points are red, automatic ones blue (dimmed when
they no longer fit the score). Flags are drawn left to right in recording order, so a
repeated section keeps the first pass's bar numbers and its later passes add **(2×)**, **(3×)**
after the bar number; points are kept in the order they are heard, not in score order. Both
kinds drag; grabbing a flag labels it without the marker
jumping (the line keeps the pointer's grab offset). A hand-set marker pushes the automatic
markers after it along, keeping their spacing, and stops rather than cross another hand-set
point; so it can pass the automatic points around it even when there is one at every bar. No
other action moves a hand-set marker: the marker keys keep an automatic marker
between its neighbours (only dragging pushes), and a new pin that would cross one is
refused. After a hand-set point changes or is created, Sync Automatically's icon turns
yellow: a new automatic sync can now realign the automatic markers around the ones placed by
hand. Dragging the
strip's top border sets its height (with the resize cursor and no extra line, like the grid
panel's border; the height is kept in the settings), and its time reads exactly like the
player's (`MM:SS`, same font and size).

### Sync mode

File › Sync Audio… has Link Audio…, Unlink Audio (greyed when no audio is linked) and Link
YouTube Video… (greyed until audio is linked, with the reason in the tooltip), plus the video
window and unlink actions. The strip's **Coupled** toggle (the link icon) keeps the audio and the score
together; turn it off (**Decoupled**, Sync mode) to search the audio:

- The audio has its own cursor. The arrow keys (Shift for 5 s, otherwise 1 s) and a click on
  the waveform seek it; Play/Pause and Stop start and stop the recording. Top of score,
  Previous bar, Next bar and End of score move it too: to the recording's start, a bar back
  or on where the sync points place the bars, and its end. The score does not play and its
  cursor does not follow. The recording is what is heard. The audio cursor
  follows **Return on Stop**: with it on, Stop (and Space while playing) returns to where
  playback started; off, it stays where the recording stopped and Space pauses. The cursor
  can then be nudged (1 s, Shift 5 s) and played again from there.
- Click the grid or the score to choose the place in the score; the audio cursor does not
  move.
- Add Sync Point (the single-marker icon) opens the dialogue above with the audio cursor's
  time and the score's bar; right-click the waveform to use that place instead. Next to it,
  Sync video here (the video-screen marker) puts the video's current frame at the score's
  place as one offset.
- Turn Coupled back on to return to playback that plays the audio along with the
  score.

Input-derived audio, paths, URLs, sync points and times are bounded and validated. Decoder and
media failures disable only the media link and leave editing and ordinary playback available.
Desktop video is the GTK 4 + WebKitGTK 6.0 work (`docs/milestones/m27-plan-gtk-video.md`, `gscore-gtk`), the
Windows system WebView2 and the macOS system WKWebView (`webview_video`, through wry): the
web view sits over the egui Video window and follows the recording's time one way. A build
whose window has no web view, or whose web view cannot start its page, keeps a song's video
link, says that the video needs a web view or did not start, and plays its recording (or its
own tracks), never silence. Local desktop formats are those craft-audio
decodes; browser codec support is the browser's. H.264 in the GTK view comes from GStreamer's
`gst-libav` where the distribution packages it. This is an intentional first-version limit,
recorded in `docs/gaps.md`.
