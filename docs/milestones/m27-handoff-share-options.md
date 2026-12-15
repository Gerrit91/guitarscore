# Handoff: Share Link options (draft, 2026-12-11)

**Landed:** the draft went into `main` as `54d5ddf3` and was built on since; this file is
the record of the draft.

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
- *Done 2026-12-11 (maintainer asked):* "Include Guitar Pro's sound data" (on by default)
  leaves out each track's RSE sound, channel strip, Guitar Pro playback settings,
  articulation table and RSE sound changes (`Song::without_guitar_pro_sound`); the writer
  then gives each track Guitar Pro's sound for its program and drum notes are written from
  their MIDI note. Measured on six band songs: only 1-2 % shorter (the 13-19 % above was
  not reproduced); the test songs 1-5 %. Almost all of a link is the music: a band song's
  GPIF is ~760 KB after sharing identical elements, ~19 KB after brotli. Much shorter links
  would need a more compact format than GPIF (a maintainer decision). Still open: a GP7
  check of a song saved from such a link.
- *Done 2026-12-11:* the tracks are a table of rows with a checkbox each (the tone presets'
  table), the messenger marks are painted (the font has no tick or cross), the link sits
  in a dark box with a copy icon, its size reads in KB with the characters beside it, the
  window is 600 pt wide. Snapshot `share_link`, UI test `test_share.rs`.
- **No PDF/audio/file fallbacks** in the window; the old text "send the song as a file" is
  still there, as a hint for > 32 000 characters.
- **The messenger limits are the messages' character limits as of 2026** and are not
  verified per client; clients also wrap/truncate below them, which the tooltips say for
  email only. Worth a small "about these limits" note and a link in the UI.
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

## Spike: a binary share format (2026-12-11, branch `share-format-spike`, not to merge)

The maintainer could fit no band song into a Telegram message (4 096 characters, about
3 KB of payload). Measured on four band songs and the test songs, link characters after
brotli and base64:

| Encoding | Band songs (10-21 tracks) | One track |
|---|---|---|
| Today (GPIF XML, shared elements) | 25 000-34 000 | 5 200-9 000 |
| GP5 binary | 7 600-11 000 | 1 100-2 700 |
| serde dump of `gscore_gp::Song` (CBOR, MessagePack, postcard) | 29 000-82 000 | 10 700-21 000 |

- A serde dump of the model is *larger* than today: the model keeps every field of every
  beat and note (1.7 MB raw for a band song). Size comes from a designed format (presence
  flags, defaults left out, varints), as GP5's.
- GP5 itself cannot be the format: it loses legato, harmonics, vibrato, arpeggios,
  fermatas, dynamics, tempo changes, instrument names and more on the test songs, and our
  GP5 export currently fails on all four band songs (it writes 1/256 and 1/16384 note
  values its own reader refuses) and refuses `advanced_ornaments.gp` (trill duration 4).
- A designed format of our own should reach about GP5's size: one track then fits Telegram,
  Discord and SMS; a whole band song stays above Telegram but well within email and
  WhatsApp.

## Share format 2 (2026-12-11, branch `share-format-v2`)

Links are now format 2; format 1 links still open (`testdata/share/*.v1` guard that).

- `gscore-io/src/share_columns.rs`: a serde codec of our own. Every field of every type
  is a column (`Note.fret`, `Beat.notes#` for lengths, `…?` for presence,
  `Enum::Variant` for payloads); integers are varints, a column of only zeros is left out
  and reads back as zeros (so a field added later reads old links as its default), and a
  counting column is written as differences when that compresses smaller. Which columns
  are present is a bitmap over the append-only name table in `share_keys.rs`;
  `every_test_songs_stream_has_a_number` lists names to append after a model change.
- The body is Brotli-compressed against a fixed dictionary,
  `gscore-io/src/share_dictionary.bin` (171 KB, built once from repository files only:
  the encoded `multi_staff.gp`, the test songs' Guitar Pro sound data, the writer's drum
  kit set, GP7's page templates). It is the biggest single gain: GP7's 43 KB drum kit
  articulation list and the RSE sound data cost a few dozen bytes instead of 2-3 KB.
  `the_share_dictionary_never_changes` pins its bytes: **a new dictionary is a new
  format**. It adds 171 KB to the binaries and the web bundle.
- `gscore_gp::Song::for_sharing` leaves out what a GP7 save computes again (kept written
  pitches and articulations when the writer works out the same, rest dynamics equal to
  the running one, instrument sets equal to the default, automatic stem directions, lyrics
  of a track not in the song). `a_song_for_sharing_saves_the_same_file` checks the GPIF is
  identical apart from stems; it held on all band songs too.
- Reading decodes the model, writes it as GPIF and reads that back with the GPIF reader,
  so a link holds only what a file can; the decoded value count is capped (8 Mi; a
  25 000-note band song reads 2.3 Mi).
- A model change that renames or moves a field breaks format 2 links already sent:
  `a_format_2_link_from_the_first_build_still_opens` (`testdata/share/*.v2`) fails then.
  Add fields freely; rename with `#[serde(rename = "old")]`.

Measured on 26 band songs (238 tracks), link characters:

| | Format 1 | Format 2 |
|---|---|---|
| One track | 3 100-9 000 | all ≤ 3 356 (≤ 3 212 without GP sound data) |
| Whole song | 5 200-34 000 | 916-13 704 (788-12 048 without GP sound data) |

Every single band track fits a Telegram message (4 096 characters) with room for the URL.

Found on the way, not fixed: deleting a track does not move `Lyrics::track_choice`, so
the lyrics end up on another track or are lost on save (format 1 and 2 alike, and a GP7
save after deleting a track in the editor).
