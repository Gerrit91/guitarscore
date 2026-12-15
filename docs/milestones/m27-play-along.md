# M27: Play along with a recording or a video

**Status:** about 98 % (2026-12-16, the maintainer's answers). The "done when" is met: a
band song with its recording stays in sync from start to end, also at 75 % speed.
Recordings, automatic sync, the sync strip, GP8 backing tracks, YouTube in the browser,
desktop video on Linux (GTK 4 + WebKitGTK) and Windows (WebView2), share links with their
options, and the audio and video grid rows are built and merged. One point is open.

## What is missing

- [ ] A dialog moved even slightly over the video turns the video black at once (Linux,
      GTK host; maintainer, 2026-12-16). That is the parking of round 2026-12-07 B6: the
      native web view would otherwise cover the dialog, so it is moved off the window
      while anything overlaps it. To decide with the maintainer: acceptable, or show the
      last frame as a still in its place while parked.

## Settled 2026-12-16 (maintainer)

- [x] The "done when", also at 75 % speed: works.
- [x] Desktop video on Windows (WebView2): works.
- [x] Shift-click selection in the GTK window (round 2026-12-07, B3): works.
- [x] Share Link options: in `main` since `54d5ddf3` and built on (track table, messenger
      marks, each video can be left out); the draft's worktree is left over.
- [x] Desktop video on macOS: no Mac available; in the backlog's Mac checks.

## Original text

As it stood in `AGENTS.md` section 9 until 2026-12-15:

- **M27: Play along with a recording or a video** (maintainer, 2026-11-29; written down, not
  scheduled). Align the tab's playback to an audio file or a YouTube video, as alphaTab
  does (github.com/CoderLine/alphaTab, MPL-2.0, TypeScript: study its behaviour and
  docs, copy no code). Its model: sync points pin bars (or beats) to media times, the
  positions in between follow the notation's tempo; the app drives the media (play,
  pause, seek, rate, volume) and the media clock drives the cursor.
  - Step 1, the model: sync points (bar, beat, media time) kept with the song's
    GuitarScore state (not the GP file), a time map from them (piecewise between points,
    the written tempo inside each piece), and its inverse for seeking. Read Guitar Pro 8's
    backing-track sync data if a file has it (check the GPIF format first).
  - Step 2, a local audio file (desktop and web): decoded and played by our engine beside
    the tracks, at the practice speed (time-stretched or pitch-following, decide), the
    cursor following the time map; mute or solo the tab against it.
  - Step 3, a sync editor: a strip under the song grid with the waveform; drag a bar's
    marker to its place in the recording; tap along to place markers while it plays.
  - Step 4, YouTube: only through YouTube's IFrame player API (no downloading: its terms
    forbid it), so it needs a web view. The browser build can lay an iframe over the
    page; the desktop app would need a web view window (wry or similar, a new dependency
    to approve) or opening the browser build. Check YouTube's terms for an embedded
    player in a desktop app first.
  - *Headless groundwork 2026-12-02* (branch `m27-play-along`): `MediaSync`, GP8 sync-data
    exposure and undoable persisted media state; then typed `MediaState` and sync points
    (with repeat pass) retiming playback, no count-in while linked. No media playback, sync
    editor or browser integration yet. Maintainer decisions: no new decoder dependency (WAV/Ogg first), YouTube is
    media-only. Continuation and acceptance checks: `docs/milestones/m27-handoff.md`.
  - *Desktop steps 1-3 done 2026-12-03* (merged): recordings decoded with craft-audio and
    played at practice speed, automatic sync (approved by ear), the sync strip and the
    recording in the grid's Master row, markers chosen, moved and pinned with the keyboard
    or a double-click, a GP8 file's own backing track and sync points opened and saved, a
    linked recording embedded in the saved file (`docs/play-along.md`). Open: step 4 (browser, YouTube), `cargo xtask ci` and corpus.
  - **Done when:** the maintainer opens a band song with its recording, places a few markers,
    and the cursor and the tab's playback stay with the recording from start to end, also
    at 75 % speed.

## Related

- `docs/play-along.md` (model and behaviour)
- `docs/milestones/m27-handoff.md`
- `docs/milestones/m27-plan-gtk-video.md`, `docs/milestones/m27-handoff-gtk-video.md`
- `docs/milestones/m27-handoff-share-link.md`, `docs/milestones/m27-handoff-share-options.md`
- `docs/milestones/m27-handoff-old-format-saves.md` (GP7 saves Guitar Pro opens as its own, done on the M27 branch)
- `docs/milestones/round-2026-12-07.md` workstream A (sync markers, media grid rows, alternative videos)
