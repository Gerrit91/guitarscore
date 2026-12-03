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

A recording linked from a file of its own is embedded on Save as the GP file's Guitar Pro 8
backing track (`Content/Assets/backing-track.<ext>`, a new `<BackingTrack>` right after the
master track and an `<Assets>` entry; frames counted from where bar 1 is pinned, as Guitar
Pro 8 counts them), with our sync points; the save reads the file, not the UI thread. The
link stays saved in the notes block. A recording over 48 MiB is not embedded (a `.gp` file
must stay under 64 MiB to open again): the save says so and keeps the link. A linked file
that is missing when the song is opened (another computer) plays the copy in the file. A local source stores its
path/name, never its audio bytes in the JSON. A YouTube source stores its URL/video id.

## Playback

Desktop decodes the recording with craft-audio in `gscore-audio` (`decode_recording`: WAV, AIFF,
FLAC, MP3, Ogg Vorbis, Opus, AAC/M4A, ALAC; at most 1 GiB and 30 minutes, kept as 16-bit stereo
with a waveform overview). The clip is mixed by the existing `SynthPlayer` callback. A small overlap-add time stretcher keeps
pitch when practice speed changes; it performs no allocation, locking or I/O in the audio
callback. Recording and score transport use the same audio-clock anchor and speed.

The browser uses `HTMLAudioElement` for local files, which gives codec support and the browser's
pitch-preserving `playbackRate`. Its clock is polled, the score clock is corrected if it drifts,
and the inverse media map positions the cursor. YouTube uses only the official IFrame Player
API; no audio or video is downloaded, and synthesized tab tracks stay muted in this mode
(maintainer decision, 2026-12-02). A webview dependency for the desktop is deliberately not
introduced.

Media playback requires the built-in synthesizer. With MIDI-only output the recording can be
edited, but linked playback reports that the built-in audio output is needed rather than
silently playing unsynchronized audio.

## Sync editor and limits

While the open song links a recording, a strip above the song grid shows it: the recording's
name, Play along, a Recording / Song switch (one of the two is heard, the other keeps the
time), volume, Sync Automatically, Steady tempo, Clear Sync Points, zoom and the time. Below
them the waveform, with two seconds before the recording's start (a pickup's rests are not
recorded, so bar 1 may start before it), every played bar's start as a faint line (each pass
of a repeated bar its own), the sync points as flags and the playhead. The grid's Master row
draws each bar's first pass of the recording in its column, with the sync points and the
position; the repeat signs and endings are drawn in the measure ruler.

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

Input-derived audio, paths, URLs, sync points and times are bounded and validated. Decoder and
media failures disable only the media link and leave editing and ordinary playback available.
Unsupported desktop video embedding returns an actionable error. Local desktop formats are those
craft-audio decodes; browser codec support is the browser's. This is an intentional first-version
limit, recorded in `docs/gaps.md` if it remains when M27 lands.
