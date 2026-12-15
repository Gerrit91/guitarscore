# M18: Playback

**Status:** about 95 %. The planned items were done 2026-11-06; small gaps remain.

## What is missing

Estimate 2026-12-15, rough, from `AGENTS.md`, `docs/gaps.md`, `docs/devlog.md` and the git history; the maintainer corrects it.

- [ ] WAV export shows no progress and cannot be cancelled (`docs/gaps.md` item 3).
- [ ] Pause and resume do not re-trigger notes that were sounding (`docs/gaps.md` item 4).

## Original text

As it stood in `AGENTS.md` section 9 until 2026-12-15:

- **M18 (playback):** a speed slider, export to audio (WAV), fermatas and
  D.C./D.S./coda in playback; previous/next bar during a count-in should count in again
  instead of stopping. *Done 2026-11-06:* speed 50-120 % and a speed trainer, WAV export
  (desktop and `gscore-cli wav`), fermatas, D.C./D.S./coda/fine, count-in navigation.
- Pulled forward from M18-M20 and done: play from a selection and loop it, count-in (1-4
  bars, also before each loop pass) and metronome with its own click, every technique
  played (vibrato, let ring, palm mute, grace notes, trills, whammy, swing, strokes),
  export to MIDI and GP7/GP6/GP5/GP4/GP3, the browser build, release packages (Linux
  tarball and AppImage, Windows, macOS) with a bundled SoundFont.

## Related

- `docs/devlog.md`: "2026-11-03 — M18 playback (first slice)", "2026-11-06 — M18 finished"
