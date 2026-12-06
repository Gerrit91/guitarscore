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
leave it at its own tempo and are reported once. While media is linked there is no count-in:
the recording's own time is the start.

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

A recording linked from a file of its own is never copied into the song: Save keeps its
link (path and name) in the notes block, no audio (decided 2026-12-04; a recording is not
the user's to pass on). Opened where the file is missing (another computer), the song tells
so in a notification and the strip says File not found with the saved path; a click anywhere
on the strip (or Find the File…) opens the recording picker, and the sync points stay. A
local source stores its path/name, never its audio bytes in the JSON. Opening a song that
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

## Sync editor and limits

The strip starts hidden; the waveform icon in the grid header (or View › Sync strip) shows it,
and the state is kept in the settings across restarts. While the open song links a recording,
the strip above the song grid shows it. At the left are Enable (power: the song follows the
recording's time), the trash that unlinks the recording and its sync points after asking, the
speaker (which shows or hides the level knob), three source toggles, and the video's link and
show controls. The toggles share one rounded background and are a CD for the recording, a
film camera for the video and beamed notes for the song's own tracks: the recording and the
video replace each other, the song adds to either (or plays alone), and clicking the only
heard source leaves nothing heard. The sync tools (Coupled audio, Add sync point, Sync video
here, Sync Automatically, Steady tempo, Clear Sync Points) sit centered in the row, with the
time and the waveform's zoom at the right. Every control stays in place; one whose media or
state is missing is greyed out with the reason in its tooltip. Show the whole recording (the
long-timeline icon) appears when the song is only part of a long take: on shows all of it,
off only the song's part; when the song already fills the recording it is greyed. The
recording's full path (elided, with the full path in the tooltip) is at the waveform's
bottom-left in light grey over a translucent dark backing, and it hides while the pointer is
on the waveform so the waveform stays free; the bar numbers under it are skipped, and a strip
too narrow for both leaves the name out. The bar
numbers have the same backing so they read over the waveform. The volume knob and mute open
directly under the speaker. The strip resizes like the grid, with the same border and
separator. Below the controls the waveform, with two seconds before the recording's start (a
pickup's rests are not recorded, so bar 1 may start before it), every played bar's start as a
faint line (each pass of a repeated bar its own), the sync points as flags and the playhead.
The grid's Master row draws each bar's first pass of the recording in its column, with the
sync points and the position; the repeat signs and endings are drawn in the measure ruler. A
video without a recording (a share link) has no strip: its window still opens, and its own
small row chooses whether the video or the song is heard and sets the volume.

The Video window always shows Play/Pause, a level slider and Mute, plus a **Decouple
video** toggle (the link icon) and **Sync Video Here** (the pin); its frame-back and
frame-forward buttons (one frame at 30 fps) sit in the title bar. While the window has the
keyboard (a click inside it), `.` and `,` step one frame, `j` and `l` jump ten seconds, the
left and right arrows seek five seconds, and the up and down arrows change the volume
(written to the song when they are released). Clicking the picture hands the keys to YouTube,
whose own shortcuts then apply. The window's native picture hides while any of the app's own
windows or dialogs is open (Settings, a question, the Sound chain), so it never covers them,
and returns when the dialog closes.

**Sync a video by hand.** Audio is synced first. Go to the bar in the score (for example bar
5); while the score is not playing (stopped or paused, both show Play) the video is free, so
play and search it with YouTube's own controls, the window's Play/Pause, the frame buttons,
the arrows or `j`/`l` — the score does not move. Starting the video in its own player while
the score is not playing enters this search mode by itself, and the window's Play always
plays the video while the score is not playing. For a video decoupled while the score is
playing, the **Decouple video** toggle keeps the score out of the way (it pauses the score).
When the frame is the one for that bar, click **Sync Video Here** (or the strip's pin). It
computes `offset = video_time - the score's recording time` with the reported frame time,
pauses and re-couples the video. Play the score (the main Play or Space) and the video
follows from that frame; Stop re-couples and pauses the video. Right-clicking a place on the
waveform offers Sync YouTube Video Here to use that place instead. The link dialog also shows
and edits the offset. This is the only way to place a video: there is no video timeline and
no sync point made against a video alone. The picture follows the recording, never the other
way.

Once a recording is decoded and the song has no sync points, the app syncs by itself
(`gscore_audio::align_recording`: landmarks such as band entries and breaks paired first,
then chroma and onset matching, each bar settled on the recording's onsets) and pins every
bar where it is played, as one undo step. Points it placed are marked `auto`; a point dragged,
pinned or moved by key is placed by hand. Sync Automatically keeps those and corrects only
around each of them. Steady tempo (a band that played to a click) spaces the bars between
placed ones by the written tempo.

Corrections, after alphaTab's sync editor:

- Drag a flag: its time in the recording (it stays between its neighbours; held at the
  view's edge the zoomed waveform scrolls on).
- Click the waveform: playback (stopped: the cursor) goes to that exact place, and the
  marker there is chosen. The strip then has the keyboard until a press elsewhere or Escape.
- ← / →: the previous or next marker; Shift + ← / →: the previous or next sync point.
- Alt + ← / →: move the chosen marker 10 ms, with Shift 100 ms; a bar that was no sync point
  becomes one. Moves of one marker in a row are one undo step.
- Enter or a double-click on a marker: make it a sync point where it plays now, or no longer
  one. Delete or Backspace: no longer a sync point.
- Right-click: pin the cursor's bar at that place, or remove a sync point.
- Ctrl + wheel or the zoom buttons zoom; Fit shows the whole recording.

Every change is a `SetSongMedia` command: it can be undone and is saved with the song.

The markers show who set them: hand-set points are red, automatic ones blue (dimmed when
they no longer fit the score). Dragging a hand-set marker pushes the automatic markers it
crosses along by the same amount; it stops rather than cross another hand-set point. The
marker keys keep an automatic marker between its neighbours (only dragging pushes). After a
hand-set point changes or is created, Sync Automatically's icon turns yellow: a new automatic
sync can now realign the automatic markers around the ones placed by hand. Dragging the
strip's top border sets its height (with the resize cursor and no extra line, like the grid
panel's border; the height is kept in the settings), and its time reads exactly like the
player's (`MM:SS`, same font and size).

### Alternative sync mode

File › Sync Audio… has Link Audio…, Unlink Audio (greyed when no audio is linked) and Link
YouTube Video… (greyed until audio is linked, with the reason in the tooltip), plus the video
window and unlink actions. The strip's **Coupled audio** toggle (the link icon) keeps the
audio and the score together; turn it off to decouple them and search the audio:

- The audio has its own cursor. The arrow keys (Shift for 5 s, otherwise 1 s) and a click on
  the waveform seek it; Play/Pause and Stop start and stop the recording. The score does not
  play and its cursor does not follow. The recording is what is heard.
- Click the grid or the score to choose the place in the score; the audio cursor does not
  move.
- Add Sync Point (the single-marker icon) adds a hand-set point at the audio cursor for the
  score's current position; right-click the waveform and choose Add Sync Marker Here to use
  that place instead. Next to it, Sync video here (the video-screen marker) puts the video's
  current frame at the score's place as one offset.
- Turn Coupled audio back on to return to playback that plays the audio along with the
  score.

Input-derived audio, paths, URLs, sync points and times are bounded and validated. Decoder and
media failures disable only the media link and leave editing and ordinary playback available.
Desktop video is the GTK 4 + WebKitGTK 6.0 work (`docs/plan-gtk-video.md`, `gscore-gtk`): the
WebKit view sits over the egui Video window and follows the recording's time one way. A build
whose window has no web view (the eframe fallback, or Windows/macOS until their system views
are added) keeps a song's video link, says that the video needs a web view, and plays its
recording (or its own tracks), never silence. Local desktop formats are those craft-audio
decodes; browser codec support is the browser's. H.264 in the GTK view comes from GStreamer's
`gst-libav` where the distribution packages it. This is an intentional first-version limit,
recorded in `docs/gaps.md`.
