# Handoff: share a song by link, video sync follow-ups (M27, 2026-12-04)

Branch `m27-browser-recording`. Everything below is committed; nothing is pushed.

## Done on this branch (last session)

- Browser: File › Link a YouTube Video…, floating Video window, the score follows the
  video's clock (`app/media_video.rs`, `web/youtube.js`). Waits for the video (ads,
  buffering) are logged in the browser console ("GuitarScore: the score waits …").
- The score now starts with the video: on Play, a loop or a click while playing, the video
  is sent to the score's place and the score waits until it plays from there (8a1c3217).
  Checked headless: start exact, score and video within ~30 ms afterwards.
- Strip: while playing, the view follows the playhead only while it is on screen; scrolled
  away by hand it stays (3929a799). Fixes "cannot scroll right while playing".
- New builds in the browser are offered in the notifications (Reload).
- Web build without warnings.

Not run yet: `cargo xtask ci`, the Windows/macOS cross clippy. Run both before merging.

## Decision (owner, 2026-12-04)

A real recording is never embedded into a GP file or shipped in a link (legal reasons).
The embedding on save of b9e21c43 was removed on owner's word (2026-12-04): a linked
recording is saved as its link only; a GP8 file's own backing track is still read.

## Status 2026-12-04: share link way 1 built

`gscore-io::share_bytes`/`import_shared_bytes` (GPIF sharing pass, Brotli, version byte,
2 MB fragment / 64 MB XML caps), `Song::write_gpif`/`read_gpif_xml`, the browser's
File › Share Link… and `#s=` startup path, and round-trip tests for every test song are in.
The six test songs make 2.3–5.7 K links. `cargo xtask ci`, corpus and the web smoke test
pass on Linux; Windows/macOS cross clippy is still to run. Open: a manual-copy fallback when
the Clipboard API is refused, a real band file through a messenger, and the owner requests
below.

## Next: share link (way 1, the song inside the link)

Goal: Share Link… in the browser puts the open tab (score, YouTube link, sync points; no
audio) into the URL fragment, `…/#s=<base64url>`. The fragment never reaches the server.
Opening such a link opens the song as a new unsaved tab.

Measured on 32 songs (band files and test files), our `.gp` save output:

| step | 21-track song (123 bars) | small test songs |
|---|---|---|
| our score.gpif | 5.1 MB | 10–40 KB |
| xz of it | 82 KB | 2–4 KB |
| Guitar Pro's own gpif, xz | 36 KB | – |
| our gpif with shared Notes/Beats/Voices/Bars/Rhythms, xz | 20 KB | 2–3 KB |

With sharing, the band songs come to 4–22 KB, i.e. links of about 5,500–30,000
characters (base64url); single-track test songs 3,000–4,500. Plain xz alone gives up to
230,000 characters, so the sharing step is the important one.

Why our gpif is so big: our writer gives every beat its own `<Rhythm>` and writes every
note, beat, voice and bar out even when identical. Guitar Pro refers to identical ones by
id (a repeated riff is stored once); our reader already reads such files.

Plan:
1. `gscore-io` (or `gscore-session`): `share_bytes(song) -> Vec<u8>`: save as `.gp`
   (`save_bytes`), take `Content/score.gpif`, minify (no whitespace between tags), share
   identical elements bottom-up (Rhythms → Notes → Beats → Voices → Bars, remapping the
   id lists in `<Notes>`, `<Beats>`, `<Voices>`, `<Bars>` and `<Rhythm ref>`), then
   compress. The prototype is `docs/experiments/gpif_share.py` (Python, ElementTree).
   Our app state lives in the gpif too (score notes), so it travels along; check the
   media state (YouTube id, points) survives.
2. Compression: LZMA2 raw (`lc=4, lp=0, pb=0`, preset 9e) was best; zstd 22 about 30 %
   bigger. Pure-Rust options that build for wasm: `lzma-rs` (decoder fine; its encoder
   is weak, so check ratio) or `xz2` (C, harder on wasm32-unknown-unknown). `brotli`
   (pure Rust, quality 11, window 24) is the likely pick: measure it against xz first.
   Prefix a format byte (version) so the format can change.
3. Reading: decompress, wrap the gpif in a `.gp` zip (or import gpif bytes directly),
   `import_guitar_pro_from_bytes`, open as an unsaved tab named after the song title.
   The roundtrip test: every test song → link → song equals (`differences` empty).
4. UI: File › Share Link… copies the link and says how long it is. Over ~32,000 characters
   it warns that some messengers cut long links. The browser version must be at a public
   address for the link to work (the link uses the page's own address).
5. Size limits on reading: refuse a fragment over 2 MB and a decompressed size over 64 MB.

## Owner requests (built 2026-12-04, awaiting the owner's test)

- **Desktop video: dropped (2026-12-05, owner's decision).** Two tries, both removed:
  `gscore-video` (the system's WebKitGTK; the owner wants nothing for users to install)
  and `gscore-web`, a bundled Chromium (CEF) drawn off screen in the Video window. The
  owner found the CEF one too clunky next to Songsterr, and measuring showed why:
  - CEF's distributable builds have no H.264/AAC (patent-licensed): YouTube serves many
    videos in HD only as H.264, so they played in 360p (a VP9/AV1 video reached 2160p).
  - Off-screen drawing ran without the GPU (WebGL off): software decode, a frame copied
    and converted per paint, 20–27 frames a second; 1080p cost ~70 % of a core.
  - The page cannot pick a quality (`setPlaybackQuality` is a no-op); Auto follows the
    player's pixel size (480x270: 480p, 1280x720: 720p, 1920x1080: 1080p).
  The videos stay in the browser version (its own player: HD and fluid). The desktop has
  no YouTube menu items; opening a song drops its video link and that link's sync points
  quietly (`files::without_video`), so a song saved on the desktop loses a link made in
  the browser. The shared follow and sync code stays compiled on the desktop (with a
  player that does nothing), so its tests run there. macOS stays `GuitarScore.app`
  (`cargo xtask mac-app`), without the Chromium framework and helpers.
- **Video sync by hand (browser):** a strip click where no sync points say the bar puts
  the white line and the video there and keeps the score; Left/Right step a frame (Shift: a
  second); Play plays from it, Pause keeps it where the video stopped; a right-click on
  the line pins the cursor's bar there. Stop or a click between sync points ends it.
- **Live video crop (c599f47e):** a link with `t=` / `start=` pins bar 1 there when the
  song has no points; a song shorter than 60 % of its media is shown alone on the strip
  (10 s margin), with a "Show the whole video" toggle.
- **T key (c599f47e):** with the strip's keyboard, T pins the bar starting nearest to now
  at the time heard (tap on downbeats). Shift + T stays the score's.
- **File menu (7a42846e):** Import above Export, Share Link under Export (a window with
  the link and Copy; File › Import › Share Link… opens one), File › Play Along (recording;
  video in the browser; unlink), Close Tab above Quit.
- **No waveform for YouTube:** not possible from an embedded player (cross-origin; the
  YouTube API terms forbid analysing the audio). Sync by ear (T helps).
- **Ad test:** the owner still has to run it (A: no blocker, B: Premium, C: uBlock).

Still open from the link list: a real band file through a messenger.

## Update (review of the share link, 2026-12-04)

- Built (476f100e): File › Share Link (browser), `#s=` fragment, Brotli, version byte.
- Fixed in review (56a262a5): the link carried the bare song, so the video link, its sync
  points, tones, mixer and views were lost. It now writes the state block as Save does,
  with the media kept only for a YouTube video (no local recording paths). The fragment is
  taken out of the address once read.
- Save now shares identical rhythms, notes and beats too (2b9db920), as Guitar Pro's own
  files do; voices and bars only in links. Band songs: 0.86 MB in all (was 3.76 MB;
  Guitar Pro's own files 2.38 MB, which also hold derived note properties we leave out).
- Owner's check: the shared file with dense ids opens in Guitar Pro 7; turning Save
  sharing on again is described in `docs/milestones/m27-handoff-old-format-saves.md`. Still open:
  `cargo xtask ci` and the cross clippy before merging.
