# M18: Playback

**Status:** everything is built (2026-12-23); the maintainer has not tried the last two items
yet. The planned items were done 2026-11-06.

## What is missing

- [x] Audio export (every format, and stems) shows its progress and can be cancelled
      (2026-12-23).
- [x] Notes held at a pause are struck again on resume (2026-12-23).
- [ ] The maintainer's look at the export's progress, and listening to a pause and resume.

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
