# M31: Refactoring and broader testing

**Status:** planned, 0 % (2026-12-23).

## What is missing

- [ ] Audit the code and tests, rank the risks and agree on a short list for M31.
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
| M31.0 | Audit and prioritise | — | Open | Start with recovery and save |
| M31.1 | Rejected commands and history | — | Planned | Check existing generators |
| M31.2 | Interrupted recovery | — | Planned | Compare replay with a live editor |
| M31.3 | Save failure and retry | — | Planned | Find a deterministic failure |
| M31.4 | Desktop editing | — | Planned | Trace an edit through the UI |
| M31.5 | Playback | — | Planned | Check M18 coverage first |
| M31.6 | Browser mixer and reopen | — | Planned | Check the worklet probe |
| M31.7 | Refactoring | — | Planned | Select candidates in M31.0 |
| M31.8 | Performance | — | Planned | Record release baseline |

For each handoff, give the ID, base revision, files changed, test names, commands
and results, remaining risk and next action. Include a seed or fixture for any
failure. Distinguish a failing baseline from a regression. The focused commands
below are for iteration. Follow AGENTS.md §6 before committing.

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
