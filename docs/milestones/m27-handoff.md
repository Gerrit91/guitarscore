# M27 handoff: play along with a recording or a video

Date: 2026-12-02. Branch/worktree: `m27-play-along` (created from `main` at `b6f8b77a`).

## Scope of this handoff

Steps 1 to 3 are implemented on the desktop: synchronization, persistence, decoding and
native playback of a linked local recording, automatic sync and the sync editor (merged into
`main` 2026-12-03; the maintainer approved the sync by ear). There is **no browser bridge,
YouTube player or GP8 sync-point import in the app yet** (step 4, below). Read `docs/play-along.md` first,
then `crates/gscore-play/src/sync/mod.rs` and `crates/gscore-model/src/media.rs`.

## Landed in this slice

- `gscore_play::MediaSync`: validated tick/media anchors, forward and reverse time conversion,
  and `synchronize(&Sequence)` to retime both notes and cursor. Written tempo changes and
  holds retain their proportions within each anchored segment. Rounding corrections at anchors
  prevent cumulative drift. An implicit `(0, 0)` anchor is added if the first anchor is later.
- User `SyncPoint` (measure, beat, media microseconds) and lower-level `TickAnchor`; GP8 repeat
  occurrence and bar-fraction conversion. GP8 uses nested `BarIndex`, and
  `(FrameOffset - FramePadding) / 44_100`, not the recording's own sample rate.
- `gscore-model` exposes embedded audio and GP8 points without leaking `gscore-gp` types.
  `gscore-gp` now reads backing-track `Enabled` and `FramePadding` while preserving the whole
  raw element as before.
- Separate opaque per-song media JSON on `Song`, with a 1 MiB bound and undo data.
  `Command::SetSongMedia` (`set_song_media state=...`) is registered for CLI scripts and
  `panic_hunt`, merges continuous edits, and round-trips through the existing checksummed
  GuitarScore notes block via `SongState.media`.
- Tests: anchor inversion, offsets, tempo changes/holds, tail continuation, malformed anchors,
  GP8 nested bar/repeat/44.1 kHz/padding conversion, sequence retiming, command apply/undo and
  parsing, app state persistence, and GP8 backing settings round-trip.

## Maintainer decisions (2026-12-02)

1. **No new decoder dependency now.** Desktop supports only the existing WAV/Ogg route; do
   not add Symphonia. The maintainer expects the future craft-libs evaluation (M26) may help with
   MP3/FLAC/M4A/AIFF. Unsupported codecs must produce an actionable error, not fail the song.
   *Open question (2026-12-02):* M26 is merged, but `docs/milestones/m26-evaluation-craft-libs.md` judged `craft-audio`
   from a summary only. Its README (crate at `crates/audio` in craft-libs) says it decodes
   WAV/AIFF, MP3, AAC/M4A, ALAC, Opus and AC-3 natively and Ogg Vorbis and FLAC through
   symphonia 0.6 (MPL-2.0, optional `decode` feature); it has a `peaks` feature (min/max
   pyramid, per-column RMS: the sync strip's waveform), no resampler and no time-stretch,
   and builds for wasm32 (a symphonia panic aborts there). Git-only, Rust 1.95+. Adopting it
   would bring symphonia in after all: the maintainer decides; WAV/Ogg via our own code
   stays the plan until then. **Decided 2026-12-02: use craft-audio** (`decode` feature,
   symphonia accepted); `gscore_audio::decode_recording` is the bounded decoder.
2. **YouTube is media-only.** Use the official visible IFrame player, never download/extract
   media or a waveform, and mute synthesized tab tracks during YouTube-linked playback. Local
   recordings are intended to mix recording + tab. Query actual available playback rates;
   75% is not guaranteed for every video.

## Next implementation steps

### 1. Typed app state and sequence integration (done 2026-12-02, second session)

- `app/media.rs`: `MediaState` (source `local {path, name}` or `youtube {video}`, enabled,
  muted, volume, points) read tolerantly from the model's payload: unknown fields ignored,
  defaults for missing ones, volume clamped, malformed video ids and points past
  `MAX_MEDIA_MICROS` dropped, at most `MAX_SYNC_POINTS`, sorted. Unparsable JSON is no media.
- User `SyncPoint` and the JSON's `MediaPoint` carry the repeat `occurrence` (0 = first pass,
  omitted from the JSON when 0); `MediaSync::new` places the beat at the same offset in that pass.
- `playback/media.rs`: `Playback::set_media_points` (rebuilds in place on change);
  `build_sequence` applies `MediaSync::synchronize` before `route_sequences`, so the main
  output and the MIDI-out ports share the map. Points that no longer fit leave the score at
  its own tempo, reported once as a notice (`take_media_problem`). `media_sync()` gives the
  map for step 2's recording seeks.
- `EditEffect::MediaState`: a media edit (and its undo/redo) no longer stops playback;
  `sync_song_sound` hands the points over after every edit and on tab switches.
- The count-in is off while media is linked (`Playback::counts_in`): fresh starts, jumps and
  loop restarts start straight away. Previews and monitoring do not yet touch any recording
  transport (none exists); keep it that way in step 2.

### 2. Native local recording

- Done: `gscore_audio::decode_recording(_bytes)` (`recording.rs`) streams craft-audio's
  `Decoder`, keeps two channels as interleaved `i16` (centre mixed in, LFE/surrounds left out),
  builds a min/max overview per 512 frames, and checks size (1 GiB), length (30 min) and rate
  (192 kHz) while decoding; `cancel` is asked per block. Debug builds optimize craft-audio and
  craft-media (a 7.8-minute MP3: 34 s unoptimized, 0.9 s now). Try a file with
  `cargo run -p gscore-audio --example decode_recording -- FILE`.
- Done: `recording_voice.rs`, a voice of `SynthEngine` (`set_recording`,
  `set_recording_gain`; `Command::Recording`/`RecordingGain`, a replaced clip retired as
  `Retired::Clip`). It needs no clock of its own: each block it reads the scheduler's piece
  time (`Scheduler::piece_micros`, which is the recording's time once the sequence is
  synchronized, so seeks, loops and holds follow without a separate seek), jumps with a 5 ms
  fade when more than 40 ms off, and fades out on pause/stop. Mixed after the tracks, before
  meter and limiter, held back by the plugins' latency like the click. Practice speed: two
  grains, 30 ms hops, triangular crossfade, new grain lined up within 10 ms (WSOLA; without
  it a sine came out 13 Hz sharp at 50 %). At speed 1 sample for sample, no search.
  Tests: `recording_voice_tests.rs`, `tests/test_recording.rs`. The maintainer listened at
  75 % (2026-12-02): sounds fine.
- Done (app, native): File › Link a Recording… / Unlink the Recording (one undo step each,
  `SetSongMedia`); `app/media_recording.rs` decodes the linked file on a worker
  (`tasks/recording.rs`), cancels a decode no longer wanted and drops a stale result by path,
  and hands the clip and its level (volume, mute) to playback, re-sent when the synthesizer
  restarts. With MIDI output a linked recording is reported as not heard.

### 3. File loading and sync editor

- Done in step 2: picked/decoded events (stale loads are dropped by path, which is all that
  matters: one recording per open song is decoded at a time).
- Done, awaiting the maintainer's look (`tests/snapshots/media_strip.png`):
  `app/media_strip.rs`, a band above the song grid while a recording is linked. Controls:
  Play along, mute, volume, Sync Automatically, Clear Sync Points, zoom (−, Fit, +), time. The
  waveform shows the score's bars where they play now (the strip builds its own synchronized
  sequence per revision), the points as flags, and the playhead. Drag a flag (one undo step,
  kept between its neighbours); click to seek (stopped: the cursor); right-click to pin the
  cursor's bar there (its nearest pass) or remove a point; a new point drops those it would
  put out of order (`place_point`). The maintainer found placing by hand too hard (tap-along
  removed): `gscore_audio::align_recording` syncs by itself after a recording is decoded
  while the song has no points (chroma + onset DTW, coarse then banded, then each bar lined
  up with the recording's onsets; bars without a note start left out). Synthetic tests:
  within 5 ms; untested on real band recordings yet.
- Done 2026-12-03: the grid's Master row draws each bar's first pass of the recording in
  its column with the sync points and the position; repeat signs and endings moved to the
  measure ruler. The strip keeps its own axis (the recording's time). The count-in is also
  off while a recording plays along without points.
- Done 2026-12-03: the automatic sync on real band mixes. Landmarks (band entries, breaks)
  are paired first; bars placed by hand are kept and correct only their neighbourhood;
  Steady tempo for recordings made to a click. Both reference songs match their references.
  `gscore-cli sync` (`--pin BAR=SECONDS`, `--steady`) checks the same without the app.
- Done 2026-12-03 (`app/media_marks.rs`), after alphaTab's editor: every played bar's start
  is a marker (each pass its own). A click chooses one and gives the strip the keyboard until
  a press elsewhere or Escape. ← / → step through markers, Shift through sync points. Alt +
  ← / → move the chosen one 10 ms (Shift: 100 ms; a row of moves is one undo step). Enter or
  a double-click toggles a sync point, Delete removes one. Not taken over from alphaTab:
  dragging a bar that is no sync point (only sync points drag).
- `gscore_play::resolve_point` is the tick resolution `MediaSync::new` uses.
- Poll media before loop/end handling and `follow_playback`. Linked position/display position
  use `MediaSync::tick_at(media_clock)`. Keep user seek (score + media) separate from sparse
  score-only drift correction; seeking silences notes, so never correct every frame.
- Browser picked files cannot be reopened by path. Decide whether to ask for the file again or
  add a separately bounded IndexedDB media store; do not put recording bytes in SongState or
  the existing small recent-song store.

### 4. GP8 sync points, browser local media and YouTube

- GP8: done 2026-12-03 (`app/media_gp8.rs`, `docs/play-along.md`): a file's own backing
  track opens linked with its sync points; Save writes ours back as GP8 sync points, and
  embeds a separately linked recording as a new backing track (maintainer decision
  2026-12-03; `gscore-gp` `set_backing_track`, element layout from alphaTab's GP8 files).
  Still unchecked against Guitar Pro 8 itself: the file keeps the GP7 version header.
- The browser build has no strip: `app/media_strip_web.rs` stands in (no master wave, no
  clicked place), so the web build compiles.

- Implement local media with `HTMLAudioElement` (`playbackRate`, `preservesPitch`) beside the
  existing AudioWorklet. Reuse `globalThis.guitarscoreAudio` where useful. Poll roughly every
  50 ms, drive cursor through the inverse map, and only correct score drift beyond a deadband.
- Add the bridge to `web/`, `xtask/src/web.rs`, and `web/sw.js`; revoke object URLs and handle
  `play()` promise rejection visibly. Run `cargo xtask web --smoke`.
- YouTube: official IFrame API only, visible player beside (never under) egui controls, pause
  when hidden, handle unavailable rates/errors/deferred initial seek. No waveform or caching.
  Desktop gets an actionable browser-build route, not a new `wry` dependency.

## Verification still required

- Final gate: `cargo xtask ci` green (including workspace tests, clippy,
  layers and wasm) and `cargo xtask corpus` green: 6 GP7 files re-saved, 0 new losses and
  0 known outstanding losses.
- Run `cargo test -p gscore-edit --test panic_hunt` after changing commands and
  `cargo xtask layers` after touching core crates. Browser integration requires the web smoke
  test. UI changes need offscreen snapshots inspected visually.
- `cargo xtask corpus` is required because `gscore-gp`/`gscore-model` changed. Real GP8 files
  with 48/96 kHz recordings, repeats, negative padding and disabled backing tracks are still
  needed to validate the researched GP8 behavior against Guitar Pro itself.
- Full acceptance remains: open a band recording, place a few markers, keep cursor **and notes**
  aligned from start to end at 75%, test pause/seek/loop/speed trainer/tab switch/missing or
  corrupt media, then test the visible media-only YouTube path in a real browser.

## Useful references collected during research

- alphaTab behavior (study behavior only; MPL-2.0, copy no code):
  <https://alphatab.net/docs/guides/audio-video-sync>,
  <https://alphatab.net/docs/guides/media-sync-editor>,
  <https://alphatab.net/docs/features/play-sync/sync-points-at-runtime>.
- Guitar Pro 8 backing-track guide:
  <https://www.guitar-pro.com/docs/gp8/audio/backing-track>.
- YouTube IFrame API and policies:
  <https://developers.google.com/youtube/iframe_api_reference>,
  <https://developers.google.com/youtube/terms/required-minimum-functionality>,
  <https://developers.google.com/youtube/terms/developer-policies-guide>.
