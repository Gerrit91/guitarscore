# M31: Refactoring and broader testing

**Status:** in progress (2026-12-24). Tests now cover rejected edits with redo
pending, recovery, save failures and retries, desktop editing and repeat playback.
Backup policy lives in `gscore-session/src/save/backup.rs`. Browser workflow
coverage (M31.6) and performance measurements (M31.8) remain open.

## What is missing

- [x] Audit the code and tests, rank the risks and agree on a short list for M31.
- [ ] Cover gaps in command, undo, recovery and file handling tests.
- [ ] Exercise complete editing and playback workflows on desktop and in the browser.
- [ ] Simplify the selected modules in small, independently reviewable changes.
- [ ] Measure slow paths and check the results against the performance budgets.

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
| M31.1 | Rejected commands and history | — | Planned | Check existing generators |
| M31.2 | Interrupted recovery | Codex | Tested | Both recovery suites passed, including pending redo and the loss notice |
| M31.3 | Save failure and retry | — | Planned | Block the desktop backup path with a directory |
| M31.4 | Desktop editing | — | Planned | Trace an edit through the UI |
| M31.5 | Playback | — | Planned | Check M18 coverage first |
| M31.6 | Browser mixer and reopen | — | Planned | Check the worklet probe |
| M31.7 | Refactoring | Codex | In progress | Save and close extracted. Backup write still proposed after M31.3 |
| M31.8 | Performance | — | Planned | Record release baseline |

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

1. **WAV export.** `gscore-audio/src/wav.rs` takes 11 arguments in
   `write_wav_with` and 12 in `write_wav_part_with`. The latter immediately
   assembles seven of them into the existing `RenderChoices`. Pass those
   choices together. In `gscore-app/src/tone_tool/{measure,mix}.rs`, the
   empty slices would then have names. Check API compatibility before
   changing public signatures. Compare whole mixes and stems sample for
   sample and retain `a_bus_stem_carries_only_what_the_bus_returns`.
2. **Merge choices.** `gscore-sound-state/src/merge.rs` takes two adjacent
   `&[Choice]` arguments in `merge_all` and `merge_all_two`. Swapping score
   and sound choices still compiles. Try named fields for the two sets and
   for the three outputs. Compare the app's initial merge in `tasks.rs`,
   its recalculation in `app/merge/mod.rs` and the CLI's `merge.rs`. Test
   opposite choices for a score conflict and a sound conflict in one song,
   plus `changing_a_merge_choice_during_save_keeps_the_new_result_dirty`.
3. **Mixer strips.** `gscore-app/src/app/grid/mod.rs` passes 13 arguments
   to `strips::strips`. Several collections must agree on track order.
   Try a borrowed per-track view at the point where a row, sends, levels,
   drum parts and plugin editor are matched. Keep mutable UI state and
   returned actions separate. Check `the_mixer_matches_its_snapshot` and
   `a_click_on_a_strip_selects_its_track`, including a folded drum kit.
   Measure frame cost before changing the draw path.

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

## Done when

- [ ] Each selected finding has passed its acceptance check. Remaining findings
      are recorded in `docs/gaps.md` with enough detail to pick them up later.
- [ ] The new regression and workflow tests run in the relevant automated suites.
- [ ] `cargo xtask ci` and `cargo xtask web --smoke` pass, along with the applicable
      panic hunt, corpus, benchmark and visual checks in AGENTS.md §6.
- [ ] The maintainer has reviewed the changes and the before-and-after measurements.
