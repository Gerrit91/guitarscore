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
and sync data already preserved by `gscore-gp` remain in the GP file. A local source stores its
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

The strip under the song grid contains source selection, enable/mute and volume controls, a
waveform overview, score-position markers and the media playhead. Dragging a marker changes its
media time; tap-along puts the current score bar/beat at the current media time. Marker edits
are ordinary undoable commands, with one undo step per drag.

Input-derived audio, paths, URLs, sync points and times are bounded and validated. Decoder and
media failures disable only the media link and leave editing and ordinary playback available.
Unsupported desktop video embedding returns an actionable error. Local desktop formats are those
craft-audio decodes; browser codec support is the browser's. This is an intentional first-version
limit, recorded in `docs/gaps.md` if it remains when M27 lands.
