# M29: diff and merge tabs in version control

**Status:** about 95 %. Steps 1 (text diff), 2 (diff in the app) and 3 (three-way merge) are
built and in `main` since 2026-12-17 (`9115dd49`, branch `m29-step2`).

## What is missing

- [ ] The maintainer's look at the finished diff and merge views.
- [ ] Guitar Pro 7 shows the fermatas of a merged file on the right beats (a file with
      fermatas on beats 1 and 4).

The merge view's rounds of 2026-12-17 (conflicts start open, undo and redo, changes merged by
themselves, sound per block, playback of each side, lyrics on every track) are in
`m29-handoff-merge-review.md`; how it is used is in `docs/diff.md`. The rest of this file is
the plan it was built from.

## Why

People who share tabs in a repository edit the same song. Version control sees a Guitar
Pro file (a zip archive) as a binary blob: no readable diff, no merge. GuitarScore reads
every format into one model, so it can compare songs by their music and their sound.

## Decisions (maintainer, 2026-12-15)

- Repositories: Subversion (the `svn` command line, TortoiseSVN on Windows) and git.
  Files: GP7/8 (`.gp`). Other formats work because the format comes from the content,
  but they are not tested beyond one GP5 pair.
- Step 1, the text diff, comes first and is useful on its own.
- The diff writes notes out in words, with the changed bar as small ASCII tab before and
  after. Music and sound in detail; layout, score views and the linked recording or video
  one line each.
- Sound chains and tones count: Guitar Pro's sound fields and GuitarScore's own sound
  block, decoded, block by block with knobs.
- An added or removed track is one line (name, instrument, tone name).
- TortoiseSVN gets nothing until step 2 (a window).
- Merge (step 3) is beat by beat, with "take my bar" for a whole bar; a bar whose rhythm
  changed on one side is one conflict for that bar. Sound merges per track.
- The fallback line diff for files that are not songs uses `diffy` (MIT OR Apache-2.0).
- The sound block's types and decoder move out of `gscore-app` into a lower crate shared
  by the app and `gscore-cli`.

## What exists (facts this plan builds on)

- `crates/gscore-model/src/compare.rs`: `differences(before, after)` and
  `settings_differences`, used to check every save (read back and compare). They compare
  bar N with bar N and produce flat strings (`Difference { location, detail, ... }`).
  Keep them as they are: the save check depends on their exact behaviour. The diff is a
  new module beside them; shared helpers (`BeatContent`, `NoteContent`) may move to a
  common private module if both use them.
- `crates/gscore-io/src/format.rs`: the format is detected from the bytes, so the
  temporary files Subversion and git hand over (no `.gp` extension) open.
- `crates/gscore-layout/src/ascii_tab/mod.rs`: `render(song, only_track, width)` draws
  ASCII tab for `gscore-cli dump`; it has no bar range yet.
- GuitarScore's sound block: `crates/gscore-app/src/app/song_state/` (`mod.rs`: `SongState`,
  `TrackState`, `TrackSound`, `Buses`, `ViewState`, `TrackIdentity`; `codec.rs`: the
  `::GS1:` lines in the song's notes, deflated with `miniz_oxide`, `crc32fast`, base64 from
  `crates/gscore-app/src/base64.rs`). Its types reach into `chain_settings.rs` (`Tone`,
  `ChainSetting`, `BlockSetting`, `BlockChoice`, `PluginBlock`, `DrumPart`), `settings.rs`
  (`PresetTone`, `StringSound`, `ReverbBus`, `CompressorBus`, `ChorusBus`) and
  `playback.rs` (`MidiOutRoute`, `TrackDrumPart`), and use `gscore-play` (`StringKind`,
  `TrackEngine`) and `gscore-guitar`. Nine files outside `song_state/` use it.
- Guitar Pro's sound fields in the model: `Song::track_sound`, `sound_entries`,
  `sound_switches` (sound changes along the song), volume and pan via `settings_differences`.
- Layers (`xtask/src/layers.rs`): model 1; io, layout, play, guitar 2; edit, audio 3;
  session 4; cli and app 5. The CLI cannot use `gscore-app`.
- CLI subcommands are a clap enum in `crates/gscore-cli/src/lib.rs`; golden outputs in
  `crates/gscore-cli/tests/golden/`, checked by `tests/test_golden.rs`
  (`GSCORE_UPDATE_GOLDEN=1` rewrites; the maintainer reviews the change).
- Test songs: `testdata/basic/` only. Never the maintainer's band songs or other bands'
  songs (memory rules); song pairs for tests are made from test songs with the edit
  commands in the test itself.

## Interface contract (agree first, then work in parallel)

Task A0 writes these types with doc comments and `todo`-free empty implementations
(returning "no changes"), so the other tracks build against them from day one. Names
can change in A0; after A0 merges, change them only together with every track.

```rust
// A sketch: fields elided with `..`; A0 writes the real definitions.
// gscore-model, module `diff` (pub).
pub struct SongDiff {
    pub song: Vec<FieldChange>,           // title, artist, tempo, notes text (sound block lines removed), lyrics, ...
    pub bars: BarAlignment,               // how old bars map to new bars
    pub headers: Vec<HeaderChange>,       // per aligned bar: section, tempo change, signatures, repeat, feel, fermata, directions
    pub tracks: Vec<TrackDiff>,
    pub summaries: Vec<Summary>,          // one-liners: layout, score views, media, metadata
}
pub struct BarAlignment(pub Vec<BarPair>);
pub enum BarPair { Same { old: usize, new: usize }, Changed { old: usize, new: usize },
                   Inserted { new: usize }, Removed { old: usize } }
pub enum TrackDiff {
    Added { new: usize, name: String, instrument: String },
    Removed { old: usize, name: String, instrument: String },
    Matched { old: usize, new: usize, renamed: Option<(String, String)>,
              fields: Vec<FieldChange>,        // tuning, capo, strings, program, volume, pan, ...
              sound_changes: Vec<SoundSwitchChange>,
              bars: Vec<BarDiff> },
}
pub struct BarDiff { pub old: Option<usize>, pub new: Option<usize>, pub voices: Vec<VoiceDiff>,
                     pub rhythm_changed: bool }
pub struct VoiceDiff { pub voice: usize, pub beats: Vec<BeatChange> }
pub enum BeatChange { Added { at: BeatPos, .. }, Removed { at: BeatPos, .. },
                      Changed { at: BeatPos, beat: Vec<FieldChange>, notes: Vec<NoteChange> } }
pub struct BeatPos { pub index: usize, pub onset: Fraction } // onset within the bar
pub enum NoteChange { Added { string: u8, .. }, Removed { string: u8, .. },
                      Changed { string: u8, fields: Vec<FieldChange> } }
pub struct FieldChange { pub what: &'static str, pub before: String, pub after: String }
pub fn diff(before: &Song, after: &Song) -> SongDiff;

// new crate (task B1), module `diff`.
pub struct SoundDiff { pub tracks: Vec<TrackSoundDiff>, pub buses: Vec<FieldChange>,
                       pub master: Vec<BlockChange> }
pub fn sound_diff(before: &Song, after: &Song, tracks: &[TrackPairing]) -> SoundDiff;
```

The text renderer (track D) only reads these types. The app's diff view (step 2) and the
merge (step 3) use the same types, so they stay free of text.

## Parallel tracks

```
A0 contract ──┬── A (model diff engine) ──────────┐
              ├── B (sound block moves down) ─ B2 ┤
              ├── C (CLI front, fallback, git/svn)┼── D (text rendering) ── E (docs, checks) ── step 1 done
              └── D can start on hand-built diffs ┘
```

- A, B and C touch different crates and can run at once after A0. D starts as soon as
  A0 is merged, on hand-built `SongDiff` values; it switches to real ones when A lands.
- Branches: each track on its own branch off `m29-tab-diff` (`m29-a-engine`,
  `m29-b-sound-state`, `m29-c-cli`, `m29-d-text`); the coordinating agent merges them
  into `m29-tab-diff`. The maintainer merges `m29-tab-diff` into `main`. Agents never
  commit on `main`, never push. Check the branch right before each commit.
- Disk: a full build is about 9 GB. At most one extra worktree at a time, with its own
  target dir on the home disk, deleted when its branch is merged.
- Each task is done with: its tests, `cargo fmt`, `cargo clippy --workspace`,
  `cargo xtask layers`, the affected crates' tests. `cargo xtask ci` before the step is
  handed over (never claim CI green without it).

## Step 1: the text diff

### A0. The contract

- [x] `gscore-model/src/diff/mod.rs` with the types above, documented; `diff()` returns
      an empty `SongDiff`. Re-exported from `gscore-model`.
- [x] The sound diff types as a stub in the crate B1 creates (or, if B1 has not started,
      in a placeholder module the B track moves).
- [x] A test that `diff(song, song)` is empty for every file in `testdata/basic/`.

### A. Model diff engine (`gscore-model`, layer 1, no new dependency)

- [x] **A1 Bar alignment.** A fingerprint per bar: its header (signature, repeat,
      section, ...) and every track's measure content (hash of `BeatContent`s). Longest
      common subsequence over the two fingerprint lists (own code; O(n·m) is fine for
      the few hundred bars of a song, bounded at, say, 4000 bars each, beyond which bars
      pair by index). Unmatched runs between matched bars pair up as `Changed` while both
      sides have bars, the rest `Inserted`/`Removed`.
      Tests: 4 bars inserted in an intro → `Inserted` 5-8, every later bar `Same`;
      bars deleted; one bar changed; a bar moved (reads as removed + inserted);
      repeated identical bars (riffs) align to the nearest, not the first.
- [x] **A2 Track matching.** By name (as `TrackIdentity` does, GP3-5 short names
      included), then by position among the unmatched, then instrument; the rest are
      added or removed. A renamed track at the same position with mostly the same bars
      is `renamed`. Tests: added, removed, renamed, reordered tracks.
- [x] **A3 Bars, voices, beats, notes.** For each aligned bar pair of a matched track:
      beats keyed by onset within the bar (and voice); an LCS on beats when the rhythm
      differs, `rhythm_changed` set. Beat fields (duration, dots, tuplet, rest, text,
      chord, stroke, ...) and note fields (fret, tie, effects: bends, slides, palm mute,
      let ring, harmonics, vibrato, dead, ghost, accent, dynamic, ...), reusing what
      `compare.rs` compares. Readable `what` names ("palm mute", not `palm_mute`).
      Tests: one fret changed; effect added; a beat split in two; a note added to a
      chord; a second voice added.
- [x] **A4 Song-wide and headers.** Title and other info, tempo, notes text without the
      `::GS` lines, lyrics; per aligned bar: section, tempo change, key and time
      signature, repeat, alternate endings, directions, feel, fermata.
- [x] **A5 Guitar Pro sound fields.** Per matched track: program/instrument, volume,
      pan, tuning, capo, sound entries (the track's sounds) and sound switches along the
      song, by aligned bar ("bar 33: switches to Lead Drive").
- [x] **A6 One-line summaries.** Layout (line breaks, page setup, bars per line, multi-
      track systems), score views, linked media and its sync points (count moved, added,
      removed), file metadata Guitar Pro writes itself. Each as one `Summary`.
- [x] **A7 Robustness.** Property test: `diff(a, a)` is empty; `diff(a, b)` never panics
      on any pair from `testdata/basic/` (all pairings); a GP5 vs GP7 of the same song
      reports only format-caused differences. Bench: two 300-bar, 8-track songs diff
      in under 200 ms in release (`gscore-cli bench` or a test with a generous bound).

### B. The sound block moves down (pure refactor first, then its diff)

- [x] **B1 Choose and create the crate.** Read what `SongState` and its types pull in.
      Most likely a new crate `gscore-sound-state` at layer 3 (it needs `gscore-model`,
      `gscore-play`, `gscore-guitar`, `serde`, `serde_json`, `miniz_oxide`,
      `crc32fast`; all already in the workspace). `gscore-session` (layer 4) is the
      alternative if the types fit there without pulling in more. Register it in
      `xtask/src/layers.rs`; check the wasm build (`cargo xtask layers` checks it).
- [x] **B2 Move the serialized types and the codec,** not the app logic around them:
      `SongState`, `TrackState`, `TrackSound`, `Buses`, `ViewState`, `TrackIdentity`,
      `DrumPartSound`, `SoundEngine`, the codec and base64, and the serialized parts of
      `Tone`, `ChainSetting`, `BlockSetting`, `BlockChoice`, `PluginBlock`, `PresetTone`,
      `StringSound`, the buses, `MidiOutRoute`, `TrackDrumPart`. Where an app type mixes
      stored fields with app behaviour, move the stored struct and keep the behaviour in
      the app (an extension trait or free functions). The JSON must stay byte for byte
      the same: existing files and share links read as before.
      Tests: every existing `song_state` and `chain_settings` test passes unchanged in
      its new place; a golden test of the encoded block for a fixed state (written before
      the move, kept after); share-link round trip tests pass.
- [x] **B3 Decode for the diff.** `SongState::of_song(&Song)` (read-only, no app
      settings needed); a block that does not read is reported as "GuitarScore sound
      settings unreadable", never a failure of the diff.
- [x] **B4 Sound diff.** Per paired track: engine, MIDI-out route, plugin instrument
      (name; its settings blob only "changed"), tone name, string model, chain block by
      block by slot ("slot 3: delay added", "amp: gain 4.5 → 6.0"), output level, drum
      parts, compressor send, playback transpose. Song: buses (reverb, compressor,
      chorus) and the master chain. Knob names as the Sound chain window labels them
      (take them from the same place the window does, not retyped).
      Tests: one knob changed; a block added, removed, swapped; engine switched; plugin
      state changed (opaque); buses changed; no block on either side → nothing.

### C. CLI front (`gscore-cli`)

- [x] **C1 `diff` subcommand and argument forms.** `gscore-cli diff OLD NEW`, plus:
      - Subversion's `diff-cmd` form: `-u`, `-L <label>` twice (and other GNU diff flags
        `svn` may pass, such as `-x` options from `--extensions`, accepted and ignored),
        then the two files. Labels shown in the header.
      - git's external diff form: seven arguments `path old-file old-hex old-mode
        new-file new-hex new-mode` (detected by count and the hex/mode shapes), and the
        one-argument form git uses for an unmerged path. `/dev/null` (and git's empty
        blob) as an added or removed file.
      Exit codes: 0 equal, 1 different, 2 error, as GNU `diff`. Note: git treats a
      non-zero exit of an external diff as an error unless `diff.<driver>.trustExitCode`
      is set; document it, and default to exit 0 in the git form (verify with real git).
      Tests: each argument form parsed; labels kept; exit codes.
- [x] **C2 Fallback.** If either side does not read as a song (format detection fails),
      print a unified diff of the two as text with `diffy` (new dependency, approved),
      labels as given; binary files (a NUL in the first 8 kB) print
      "Binary files X and Y differ", as GNU diff. A song that is broken (detected but
      fails to read) is an error message plus exit 2, not a text diff of zip bytes.
      Tests: two text files; a text file vs a missing one; two binaries; a damaged `.gp`.
- [x] **C3 `diff-text` for git's textconv.** `gscore-cli diff-text FILE`: the song as
      stable text, one block per bar and track (bar header line, then the bar's beats as
      the words form uses, then the bar's ASCII tab), the sound block decoded as sorted
      `key = value` lines per track, summaries last. Stable: the same song always gives
      the same text, and an edit to one bar changes only that bar's block.
      Tests: stability (read, save as GP7, read again: same text); one-bar edit changes
      one block.
- [x] **C4 Windows.** `gscore-cli.exe` is a console program, so `svn diff` output reaches
      the terminal; check the `gscore-win-console` arrangement does not swallow it.
      Cross clippy for Windows and macOS before handover.

### D. Text rendering (`gscore-cli`, module `diff_text`)

- [x] **D1 Layout of the output.** Header (labels or file names), one summary line
      ("3 bars changed, 4 inserted in 2 tracks; sound changed in 1 track"), song-wide
      changes, bar headers, then per track its bars, then sound, then the one-liners.
      Bars named by the new numbering, with the old in brackets when it differs
      ("bar 21 (was 17)"). Show a first golden output to the maintainer before polishing
      (they decide the wording).
- [x] **D2 Beat positions in words.** Name a beat by its count in the bar for common
      signatures ("beat 3", "beat 2&", "beat 4e") with the index as fallback for
      tuplets and odd onsets. Ask the maintainer on the first golden output.
- [x] **D3 Mini ASCII tab.** `ascii_tab::render` gains a bar range (and stays as it is
      for `dump`); a changed bar is drawn old and new side by side, or one above the
      other when wider than the width (default 100 columns, `--width`).
- [x] **D4 Sound in words.** From `SoundDiff`: "Lead Guitar: amp gain 4.5 → 6.0; slot 3:
      delay added (time 380 ms, mix 25 %)". An added track: one line with its tone name.
- [x] **D5 Colour.** Optional `--color auto|always|never` (red removed, green added) only
      when writing to a terminal; never in the svn/git forms unless `always`.
- [x] **D6 Goldens.** Pairs built from `testdata/basic/` in the test with edit commands:
      a fret change, inserted bars, deleted bars, added track, renamed track, tempo and
      section change, a sound knob change, a chain block added, layout only, identical.
      Files `crates/gscore-cli/tests/golden/diff_*.txt`.

### E. Documentation and checks

- [x] **E1 `docs/diff.md`:** what the diff shows; setting it up:
      - `svn`: `diff-cmd = gscore-cli` in `~/.subversion/config` (affects every file:
        the fallback handles text), or per call `svn diff --diff-cmd gscore-cli song.gp`;
        `svn log --diff`.
      - git: `.gitattributes` `*.gp diff=gscore`; `git config diff.gscore.command
        "gscore-cli diff"` (full diff) and/or `diff.gscore.textconv "gscore-cli
        diff-text"` (blame, gitk, IDEs); `git log -p`, `git show`. Forge web views show
        neither.
      - TortoiseSVN: from step 2.
- [x] **E2 Real-tool test.** An integration test creates a temporary git repository,
      commits a test song, edits it with the edit commands, and runs `git diff` with the
      driver set to the built binary; checks the output names the changed bar. The same
      for `svn` (`svnadmin create`, `svn checkout file://`) when `svn` is installed;
      without it the test says so and passes, and the maintainer runs it once by hand.
- [x] **E3 `docs/usage.md`** gets the `diff` and `diff-text` commands; `docs/parity.md`
      a line (Guitar Pro has no diff).
- [x] **E4 Handover:** `cargo xtask ci`, cross clippy, a summary for the maintainer with
      the commands to try on a real repository.

**Step 1 done when:** `svn diff --diff-cmd gscore-cli` on a `.gp` file two people changed
shows in words which bars, beats, notes and sound settings changed, inserted bars read as
inserted, and a plain text file in the same commit still diffs normally; `git diff` with
the driver does the same.

## Step 2: diff in the app

Status: built 2026-12-16, in `main` since 2026-12-17.

### S2.1 Command line and the read-only diff tab

- [x] `guitarscore --diff OLD NEW [--labels A B]` opens a diff tab named from the labels
  (default: the two file names). `guitarscore OLD NEW [--labels A B]` is accepted too, so
  TortoiseSVN can run `guitarscore %base %mine --labels %bname %yname` (or with
  `--diff`). One file still opens a song; `--labels` needs a diff.
- [x] Both files are read and diffed off the UI thread (`SongDiff::diff`,
  `SoundDiff::sound_diff` via `track_pairings`). A failure shows a notice and opens no tab.
- [x] A diff tab holds both songs and the two diffs; its `Document` view is read-only (no
  journal, not reopened or remembered as a recent file, never dirty). Every edit, save,
  playback and recovery path ignores or refuses a diff tab; closing it never asks.
- [x] `Tab` keeps `diff: Option<Box<DiffTab>>`; the normal page/panels/grid are replaced by
  the diff view while a diff tab is active. The tab strip shows the diff title and close
  button.

### S2.2 The diff view

- [x] **Header:** the two labels, a summary of what changed (bars changed/inserted/removed,
  tracks, sound), a read-only badge, and Previous/Next change buttons. Their shortcuts are
  looked up from the keymap (`ActionId::PreviousChange` / `NextChange`, defaults `Shift+F8`
  and `F8`).
- [x] **Song grid:** columns are the aligned bars of `SongDiff::bars`; each matched track has
  an old row and a new row, an added track only a new row, a removed track only an old
  row. A bar that exists on one side only (inserted/removed) leaves an empty gap on the
  other side. Cells are coloured by status: same (track colour), changed (amber), inserted
  /added (green), removed (red); a bar with no notes is outlined. The ruler names aligned
  bars by the new number, with the old in brackets when different, and marks the change
  kind. Clicking a column selects the bar; clicking a track row selects the track.
  Accessible labels give each column its bar and change kind.
- [x] **Chosen bar:** below the label, the selected track's bar is laid out old (top) and new
  (bottom) with `gscore-layout` and painted like the score page (compact tablature).
  A missing side says it is not in that version. Changed beats are highlighted in amber on
  both sides, and the bar's beat/note changes and bar-header changes are listed in words
  below. The layout is cached per selection.
- [x] **Sound differences:** a right-hand panel from `SoundDiff`: per track its changed simple
  fields and chain block changes (slot, added/removed/replaced/changed, knob changes), plus
  the song's buses and master chain; added/removed tracks name their tone; an unreadable
  block says so. `SongDiff` track field changes (tuning, pan, ...) also show per track so
  the panel covers Guitar Pro sound fields too.
- [x] **Keymap:** `previous_change` / `next_change` jump to the previous/next changed,
  inserted or removed bar in a diff tab (wrapping at the ends); elsewhere they do nothing.
  The actions are in `ACTIONS`, the built-in keymap, `gscore-cli keymap` and tests.

### S2.3 Documentation and tools

- [x] `docs/diff.md`: TortoiseSVN Diff Viewer setup for `.gp` (`%base %mine --labels %bname
  %yname`, the Windows owner/`gscore-win-console` check) and `git difftool` setup, plus
  `guitarscore --diff` in the app.
- [x] `docs/usage.md` lists `--diff`, the app diff tab and the new default keys; `docs/parity.md`
  notes the diff view (Guitar Pro has no diff).

### S2.4 Tests and visual check

- [x] Unit tests: CLI parsing (`--diff`, labels, two positional files, errors), diff state
  (change list, next/previous wrapping, selected track), summary text.
- [x] App headless tests (`egui_kittest`, no windows): opening `--diff` opens a read-only diff
  tab with both labels; editing keys and Save leave the songs unchanged; two positionals
  work; errors show a notice; grid click selects a bar and track; next/previous change via
  keymap moves the chosen bar; inserted/removed bars show gaps in the right rows; sound
  panel shows changed knob and block; rebinding the change actions updates the header
  shortcuts.
- [x] Headless snapshots: a diff view with a changed bar, an inserted bar and a removed bar,
  and a sound change, in light and dark (or one theme if the page theme drives the bar
  preview). Regenerate with `UPDATE_SNAPSHOTS=1`; maintainer reviews the PNGs before the
  final commit. No window is opened on the maintainer's screen.
  `diff_view.png` was generated headlessly and the first version reviewed by the
  maintainer 2026-12-16; the enhanced snapshot (change list, context bars, coloured
  highlights, notation switch) awaits the final whole review.

### S2.5 Follow-up enhancements (maintainer, 2026-12-16)

- [x] Right-hand **Changes** panel lists every change (clickable bars with per-track
      changes, song/layout, track changes and sound switches, then Sound differences);
      clicking a bar/track/switch jumps there and updates the chosen bar.
- [x] Grid unchanged cells are dimmed into the background; changed/inserted/removed cells
      are bright with an outline, plus a header colour legend.
- [x] Preview shows one context bar before and after (and surrounding context when the
      chosen bar is inserted/removed); additions green, removals red, modifications darker
      red (old) / darker green (new); changed-string highlights too.
- [x] Notation switch in the preview: Tablature, Standard notation, Slash notation.
- [x] **File › Compare with…** dialog opens the diff tab without command-line arguments
      (prefilled with the active file, browse buttons, Compare button).

**Step 2 done when:** `guitarscore --diff old.gp new.gp --labels old new` (or two files)
opens a read-only diff tab whose grid, chosen-bar old/new view and sound panel show the
music and sound changes; TortoiseSVN and `git difftool` setups are documented; headless
tests and snapshots pass and the maintainer has seen the snapshot.

## Step 3: three-way merge

Status: built 2026-12-16/17, in `main` since 2026-12-17.

### S3.1 Model merge (`gscore-model::merge`)

- [x] `merge(base, mine, theirs, choices) -> Merge { song, conflicts, track_origins }`
      computes the two `SongDiff`s and aligns bars/tracks to base. Bars/tracks kept,
      inserted, removed, added use the same alignment as `diff`; mine's Guitar Pro data
      and layout are the base shell, so unknown fields stay. Choices are indexed by
      conflict order (stable across re-merges) and select Mine/Theirs.
- [x] Song fields and bar headers merge field by field; text notes merge without the
      `::GS` sound block (the sound merge writes it back); track fields/channels merge
      field by field. Added-on-one-side bars/tracks are carried over; removed on one side
      and unchanged on the other is removed; removed against changed is a conflict; two
      different insertions at the same place are a conflict.
- [x] Measures merge beat by beat when both sides changed: unchanged-side changes apply,
      different beats combine, the same beat changed differently is a `Beat` conflict.
      A bar whose rhythm changed on one side and anything changed on the other (or both
      rhythms changed) is one `BarRhythm` conflict for the bar. Staff metadata merges
      field by field; missing measures for added tracks get rest-filled empty bars.
- [x] New `PartialEq` derives on the `gscore-gp` model types (documented in
      `docs/guitarpro.md`); no reader/writer change.
- [x] Tests (`merge::tests`): different bars merge, same-beat conflict and Theirs choice,
      rhythm conflict and choice, header/song fields merge and conflict, inserted/removed
      bars, added track, removed-vs-changed track conflict/choice.

### S3.2 Sound merge (`gscore-sound-state::merge`)

- [x] `sound_merge(merged_song, base, mine, theirs, origins, choices) -> SoundMerge`:
      per matched track the `TrackSound` is one unit; three-way merge on clear changes
      and a `SoundTrack` conflict when both changed differently. Non-three-way origins
      (added/removed/kept tracks) take the kept side's sound. Mixer buses (reverb,
      compressor, chorus) are one unit (`Buses` conflict); master chain one unit
      (`Master`); score views and linked media are opaque units (`SoundBlock`).
      Unreadable sound blocks become a `SoundBlock` conflict and mine's notes block is
      kept. `finish_song` re-encodes the state into the merged song's notes.
- [x] `merge_all` combines model+sound merges and the finished song for CLI and app.
- [x] Tests: track sound conflict/choice, unchanged-side changes apply, buses conflict,
      unreadable block keeps mine's notes.

### S3.3 Writing and CLI

- [x] `gscore-cli merge BASE MINE THEIRS [-o OUT] [--path P]`: reads the three songs,
      merges with default Mine choices, writes OUT (default MINE) using
      `gscore_session::save` (GP7, `.bak` of the replaced file on the first overwrite,
      atomic replace, write/read-back comparison; refuses losses), prints merged path or
      the conflict list with `--path` in messages. Exit codes: 0 clean, 1 conflicts (mine
      kept in OUT), 2 error. Panics are contained.
- [x] Integration tests: clean merge combines both sides and exits 0; conflict keeps mine,
      writes `.bak`, exits 1 and lists the conflict; missing input exits 2; real git
      merge driver merges two branches cleanly (`merge.gscore.driver "gscore-cli merge
      %O %A %B -o %A --path %P --no-backup"`).

### S3.4 App merge view and entry points

- [x] `guitarscore --merge BASE MINE THEIRS [-o OUT]` and `guitarscore --merge-tool BASE
      THEIRS MINE MERGED` (TortoiseSVN placeholder order); startup reads/merges off the
      UI thread (caught panics -> notice, no tab). Merge tab is read-only except
      Mine/Theirs choices and Save.
- [x] Merge view: header with conflict summary, output path and Save merged file (from
      the keymap's save key), merged-song grid with dimmed track colours and red/orange
      conflict cells, right-hand Conflicts list (clickable locations, Mine/Theirs per
      conflict) and Take my bar, central chosen-bar tablature preview with conflicted
      beats highlighted and in-bar Take my bar. Choosing re-merges (`merge_all` with the
      choice vector, panic-contained) and replaces the read-only document song.
- [x] Save writes the output path through the app's normal background save (read-back
      check, `.bak` only of a file another program wrote last). Ctrl+S / File › Save save
      the merged result. The merge tab is unsaved until saved and after each new choice:
      close and quit ask; auto save skips it. (Review fix 2026-12-16: it saved on the UI
      thread with the CLI backup rule and never asked before closing.)
- [x] Entry points documented in `docs/diff.md`: git merge driver, `git mergetool`
      (`--merge-tool "$BASE" "$REMOTE" "$LOCAL" "$MERGED"`), Subversion conflict files
      and `merge-tool-cmd` wrapper, TortoiseSVN Merge Tool (`%base %theirs %mine
      %merged`), and `svn resolve` as the user's step afterwards.
- [x] App tests (`tests/test_merge.rs`): clean merge opens/saves both changes with a
      backup; conflict shows grid/conflict list, switches to Theirs, Take my bar returns
      to mine, saves theirs choice with backup; read-only keys; headless snapshot
      `merge_view.png` generated. Startup parsing tests (`--merge`, `-o`, `--merge-tool`,
      errors).
- [x] Docs: `docs/diff.md` merge section; `docs/usage.md` `merge` and app merge commands;
      `docs/parity.md` merge row; `docs/devlog.md` entry.

**Step 3 done when:** `gscore-cli merge` and the app merge view combine non-conflicting
changes of both sides, mark and resolve conflicts (Mine/Theirs per beat/conflict, Take my
bar), write valid Guitar Pro files safely with backups/read-back, and git/SVN/TortoiseSVN
merge setups are documented.

## Open

- What is still open is at the top, under "What is missing".
- Resolved earlier open items: the wording of the golden diff and beat names was accepted
  with step 1; git's external-diff exit code behaviour was verified and documented;
  step 2 details were written before starting (`b9d414bb`). The detailed step 3 write-up
  landed with the implementation (`5b815016`) rather than before starting it; it is now
  recorded above.
