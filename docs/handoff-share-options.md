# Handoff: Share Link options (draft, 2026-12-11)

Branch `share-link-options`, worktree only. Not committed, not pushed, `cargo xtask ci` not
run. This is a working draft of the maintainer's idea: share the tab for mobile, with the
embedded YouTube video as the sound, leaving tracks (above all drums) out, and see at a
glance which messengers the link fits.

## What the draft does

File › Export › Share Link… no longer makes the link at once. It opens a window with:

- **Tracks (n of m)**: a checkbox per track (drum kits marked), and the quick choices
  `All`, `No drums`, `Shown track`. At least one track must stay.
- **Include the video and its sync points** (only when the song has a YouTube video).
- **Include the sound settings (tones, effects, mixer)** (on by default). Turning it off
  drops `TrackState.sound` entirely, which also drops the plugin state blob, the
  impulse-response paths and the per-track transposition (playback only, kept in the same
  block) — the trap measured 2026-12-11: each KB of plugin state is about 1.3 KB of link.
- The link itself, its character count, and one small ✓/✗ per messenger (Instagram 1 000,
  SMS 1 600, Discord 2 000, Slack 4 000, Telegram 4 096, email 32 000 with a wrapping
  caveat, WhatsApp 65 536), with the limit in the tooltip.
- **Copy** (disabled until a link exists) and **Close**.

Toggles rebuild the link in the background (native): the window shows "Making the link…"
and stays usable. Builds are serialised: changing options while one runs marks it dirty and
the newest options are built when the running one reports; older results are dropped by a
generation counter. In the browser there are no threads, so a build runs in the frame (as
the old one-click link did) and the page holds while it compresses.

## How it works (files to read first)

1. `crates/gscore-app/src/app/share_song.rs` (new, the heart):
   - `ShareOptions { tracks: Vec<bool>, video, sound }`, `ShareTrack { name, drums }`,
     `tracks_of(song)`.
   - `reduce(song, state, options)` deletes the unchecked tracks with the model's own
     `Song::delete_track` (from the end), remaps `TrackState.track` and every
     `ViewTrackState.track` to the new indices (identities stay valid), drops views that
     end up empty, applies `media::shareable` only when the video is wanted, and nulls the
     sound settings and mixer buses when they are not. The caller's song is never changed.
   - Tests cover remapping (the kept tracks keep *their* settings, not a shifted
     neighbour's), the video/sound switches, the one-track minimum, the drum flag, and a
     full `share_bytes`/`import_shared_bytes` round trip of a reduced song.
2. `crates/gscore-app/src/app/files.rs`:
   - `share_link_active` collects the tracks, the video flag and the shown track, opens the
     window, and calls `start_share_build`.
   - `song_to_share(tab, options)` now returns `Result<Song, String>`: GP8 sync points only
     when the video is included, then `share_song::reduce`, then the state block.
   - `start_share_build` / `share_options_changed` / `share_link_built` /
     `share_link_problem` implement the serialised, generation-checked build; `share_url`
     is the browser page's address or `PUBLIC_SITE`.
   - `handle_events` handles `Event::Shared { generation, result }`.
3. `crates/gscore-app/src/tasks.rs`: `Event::Shared` and `Tasks::share(song, generation,
   ctx)`, which uses the existing `spawn` (a thread on native, this frame in the browser;
   panics become `Event::Failed`).
4. `crates/gscore-app/src/app/share_dialog.rs`: `ShareDialog::Make(ShareMake)`, the window
   body (`make_body`) and the link field. `ShareDialog::Open` (paste a link) is unchanged, as
   are `link_payload`, `shared_name` and their tests.
5. `crates/gscore-app/src/app/share_targets.rs` (new): the messenger table (name, character
   limit, what the limit is, note), `fits`, `thousands` and the ✓/✗ marks, with tests for
   the order of the limits, the boundary and the grouping.
6. `crates/gscore-app/src/app/mod.rs`: `mod share_song; mod share_targets;`.

`ShareOptions` lives in the app, not `gscore-io`: it is a choice about the document (which
tracks, our own state), not about the wire format. The payload format is unchanged.

## What is deliberately not done (decisions for the maintainer)

- *Done 2026-12-11 (review):* an edit to the song while the window is open (typing, undo,
  a track added) builds the link again (the editor's revision); when the track list itself
  changed, the checkboxes are read again and every track is chosen, with a note, instead
  of pointing at other tracks.
- *Decided 2026-12-11 (maintainer):* a link never carries plugin instruments, Plugin
  blocks, impulse-response file paths or MIDI port names, sound settings on or off
  (`share_song::strip_local_sound`): they are paths and data of this computer, would show
  the sender's folders, and no recipient can load them. A Cab or Room block then plays its
  built-in response; a plugin- or MIDI-device-played track plays the General MIDI sound.
  With the sound settings off, the per-track transposition still travels (it is pitch, not
  tone). The sound checkbox stays on by default.
- **GP's own per-track sound data** (`RSE`, `Sounds`, `InstrumentSet`, `MidiConnection`,
  `PlaybackState`, `AudioEngineState`) still travels. Trimming it measured 13–19 % smaller
  links on guitar songs and 46 % on a GP file with a drum kit. It is a writer/share
  projection, so it needs a loss verdict and a save-from-a-link check (the writer already
  synthesizes default articulation tables when one is missing).
- **No PDF/audio/file fallbacks** in the window; the old text "send the song as a file" is
  still there, as a hint for > 32 000 characters.
- **The messenger limits are the messages' character limits as of 2026** and are not
  verified per client; clients also wrap/truncate below them, which the tooltips say for
  email only. Worth a small "about these limits" note and a link in the UI.
- **No snapshots or UI tests** for the window yet, and the window's layout at a narrow
  width is unchecked (fixed 488 pt content).
- **The browser build has not been run end to end.** The window compiles for wasm
  (`cargo check --target wasm32-unknown-unknown --no-default-features --features web`
  passes) and uses the same `tasks::spawn` path, but the web smoke test and
  `cargo xtask web` are open, and a compression still holds the page while it runs.

## Try it

```
cargo run -p gscore-app --bin guitarscore     # or: cargo xtask gui
```

Open a band file with a YouTube link, File › Export › Share Link…, untick drums and watch
the character count and the messenger marks. On the browser build the same menu item is in
File › Export; `cargo xtask web --smoke` is the quickest way to check it opens.

## Known checks that still have to pass

- `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test --workspace --no-fail-fast`, `cargo xtask layers` (wasm check for
  `gscore-app`)
- `cargo xtask web --smoke` if the browser menu is touched (it is, only in the same code)
- The standard `cargo xtask corpus` is unaffected (no writer/reader change), but the share
  round trip of one real band file by hand is the important check.
