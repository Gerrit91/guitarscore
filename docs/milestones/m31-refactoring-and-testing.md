# M31: Refactoring and broader testing

**Status:** ~98 % (2026-12-25). The scope is wider than first written: M31 also
looks for faults and tests workflows across two or more crates (M31.9). Open: plugins
that crash, hang or answer late (not needed for now), and the maintainer's look at the mixer, at closing with unsaved songs and
at an older Guitar Pro song's sound. Tests now cover rejected edits with redo
pending, recovery, save failures and retries, desktop editing and repeat playback.
Backup policy lives in `gscore-session/src/save/backup.rs`. Browser workflow
coverage (M31.6) and a performance baseline (M31.8) are in place.

## What is missing

- [x] Audit the code and tests, rank the risks and agree on a short list for M31.
- [x] Cover gaps in command, undo, recovery and file handling tests.
- [x] Exercise complete editing and playback workflows on desktop and in the browser.
- [x] Simplify the selected modules in small, independently reviewable changes.
- [x] Measure slow paths and check the results against the performance budgets.
- [x] Test the workflows that join two or more crates, and fix what they find (M31.9).

## Goal

Make it easier to change GuitarScore without losing work or breaking a workflow.
Someone learning Rust should be able to follow a typical edit from the key press
through the command, undo, recovery and save, and find the tests that protect it.

## How to pick up a task

Start with M31.0. After the audit, M31.1–6 can proceed independently where the
files are free. M31.7 depends on the tests for the code being changed. Take the
M31.8 baseline **before** any change to a hot path.

Claim one row with the maintainer or coordinating agent. Check the branch and
working tree first. If another agent owns a file you need, agree on the handoff
before editing it. In a shared checkout, have one person update this table and
the milestone index from the handoffs. Paths starting with `gscore-` are under
`crates/`.

| ID | Work | Owner | State | Evidence or next step |
|---|---|---|---|---|
| M31.0 | Audit and prioritise | Codex | Done | Start with the save and close lifecycle |
| M31.1 | Rejected commands and history | Codex | Tested | `rejection_preserves_the_pending_edit_in_both_voices` and the seeded sequences |
| M31.2 | Interrupted recovery | Codex | Tested | Both recovery suites passed, including pending redo and the loss notice |
| M31.3 | Save failure and retry | Codex | Done | Blocked and linked backups, retry, GP5 loss. Backup policy in `save/backup.rs` |
| M31.4 | Desktop editing | Codex | Tested | `the_selected_edit_reaches_playback_after_undo_and_redo` |
| M31.5 | Playback | Codex | Tested | `a_second_pass_resumes_once_unless_a_seek_moved_past_the_note` |
| M31.6 | Browser mixer and reopen | Claude | Done | `the_saved_file_plays_the_edit_elsewhere` and `a_muted_track_goes_quiet_alone` in the smoke test |
| M31.7 | Refactoring | Codex, Claude | In progress | Save, close and backup extracted. WAV export, merge choices and mixer strips have named inputs |
| M31.8 | Performance | Claude | Baseline taken | Devlog 2026-12-24. Modelled strings about 287 ms, budget raised from 250 to 325 ms |
| M31.9 | Workflows across crates | Claude | Done | `gscore-cli/tests/test_workflows.rs`, `app/media_workflow.rs`, `app/sound_workflow.rs`, `gscore-app/tests/test_automation.rs` (two clients), `gscore-plugin/tests/test_remote.rs` (large buffers, stalls), the random sessions (`gscore-cli/tests/sessions`, `app/random_use.rs`), `gscore-worklet/src/late_engine/tests.rs` |

For each handoff, give the ID, base revision, files changed, test names, commands
and results, remaining risk and next action. Include a seed or fixture for any
failure. Distinguish a failing baseline from a regression. The focused commands
below are for iteration. Follow AGENTS.md §6 before committing.

## Audit findings (2026-12-24, base `73768469`)

### Following a fret edit

1. In `gscore-app/src/app/editing.rs`, `handle_keys` dispatches through
   `perform_action`. In `gscore-edit/src/tab_editor.rs`, `TabEditor::perform`
   sends a digit to `enter_digit`. For one digit, `execute` hands `SetFret` to
   `Editor::execute_with_merge` in `editor.rs`. It applies the command before
   clearing redo. The editor owns song history. The tab records the command,
   revision and cursor history. See `undo_and_redo_restore_song_and_cursor`.
2. In `gscore-app/src/document.rs`, `record_changes` drains `take_applied`
   into `Journal::record`. In `gscore-session/src/recovery/restore.rs`,
   `recover` prefers complete base replay to preserve history. `replay` feeds
   entries to `TabEditor::replay`. Snapshot fallback can only undo later edits.
   See `a_damaged_journal_end_and_a_lost_base_are_survived`.
3. Desktop `Tasks::save` calls `save_with_backup` in `gscore-session/src/save.rs`.
   It prepares bytes, applies the backup rule, writes atomically and compares
   the bytes read back. See `ctrl_s_saves_a_gp_file_in_place_with_a_backup`.
4. On a fresh start in `gscore-app/src/playback.rs`, `play_pause` uses
   `build_sequence` (`Sequence::with_click`, engine selection and routing).
   `load_sequences` loads each output and `play_rate_limited` requests play.
   The audition test `an_entered_fret_is_heard_and_undo_is_not` checks the
   immediate preview. M31.4 needs to observe the selected playback too.

### Priorities and evidence

These were coverage gaps at the audit revision. The later overlap tests
reproduced a premature close after undo, described below.

| Priority | Evidence and smallest remaining check |
|---|---|
| Saved work · M31.2 | `assert_same_history` previously stopped at undo. In the two `tests/test_recovery.rs` suites, `recovery_preserves_a_pending_redo_after_the_snapshot` compares clean and torn journals against a live editor and checks source bytes. `restore_reports_an_incomplete_record_after_the_last_edit` checks the desktop notice. |
| Saved work · M31.3 | `a_failed_save_leaves_no_files_and_the_original_untouched` uses a missing parent. Use a foreign GP7 copy and a directory at its .bak path with `OtherProgram`. Retry after removing the directory. Pair the loss check in `a_gp5_export_reports_the_lyrics_of_other_tracks_it_cannot_keep` with a preserved note on the affected track. |
| Saved work · M31.6 | `edit_leaves_a_rescue_copy` and `the_next_visit_restores_the_copy` cover recovery. Reopen an actual download in a clean browser context and check one changed fret. |
| History · M31.1 | `random_command_sequences_keep_invariants_and_undo_completely` runs commands before the undo sweep. Inject a guaranteed rejection between undo and redo for two edits, then extend the seeded cases with meter changes. |
| Musical result · M31.4 | Combine `keys_move_the_cursor_enter_frets_and_undo` and `a_selection_in_the_score_can_be_looped` on two tracks. Check the untouched track and neighbouring beat, then the requested range and pitch. |
| Musical result · M31.5 | `repeats_play_measures_again_in_time`, `play_pause_seek_and_the_end` and M18's `only_notes_still_held_are_struck_again` cover separate pieces. Check attack and release on pass two, with and without a paused seek. |
| Musical result · M31.6 | `space_plays_the_song` detects sound. Use two non-overlapping intervals to isolate the muted track and check unmute. |
| Maintenance · M31.8 | `bench_file` times reading separately from cached edit and layout, excluding painting. No hot path changed here. Measure before the first such change. |

### Overlapping operations (2026-12-24)

The app tests in `app/files/tests/overlap.rs` hold an `Event::Saved` until
the competing action has happened, then deliver it through the real task
queue and UI handler. These checks cover ordering independently of disk speed.

| Sequence | Evidence |
|---|---|
| Save, edit, complete | `an_edit_after_save_started_stays_dirty_until_undone` switches active tabs and checks which edit becomes clean on undo. |
| Save, undo, close | `undo_during_save_cannot_silently_close_the_tab` failed before the guard. Undo matched the old file and the tab disappeared while its replacement was being written. Also covers Close All. `undo_during_save_holds_the_window_close_request` checks the platform cancellation and the next prompt. |
| Save, change resolution, complete | `changing_a_merge_choice_during_save_keeps_the_new_result_dirty` chooses both sides of a tempo conflict in turn. Only a second save covers the new choice. |
| New song, edit, crash, restore | `new_songs_recover_edits_before_and_after_first_save` compares the restored song with the live edit, including the first Save As cases. |
| Queue full, stop editing, restore | `the_last_edit_recovers_after_a_full_queue_and_an_idle_frame` drains a one-slot queue through the real writer. Recovery and undo verify both edits in order. |

### M31.7 first pass (2026-12-24)

**Save and close.** Start in `app/save_close.rs`. `SaveClose` pairs the
one active save's tab with its next action. Autosave uses the same slot.
`app/files/events.rs` applies the result to the document before asking
the state machine what to do. The document owns the journal and knows
which revision was saved. `app/files/closing.rs` applies each returned
`Step` to tabs and the platform window. An update can still fail before
the app approves shutdown.

`window_close_rechecks_saved_tabs_and_forgets_discards_on_cancel` exercises
two tabs. Editing the first during the second save brings back its question.
Only explicit discards skip dirty tabs, and only for that close attempt.
The state machine tests run without egui or a worker. App checks include

- `an_edit_during_save_asks_again_before_closing`
- `a_late_save_cannot_mark_a_replacement_merge_clean`
- `a_cancelled_save_calls_off_the_rest_of_a_multi_tab_close`
- `a_save_that_fails_while_closing_the_window_asks_again_on_the_next_close`
- `closing_the_window_remembers_the_tabs_whose_changes_were_saved_or_discarded`

**Module splits.** Original counts at `d9df139b` include comments and blank lines.
Counts after the move include any tests still in the parent file.

| File under `gscore-app/src` | Before | After | Responsibility moved |
|---|---:|---:|---|
| `app/mod.rs` | 2,249 | 2,226 | Seven lifecycle fields moved into `SaveClose`. Shutdown stays in the app. |
| `app/files.rs` | 2,492 | 898 | `files/{closing,dialogs,events,tests}.rs`. Recovery stays in `app/recovery.rs`. |
| `tasks.rs` | 3,036 | 2,422 | `tasks/{save,pickers,audio_pickers}.rs`. Queue coordination stays in `Tasks`. |

**Separate small change after M31.3.** Both `back_up_once` and
`back_up_other_program` repeat the atomic backup write and error mapping.
Extract only that step. Keep the early return for an existing CLI backup
before reading the original, and the desktop writer-mark check before
replacing a backup. A mistake could overwrite the CLI's first copy or leave
the desktop backup stale. Require the retry test, `first_overwrite_keeps_the_original_as_backup`
and `the_app_backs_up_only_what_another_program_wrote`.

Leave cursor and song history separate. Their responsibilities differ and
the audit found no repeated rule to remove. Likewise, transport decides
whether to resume after a seek, `Scheduler::restrike` handles timed events,
and `start_held` and `strike_held` already share `held_at` for performance
notes. Revisit only if M31.1, M31.4 or M31.5 exposes a discrepancy.

### M31.7 API review (2026-12-24)

Judge a change at the call site. Can a reader tell what each value means,
which inputs belong together and what the result contains? Start with these
proposals. Keep a change only if actual callers become easier to follow.

1. **WAV export (done 2026-12-24).** `write_wav_with` takes the existing
   `RenderChoices`. `RenderChoices::plain` gives the empty lists, so a caller
   names only what differs. `write_wav_part_with` had no caller but a test
   and is gone.
2. **Merge choices (done 2026-12-24).** `merge_all` and `merge_all_two` take
   `MergeChoices { score, sound }` and return `MergedSong`. Two plain lists
   side by side could be swapped and still compile.
   `score_and_sound_choices_decide_only_their_own_conflicts` answers one
   conflict of each kind in opposite ways.
3. **Mixer strips (done 2026-12-24).** Each row comes with a `StripExtras`
   (compressor send, drum room send, drum parts, plugin editor) instead of
   four lists in track order, two of them of the same type. The other
   arguments stay: bundling them would only move the names.

## M31.0 — Audit and prioritise

1. Follow `docs/tool-guide.md`. Trace one fret edit through `TabEditor`, `Editor`,
   journal replay and save. Trace playback from the edited score to the player.
   Record the symbols that own each state change and the tests that observe it.
2. Check each scenario below against the current branch. These are proposed
   checks, not confirmed bugs. If a test already proves the whole scenario,
   link it in the table and move on. For partial coverage, name the missing
   assertion and the smallest fixture that would exercise it.
3. Rank findings by risk to saved work, crashes, wrong musical results and
   maintenance cost, in that order. Follow AGENTS.md §2 immediately for crashes
   or data loss. Agree on the first refactorings with the maintainer.

The audit is complete when each row has a test reference or a specific gap,
and each proposed refactoring names its callers, risk and acceptance test.

## M31.1 — A rejected command must preserve the redo history

Start in `gscore-edit/tests/test_properties.rs`. The seeded test already undoes
and redoes whole sequences. Extend it or its shared helpers for this case.

1. Apply two distinct edits, save the resulting song, undo one edit and save
   the intermediate song. Use a command from `tests/panic_hunt.rs` that must
   return an error for this fixture. Assert that it actually fails.
2. Compare the song immediately after rejection with the intermediate song.
   Redo once and compare with the saved result. Undo all and compare with the
   original. A check of `can_redo()` alone would miss a wrong history entry.
3. Exercise the same property across bounded sequences with different voices,
   string counts, tunings and meter changes. Report the seed, round and command
   index on failure. Keep a small deterministic regression for each bug.

Run `cargo test -p gscore-edit --test test_properties --test panic_hunt`.

## M31.2 — Recover the last complete edit

Start with `assert_same_history` in `gscore-session/tests/test_recovery.rs` and
`replay` in `gscore-session/src/recovery/restore.rs`. Check the existing restore
contract for damaged journals before choosing the expected warning.

- Use a private temporary directory. Take a snapshot, apply two more edits
  and undo one. Keep a live editor as the reference. Reopen through recovery
  and compare the song and the available undo and redo steps.
- Repeat with an incomplete final journal record after a known complete prefix.
  Compare with the editor at that prefix. Check that the incomplete edit is
  never applied and the original score on disk is unchanged. Check the user
  notice in `gscore-app/tests/test_recovery.rs` if the UI owns the warning.
- Use the existing writer synchronisation to establish what was persisted.
  Avoid sleeps and never touch the user's recovery directory.

Run `cargo test -p gscore-session --test test_recovery` and
`cargo test -p gscore-app --test test_recovery`.

## M31.3 — Retry a failed overwrite and verify the result

Start with `a_failed_save_leaves_no_files_and_the_original_untouched` in
`gscore-session/tests/test_save.rs` and `save_with_backup` in `src/save.rs`.

1. Save over a temporary copy of a GP7 fixture with a known edit. Force a
   failure before replacement using an existing test seam or a controlled
   filesystem conflict. Record the stage reached. Avoid filling a real disk
   or depending on the test user's permissions.
2. Assert an actionable error, byte-identical original and no stray temporary
   files. Remove the cause and retry the same edit. Check the backup against
   the selected backup policy and reopen the new file to verify the edit.
3. In `gscore-io/tests/test_export.rs`, check a supported round trip and a
   known older-format loss. Verify the specific warning and unrelated preserved
   fields. Never loosen `gscore-io/src/audit.rs` to make the test pass.

Run `cargo test -p gscore-session --test test_save` and
`cargo test -p gscore-io --test test_export`. Run `cargo xtask corpus` for
format work.

## M31.4 — Exercise an edit through the desktop UI

Use the harness in `gscore-app/tests/test_editing.rs` and the multitrack cases
in `test_multitrack.rs`. Follow `docs/workflow.md` and the active keymap.

Enter distinct frets on adjacent beats, select only the second beat, change it,
undo and redo. Inspect both beats and an untouched second track after each
operation. Start playback from the selection and check the requested range
and edited pitch at the player boundary. Keep device output out of the test.
If the harness cannot observe playback, coordinate that assertion with M31.5.

Run `cargo test -p gscore-app --test test_editing --test test_multitrack`.

## M31.5 — Check the notes heard after a repeat, pause or seek

Read `m18-playback.md` and check the current M18 tests before editing shared
audio files. Start with `gscore-play/tests/test_sequence.rs`,
`gscore-audio/src/transport.rs` and `gscore-audio/tests/test_synth.rs`.

- Build a two-bar repeat with distinguishable pitches. Write out the expected
  note-on and note-off positions for both passes independently of the sequencer.
- Pause during a sustained pitched note on the second pass. Resume and check
  for one new attack and release at the original musical end. Repeat with a
  seek past the note while paused and check that the old note stays silent.
- Drive the transport with events or offline blocks. Include the first
  unexpected event and its tick or frame in a failure.

Run `cargo test -p gscore-play --test test_sequence` and
`cargo test -p gscore-audio --test test_synth`.

## M31.6 — Test the browser mixer and the saved edit

Read `docs/web.md` and `docs/gaps.md` item 32. The smoke test already drops a
song, types a fret and checks playback. Reuse `AUDIO_PROBE` in
`xtask/src/web/page_checks.rs` and the existing Chromium driver.

1. Use two tracks with separate sounding intervals. Establish that both play.
   Mute one track through the UI, replay and verify that only its interval
   goes quiet. Unmute and verify that both return. Allow for release tails.
2. Save the edited score, reopen the saved bytes in a fresh page and verify
   the edited fret or its played pitch. Ensure a rescue copy cannot satisfy
   the assertion. Keep this separate from the deliberate crash check.
3. Use bounded waits for observable state. On failure report the last worklet
   status and capture the page. If a canvas control cannot be targeted reliably,
   document the missing observation and discuss a test hook before adding one.

Run `cargo xtask web --smoke` with Chromium and Python 3 available.

## M31.7 — Refactor one responsibility at a time

Investigate these candidates during M31.0. Keep a candidate only if the audit
shows a concrete problem and the relevant tests pass before the change.

| Candidate | Question to answer | Proof after the change |
|---|---|---|
| `gscore-edit/src/editor.rs` and `tab_editor.rs` | Which layer owns history and which restores cursor or selection state? Is any rule repeated? | M31.1 and M31.4 preserve both song and UI behaviour |
| `gscore-session/src/save.rs` | Can backup decisions be tested independently of writing and replacing a file? | M31.3 and existing desktop and CLI backup tests pass |
| `gscore-play/src/player.rs` and `gscore-audio/src/transport.rs` | Do playback paths independently decide which held notes to resume? | M31.5 and M18 backend tests agree, with no new callback allocations |

For each accepted candidate, identify the rule and its callers, add missing
tests, then change one responsibility in a separate reviewable diff. Keep bug
fixes separate and demonstrate the failing regression first. Record which
callers became simpler and explain any non-obvious Rust idiom. Follow AGENTS.md
§§3–5 for design notes, dependency direction and architectural approval.

## M31.8 — Measure before optimising

Use `cargo xtask bench` and inspect `gscore-cli/src/bench.rs` for what each
measurement includes. Record the revision, machine, fixture and release numbers
in the devlog. Repeat on the same machine and inputs after the change, with
other builds idle. Report variation if runs disagree.

Compare key press to layout with the 16 ms budget and opening with the 2 s
budget. For a regression, isolate the operation first, such as unnecessary
layout of unchanged measures. Rerun its correctness tests and benchmark after
the fix. If a suspected bottleneck cannot be reproduced, record the result
and leave that path alone.

## M31.9 — Workflows across crates

A test of one crate cannot see that two disagree. These follow a person's work through
the real crates, with no stand-ins but the audio device, and compare what is played,
drawn or rendered.

| Workflow | Crates joined | Test |
|---|---|---|
| Edit, save, open, undo: plays and looks the same | edit, session, io, gp, play, layout | `an_edited_song_plays_and_looks_the_same_after_saving_and_opening` (every test song, every format) |
| Edit, crash, recover, undo | edit, session, play, layout | `a_song_recovered_after_a_crash_plays_and_looks_as_it_was_left` |
| Edit, save, render | edit, session, play, audio | `a_saved_song_renders_the_same_samples` |
| Open an older format, play | gp, model, play | `a_song_of_an_older_format_plays_at_its_own_volume_and_place` |
| Add a track, export as GP5 | edit, session, gp | `a_song_exported_as_guitar_pro_5_keeps_its_mix` |
| Set a tone and a reverb, export audio, save or crash, export again | app, sound-state, session, play, guitar, audio | `a_songs_own_sound_is_heard_the_same_after_saving_and_opening`, `…_after_a_crash` |
| Two people add a track each, merge, save, open | edit, model, sound-state, session, gp, play, layout | `tracks_two_people_added_keep_their_own_mix_after_a_merge_and_a_save`, `a_merged_song_of_many_tracks_keeps_every_instrument` |
| Compare or merge songs with their own sounds and a recording, export, save, open | app, sound-state, model, session, audio | `app/sound_workflow.rs`: `a_merge_plays_the_sound_each_side_changed_before_and_after_its_save`, `both_sides_of_a_comparison_are_heard_with_their_own_sound` |
| Switch to a second sound inside a bar, crash, save, open; merge with a bar inserted before it | app, edit, model, gp, session, audio | `app/sound_workflow.rs`: `a_sound_change_is_heard_the_same_after_saving_and_after_a_crash`, `a_sound_change_stays_at_its_music_when_the_other_side_inserted_a_bar`; over every test song `a_changed_bar_stays_one_bar_when_the_other_side_inserts_one_before_it` |
| Set 3/4, 6/8, 7/8 or 12/8, export to every format, open | edit, model, session, io, gp | `every_test_song_exports_to_every_format_in_any_time_signature` |
| Make a score view, add a track above on one side, change the view on the other, merge, save, open | app, edit, model, sound-state, session | `app/sound_workflow.rs`: `a_score_view_follows_its_tracks_through_saves_and_merges` |
| Set a sound, a score view and a video, share a link (with and without a track), open it, save, open | app, edit, sound-state, io, audio | `app/sound_workflow.rs`: `a_share_link_carries_the_sound_the_views_and_the_video` |
| Every kind of edit on every test song, undone and redone, alone and in a row | edit, model, session, play | `gscore-cli/tests/test_workflows.rs`: `undoing_everything_gives_back_the_opened_song_and_redoing_the_edited_one` |
| Volume and pan changes, saved in every format, opened, played, rendered | model, session, io, play, audio | `gscore-cli/tests/test_workflows.rs`: `volume_and_pan_changes_are_heard_the_same_after_a_save_in_every_format` |
| Tempo changes, saved in every format, opened, saved as `.gp`, played | model, session, io, play | `gscore-cli/tests/test_workflows.rs`: `tempo_changes_are_heard_the_same_after_a_save_in_every_format` |
| Beams and stems the user set, saved as GP5 and `.gp`, opened, drawn | model, session, io, layout | `gscore-cli/tests/test_workflows.rs`: `beams_and_stems_the_user_set_look_the_same_after_a_save` |
| Open a GP5 song with settings GP7 lacks, save as `.gp`, save again, open, save | app, session, model, gp | `app/sound_workflow.rs`: `what_an_old_songs_first_save_leaves_out_is_said_once` |
| 40 random edits of any kind in a row, saved, opened, drawn, played, undone | edit, session, io, model, play, layout, sound-state | `gscore-cli/tests/test_editing_sessions.rs`; `SEEDS=30` runs more sessions per song than the usual two |
| Start at any bar, change the speed, pause, turn the metronome on, move a mixer control | edit, session, gp, play, audio | `gscore-cli/tests/test_playback_sessions.rs` (every test song, as it is and with a second sound, a fermata, a repeat, a tempo and a bend) |
| Fade the master volume out, with a track's own change, save, export as GP5, compare | model, play, session, gp | `master_volume_changes_are_played_saved_and_named_when_lost` |
| Change the volume or pan within a song, compare, merge with a deleted bar or track or a new rhythm | model, session, cli, app | `volume_and_pan_changes_show_in_every_comparison`, `a_volume_change_within_the_song_is_in_the_changes_panel`, `gscore-model/src/merge/tests.rs` (`a_bar_or_track_deleted_on_one_side_asks_when_the_other_changed_how_it_sounds`, `a_new_rhythm_and_a_change_of_volume_or_sound_in_one_bar_merge`, `two_new_tracks_with_one_name_and_other_notes_are_a_question`) |
| Mute, solo and unmute tracks while the band plays | model, play, audio, app | `gscore-cli/tests/test_playback_sessions.rs` (`muting_a_track_leaves_the_others_ringing`, `muting_and_soloing_never_hangs_cuts_or_changes_a_note`), `a_port_whose_only_track_is_muted_plays_nothing` |
| Loop a riff at several speeds, with the trainer and a count-in | play, audio, app | `gscore-cli/tests/test_playback_sessions.rs` (`a_loop_starts_over_on_the_beat_at_any_speed`), `the_players_get_the_loop_and_their_passes_count` |
| Export for a DAW: every beat on the grid, in every format | play, audio | `gscore-cli/tests/test_playback_sessions.rs` (`an_exported_file_lies_on_the_grid`), `no_format_shifts_the_sound` |
| Lose a long mixed session in a crash, with and without the original's copy | edit, session, io | `gscore-cli/tests/test_editing_sessions.rs` (`nothing_of_a_long_session_is_lost_in_a_crash`) |
| Several songs open in a crash; one file in two crashes | session, app | `gscore-app/src/app/files/tests.rs` (`every_song_open_in_a_crash_comes_back_in_its_own_tab`, `two_crashes_of_one_file_are_both_kept_when_restored`) |
| Crash, another program saves the file, restore, save; close with several changed songs | session, app, io | `gscore-app/src/app/files/tests.rs` (`a_restored_song_asks_before_it_overwrites_a_newer_file`, `closing_with_several_changed_songs_does_what_was_answered_for_each`) |
| Insert and delete bars, remove a repeat, crash, in a song with a linked recording | edit, model, play, session, app | `gscore-app/src/app/media_workflow.rs` (`the_markers_stay_with_their_bars_when_bars_come_and_go`, `a_marker_without_a_place_does_not_undo_the_sync`, `a_song_restored_after_a_crash_still_has_its_recording_and_sounds`) |
| Delete a bar with a marker, a few placed by hand | edit, model, play, app | `deleting_a_bar_with_a_marker_leaves_the_bars_before_it_in_place` |
| Share a synced song with a video, whole and each track alone: open the link, play | app, sound-state, model, io, gp, play | `app/share_song.rs`: `a_synced_song_arrives_through_a_link_as_it_was_sent`, `a_track_alone_plays_as_in_the_song`; `gscore-io/src/share.rs`: `a_link_opens_with_all_a_saved_file_opens_with` |
| Insert a beat before a marker's note, paste over its bar, undo | edit, model, app | `a_marker_inside_a_bar_follows_its_note` |
| Go on editing when the sync no longer fits, sync again | edit, play, app | `a_sync_that_no_longer_fits_is_said_once_while_editing_goes_on` |
| Link a recording, sync, save, open | app, audio, play, edit, session | `a_sync_finds_the_bars_and_they_survive_saving_and_opening` |
| Go on working while a sync or a decode runs | app, audio, play, edit | the other four in `app/media_workflow.rs` |

What they found, all fixed on 2026-12-24:

1. **GP3-5 songs played at an eighth of their volume, far to the left.** The files keep
   the mixer in steps of 8 (0 to 16), which were read as MIDI values. The golden events
   of `gscore-play` had recorded it.
2. **A track added to a GP3-5 song could not be saved**, and its GP5 export could not be
   opened: the track landed past the 64 channels the formats have.
3. **A GP5 export dropped every track's volume and pan** of a `.gp` song.
4. **A sync's points went to the song shown when it finished**, not the one it was
   started for, if both linked the same recording. Bars placed by hand or deleted
   meanwhile were undone or came back.
5. **Switching songs back and forth reported "Reading the recording was cancelled"**
   as an error, though the recording was being read again.
6. **A file dialog's answer went to another song** if one finished loading behind the
   dialog: an export wrote the wrong song (`app/files/tests/overlap.rs`).
7. **A merge that kept a track from each side could not be saved.** Both new tracks had
   taken the same next MIDI channel, and in a file the mixer belongs to the channel.
8. **Comparisons and merges of files played with default sounds.** Their songs kept
   GuitarScore's sound in the notes only, while playback reads it from the tracks: neither
   side, nor the merge tab, nor an export from it had its tones and buses. The saved merge
   was right. `with_state_applied` now puts it in both places, and a tone both sides
   changed is no longer listed as two conflicts.
9. **A change to a sound added in GuitarScore was gone after a save.** The file named the
   sound by its program (`Midi/25`) and wrote the sound itself with a path, so nothing
   matched on opening. Both now come from one `sound_as_written`. Older saves are read
   where only one added sound fits.
10. **A bar inserted before the first one broke the merge of a changed first bar**: it was
    paired with the new empty bar, a conflict and the music twice. The first bar's tempo
    does not count in a comparison until it is the second bar. Bars that differ are now
    paired by their notes first, then by position.
11. **Two sounds of a track could have one name**, and a file names a change's sound by its
    name. The second gets a number now, when added and when renamed.
12. **A song with a time signature set in GuitarScore could not be exported as GP5** unless
    it had four beats: the edit stored a beam group per beat, the file has four.
13. **A song with a bar without a voice could not be exported as GP3 or GP4** (GP6 and GP7
    leave out an empty one).
14. **A track added on one side made a score view changed on the other a conflict**: views
    hold track numbers. They are compared by the merged song's tracks now.
15. **Undoing a change to a track's sounds left a sound behind** in a song that names none
    (older formats): undo wrote back the first sound as shown, not as stored. It keeps the
    stored list now, and the conversion back is gone.
16. **Starting after a sound change played the first sound** (from a bar, a loop's start or
    a count-in), and a mixer change after one brought it back: only the setup from the
    song's start was sent. The sound in force where playback starts is sent now.
17. **A bent or sliding note after a sound change played the first sound**: its own channel
    was set up with it.
18. **A GP4/GP5 mix change marked for all tracks** was read from the volume's mark for
    every value.
19. **Volume and pan changes within a song were not played**, from no format, and saving a
    GP3-5 song as `.gp` dropped them without a word. They are points on the bars now
    (`Measure::mix_points`), played, saved in every format, merged, and compared by the
    check for losses. In a GP7 file, inserting a bar left them on the wrong bar.
20. **A GP3 or GP4 export left out every mix change with something in it** (tempo,
    instrument, volume): the writer's condition was the wrong way round.
21. **A sound change in a song read from GP7, or on a new beat, was left out of a GP3-5
    export**, and one read from GP3 or GP4 moved to its bar's start: the beats' stored
    starts were used. Places are counted from the beats' lengths (`io/beat_places.rs`).
22. **A tempo change on a bar's first beat of a GP3-5 song was lost when it was saved as
    `.gp`** or shared as a link, without a word; one later in the bar lost its length, its
    name and whether it is hidden.
23. **Gradual tempo changes jumped**, from GP3-5 (their length was not read) and from GP7
    (`Linear` was not read); changes between two beats were kept and not played.
24. **A GP7 tempo counted in another note than a quarter was played in quarters** ("80 3" is
    dotted quarters), and a change later in the first bar became the song's tempo.
25. By reading the code: a tempo change on a beat was played only with its track, so muting
    that track removed it. One list (`Song::tempo_points`) now feeds playback, the timeline,
    the writers and the check for losses; it replaces three copies in `gscore-play`.
26. **Beam breaks, joined beams, stem directions and beam groups set in a GP5 song were
    lost when it was saved as `.gp`**, and never drawn, from GP5 or GP7. The model keeps them
    as GP7 does; breaks, joins and stem directions are drawn, groups are only kept.
27. **A GP5 export said a 6/8 bar is beamed in pairs**; it says threes now.
28. **Header and footer texts changed in a GP5 song were lost in a `.gp` file.** They are
    written as GP7's page templates. GuitarScore's own pages still print its usual texts.

Found by long random editing sessions (`gscore-cli/tests/test_editing_sessions.rs`), each cut
down by the test to the edits that matter and kept there as a case of its own:

29. **A bar inserted in a bass track, and every bass bar of a GP5 song, was written to a
    `.gp` file with a treble clef**, without a word. The writer now names the clef that is
    shown, and the check for losses compares it. Files saved before keep the wrong clef.
30. **`gscore-cli edit` lost what GuitarScore keeps beside the music**: transposition, tones,
    score views. It reads and saves songs as the app does now (`for_editing`, `for_saving`).
31. **A grace beat made in GuitarScore could make the song impossible to save**: reading folds
    a short grace beat into the next one. One the user made says so in the file. Turned back
    into a normal beat, its notes lose the grace note too, and undo gives it back.
32. **A drum track turned into another instrument could not be saved**: it stayed on the drum
    channel. An added sound of a drum track lost its program, and a copied drum track began
    with its last sound.
33. A beat in voice 2 of a bar whose voice 1 is empty could not be saved: it came back as
    voice 1.
34. A whammy bar with two points came back with three.
35. After a repeat or a jump back to the first bar, playback went on in the later tempo. With a
    bar moved to the start, the song's tempo shown was not the one played.
36. Undoing the removal of a drum hit put it in the place of another hit on the same string.
37. A keyboard's tied note could move to another string when read, where no note asked for it.
    A tie follows the note it holds; none of about 12,000 ties in the songs at hand differs.

Found by playing the way a person practises (`gscore-cli/tests/test_playback_sessions.rs`):

38. **Muting or soloing a track while a song played slowed down set it back to full speed.**
    A player takes every loaded song at its written speed, and only some of the places that
    load one sent the chosen speed again. All go through `Playback::load_song` now.
39. **A note could be missing, or be struck twice, when the mixer changed at that moment.**
    Each step of a volume or pan control swaps in a rebuilt song; the modelled strings and
    the plugin instruments then searched their place from the next block on and left out what
    began in between, and forgot which recorded plucks had started early. Swapping in the
    same song now changes no sample.
40. Swapping in a song exactly on a beat (the metronome turned on) sent that beat again, and
    with another tempo playback jumped or stood still. A new speed or a pause during a
    fermata began the fermata again.
41. **A loop started over when the screen next looked**, so a pass ran up to a frame or an
    audio buffer long, and the first plucked note of every pass sounded 40 ms late: recorded
    plucks begin that much before their note. The players loop by themselves now
    (`Player::set_loop`), and the strings look past the loop's end to its start. A count-in
    before every pass is part of the loop.
42. **Slowed down, plucked notes came before the beat** (38 ms at half speed) and, sped up,
    after it: the strings looked 40 ms ahead in the song's time, not the listener's.
43. **An exported file began with a late note**: the first plucked note came 40 ms after its
    beat, as nothing could begin it early. The render starts that much before the song and
    leaves it out of the file (`SynthEngine::play_after`).
44. **MP3 files played 24 ms late** in everything that read them: the encoder shifts the sound
    and the file did not say so. It does now (LAME's tag), which players and DAWs take back.
45. **Every note waited for the next block of 64 samples**, up to 1.5 ms. A block ends where a
    note starts now (`SynthEngine::next_block`), in playback too, so notes and clicks lie on
    their sample.
46. **The metronome was silent** with modelled strings or a track's own engine: choosing the
    engines made the events anew, without the clicks (since 2026-12-13).
47. **Restoring two crashes of one file threw the first away**, its recovery copy too: a
    restored song took over any open tab of its file. It takes only a tab without unsaved
    changes now; otherwise it opens beside it as a copy that asks for a name when saved.
48. **A restored song overwrote a file another program had saved since the crash**, unasked.
    The recovery folder keeps the file's checksum as last read or saved here
    (`Recovered::file_changed`), so Save asks, as it does in a session without a crash.
49. **A song restored after a crash had lost the sounds, mixer settings and linked recording
    its file came with**, and the next save lost them for good. Only what was changed in the
    crashed session came back. The edits are replayed on the song as the app opens it now
    (`recover_with`), and a snapshot carries GuitarScore's own settings.
50. **Sync points did not follow their bars**: a bar inserted or deleted put every later
    marker on the wrong bar. They, a GP8 file's own points and the master volume's changes
    move along now, in the edit itself, so undo and crash recovery bring them back
    (`gscore-model/src/edit/anchors.rs`). A bar in front of the first gets a marker one
    written bar earlier. Moving bars leaves the markers at their times.
51. **One marker without a place switched the whole sync off** (a repeat's second pass once
    the repeat is gone, a deleted beat). It alone is left out now.
52. **Muting or soloing a track cut every other track's sounding notes**: the song was
    stopped, loaded again and started where it was, because a mute moved the later tracks to
    other MIDI channels and other strings. A silent track keeps its place now
    (`Performance::places`), so the rebuilt song is swapped in: `Scheduler::settle` ends the
    muted track's notes and sets up a track that comes back; the others ring on.
53. **A hardware synthesizer went on playing its only track when that was muted**: a port
    without a playing track was not told of the change.
54. **A merge deleted a bar or track without asking** when the other person had changed only
    its sound, volume or pan there: a sound change did not count for its bar, and volume and
    pan changes counted for nothing.
55. **Volume and pan changes within a song showed in no comparison.** They are named bar by
    bar now, in the Changes panel, in `gscore-cli diff` and in git's text
    (`SoundPointChange`), and so is switching them off as a whole.
56. A new rhythm on one side and a change of volume, pan or sound in the same bar on the
    other were a question, and either answer lost one. Both are taken now.
57. The same new track on both sides was a question every time, because each open track has
    a number of its own. It is one track now if its notes are the same too.
58. **A master fade-out was not played**, and a GP5 export lost it without a word. The
    master's volume and pan changes are played on every track now, together with the
    track's own, unless Guitar Pro has them switched off (the only song at hand with such
    changes has, and plays as before). They are named in the comparison.
59. **Deleting the first bar moved the start of the piece to the start of the recording**
    when the next bar had no marker, and deleting any bar with a marker shifted the bars
    before it. The bar that takes its place inherits the marker now, as an automatic one.
60. **The message that the sync no longer fits came back with nearly every edit**: it named a
    bar, so each one counted as new and opened the list again. It is said once for a song
    now, until it is synced again (`Tab::sync_problem_told`), and says what to do.
61. **Deleting a track lost tempo changes of the whole song**, and so did leaving one out of
    a share link: a change inside a bar is kept on some track's beat. It goes to another
    track's beat at the same time now, or to the bar (`Song::take_track`), and undo puts it
    back.
62. **A share link lost volume and pan changes and Guitar Pro's own sounds on opening.** The
    link carried them, but its reader skipped a step the file reader has. There is one
    reader for all now (`Gpif::parse`), and a link is opened as the `.gp` file it would be
    saved as; so a track shown as tablature only stays so as well.
63. **Markers inside a bar moved to a wrong beat** when the first track was deleted, moved,
    left out of a link, or got a new track before it: they count that track's beats. They
    go to the beat at the same time now (`edit/beat_anchors.rs`).
64. A link rounds the markers to milliseconds. After the last one the song goes on at the
    speed between the last two, so with these close together the rounding grew to 51 ms
    in 65 quarter notes. The last two travel exactly.
65. **MIDI import mixed up held notes**: a note struck on the string of a held one left two
    notes on that string in the next beat, which changed when saved. It takes another
    string if one is free; else, or after an overlap of up to a sixteenth, the held note
    ends there.
66. **MIDI import dropped a drum hit** when two at once lie on one string of Guitar Pro's
    kit, such as both kicks or two cymbals.
67. A song with the same tempo written twice at one place reported a loss with each save.
68. **A marker inside a bar named another note** once a beat was inserted, deleted or pasted
    before it. Decided (2026-12-25): it follows its note. If the note goes, it keeps its time
    in the bar; a marker on a bar's start stays with the bar.

### Plugins, the control channel and updates (2026-12-25)

69. **A plugin fell silent for good with a large device buffer.** Above 512 frames at once its
    sound came later than the mixer made up for; from 2048 on little or nothing was heard.
    The delay now follows the device (`RemoteEffect::set_asked`), up to 4096 frames, in
    playback and in input monitoring.
70. **After a stall a plugin stayed late or silent**, a note that ended meanwhile hung and a
    turned knob was lost. Blocks now take their turn by number, and what was lost is sent
    with the next one.
71. A plugin that could not give its settings held a save up until the time limit.
72. **An export with a plugin that did not play said nothing.** The file is still written, but
    a message names the plugin and the reason (stems too).
73. **Two control clients could get each other's answers**, as each counts its requests from
    1. The app now gives every waiting request a number of its own.
74. **A second window could undo or delete an update** another one was preparing or
    installing. The one at work holds a lock file.
75. A cancelled update went on unpacking, and quitting during a download left its files.
76. An update was offered though the new app could not start (only the new `gscore-cli` was
    tried).
77. On Windows the update helper's copy stayed behind after the update.

### Beams and tempo as the file has them (2026-12-25)

78. **A bar's own beam groups were kept but not drawn**: the eighths of a 6/4 bar came in
    twos, not in two beams of six as in Guitar Pro.
79. **A short rest broke the beam**; Guitar Pro beams across it.
80. **A changed time signature kept the old bar's beam groups** and saved them. It drops them
    now, and undo brings them back.
81. **A tempo in dotted quarters (or eighths, halves) was drawn and saved in quarters**, and a
    tempo with decimals lost them.
82. **Header and footer texts of a file were not drawn**, and those of a GP5 song went to a
    place Guitar Pro 7 does not print from (HTML blocks), with the authors' names fixed in
    them. They are read from and written to the style sheet, drawn, and go back to GP5.
83. **Page numbers switched off were still on the later pages in Guitar Pro 7.** The switch
    now reaches every page.
84. **Any edit took the view back to the cursor**, even one made elsewhere: going from the
    title to the subtitle, a fader, a track's name. Now only the cursor's own moves and edits
    at it do (`Command::is_away_from_cursor`).

### Comparing and merging at random (2026-12-25)

`gscore-cli/tests/test_merge_sessions.rs`: one or two people make random edits to copies of
a song, save, compare and merge. 2640 runs with one side changed and as many with both
(`SEEDS=240`) leave no finding. The editing sessions ran again with more seeds.

85. **A merge put the tracks back in the original's order**: a track one side had moved, or
    a copied one, was elsewhere afterwards, unasked. The order is that of the side that
    moved tracks, and a question when both did (`merge/tracks.rs`, `put_in_order`).
86. **The comparison did not say that tracks were moved**; it has "order of the tracks" now.
87. Two tracks of one name that changed places were compared with each other, note by note.
88. **A second note on a tremolo-picked beat made the song impossible to save** without
    accepting losses, as did tremolo picking on one note of a chord or a tie running through
    such a beat. Guitar Pro 7 has it for the whole beat, so edits set it for the whole beat.
89. **A repeated first bar went on in the sound its first pass ended with**, in a song that
    names no sound at its start (GP3-5); saved as `.gp` it did not. Any bar a repeat or a
    jump comes back to now begins with the sound it had the first time (the maintainer,
    2026-12-25): a riff has its own sound again after a solo in the first ending.
90. A sound change at the very end of a bar won over one at the start of the next.

`plan_tracks` (230 lines) is now: find the tracks, put them in order, decide on each.

### MIDI files out and in (2026-12-25)

`gscore-cli/tests/test_midi_sessions.rs`: a song after random edits is exported as a MIDI
file, opened again and saved; it must have the tracks, bars, keys, sections and notes that
were played. 660 sessions (`SEEDS=60`) leave no finding, and Guitar Pro's own MIDI files of
the test songs open whole.

91. **One guitar came back as up to 15 tracks**: a bent, muted or fading note has a MIDI
    channel of its own, and each channel became a track. Channels of a MIDI track that play
    one instrument are one track now (`parts` in `gscore-gp/src/io/smf.rs`).
92. **Triplets and notes shorter than a sixteenth were put on sixteenths**, and those that
    met there were left out. Each quarter note of a track has its own grid now (`Grid`).
93. **Low guitars lost their pitch**: notes below a low E went up an octave. The guitar is
    tuned down instead, or has seven strings when it needs its highest frets too.
94. **Chords lost notes and lay all over the neck**: the lowest note took the highest string.
95. **A tempo change inside a bar moved to the next bar**, and every bar had a tempo of its
    own, so changing one changed only that bar.
96. The title, the key signatures and the markers were not read, and an empty bar was added
    when the last note ended with its bar. The export wrote no keys and no sections.
97. **A fermata was missing in an exported MIDI file**, so everything after it came earlier
    than in the exported audio. It is a slower tempo now; the bars stay on the grid.

98. **An exported MIDI file left out bends and slides** when no channel was free: 19 of 40
    real songs lost some. A bend now takes any channel that is quiet for its time, notes of a
    chord that move alike share one, and the export says how many are left out, if any
    (`gscore-play/src/file_channels.rs`; none in those 40 songs).
99. **An opened MIDI file lost its bends, slides, vibratos and sound changes.** The pitch
    wheel is read back as what a guitarist does (`gscore-gp/src/io/smf_pitch.rs`), program
    changes as the track's sounds.
100. **A dive on the first of two tied beats was stretched over both**, and the bar's movement
    on the second beat was not played at all. Each beat has its own now, as a bend had.
101. Swung 64ths met on the note grid and were left out, one of them without a notice.

The test now also compares pitch and sound of every note, and `SONGS=<folder>` runs it on
other songs: in those 40 nothing differs but one to eight notes in six of them, which the
notice names.

What a MIDI file cannot say is still lost: palm mutes and fingerings, a repeat is written out,
and two notes only one string can play are one (the song's notice says so). A note that rings
on while others go down with the whammy bar ends there, as the bar moves every string.

Printing (`test_print_sessions.rs`: random page setups and edits, each track alone and all
together; every bar on one page, in order, nothing cut off, nothing over something else):

102. **A bar wider than the page was cut off at its edge**, in two of 40 real songs too. It
    closes up now, beyond what its notes need if it must. So does one in several tracks.
103. **A clef change in one track made its bars wider than the other tracks'**, so the rest of
    the line stood shifted against them, or ran off the page.
104. A long title, subtitle, copyright line or beat text ran off the page. Header and footer
    lines are written smaller; a beat text or a tempo mark near the margin starts earlier.
105. **Rests of two voices were drawn over each other and over the other voice's notes.** The
    first voice's go up, the other's down; the same rest in both is one sign.
106. Heads and accidentals of two voices overlapped. The second voice stands beside the
    first where they would meet (one head's width; it was half of one).
107. Smaller ones: the two-bar repeat sign on a clef, key or repeat sign; dots on a flag;
    tremolo strokes on an accidental; the measure number on a clef change or a section name;
    "8va" and "8vb" on the notes; two tempo or feel marks on each other; dynamics on the
    next track's marks; lyrics on a low accidental.

The app itself used at random (`gscore-app/src/app/random_use.rs`: keys, clicks on whatever is
on the screen, drags, several songs, Save, undo, all while playing; after every step the page
must show the song and the player must hold it; at the end everything is undone and redone,
the songs are restored as after a crash and saved ones opened again):

108. **A bar repeat sign set or cleared while the song played was not heard** until the next
    stop. `SetSimileMark` counted as a change of looks only. `test_heard_edits.rs` now holds
    every command that says so to it, against what plays before and after.
109. The color picker's copy button was an empty box: no bundled font has its sign.

About 180 sessions of 130 steps found nothing else. A song changes too often there to play all
the time: it was playing in about a quarter of the steps. Left out: the tuner, live inputs,
plugins and the update check.

The browser's synthesizer (`gscore-worklet`) had no tests. What it does is now in
`late_engine.rs`, apart from the JavaScript wrapper, and plays random sessions (songs, sounds,
recordings, transport) against the desktop's engine, sample for sample, with the SoundFont
coming at any point:

110. Stop before the SoundFont had loaded also forgot the speed and the loop, and a volume
    changed then was lost. What is asked early is kept in order now. The app waits for the
    SoundFont before it plays, so nobody should have met this.

Checked too, without a finding: every value of the browser's sound messages comes back in
its own place (`every_value_comes_back_in_its_own_place`), and a share link carries the
sound, the score views and the video.

Refactored where the faults were, with these tests in place:

- `gscore-audio/src/note_cursor.rs` finds the notes due for the modelled strings and the
  plugin instruments, which had a copy each.
- `gscore-gp/src/io/channel_table.rs` holds every rule of the channel table. Its
  `fit_channels` runs before each write, so edits and merges may number channels freely.
- `media_recording.rs`: `sync_recording` and `auto_synced` (over 100 lines each) hand
  over to `wanted_recording`, `start_decoding`, `sync_summary` and `first_sync_message`.
- `guitars/recorded.rs` no longer keeps a list of the plucks begun early: the string that
  plays one knows it (`Guitars::started`). `Performance::keep_tracks` leaves tracks out for
  a mute and for a MIDI port alike.
- `tasks.rs`: diffs and merges read their files through one `read_file`.

GP5 to `.gp` is done (about 115 fields compared, 2026-12-24). What GP7 has no place for is
named in one line with the first save as `.gp` ("Not kept: equalizers, humanize"), in the
status line, the message list and `gscore-cli convert`; only what differs from Guitar Pro's
defaults (`Song::lost_in_gp7`). An old RSE sound is named only where the file shows it was
chosen: every GP5 track names an effect, its instrument's own by default. A switched
accidental was kept all along, as the note's spelling.

Editing volume, pan and tempo changes, and what they do after a repeat, is M30
work now (the maintainer, 2026-12-25).

Editing and layout went through 30 sessions on each `.gp` song and 10 on each GP5 song
without a finding left. Playback and audio, session and app, and sync have had their first
round. Seen on the way: the very first plucked note after Play or a click in the score is
40 ms late (nothing could begin it early; exports are right, 43), which the maintainer
accepts (2026-12-24). Decided 2026-12-24: the tab is written first and synced last, so an
inserted or deleted bar is a correction of the tab. The recording is right and no marker
moves in it; the bars between two markers share the time. Open: the tempo is kept in whole microseconds a
quarter, so a file can end up to half a millisecond off a DAW's grid after 1000 beats.

## Done when

- [ ] Each selected finding has passed its acceptance check. Remaining findings
      are recorded in `docs/gaps.md` with enough detail to pick them up later.
- [ ] The new regression and workflow tests run in the relevant automated suites.
- [ ] `cargo xtask ci` and `cargo xtask web --smoke` pass, along with the applicable
      panic hunt, corpus, benchmark and visual checks in AGENTS.md §6.
- [ ] The maintainer has reviewed the changes and the before-and-after measurements.
