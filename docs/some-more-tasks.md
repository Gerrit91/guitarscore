# Next work — plan (2026-12-07)

This is the working plan for the next sessions, refined from the scratch list of
2026-12-06/07. Every note from that list is kept below; each is now a work item with what
the user sees, where the code is, how I intend to do it, and how it is proven.

Read order:

1. **Decisions** — settled 2026-12-07, recorded here so the plan cannot drift. The
   recommended answer was chosen in every case.
2. **A: media sync and video** — your priority list, in your order.
3. **B: app and editing fixes** — ordered by damage: data loss first, then the rest.
4. **C: updates that replace themselves** — a design note first, not code.
5. **D: M28 planning document** — writing the plan, not the feature.
6. **Order of work** — what I would do first, and why.
7. **GP8 shortcut suggestions** — a proposal only; nothing is bound.
8. **Appendix** — the original notes and where each one landed.

## Progress

Ticked when the item is in the tree and its tests pass on this branch. C and D are documents,
so they are done when the documents are written and reviewed.

- [x] A1 — drag hand-set sync markers
- [x] A2 — add-sync-marker dialogue
- [x] A3 — pinning across existing points
- [x] A4 — audio and video grid rows
- [x] A5 — relative audio paths
- [x] A6 — automatic-sync notification
- [x] A7 — Show video in the grid header
- [x] A8 — disabled audio stays visible
- [x] A9 — alternative YouTube videos
- [x] B1 — recovery on window close; no duplicate tab
- [x] B2 — save read-back mismatch and dialog
- [x] B3 — shift-click selection
- [x] B4 — tab menus, Save All, reorder
- [x] B5 — vertical screen view uses the width
- [x] B6 — dialogs do not interrupt the video
- [x] B7 — update check always answers
- [x] B8 — startup loading and Play waits
- [x] B9 — web build updates
- [x] B10 — tuner and page preview in WASM
- [x] B11 — grid dB typing and fader reset
- [x] B12 — transpose +/− order
- [x] B13 — section in the bar menu
- [x] C — self-update design note (`docs/milestones/m20-plan-self-update.md`)
- [x] D — M28 audio-input plan (`docs/milestones/m28-audio-input.md`)

A4, A9 and B6 are merged from their worktrees. Notes: A5 stores the relative base on
`MediaState` (`source_base`/`source_absolute`) rather than on `MediaSource::Local`; A7 keeps
the video eye hidden when no video is linked; A4's media solo applies among the media
sources only (song tracks keep their own solo), and a newly saved song with several videos
writes `videos`, which an older build does not read; A9's list lives in the link dialogue;
B6 parks the native view off the window, which still needs a real GTK display check; B10's
page preview could not be reproduced broken on the current source, so it got a wasm-safe
guard, a preview-ink smoke check and the browser tuner instead; B9's real Windows/Edge check
is still manual; B3's GTK Shift delivery is still a manual check. B11's fader reset needed a
second pass (2026-12-08): egui's slider senses only drags, so it reports no double click at
all; the reset now lands on the click's release, as one undo step, on the track, media and
master faders (`mixer::volume_fader`) and on every mixer strip's fader, and the grid fader
no longer overlaps the solo button.

Ground rules from `AGENTS.md` apply: no panics, commands stay transactional, every fix has
a regression test, `cargo xtask ci` decides "done", and `docs/devlog.md`, `docs/gaps.md`
and `docs/parity.md` are updated in the same change. Each item that touches the UI gets a
screenshot or snapshot I have actually looked at.

---

## 1. Decisions (settled 2026-12-07)

### 1.1 The "add sync marker" dialogue — yes

Your proposal is better than the current mode-gated icon. Today the single-marker icon
only works while **Coupled is off** (Sync mode), because that is when there is an "audio
playhead" separate from the score. That is a hidden precondition; the dialogue removes it.

Proposed dialogue:

- **Bar**: a number field, defaulting to the bar under the score cursor (the best guess);
  if there is no usable cursor, the bar whose mapped time is nearest the playhead.
  One-based, as everywhere in the UI; clamped to the song.
- **Beat**: optional, second field, default 1 (the bar's first beat). This keeps the
  existing ability to pin a later beat, without making the common case harder.
- **Time**: an editable time field, defaulting to the current playhead (the audio cursor
  when decoupled, the score's mapped time when coupled), shown as `M:SS.mmm` and editable
  as seconds. A "Use the audio cursor" button appears when decoupled.
- **Summary line**: "Bar 12 will start at 1:23.456" plus, when points would move, "Bars
  13–16 move 2.4 s later." This is the preview of 1.2.
- **Buttons**: Pin (Enter), Cancel (Escape). The bar field takes focus.

It works in both modes, needs no mode switch, and is one `SetSongMedia` undo step. The
waveform right-click menu keeps its "Pin bar N here…" entry and opens the same dialogue with
the time from the click. The `SyncMarker` toolbar icon opens it too.

### 1.2 What a pin does to the points in between — yes, with one rule

Your example is the right behaviour, but it needs to be stated in score-play order, not
measure-number order (repeats and jumps make bar 9 play before bar 7 in a D.C. form):

- Insert the new hand point at (bar/beat, time).
- **Automatic** points whose played position is after the new point but whose media time is
  at or before it move later: the first crossed one goes to `time + gap`, the rest keep
  their spacing after it. Symmetrically, automatic points before the new point but at or
  after its time move earlier, the last one to `time - gap`.
- **Hand-set** points never move. If the new pin would cross one, the pin is refused with a
  message naming the marker ("Bar 8 would cross the marker you placed on bar 10 at 2:14.0;
  move that one first"), and the dialogue stays open. This is the decided consequence of
  your first rule ("hand-set markers cannot be pushed away by others"); nothing may move a
  marker you placed except dragging it yourself.
- `gap` is one of the existing neighbour gaps (`NEIGHBOUR_GAP_MICROS`, at least a few
  screen points apart at the current zoom), so two pins never land on the same time.
- After any hand change, `sync_stale` turns Sync Automatically yellow, as today.
- The whole operation is one undo step and is saved with the song.

### 1.3 Audio and video as real grid rows, and can both sound — yes

Decided 2026-12-07: both may sound together.

- Free the Master row. Give the recording and the video their own rows before Master, each
  with mute, solo (that source alone) and volume, and their mixer strips. Move the
  waveform from the Master row into the Audio row.
- **Both may sound together.** The current exclusivity exists only because `AudioSource`
  is an enum of six combinations; that is a data model limit, not a musical one. A band
  practising with a backing track and a video may well want both, and the per-row mute
  buttons make it explicit. Keep `Auto` as today (video if linked, else the recording,
  else the song) so the common case does not suddenly double; add an explicit
  recording + video (+ song) combination. When both are heard and they look like the same
  performance, the strip can say so once ("The video and the recording are both heard"),
  but it must not force a choice.
- Since this changes the media JSON, keep the old fields readable (`volume`, `mute` map to
  the recording's row) and write the new shape only when something differs.

### 1.4 Alternative YouTube videos per song — yes, it fits the use case

Model it as a **list** of video links, one of them active, instead of one link:

- Each link keeps its own offset (different uploads of the same take start at different
  places). The sync points stay against the recording (or against the first video for a
  video-only share).
- The Video pane (or the link dialogue) gets a small list: add a link, rename it, choose
  the active one, remove. Choosing another video keeps the score's sync and applies that
  video's offset; if it has no offset yet, the pane asks for one pin ("Sync Video Here").
- A share link carries **all** the alternatives, so a recipient can pick the backing track
  for their instrument. This is exactly your band scenario, and it costs almost nothing
  once the model is a list.
- YouTube stays through the IFrame player only (no download), per the existing rules.

### 1.5 Video controls and the empty tab strip — settled

- **Empty tab strip**: "New" is **New Song…** (the New Song dialogue), with "Open…" beside
  it.
- **Show video**: moves to the grid header, right of the sync-strip toggle. **Link YouTube
  video stays in the strip** (your choice); the strip keeps its link control and gains no
  new video section.
- **Video sync naming**: the waveform context-menu entry is **"Sync Video Here"** (greyed
  when no video is linked), matching the video pane.

---

## 2. Workstream A — media sync and video

Priority P1, in your order. Every item edits `docs/play-along.md` and gets tests in
`crates/gscore-app/tests/test_media_strip.rs` (or the module's own tests) plus a devlog
entry. A4 changes `MediaState`, but the sync points keep their shape: a GP8 file's
`SyncPoint` automations are still read and written as today (`media_gp8.rs`), and the
share link still carries the points.

### A1. Dragging hand-set sync markers (P1)

**What you see.** A marker you placed by hand cannot be dragged; dragging an automatic one
works.

**Where.** `media_strip.rs`: `near` and the drag handling around lines 1553–1669,
`move_point` (2126), `drag_bounds` (2210); `media_marks.rs` for the keyboard equivalent.

**State in `main`.** The machinery already intends to support this: `move_point` pushes
automatic points for a hand point too, and `drag_stopped` marks the dragged point
`auto = false`. So first reproduce on the current build; if it already works, close this
with a regression test instead of changing code.

**Likely cause if it fails.** When a hand point and an automatic point share a time (or are
within `MARKER_GRAB`), `near` returns the first point in list order, which is often the
automatic one. That one is bounded by its neighbours (including the hand point) and
therefore cannot move; the hand flag looks stuck. Fix by hit-testing preference: among
points within grab range, prefer the hand-set one; if two distinct points overlap, prefer
the drawn top flag and let a repeated click cycle. Add the missing test.

**Done when.** Dragging a hand marker left and right moves it across automatic points,
pushes them, stops at another hand marker, never reorders, and is one undo step. Dragging
the same marker after a zoom, with edge scrolling, does the same. Tests:
`a_hand_point_drags_even_when_an_auto_point_shares_its_time`,
`dragging_a_hand_point_pushes_automatic_points_both_ways` (both directions),
`a_hand_point_stops_at_another_hand_point`.

### A2. "Add sync marker" becomes a dialogue, not a mode (P1)

**What you see.** The icon is greyed unless Sync mode is on, and it silently uses the audio
cursor. You want a dialogue that pins bar X to the current audio time, with X editable.

**Where.** `media_strip.rs`: `state_with_sync_point` (435), `Action::AddSyncPoint` (around
1021), `place_point` (2057), the context menu (1713). New state on the app
(`sync_marker: Option<SyncMarkerDialog>`), drawn like the other small windows
(`beat_text_editor.rs` or `transpose.rs` is the pattern).

**Approach.** Implement 1.1:

- The icon is enabled whenever a recording is linked and decoded, in either mode. The
  tooltip says what it does without mentioning Coupled.
- The dialogue guesses the bar from the cursor (1.1), lets the user change bar, beat and
  time, and shows the summary and push preview before Pin.
- Pinning uses `place_point` for the point and the push logic of A3 (1.2), all inside one
  `MediaState` write.
- The waveform context menu opens the same dialogue at the clicked time. The dialogue and
  the menu keep their other entries ("Remove this sync point").
- No notification on success; the flag appearing is the feedback. A refusal (crossing a
  hand point) is an inline message in the dialogue, not a toast.

**Done when.** From a coupled song with audio, the icon opens the dialogue with the
cursor's bar and the score's time; Pin places a red flag; undo removes it. From decoupled
mode, the time defaults to the audio cursor. Editing the bar number works. Tests:
`the_sync_marker_dialogue_defaults_to_the_cursor_bar_and_the_playhead`,
`pinning_from_the_dialogue_is_one_undo_step`,
`the_context_menu_opens_the_dialogue_at_the_clicked_time`, and the refusal case below.

### A3. Pinning across existing points: push the automatic ones (P1)

**What you see.** Pinning bar 8 after the automatic marker of bar 10 should move 9 and 10
later; pinning bar 8 before the marker of bar 5 should move 5–7 earlier.

**Where.** `media_strip.rs` `move_point` (2126) is the model to generalise; add a pure
function next to it (for example `insert_point` / `reflow_automatic`) that takes the
current points, the new point and its played tick and returns `Result<Vec<MediaPoint>,
Conflict>`. Use `point_ticks`/`resolve_point` so repeated bars are handled in play order.

**Approach.** Implement 1.2 exactly. Keep the old `move_point` for dragging; the insert
path should reuse the same "shift by delta" helper rather than duplicating it. A conflict
returns the index of the hand point it would cross, so the dialogue can name it.

**Done when.** The two examples from your list behave as described, plus the mirror cases;
hand points do not move; a refused pin changes nothing; all of it is one undo step.
Tests: `pinning_after_a_later_automatic_point_moves_it_later`,
`pinning_before_an_earlier_automatic_point_moves_it_earlier`,
`a_pin_never_crosses_a_hand_point`, and a repeat test
`pins_follow_the_played_order_of_repeated_bars`.

### A4. Audio and video get their own grid rows (P1, the biggest item here)

**What you see.** The recording's waveform sits in the Master row and the master volume
controls everything; the video has no row at all. You want two rows (Audio, Video) before
Master, each with mute, solo and volume, and the master free again.

**Where.** `grid/rows.rs` (`track_rows`, `body`, `master_row`), `grid/bar.rs`
(`master_row`), `grid/strips.rs` (`strips`, `master_strip`, `db_field`), `grid/matrix.rs`
(`matrix`, `master_wave`, `pointer_cell`), `grid/mod.rs` (`draw`), `media_strip.rs`
(`MasterWave`, `master_wave`), `media.rs` (`MediaState`).

**Approach.**

1. **Data first.** `MediaState` gets per-source levels:
   `recording: Level { volume, muted, soloed }` and `video: Level { ... }`; keep reading
   the old `volume`/`mute` into the recording. `heard()` becomes a resolved set, not an
   enum of six combinations (see 1.3). Update `play-along.md`.
2. **Rows.** Treat the media rows like Master: they are not song tracks. Do **not** put
   them into `Vec<TrackRow>`; that vector drives track indices everywhere. Draw them in
   `rows::body` between the last track and the master, and in `matrix` using a new
   `row_count(rows, media)` helper instead of `rows.len()` for the master rect and
   `pointer_cell`. Clicks on a media row must never map to a track.
3. **Strips.** Add `audio_strip` and `video_strip` in `strips.rs` before `master_strip`,
   with the same fader/dB/mute look. Their actions are `SetSongMedia` commands (undoable),
   not track commands.
4. **Waveform.** Move `MasterWave` to the Audio row; the Master row keeps only master
   controls. The Video row shows the video's offset/position line (we have no audio samples
   to draw; do not pretend).
5. **Controls.** The sync strip's speaker/volume and the Video pane's volume become
   shortcuts to the two rows, not separate state.

**Done when.** A song with a recording shows an Audio row with its waveform, mute/solo/
volume; a linked video shows a Video row; both can sound and be mixed; undo restores the
levels; the Master row affects only the song's tracks. Snapshot of the mixer and the grid
at three track counts (1 track, many tracks, drums) plus a YAML test that a click on a media
row does not change the shown track. Tests for JSON backward compatibility and for
`heard()` covering every set.

**Risk.** This is the only item that touches row indexing in several files. Do it on its
own branch, after A1–A3, with the media-row height centralised in one helper.

### A5. Relative audio paths (P2)

**What you see.** A tab and its audio should move together to another computer (SVN), so the
song must be able to store the audio path relative to the tab.

**Where.** `media.rs` `MediaSource::Local`, `media_recording.rs` (linking), `files.rs`
(`Document::path`), `tasks/recording.rs`.

**Approach.** Add `base: PathBase { Song, Absolute }` (serde default `Absolute` for old
songs). On import, offer "Store next to the song (relative)" when the audio lies under the
song's folder or a sibling; default on when it does, off otherwise, with the reason in the
tooltip. Store the relative path as written; on load, resolve against the song's directory
first, then fall back to the stored absolute path (keep both only if the user chose
relative and it differs). Handle `.`/`..` with bounded components, never a network path on
Linux, and Windows drive roots (absolute fallback with a note). Missing file keeps the
existing "File not found" strip flow. Round-trip and move-folder tests; a Windows-only unit
test for separators (target-gated).

### A6. Sync Automatically stops notifying after the first time (P2)

**What you see.** Every press of "Sync Automatically" pushes a notification; only the
initial sync after importing the audio should.

**State in `main`.** `media_recording.rs::auto_synced` already only informs when
`state.points.is_empty()` before the sync. So either the release you tested is older, or
the empty case recurs (for example after Clear Sync Points). Verify on the current build,
then make the intent explicit:

- `sync_automatically(ctx, origin: SyncOrigin)` where `origin` is `Automatic` (right after
  linking/importing) or `Manual` (the button).
- Toast only for `Automatic` (first sync) and for errors. `Manual` shows a short status
  line or nothing; the strip's spinner is the feedback.
- Test that a second manual sync does not call `inform`, and that an error still does.

### A7. "Show video" moves to the grid header (P2)

**What you see.** You can open a file with a linked video but cannot hide the window
without finding a control in the sync strip, and the strip should be about audio.

**Where.** `media_strip.rs` (the show-video block around 832), `grid/bar.rs::header`
(the right end, around 140–170), `media_video.rs` (`ToggleVideo`, `video.hidden`), File
menu.

**Approach.** Put a Video toggle immediately right of the waveform/sync-strip toggle in the
grid header (shift the zoom group left; the slots are laid out by fixed positions). It is
present only when a video is linked, or greyed with "Link a YouTube video first". Remove the
show control from the strip; the **link control stays in the strip** (decided 2026-12-07).
Add "Sync Video Here" to the waveform context menu (greyed when no video); it reuses the
existing one-offset pin, not a sync point.

**Done when.** With a video linked, the header icon hides and shows the window; the strip
has no video show button; the waveform menu can pin the video's frame; both are greyed with
the right tooltip when no video is linked. Tests: the header action toggles `video.hidden`,
the menu entry is disabled without a video, the menu entry calls the same pin as the pane.

### A8. Disabled audio: keep the waveform, dim and inert (P2)

**What you see.** Turning audio off with the power icon makes the waveform disappear.

**Where.** `media_strip.rs` (`state.enabled`, the waveform block and the controls).

**Approach.** Always draw the waveform and bar numbers; when `enabled` is false, paint it
with reduced alpha (`gamma_multiply` around 0.45), keep the path/name, and gate every
waveform interaction (click, drag, context menu, marker keys, zoom?) behind `enabled`. The
power button, unlink and the enable reason stay live; a hovering strip says "Audio is off —
turn Enable on". Do not hide the strip. Snapshot both states; a test that a click/drag on a
disabled waveform writes no `SetSongMedia`.

### A9. Alternative YouTube videos (P3, after A4)

**What you see.** Band members could each choose the backing track that suits their
instrument.

**Where.** `media.rs` (`VideoLink`, `MediaState.video`), `media_video.rs` (link dialogue,
pane), `media_gp8.rs`, `share_link.rs`.

**Approach.** Implement 1.4 after A4's `MediaState` change: a list of links, each with its
own offset, one active; choosing one keeps the score sync. Update the pane and the link
dialogue; include all links in a share link. Tests: old single-link JSON reads as a
one-item list; switching videos keeps points and changes only the applied offset; a
video-only share plays the first/active video.

---

## 3. Workstream B — app and editing fixes

Ordered by damage. B1 and B2 are data-loss-adjacent and come before features (AGENTS.md
section 3).

### B1. Closing with X must offer recovery (P1, data loss)

**What you see.** Type a note, close with the window X, reopen: no recovery journal. And
after a hard kill, restoring gives a second tab of a file that is already open.

**Where.** `app/files.rs::handle_close_request` (804), `close_window` (837),
`Document::close` (`document.rs`:187), `gscore-gtk/src/app.rs` (close-request handling
around 337 and `ViewportCommand::Close` around 607), startup reopen (`app/mod.rs` around
427), `app/recovery.rs`.

**Approach.**

- Reproduce through the GTK host (`xtask gui`) and through the eframe fallback. The likely
  split is that the GTK path answers `ViewportCommand::Close` correctly, but the "discard"
  path then deletes the journal (`close(true)`) before the last entry is written, or a
  single-note edit is not considered dirty. Instrument both paths first; do not guess.
- A normal close must ask about every dirty tab (it already does on paper) and must delete
  a recovery folder only after the user explicitly chose Save or Discard for that tab.
  If the window closes with a dirty tab and no question, that is the bug.
- At startup, collect the paths of the recovered sessions first and skip those in the
  "reopen last tabs" list. If the user later opens such a file by hand, offer to restore
  into that tab instead of opening a second one. Never two tabs for one path.
- The recovery test must type a fret through synthetic input, request close, answer
  Discard, and check the folder is gone; a second run kills the process and checks the
  restore prompt, then checks there is exactly one tab for the path.

**Done when.** Both cases from your list are impossible, with tests (`test_recovery`,
`test_app`), and the GTK close path has its own test or an automation script.

### B2. The save message "pan Some(64) became Some(105)" (P1, data loss)

**What you see.** Saving a new song says "Some of the song cannot be kept — Guitar Pro 7
has no place for: track 3: pan Some(64) became Some(105) …". That is not a format limit;
it is our own write/read-back mismatch, and the wording is unreadable.

**Where.** `gscore-session/src/save.rs` (`SaveError::Losses`, `serialize_and_check`),
`gscore-model/src/compare.rs`, `gscore-gp` mix-table read/write, `app/files.rs`
(`losses_dialog`, 1056), `gscore-io/src/audit.rs`.

**Approach.**

1. Fix the round trip for the fields in the message (track pan and reverb in a new song).
   Write a regression test in `gscore-io`/`gscore-gp` that saves a song with every
   `TrackSound` field set (volume, pan, reverb, chorus, program, bank) and compares it on
   read-back. This is a bug, not an accepted loss; do not give it an audit verdict.
2. Separate the two kinds of difference in the UI and the type:
   - **Format losses** (`Losses` from the known format mapping): "Guitar Pro 7 cannot keep
     these", with plain-language names ("Track 3's stereo position", not `Some(64)`).
   - **Read-back differences**: "The saved file would differ from the song" with the
     details and "Save anyway / Cancel"; log it as a defect in the report, because it
     should not happen.
3. Reword `losses_dialog` accordingly and add a screenshot test for both dialogs.
4. Run `cargo xtask corpus`; if any field really is unrepresentable, give it a verdict with
   a reason and a readable loss label.

**Done when.** The exact new-song save from your message produces no dialog and no
difference; the two dialogs are distinguishable and readable; a regression test panics on
the old code.

### B3. Shift-click selection on the score (P1, regression)

**What you see.** Holding Shift and clicking the score does not grow the selection; it
selects the clicked beat and then draws a selection with the mouse, without Shift.

**Where.** `app/page.rs`: the drag anchor path (around 775–821) runs on `drag_started`
without looking at modifiers, while the shift-grow path is only under `response.clicked()`
(890–931); `shift_click_selection` (1081) itself is fine.

**Approach.** Make the press path modifier-aware: with Shift down, a press must not set
`drag_anchor` or start a normal drag selection; it should either grow immediately on press
(the clicked beat as focus, existing anchor preserved) or defer to the click handler and
suppress the drag until the button is released. The first is more predictable on a tablet
and does not depend on `clicked()` firing after a one-pixel move. Also verify modifier
delivery in the GTK host; the regression came with the GTK migration, so the same test must
run through both backends if possible.

**Done when.** Shift+click grows the selection to the side clicked (bars or beats), never
starts a free drag selection, and Shift+drag extends the selection from the anchor if that
is the chosen interaction. Tests: a kittest/automation test using
`control/input.rs`'s `click` with `shift`, and a pure test of `shift_click_selection` for
the empty-selection, bar-selection and beat-selection cases; a manual GTK check recorded in
the devlog.

### B4. Tab context menus, Save All and tab reordering (P2)

**What you see.** No right-click on tabs, no Save All in the File menu, and tabs cannot be
dragged into another order.

**Where.** `app/tab_bar.rs` (`tab_bar`, `tab_widget`, `switch_tab`), `app/files.rs`
(`close_tab`, `remove_tab`, `go_on`, `Dialog::Unsaved`/`Then`), `app/bars.rs` (File menu),
`keymap.rs` (Save All).

**Approach.**

- Tab menu: Save (enabled only when dirty and saved in place is possible), Save As…, Save
  All, Close, Close Others, Close to the Right. Empty strip: New Song…, Open…, Save All,
  Close All (greyed when there are none). File menu gets Save All.
- Closing several tabs with unsaved changes needs a queue; extend `Then` with
  `CloseOthers(TabId)`, `CloseRight(TabId)`, `CloseAll` (or a `CloseTargets(Vec<TabId>)`)
  and reuse the one-question-at-a-time flow. Never remove a tab whose save is running;
  wait for it, as `close_tab` already does.
- Save All: save dirty tabs in place one after another, ask Save As for unsaved ones, and
  stop at the first question or failure. One `ActionId::SaveAll`; propose `Ctrl+Alt+S`
  (free; shown in section 7) and leave it unbound until you approve the key.
- Drag to reorder: a drag ghost and a drop indicator; on drop move the `Tab` in `self.tabs`
  and fix `self.active` (it is an index today; either adjust it or move it to `TabId`, which
  is safer). Keep the order in the remembered open files so the next start has it.
- Tests: close others/right keep the expected tabs and ask only for dirty ones; reorder
  keeps the active tab active and the order persisted; Save All saves every dirty tab and
  stops at a loss dialog.

### B5. Screen view (vertical) should use the screen (P2)

**What you see.** Switching to the vertical screen view stretches the same bars instead of
showing more per line; Guitar Pro fits 8 on a 4K screen.

**Where.** `app/page.rs` (the `ScreenVertical` options around 238–270),
`gscore-layout/src/score/mod.rs` (`max_measures` from `top.view.bars_per_system()` around
245–259), `gscore-layout/src/system.rs::break_systems`.

**Approach.** In the vertical screen view, ignore the per-track `bars_per_system` limit
(`max_measures: None`) so the line fills with as many bars as fit; the window width already
sets `line_width`. Keep the limit for the page view (it is a layout property of the file).
If you want an escape hatch, add a View option "Screen view: as many bars as fit" (default
on) and keep the per-track value for those who set it. Check the last-line stretch
(`LAST_SYSTEM_STRETCH_FROM`) and the margins so a wide screen does not leave a huge empty
half-line.

**Done when.** At 3840 logical points, the same song shows clearly more bars per line than
on A4, with notes readable; a wide-viewport snapshot or golden proves it (look at the image
before accepting). A test asserts the measure count per line grows with the width and that
the page view is unchanged.

### B6. A dialog over the video must not interrupt it (P2)

**What you see.** Opening a notification (the bell/inbox) while a video plays makes the
picture disappear and the video stutter.

**Where.** `app/media_video.rs` (`show_video`, `video_covered`, `tooltip_covers`,
`picture_fits`, the "hide the native view" path around 700–764), `gscore-gtk/src/video.rs`
(`hide`/`show`/`stop_poll`), `webview_video.rs` (`hide`/`show`).

**Approach.** The native view has to step aside when an egui dialog overlaps it, but that
must not restart or seek the media. Keep the page/player running while hidden (stop
polling, do not pause, do not unload); on re-show, seek only if the score's time moved by
more than a frame since hiding. If the platform pauses an occluded video (WebKit/GStreamer),
draw a still placeholder in the egui layer and keep the audio; do not tear down the page.
Consider making the notification panel avoid the video rect rather than hiding the video at
all. Add a fake-player test: hide/show does not call `seek` or `remove`; the status keeps
playing; the score time is unchanged.

**Done when.** Opening and closing the notification while the score plays leaves the video
playing, with no audible gap, and the picture returns on its own. Manual check on Linux
(GTK) recorded in the devlog; a browser check in the smoke test if feasible.

### B7. "Check for updates" always answers, in the notification window (P3)

**What you see.** Clicking Help › Check for updates does nothing when the current version is
the latest; the result should be a notification, and so should a found release.

**Where.** `app/updates.rs` (`receive_update_answer` around 178, `start_update_check`,
`show_new_release`), `app/messages.rs` (inbox), `app/bars.rs` (Help menu).

**Approach.** While a manual check runs, disable the menu item and show "Checking for
updates…" (a spinner in the notification?); on the answer, push an inbox message for both
outcomes: "GuitarScore X is the latest version" and "X.Y is available" (the latter already
opens the release window, keep it). Errors stay as an actionable notice. Do not use the
transient status bar for a result the user asked for explicitly. Tests with fake answers:
same version adds a message; newer opens the window; error is a notice; the menu is not
clickable twice.

### B8. Startup loading is visible and Play waits (P3)

**What you see.** Starting playback too soon after launch says "playback: the synthesizer is
not keeping up"; a loading indicator should sit in the bottom bar left of the file name and
go away when loading finishes.

**Where.** `app/bars.rs` (`sounds_loading`, 665), `playback.rs` (`is_loading`, 1322,
`preload_synth`, the play path around 1031), `gscore-audio/src/synth_player.rs`
(`PlayError::Device` around 307/364/…), `app/files.rs::push_tab`.

**Approach.** Preload the SoundFont as soon as a song is opened at startup (it does), show
the existing progress spinner immediately, and **queue** a single Play request while
loading instead of starting a sequence. Do not surface "not keeping up" while
`is_loading()`; report it only when a real sequence is playing. Rate-limit the message if
it repeats. Make the indicator's place explicit: before the file name in the bottom bar,
with "Loading sounds…" and the Cancel link; ensure it also shows in the browser while the
font downloads. Test: play pressed during loading starts playback once when the font is
ready, with no device notification; the spinner is in the tree (accesskit) and disappears.

### B9. The web build stays on version 4.1 (P2)

**What you see.** On a Windows desktop, the browser build stays at 4.1 even after a shift
reload, while the server has a newer version.

**Where.** `web/index.html`, `web/sw.js`, `xtask` web stamping, `docs/web.md` "Updates",
`app/update.rs` (`fetch_latest_web`).

**Approach.** Reproduce with headless Chromium: install an old worker, deploy a new build,
and test the "page already used" path (Later, reload, next visit, shift reload). Likely
causes: the old worker serves the cached shell until it is replaced; a page with any
interaction never lets the worker take over; GitHub Pages' short cache on `sw.js`; an
unsaved-edits guard asking and the user choosing Later. Fixes:

- call `registration.update()` on load and on visibility, with a cache-busting fetch;
- when a worker is `waiting`, show the "new version ready" bar at once, even if the page
  was used, with a Reload that `postMessage`s `skipWaiting` and reloads;
- add Help/About "Clear cached app files" (unregister workers, delete caches, reload) as
  the last resort when a site is stuck;
- show the build stamp (version + build time) in About, so a user can tell what they run.
Extend the smoke test: an old worker then a new deploy updates without a manual cache
clear. Record the Windows check in the devlog; if it still fails, inspect the response
headers there.

### B10. Tuner and page preview in WASM (P3)

**What you see.** The tuner and the Settings page preview do not work in the browser.

**Where.** `gscore-audio/src/tuner_web.rs` (a stub that always errors),
`gscore-audio/src/web_player.rs`/`web/worklet.js`, `app/tuner.rs`,
`app/settings_window.rs` (`PagePreview::layout` around 258),
`app/settings_page.rs` (`preview_panel`).

**Approach.**

- Tuner: make the browser tuner a real reference tone. The simplest reliable path is an
  `OscillatorNode` (or a sine in the existing worklet) with the same interface as
  `TunerPlayer`; no microphone yet (that is M28/D). Test that starting and stopping does
  not error and that the frequency matches the chosen string within a cent.
- Page preview: reproduce in the browser smoke test. The preview runs `catch_unwind`,
  which aborts on wasm; if a layout or font panic is the cause, fix it and add a wasm-safe
  guard (no `catch_unwind` on wasm). If the preview needs the whole song and a tab is
  open, check the font load path. Add a smoke step: open Settings → Page, screenshot it,
  and assert the preview canvas has ink.
- Update `docs/gaps.md` items 17/33 accordingly.

### B11. Grid dB typing and volume reset (P3)

**What you see.** In the mixer strips, clicking the dB value lets you type; in the grid
track rows it does not. Double-clicking a volume handle should reset to 0 dB.

**Where.** `grid/rows.rs` (the volume block around 325–370, `paint_db`),
`grid/mixer.rs` (`volume_slider`, `paint_db`, `db_field` is in `strips.rs`:1694),
`grid/bar.rs::master_row` (already resets on double-click, 333).

**Approach.** Move `db_field` into `mixer.rs` so the grid row can use it; the grid has no
`MixerState`, so put the `editing_db` state in the app/grid view (a small `DbEdit` with a
target id) or pass a `&mut Option<DbEdit>`. Make the row's dB readout clickable (single
click is fine; keep double-click as the same action). Add double-click-to-unity on the
volume slider in `volume_slider` (it returns a response; the caller compares) for track
rows, and make sure the master row keeps doing it. Tests: a test clicking the dB field in
the grid enters editing and typing "−6.0" sets the volume; double-clicking the handle sets
`TRACK_UNITY`; one undo step each.

### B12. Transposition +/− order (P3)

**What you see.** The transpose pair shows − above +; you want + above −.

**Where.** `app/icons.rs::step_pair` (271) — it draws `−` first, then `+`, in a top-down
layout. Callers: `toolbar.rs` (transpose), `edit_staff_dialogs.rs`, `track_panel/tuning.rs`,
`staff_pickers.rs`.

**Approach.** Swap the drawn order inside `step_pair` while keeping the returned
`(down_clicked, up_clicked)` tuple, so no call site changes logic. Check every caller reads
well with + on top (they are all step-up/step-down pairs). Update the affected app
snapshots and look at the transpose control.

### B13. Section in the bar menu and Shift+Insert (P2)

**What you see.** "New section" is missing from the bar menu, and Shift+Insert (Guitar
Pro's Edit Section) does nothing.

**Where.** `app/page_menu.rs::bar` (300), `app/edit_staff.rs` (the Staff section's section
dialog, around 147/274), `page_menu.rs` `MenuTarget` (add the section), `keymap.rs`
(Shift+Insert is free; `Cmd+Shift+Insert` stays Paste Around).

**Approach.** Add "New section…", "Edit section…" and "Remove section" to the bar menu,
opening the existing section title/color editor for that bar (`Command::SetSection` /
`ClearSection`). Add an `ActionId::EditSection` and propose `Shift+Insert` (not applied until
you approve; see section 7). One undo step; the menu entries are enabled only when the bar
exists. Tests: the menu sets/clears a section, undo restores it, the key opens the editor,
and `panic_hunt` covers the new command path.

---

## 4. Workstream C — updates that replace themselves

**Your note.** Downloading, unpacking and moving things every time is cumbersome.

This is not a small UI fix; it is a platform-by-platform updater and needs a design note and
your approval before code. Write `docs/milestones/m20-plan-self-update.md` with:

- **Consent and safety.** Check on request or daily (existing), show the release notes and
  the checksums, download only with a click, verify SHA-256 against `SHA256SUMS`, keep the
  old binary until the new one has started once, and never update silently. A failed update
  leaves the old version working.
- **Platforms.** Linux: AppImage can replace itself; a tarball in a user-writable directory
  can replace its files (keep the running binary and rename on exit); a distro package must
  not be touched — detect `.deb`/Flatpak/Snap and say "use your package manager". Windows:
  a running `.exe` cannot be overwritten, so use a small restart helper (rename the old
  `.exe`, move the new one in, relaunch) or an installer; a zip needs a writable install
  dir. macOS: replace the `.app` bundle with `ditto` from a helper, then relaunch; unsigned
  builds still meet Gatekeeper. Browser: the service worker already does this (B9).
- **What "replace" means per install layout**, what happens with a read-only install, and
  how the user can opt out. No new dependency without approval; craft-update is named in
  M26 but has not been evaluated for this.
- **Tests.** A fake release server and a temporary install tree per platform where the OS
  allows it; checksum mismatch, interrupted download, read-only directory, and "old version
  still runs". The real in-place checks on Windows and macOS are manual.

Do not implement before the note is approved. Until then, improve the current flow: the
Download button should open the release page (it does), and About should name the install
layout (tarball/AppImage/package) so the user knows what to do.

---

## 5. Workstream D — M28 planning document: real audio input

**Your note.** Write a planning document for real audio input: guitar into the tuner (a real
tuner) and through our sound chains.

Deliverable: `docs/milestones/m28-audio-input.md` (or `docs/audio-input.md`) and, once you approve it, an
M28 section in `AGENTS.md` and `docs/gaps.md`. The note must cover:

- **Input path.** `cpal` input (already a dependency) on desktop: device choice, channel
  selection, sample rate and buffer size, clock vs output, and the latency budget. On the
  web: `getUserMedia` + Web Audio into the worklet, with the browser's permission flow.
- **Monitoring and routing.** Input → tuner and input → the track's sound chain (amp,
  cabinet, effects) → output, with direct monitoring, mute, level and a feedback guard;
  what happens with the modelled strings vs SoundFont vs a plugin (M24); per-device
  settings; Bluetooth and aggregate devices.
- **A real tuner.** Pitch detection on the input (autocorrelation/YIN class, no new
  dependency without approval), note names and cents, reference A, capo/alternate tunings,
  and the UI already in `app/tuner.rs`.
- **Never crash, never block.** Input buffers are hostile; no allocation on the audio
  thread; the UI thread never waits; device hot-plug and unplug; permission denied; a
  device that delivers garbage. Panic containment stays a net, not a plan.
- **Recording?** Out of scope unless you ask: this is monitoring and tuning, not tracking.
- **Tests.** A synthetic input source (a sine with known pitch, noise, silence) for the
  tuner; a loopback/latency test; `panic_hunt` over the new settings; a browser smoke check
  with a fake capture stream.
- **Privacy and permissions**, especially macOS microphone and Windows privacy settings.

This is a document first; no code in this workstream.

---

## 6. Order of work

Sizes are rough: S (hours), M (a day or two), L (several days).

| Order | Item | Size | Why now |
|---|---|---|---|
| 1 | B1 recovery on close and duplicate restore | M | Data loss; blocks trust in the app |
| 2 | B2 save read-back mismatch and dialog | M | Data fidelity; the message is unreadable |
| 3 | A1 drag hand-set markers | S | Verify first; a bug in your daily flow |
| 4 | A2 + A3 add-marker dialogue and push rule | M | The main sync UX change; pure functions, testable |
| 5 | B3 shift-click regression | S | Fast, and a test keeps it fixed |
| 6 | A4 audio/video rows | L | The largest change; its model is independent of A2/A3, but doing those first settles the dialogue that will use the rows |
| 7 | B4 tab menus, Save All, reorder | M | Daily convenience; touches close/save paths, so after B1 |
| 8 | A5 relative paths | S–M | Independent, useful for SVN |
| 9 | A7 + A8 show video and disabled audio | S | Small UI moves, high visibility |
| 10 | B5 screen view | M | Layout; golden/snapshot approval |
| 11 | A6 + B6 sync toast and video interruption | S–M | Polish on the new media work |
| 12 | B7 + B9 + B8 update result, web cache, loading | M | Release quality |
| 13 | B10 + B11 + B12 + B13 wasm, dB, transpose, section | S each | Fits between larger items |
| 14 | C self-update design note | M | Decide before promising it |
| 15 | D M28 planning document | M | Write it when the media work is stable |
| 16 | A9 alternative videos | M | After A4; also a share-link change |

Do not batch unrelated items into one branch. Suggested branches: `fix-recovery-save`,
`media-sync-markers`, `media-grid-rows`, `app-tabs`, `layout-screen-view`, `web-updates`.

---

## 7. GP8 shortcut carry-over — bound 2026-12-08

Source: Guitar Pro's official "GP8 — List of keyboard shortcuts"
(`support.guitar-pro.com/hc/en-us/articles/360001646978`, read 2026-12-08). The maintainer
approved the list below on 2026-12-08; every chord is free in its context (step entry has a
context of its own, where `F` and `Cmd+Up`/`Cmd+Down` mean other things). Existing users'
overrides are unaffected.

### 7.1 Bound

| Action | Key | Note |
|---|---|---|
| Edit Section… | `Shift+Insert` | Bound 2026-12-08 with B13; creates or edits the bar's section |
| Key signature… | `Ctrl+K` | The cursor bar's dialog |
| Time signature… | `Ctrl+T` | The cursor bar's dialog |
| Fermata… | `F` | Outside step entry, where `F` is a note name |
| Previous / next section | `Ctrl+Alt+Left` / `Ctrl+Alt+Right` | To the previous/next section's first bar; backwards from inside a section, to its own start first |
| Previous / next track | `Ctrl+Up` / `Ctrl+Down` | Among the tracks on screen, else in the song's order, at the same bar |
| Next / previous tab | `Ctrl+Tab` / `Ctrl+Shift+Tab` | Wraps around |
| Play from the beginning | `Shift+Space` | Stops, puts the cursor at the start, plays; a browser reserves `Ctrl+Space` |
| Note a semitone up / down | `Alt+Shift+Up` / `Alt+Shift+Down` | Guitar Pro's "One semitone up/down" |
| Design mode | `Ctrl+Alt+D` | The palette's Design tile toggles it too |
| Add track… | `Ctrl+Alt+N` | Guitar Pro's other chord for Add Track: its `Ctrl+Shift+Insert` is our Paste Around (AGENTS.md section 7) |
| Save All | `Ctrl+Alt+S` | No GP8 key; saves the changed tabs one at a time |
| Close all tabs | `Ctrl+Shift+W` | Asks about unsaved changes |

Known platform caveat: many Linux desktops keep `Ctrl+Alt+arrows` for switching workspaces and
`Ctrl+Alt+D` for showing the desktop, so those three may not reach the app there; the same
commands are in the menus. A browser reserves `Ctrl+K`, `Ctrl+T`, `Ctrl+Tab`, `Ctrl+Shift+W`
and `Ctrl+Space`, so those are desktop-first (the tab menu and the toolbar do the same).

### 7.2 Not now — no feature to bind yet

- **Go to bar (`Ctrl+G`)**: needs a small "bar number" input window; we have none.
- **Toggle loop (`F9`)**: the player loops, but only the practice view sets a loop; a key needs
  a rule (the bar selection?).
- **Voices 1–4 (`Alt+1..4`; GP's `Ctrl+1..4` clash with our note values)**: we have no voice
  commands yet, and step entry binds `Alt+0..9` to chord frets.
- **Multirest `Ctrl+R` / multivoice `Ctrl+M`**: `Ctrl+R` reloads the page in a browser; there is
  no multivoice mode.
- **Print `Ctrl+P`**: native printing is M21 backlog; in a browser it prints the page.
- **Show/hide panels (`F5`, `F6`, `F8`), score stylesheet `F7`, measure-duration check `F4`**:
  no equivalent windows yet (ours: `F2` practice view, `F3` mixer).
- **Repeat signs `[`/`]`, one/two-bar repeat `%`**: on German layouts these need AltGr, which
  our keymap rule forbids (AGENTS.md section 5, decision 7); the bar menu and palette have them.
- **Accidentals (`Ctrl+7/8/9`, `Ctrl+Alt+7/8/9`)**: ours are key-aware from the notation; there is
  no accidental action to bind.
- **Barre, slap/pop, wah, volume swell, tremolo bar (`Shift+I`, `$`, `)`, `Ctrl+Alt+C/O`,
  `Alt+</>`, `Ctrl+Alt+V`)**: not in our model yet; ours are `Shift+T` (tapping) and `W` (whammy).
- **Move the selection up/down (`Alt+Up/Down`), next/previous staff (`Tab`/`Shift+Tab`)**: the
  Alt+arrows are step entry, and `Tab` is egui's focus key.
- **Copy last beat (`C`), triplet feel (`Ctrl+/`)**: `C` is step entry; the feel is a dialog.

### 7.3 Deliberately not carried over (ours is already better for tablature)

`Ctrl+1..7` (note values), `A`/`B`/`N`/`G`/`H`/`S`/`V`/`W` (techniques; GP8 uses different
letters), `Delete`/`Backspace` (ours deletes the selection or note), `+`/`-` (ours already
matches GP8's direction: `+` shorter, `-` longer), arrows (cursor), `Home`/`End` (bar bounds),
`Insert`/`Ctrl+Insert` (ours: beat/bar; GP: bar/beat), `Ctrl++`/`Ctrl+-` (zoom, the same).

**Method when you approve.** Add the line to `DEFAULT_KEYMAP` in `crates/gscore-edit/src/keymap.rs`,
add or reuse the `ActionId`, update the shortcut sheet (`app/shortcuts.rs`) and `docs/usage.md`,
and add a test in `crates/gscore-edit/tests/test_keymap.rs` that the chord resolves to the
action and does not collide with an existing one. Existing users' overrides are unaffected.

---

## 8. Appendix — original notes and where they landed

- Drag hand-set markers → A1
- Add-marker icon becomes a dialogue → A2; points in between → A3
- Audio and video as grid rows; may both sound → A4 + 1.3
- Relative audio path for SVN → A5
- No notification on every automatic sync → A6
- Show-video icon to the grid header; video sync in the waveform menu → A7
- Disabled audio dims instead of hides → A8
- Alternative YouTube videos → A9 + 1.4
- Shift-click selection + test → B3
- Tab menus, empty strip menu, Save All, drag reorder → B4
- Vertical screen view uses the width → B5
- Recovery on window X; duplicate tab after restore → B1
- Video stutters when a dialog opens → B6
- Updates replace themselves → C
- Transpose +/− order → B12
- "Check this version" result in a notification → B7
- Tuner and page preview in WASM → B10
- Loading spinner instead of "not keeping up" → B8
- Unreadable save loss message → B2
- New section missing; Shift+Insert; GP8 shortcut suggestions → B13 + section 7
- Web version stuck on 4.1 → B9
- Grid dB typing; double-click volume reset → B11
- M28 planning document for real audio input → D
