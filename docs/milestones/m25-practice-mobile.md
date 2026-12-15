# M25: Practice on phones and tablets

**Status:** about 90 % (2026-12-16, the maintainer's answers). The "done when" is met:
on the iPhone the maintainer opens a song, loops a passage at a lower speed and plays along
without zooming or mouse menus. Two checks are left.

## What is missing

- [ ] Touch gestures and the practice view at phone and tablet sizes in the browser smoke
      test (snapshots), so regressions are caught automatically.
- [ ] Real-device checks on Android Chrome and an iPad (needs someone with those devices).

## Settled 2026-12-16 (maintainer)

- [x] The "done when" on the iPhone: works.
- [x] The practice drawer's Sections page and Return on Stop tile (`f1cd8b21`): looked at,
      fine.
- [x] The tuner's reference tone on a real phone: works on the iPhone.

## Original text

As it stood in `AGENTS.md` section 9 until 2026-12-15:

- **M25: Practice on phones and tablets** (maintainer, 2026-11-20: people may practise away
  from home with a tablet or phone; written down, not scheduled). In the browser build
  (GitHub Pages), no native mobile app. A practice view, not mobile editing: editing
  stays keyboard-first, and egui's touch keyboard on the web (iOS above all) is too
  unreliable to build on.
  - Step 1, find out what breaks: the current site at phone and tablet sizes (headless
    Chromium's device emulation, screenshots in the smoke test) and on real devices
    (iOS Safari, Android Chrome): touch scrolling and pinch zoom in egui, audio starting
    after the first tap (AudioWorklet on iOS), memory while the SoundFont is decoded
    (about 100 MB at the peak), the file picker (cloud storage), installing to the home
    screen.
  - Step 2, the practice view, chosen by screen width (and by hand): a compact toolbar
    with only play/pause, the loop, the speed and speed trainer, the count-in and the
    metronome; no side panels or edit palette; the score fitted to the width and moved
    by swiping; a tap on a bar starts there, a second tap makes a loop; touch targets of
    at least 44 px. Tablets in landscape, with a keyboard, may keep the full interface
    with the interface zoom.
  - Step 3, practice helpers: the screen kept awake while playing (Screen Wake Lock
    API), recent songs kept in browser storage so a song opens again without the file
    picker, working offline once installed (the service worker already caches the app
    and the SoundFont).
  - Tests: the practice view laid out at phone and tablet sizes (snapshots), touch
    gestures driven in the browser smoke test, playback started by a tap.
  - **Done when:** the maintainer can open a song on a phone, loop a passage at a lower speed
    and play along, without zooming the page by hand or opening a menu meant for a mouse.
  - *Steps 2 and 3 implemented 2026-11-21* (branch `m25-practice-view`, `docs/devlog.md`):
    checked in headless Chromium only; real devices, touch tests and snapshots still open.

## Related

- `docs/web.md`
- `docs/devlog.md`: "2026-11-21 — M25 steps 2 and 3", "2026-11-28 — Practice view fills a phone", "2026-12-10 — Practice view polish"
