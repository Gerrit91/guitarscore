# M29 handover: merge view review (2026-12-17)

**Closed:** the branch was merged into `main` on 2026-12-17 (`9115dd49`). What is still open is
in `m29-tab-diff.md`; the text below is the record of the handover.

Branch `m29-step2`, not pushed. Plan and earlier steps: `docs/milestones/m29-tab-diff.md`.
User-facing behaviour: `docs/diff.md` (merge section). Change notes: `docs/devlog.md`.

## Follow-up done 2026-12-17 (after this handover)

- Verified and tested lyrics on every track: layout draws each track's syllables, GP7
  keeps two tracks' lyrics, a GP5 export reports the other tracks' lyrics as a format
  loss; model tests cover per-track lines/undo, moving the lyric track, synchronizing;
  the editor test checks the dialog writes to the cursor's track.
- Owner point 1 done: a lyrics conflict names the first bar where the sides' syllables
  differ, shows the values above, and previews both sides' bars with their lyrics.
- Owner point 2 done: the diff's layout, score views, media and file metadata summaries
  are listed under "Merged by themselves"; tested with page setup and bars per line.
- Owner point 3 decided (owner, 2026-12-17): a conflict that belongs to no track always
  previews the first track. Implemented and tested.
- `docs/diff.md` and `docs/devlog.md` updated. Still open: owner look, Windows/macOS
  cross clippy, GP7 fermata position check, merge the branch into main.

## State

| Commit | What | CI |
|---|---|---|
| 43028bc4 | Diff and merge feedback round (11 points), every conflict readable | `cargo xtask ci` green |
| 360f92c1 | Tempo change shows on its bar in the previews; lyrics one decision | affected tests green |
| last commit (see `git log`) | Line layout as pages; lyrics on every track | affected tests + clippy green, **`cargo xtask ci` not run** |

First thing next session: run `cargo xtask ci` on the branch and fix what it finds. The last
full run broke only because the code changed while it ran.

## Done in the last commit, to check

**Line layout in the merge**
- A line break conflict shows the break in words ("a new line starts at this bar"). Below
  it, each side's page holding that bar, with the bar framed. There are no bar previews,
  because they would look alike.
- A bars-per-line conflict shows the first page where the two sides' lines start on
  different bars, with that line framed.
- The code is `layout_pages`, `line_starts` and `line_area` in `merge/bar_view.rs`, plus
  `settings_page::paint_page` (draws any page, with frames).
- The stored GP7 line layout text (`gpif_systems_layout`/`gpif_systems_default`) is no
  longer a question. It follows the side that changed it, else mine. Export derives it from
  the breaks anyway, and "4" against "None" writes the same file.
- The Conflicts panel fold-out ("What each side changed" / "How theirs differs") now opens
  under every conflict. Without a bar it shows each side's value.
- Test: `a_line_break_conflict_shows_the_page_with_its_bar_not_bars` (snapshot
  `merge_line_break.png`).

**Lyrics on every track (owner decision 2026-12-17: GP7 is the model, GP3-5 only for
compatibility)**
- Model (`gscore-model/src/lyrics.rs`):
  - `lyric_lines(track)`, `set_lyric_line(track, …)`, `lyric_syllables(track)` and
    `tracks_with_lyrics()` work on every track.
  - Storage is unchanged, as the files have it. The lyric track's typed lines are in
    `song.lyrics`; every other track's are in `track.gpif_lyrics`; syllables are on each
    track's beats (`stored_lines`, `typed_lines`).
  - `move_lyric_track`: while the lyric track has no lyrics, the track that gets lyrics
    becomes the lyric track, so a GP5 save (one track's lyrics) keeps them.
    `synchronize_lyrics` (export) does the same and fills every track.
  - Undo (`ChangeKind::LyricLine`) keeps the song's lyrics, the track's own lines and the
    beats.
- Editor:
  - `Command::SetLyricLine { track: Option<TrackIndex>, … }`. `None` means the lyric track,
    so older command lines still mean what they did; the command text is
    `set_lyric_line track=N …`.
  - The lyrics dialog edits the cursor's track and shows "Lyrics · <track name>" in its
    title.
- Diff: lyrics are a track field ("lyrics"), no longer a song field.
- Merge: one decision per track ("Track N: lyrics"), from `merge_lyrics` in
  `merge/mod.rs`. `copy_lyrics` takes each track's typed lines and beat syllables from the
  side its decision took.
- **Not yet checked:**
  - Whether the score shows lyrics on every track. `lyric_syllables` no longer refuses other
    tracks, and the layout calls it per track (`gscore-layout/src/score/part.rs:105`). Needs
    a look and a layout test with lyrics on two tracks.
  - A GP7 round trip with lyrics on two tracks (save, reopen; Guitar Pro 7 shows both).
  - A GP5 save: only the lyric track's lyrics survive, which is GP5's limit. Say so in the
    save notice, if there is one for lost data.
  - The new behaviour has no tests yet (old tests were moved to `X.lyric_track()` so they
    keep their meaning). Needed:
    - Model: two tracks each with their own lines; undo restores both.
    - `move_lyric_track` when the lyric track is empty.
    - Merge: lyrics on two tracks decided separately.
    - App: the dialog writes to the cursor's track.
  - Docs: `docs/diff.md` still says lyrics are one decision for the song. Update it to per
    track, and add a devlog entry.

## Open owner points (not started)

1. **Lyrics bar preview in the merge** (owner asked for it once lyrics are per track): a
   lyrics conflict shows each side's bars with the lyrics under them, at the first bar
   where the two sides' syllables differ. The conflict has `track`; find the first
   differing bar from `lyric_syllables` of each side and show it like a bar conflict
   (`bar_section` uses `ensure_preview` for the conflict's bar). Probably give the
   conflict `bar: Some(first_differing_bar)` and keep the values above.
2. **Layout changes missing from the merge view**: they show in the diff but not in the
   merge view (owner, 2026-12-17). Likely cause:
   - The "Merged by themselves" list (`merge/auto.rs`) is built from side diffs and leaves
     out the diff's layout summary (page setup, line breaks, bars per line, multi-track
     layout).
   - Also check that the `gpif_systems_*` change above didn't hide a change the owner made.

   Reproduce: change page setup or bars per line on one side, open a three-way merge, and
   compare with the diff of the same files.
3. **Track shown for conflicts that belong to no track** (tempo, section, other bar header
   fields): the view uses `merge.selected_track`, which is whatever was last selected, so
   the drum track shows up at random and changes when you come back. A stable rule is
   needed; **ask the owner**. Options:
   - always the first track;
   - the track the owner last picked in the grid, not changed by moving between conflicts.
4. Still from before: owner look at merge steps 2-4 and this round; Windows/macOS cross
   clippy; GP7 check of the fermata position (file with fermatas on beats 1 and 4); merge
   the branch into main.

## Where things are

- Merge model: `crates/gscore-model/src/merge/`:
  - `mod.rs`: `Resolver`, `pick_rendered`, `decide_values`, lyrics.
  - `bars.rs`: bars and beats; beats are compared without syllables.
  - `tracks.rs`.
  - `readable.rs`: values in words.
- Merge view: `crates/gscore-app/src/app/merge/`:
  - `bar_view.rs`: decision view, `value_columns`, `layout_pages`.
  - `conflicts.rs`: panel and fold-out.
  - `sound_view.rs`: boards.
  - `auto.rs`: merged-by-themselves list.
- Tests: `crates/gscore-app/tests/test_merge.rs`, `test_diff.rs`,
  `crates/gscore-model/src/merge/tests.rs`.
