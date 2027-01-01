//! The recovery journal: what is recorded comes back after a crash, with its undo history;
//! damaged and missing pieces are survived; a killed process is recovered (AGENTS.md
//! "Recovery test").

#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]
#![allow(unused_crate_dependencies)]

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command as Process, Stdio};
use std::time::{Duration, Instant};

use gscore_edit::{Command, TabEditor};
use gscore_model::{
    BeatIndex, BeatPosition, Fret, MeasureIndex, Song, StringNumber, TrackIndex, VoiceIndex,
    differences,
};
use gscore_session::{FoundSession, Journal, RecoveryOptions, discard, find_sessions, recover};

/// Set in the child process of the kill test: its recovery directory.
const CHILD_ENV: &str = "GSCORE_RECOVERY_CHILD";

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("gscore-recovery-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn base_bytes() -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/basic/note_lengths.gp");
    std::fs::read(path).unwrap()
}

fn base_song() -> Song {
    gscore_io::import_guitar_pro_from_bytes(&base_bytes())
        .unwrap()
        .song
}

/// The `i`th edit of a deterministic sequence: a fret on the first beat of a measure.
fn nth_edit(i: usize, measures: usize) -> Command {
    Command::SetFret {
        at: BeatPosition {
            staff: gscore_model::StaffIndex::new(0),
            track: TrackIndex::new(0),
            measure: MeasureIndex::new(i % measures),
            voice: VoiceIndex::new(0),
            beat: BeatIndex::new(0),
        },
        string: StringNumber::new(u8::try_from(i % 6 + 1).unwrap()).unwrap(),
        fret: Fret::new(u8::try_from(i % 20).unwrap()).unwrap(),
    }
}

/// Edits, undoes and redoes on a fresh editor, recording into `journal`.
fn edit(editor: &mut TabEditor, journal: &mut Journal, count: usize) {
    let measures = editor.song().measure_count();
    for i in 0..count {
        editor.replay(nth_edit(i, measures)).unwrap();
        if i % 7 == 6 {
            editor.undo().unwrap();
            if i % 14 == 13 {
                editor.redo().unwrap();
            }
        }
        let applied = editor.take_applied();
        journal.record(&applied, editor.song());
    }
}

fn only_session(root: &Path) -> FoundSession {
    let found = find_sessions(root);
    assert_eq!(found.len(), 1, "{found:?}");
    found.into_iter().next().unwrap()
}

/// Compare pending redos before undoing all edits, including those just redone.
fn assert_same_history(mut expected: TabEditor, mut recovered: TabEditor) {
    assert!(differences(expected.song(), recovered.song()).is_empty());
    assert_eq!(expected.undo_depth(), recovered.undo_depth());
    assert_eq!(expected.redo_depth(), recovered.redo_depth());
    for _ in 0..expected.redo_depth() {
        expected.redo().unwrap();
        recovered.redo().unwrap();
        assert!(differences(expected.song(), recovered.song()).is_empty());
    }
    while expected.can_undo() {
        expected.undo().unwrap();
        recovered.undo().unwrap();
        assert!(differences(expected.song(), recovered.song()).is_empty());
    }
    assert!(!recovered.can_undo());
}

#[test]
fn a_crashed_document_comes_back_with_its_undo_history() {
    let root = temp_dir("crash");
    let source = root.join("song.gp");
    let mut journal = Journal::start(&root, Some(&source), &base_bytes()).unwrap();
    let mut editor = TabEditor::new(base_song(), TrackIndex::new(0));
    edit(&mut editor, &mut journal, 40);
    // While the document is open, no other window may take it.
    assert!(
        find_sessions(&root).is_empty(),
        "a live journal is not offered"
    );
    drop(journal); // as a crash would leave it (without the normal close)

    let session = only_session(&root);
    assert_eq!(session.source.as_deref(), Some(source.as_path()));
    assert_eq!(session.changes, editor.undo_depth());
    let recovered = recover(&session).unwrap();
    assert_eq!(recovered.format, gscore_io::FileFormat::Gp);
    assert!(!recovered.from_snapshot);
    assert_eq!(recovered.lost, 0);
    assert_eq!(recovered.base, base_bytes());
    assert_same_history(editor, recovered.editor);

    discard(&session).unwrap();
    assert!(find_sessions(&root).is_empty());
    assert!(!session.dir.exists());
}

#[test]
fn closed_and_saved_documents_leave_nothing_to_recover() {
    let root = temp_dir("closed");
    // Closed normally: the folder goes.
    let mut journal = Journal::start(&root, None, &base_bytes()).unwrap();
    let mut editor = TabEditor::new(base_song(), TrackIndex::new(0));
    edit(&mut editor, &mut journal, 5);
    let dir = journal.dir().to_path_buf();
    journal.close();
    assert!(!dir.exists());

    // Saved, then the process ended: nothing after the save, and the leftover is cleaned
    // up when looking.
    let mut journal = Journal::start(&root, None, &base_bytes()).unwrap();
    let mut editor = TabEditor::new(base_song(), TrackIndex::new(0));
    edit(&mut editor, &mut journal, 5);
    let saved_to = root.join("saved.gp");
    journal.saved(&saved_to);
    let dir = journal.dir().to_path_buf();
    drop(journal);
    assert!(find_sessions(&root).is_empty());
    assert!(!dir.exists(), "a folder with nothing to recover is removed");

    // Saved, then edited: only the edits since the save count, and the new path is kept.
    let mut journal = Journal::start(&root, None, &base_bytes()).unwrap();
    let mut editor = TabEditor::new(base_song(), TrackIndex::new(0));
    edit(&mut editor, &mut journal, 5);
    journal.saved(&saved_to);
    let measures = editor.song().measure_count();
    editor.replay(nth_edit(9, measures)).unwrap();
    let applied = editor.take_applied();
    journal.record(&applied, editor.song());
    drop(journal);
    let session = only_session(&root);
    assert_eq!(session.changes, 1);
    assert_eq!(session.source.as_deref(), Some(saved_to.as_path()));
    assert_same_history(editor, recover(&session).unwrap().editor);
}

/// The search at the app's start runs while a file opened at the same start is creating its
/// journal: a folder caught half made (no lock file yet, or one not locked yet) is that
/// journal's, not a leftover, and stays as it is, unlocked, so the journal can still lock
/// it. Only one left half made long ago (a crash while creating it) is removed.
#[test]
fn a_journal_being_created_is_left_alone() {
    let root = temp_dir("starting");
    let no_lock_yet = root.join("1-1-1");
    std::fs::create_dir_all(&no_lock_yet).unwrap();
    let not_locked_yet = root.join("1-1-2");
    std::fs::create_dir_all(&not_locked_yet).unwrap();
    std::fs::File::create(not_locked_yet.join("lock")).unwrap();

    assert!(find_sessions(&root).is_empty());
    assert!(
        no_lock_yet.exists(),
        "a folder without its lock file yet stays"
    );
    assert!(
        not_locked_yet.exists(),
        "a folder whose lock is not taken yet stays"
    );
    let lock = std::fs::File::options()
        .write(true)
        .open(not_locked_yet.join("lock"))
        .unwrap();
    lock.try_lock().expect("the search left the lock free");
    drop(lock);

    // Half made an hour ago: a crash while the journal was created; it goes.
    let hour_ago = std::time::SystemTime::now() - Duration::from_secs(3600);
    std::fs::File::open(&no_lock_yet)
        .unwrap()
        .set_modified(hour_ago)
        .unwrap();
    assert!(find_sessions(&root).is_empty());
    assert!(!no_lock_yet.exists(), "an old half-made folder is removed");
    assert!(not_locked_yet.exists());
}

#[test]
fn recovery_preserves_a_pending_redo_after_the_snapshot() {
    for interrupted in [false, true] {
        let root = temp_dir(if interrupted { "redo-tail" } else { "redo" });
        let source = root.join("original.gp");
        let bytes = base_bytes();
        std::fs::write(&source, &bytes).unwrap();
        let mut journal = Journal::start(&root, Some(&source), &bytes).unwrap();
        let mut editor = TabEditor::new(base_song(), TrackIndex::new(0));
        edit(&mut editor, &mut journal, 1);
        journal.snapshot(editor.song());
        for i in 1..=2 {
            editor
                .replay(nth_edit(i, editor.song().measure_count()))
                .unwrap();
            journal.record(&editor.take_applied(), editor.song());
        }
        editor.undo().unwrap();
        journal.record(&editor.take_applied(), editor.song());
        assert_eq!(editor.redo_depth(), 1);
        let dir = journal.dir().to_path_buf();
        drop(journal); // Join the writer before simulating a torn final record.
        assert!(dir.join("snapshot.gp").is_file());
        if interrupted {
            std::fs::OpenOptions::new()
                .append(true)
                .open(dir.join("journal"))
                .unwrap()
                .write_all(b"0123456789abcdef set_fret meas")
                .unwrap();
        }
        let recovered = recover(&only_session(&root)).unwrap();
        assert_eq!(recovered.lost, usize::from(interrupted));
        assert!(!recovered.from_snapshot);
        assert_same_history(editor, recovered.editor);
        assert_eq!(std::fs::read(source).unwrap(), bytes);
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn a_damaged_journal_end_and_a_lost_base_are_survived() {
    let root = temp_dir("damaged");
    let mut journal = Journal::start(&root, None, &base_bytes()).unwrap();
    let mut editor = TabEditor::new(base_song(), TrackIndex::new(0));
    edit(&mut editor, &mut journal, 10);
    journal.snapshot(editor.song());
    let at_snapshot = editor.song().clone();
    edit_more(&mut editor, &mut journal);
    let dir = journal.dir().to_path_buf();
    drop(journal);

    // A crash in the middle of the last line: everything before it is recovered.
    let journal_path = dir.join("journal");
    let mut file = std::fs::OpenOptions::new()
        .append(true)
        .open(&journal_path)
        .unwrap();
    file.write_all(b"0123456789abcdef set_fret meas").unwrap();
    drop(file);
    let session = only_session(&root);
    let recovered = recover(&session).unwrap();
    assert_eq!(recovered.lost, 1);
    assert!(differences(editor.song(), recovered.editor.song()).is_empty());

    // The base is gone (a disk problem): the snapshot and the entries after it remain.
    std::fs::write(dir.join("base"), b"not a song").unwrap();
    assert!(recover(&session).unwrap().from_snapshot);
    std::fs::remove_file(dir.join("base")).unwrap();
    let recovered = recover(&session).unwrap();
    assert!(recovered.from_snapshot);
    assert!(differences(editor.song(), recovered.editor.song()).is_empty());
    let mut snapshot_editor = recovered.editor;
    while snapshot_editor.can_undo() {
        snapshot_editor.undo().unwrap();
    }
    assert!(
        differences(&at_snapshot, snapshot_editor.song()).is_empty(),
        "undo goes back to the snapshot, not before"
    );

    // Neither base nor snapshot: an error, not a panic.
    std::fs::remove_file(dir.join("snapshot.gp")).unwrap();
    assert!(recover(&session).is_err());
}

#[test]
fn a_snapshot_survives_a_missing_or_cleanly_truncated_journal() {
    let root = temp_dir("truncated");
    let mut journal = Journal::start(&root, None, &base_bytes()).unwrap();
    let mut editor = TabEditor::new(base_song(), TrackIndex::new(0));
    edit(&mut editor, &mut journal, 10);
    journal.snapshot(editor.song());
    let path = journal.dir().join("journal");
    drop(journal);
    let bytes = std::fs::read(&path).unwrap();
    let end = bytes.iter().position(|&b| b == b'\n').unwrap();
    for prefix in [Some(&bytes[..=end]), Some(&bytes[..0]), None] {
        if let Some(prefix) = prefix {
            std::fs::write(&path, prefix).unwrap();
        } else {
            std::fs::remove_file(&path).unwrap();
        }
        let recovered = recover(&only_session(&root)).unwrap();
        assert!(recovered.from_snapshot);
        assert!(differences(editor.song(), recovered.editor.song()).is_empty());
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_snapshot_only_restore_survives_another_crash_before_the_next_edit() {
    let root = temp_dir("second-crash");
    let mut journal = Journal::start(&root, None, &base_bytes()).unwrap();
    let mut editor = TabEditor::new(base_song(), TrackIndex::new(0));
    edit(&mut editor, &mut journal, 10);
    journal.snapshot(editor.song());
    let path = journal.dir().join("journal");
    drop(journal);
    std::fs::write(path, b"broken").unwrap();
    for _ in 0..2 {
        let session = only_session(&root);
        let mut recovered = recover(&session).unwrap();
        assert!(differences(editor.song(), recovered.editor.song()).is_empty());
        let mut next = Journal::start_recovered(&root, &recovered, Default::default()).unwrap();
        let applied = recovered.editor.take_applied();
        assert!(applied.is_empty());
        next.record(&applied, recovered.editor.song());
        discard(&session).unwrap();
        drop(next);
    }
    let session = only_session(&root);
    let recovered = recover(&session).unwrap();
    let mut next = Journal::start_recovered(&root, &recovered, Default::default()).unwrap();
    discard(&session).unwrap();
    next.saved(&root.join("saved.gp"));
    drop(next);
    assert!(find_sessions(&root).is_empty());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn an_unreadable_lock_never_authorizes_cleanup_or_recovery() {
    let root = temp_dir("lock-error");
    let mut journal = Journal::start(&root, None, &base_bytes()).unwrap();
    let mut editor = TabEditor::new(base_song(), TrackIndex::new(0));
    edit(&mut editor, &mut journal, 1);
    drop(journal);
    let session = only_session(&root);
    let lock = session.dir.join("lock");
    std::fs::remove_file(&lock).unwrap();
    std::fs::create_dir(&lock).unwrap();
    assert!(find_sessions(&root).is_empty());
    assert!(recover(&session).is_err());
    assert!(discard(&session).is_err());
    assert!(session.dir.join("journal").is_file());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn an_unreadable_source_is_not_assumed_safe_to_overwrite() {
    let root = temp_dir("source-error");
    let source = root.join("original.gp");
    let mut journal = Journal::start(&root, Some(&source), &base_bytes()).unwrap();
    let mut editor = TabEditor::new(base_song(), TrackIndex::new(0));
    edit(&mut editor, &mut journal, 1);
    drop(journal);
    let recovered = recover(&only_session(&root)).unwrap();
    assert!(!recovered.file_changed());
    std::fs::create_dir(&source).unwrap();
    assert!(recovered.file_changed());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_journal_damaged_at_its_start_or_unreadable_keeps_the_work() {
    let root = temp_dir("damaged-start");
    let mut journal = Journal::start(&root, None, &base_bytes()).unwrap();
    let mut editor = TabEditor::new(base_song(), TrackIndex::new(0));
    edit(&mut editor, &mut journal, 10);
    journal.snapshot(editor.song());
    let at_snapshot = editor.song().clone();
    let dir = journal.dir().to_path_buf();
    drop(journal);

    // The first line garbled (a power cut): the entries read are none, but the snapshot
    // still holds the work. It is offered and recovered, not deleted.
    let journal_path = dir.join("journal");
    let mut text = std::fs::read(&journal_path).unwrap();
    text[0] ^= 0x55;
    std::fs::write(&journal_path, &text).unwrap();
    let session = only_session(&root);
    let recovered = recover(&session).unwrap();
    assert!(recovered.from_snapshot);
    assert!(differences(&at_snapshot, recovered.editor.song()).is_empty());

    // A journal that cannot be read now (here: a folder in its place) keeps the folder for
    // a later start instead of looking like "nothing to recover".
    std::fs::remove_file(&journal_path).unwrap();
    std::fs::create_dir(&journal_path).unwrap();
    assert!(find_sessions(&root).is_empty());
    assert!(recover(&session).is_err());
    assert!(
        dir.join("snapshot.gp").exists(),
        "the snapshot is still there"
    );
    let _ = std::fs::remove_dir_all(&root);
}

fn edit_more(editor: &mut TabEditor, journal: &mut Journal) {
    let measures = editor.song().measure_count();
    for i in 20..26 {
        editor.replay(nth_edit(i, measures)).unwrap();
        let applied = editor.take_applied();
        journal.record(&applied, editor.song());
    }
}

/// The child half of the kill test: edits and journals until it is killed. Does nothing
/// unless started by `a_killed_process_is_recovered`.
#[test]
fn child_edits_until_killed() {
    let Some(root) = std::env::var_os(CHILD_ENV) else {
        return;
    };
    let mut journal = Journal::start(Path::new(&root), None, &base_bytes()).unwrap();
    let mut editor = TabEditor::new(base_song(), TrackIndex::new(0));
    let measures = editor.song().measure_count();
    let mut out = std::io::stdout();
    for i in 0..100_000 {
        editor.replay(nth_edit(i, measures)).unwrap();
        let applied = editor.take_applied();
        journal.record(&applied, editor.song());
        // Report what is on disk, which is what a crash must not lose.
        writeln!(out, "edits {}", journal.written()).unwrap();
        out.flush().unwrap();
        std::thread::sleep(Duration::from_millis(5));
    }
    // Never closed normally: the parent kills this process first.
    std::process::abort();
}

#[test]
fn a_killed_process_is_recovered() {
    let root = temp_dir("killed");
    let mut child = Process::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "child_edits_until_killed",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(CHILD_ENV, &root)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let started = Instant::now();
    let mut reported = 0;
    while reported < 60 {
        assert!(
            started.elapsed() < Duration::from_secs(60),
            "the child is too slow"
        );
        let Some(Ok(line)) = lines.next() else {
            panic!("the child ended early");
        };
        if let Some(count) = line.strip_prefix("edits ") {
            reported = count.parse().unwrap();
        }
    }
    child.kill().unwrap(); // SIGKILL: no cleanup runs
    let _ = child.wait();

    let session = only_session(&root);
    let recovered = recover(&session).unwrap();
    // Everything the child reported as written to disk comes back (the writer may have
    // written a little more before the kill).
    assert!(
        recovered.replayed >= reported,
        "{} of {reported} edits recovered",
        recovered.replayed
    );
    let mut expected = TabEditor::new(base_song(), TrackIndex::new(0));
    let measures = expected.song().measure_count();
    for i in 0..recovered.replayed {
        expected.replay(nth_edit(i, measures)).unwrap();
    }
    assert_same_history(expected, recovered.editor);
}

#[test]
fn a_crashed_document_comes_back_where_the_user_was() {
    let root = temp_dir("place");
    let mut journal = Journal::start(&root, None, &base_bytes()).unwrap();
    let mut editor = TabEditor::new(base_song(), TrackIndex::new(0));
    edit(&mut editor, &mut journal, 3);
    // Many places in quick succession (a held arrow key): the last one counts.
    for measure in 0..50 {
        journal.place(&format!("measure={measure}"));
    }
    drop(journal); // a crash: the writer still writes the last place before it ends
    let recovered = recover(&only_session(&root)).unwrap();
    assert_eq!(recovered.place.as_deref(), Some("measure=49"));
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_resting_place_is_written_without_further_calls() {
    let root = temp_dir("place-rest");
    let mut journal = Journal::start(&root, None, &base_bytes()).unwrap();
    journal.place("first");
    journal.place("second");
    // No more calls (the app draws no frames while idle): the writer writes it on its own
    // within about a second.
    let file = journal.dir().join("place");
    let started = Instant::now();
    while std::fs::read_to_string(&file).ok().as_deref() != Some("second") {
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "the resting place was not written: {:?}",
            std::fs::read_to_string(&file)
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    journal.close();
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_damaged_or_oversized_place_is_ignored() {
    let root = temp_dir("place-bad");
    let mut journal = Journal::start(&root, None, &base_bytes()).unwrap();
    let mut editor = TabEditor::new(base_song(), TrackIndex::new(0));
    edit(&mut editor, &mut journal, 2);
    drop(journal);
    let session = only_session(&root);
    for bytes in [vec![0xff_u8, 0xfe, 0x00], vec![b'x'; 10_000]] {
        std::fs::write(session.dir.join("place"), &bytes).unwrap();
        let recovered = recover(&session).unwrap();
        assert_eq!(recovered.place, None, "{} bytes", bytes.len());
    }
    // Without a place file the document still recovers.
    std::fs::remove_file(session.dir.join("place")).unwrap();
    assert_eq!(recover(&session).unwrap().place, None);
    std::fs::remove_dir_all(&root).unwrap();
}

/// Files cut, broken and lost at random: what comes back is the song as it was at some
/// moment, never older than what the whole files still hold.
#[test]
fn any_damage_leaves_a_state_the_song_really_had() {
    let mut state = 1_u64;
    let mut number = |below: usize| {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        usize::try_from(state >> 33).unwrap() % below
    };
    for round in 0..60 {
        let root = temp_dir("any-damage");
        let options = RecoveryOptions {
            snapshot_every: 1 + number(9),
            snapshot_interval: Duration::ZERO,
        };
        let mut journal = Journal::start_with_options(&root, None, &base_bytes(), options).unwrap();
        let mut editor = TabEditor::new(base_song(), TrackIndex::new(0));
        // The song after each number of journal entries.
        let mut history = vec![editor.song().clone()];
        let measures = editor.song().measure_count();
        for i in 0..5 + number(20) {
            match number(6) {
                0 if editor.undo_depth() > 0 => drop(editor.undo().unwrap()),
                1 => drop(editor.redo()),
                _ => drop(editor.replay(nth_edit(i, measures)).unwrap()),
            }
            let applied = editor.take_applied();
            if !applied.is_empty() {
                assert_eq!(applied.len(), 1);
                history.push(editor.song().clone());
            }
            journal.record(&applied, editor.song());
        }
        let dir = journal.dir().to_path_buf();
        drop(journal);

        let read = |name: &str| std::fs::read(dir.join(name)).unwrap();
        let info = std::fs::read_to_string(dir.join("snapshot")).unwrap_or_default();
        let covered = info.lines().find_map(|line| line.strip_prefix("entries="));
        let mut snapshot = covered.map(|count| count.parse::<usize>().unwrap());
        let mut bytes = read("journal");
        bytes.truncate(number(bytes.len() + 1));
        std::fs::write(dir.join("journal"), &bytes).unwrap();
        let entries = bytes.iter().filter(|byte| **byte == b'\n').count();
        let base = number(3) > 0;
        if !base && number(2) == 0 {
            std::fs::remove_file(dir.join("base")).unwrap();
        } else if !base {
            std::fs::write(dir.join("base"), b"broken").unwrap();
        }
        if snapshot.is_some() && number(3) == 0 {
            std::fs::write(dir.join("snapshot.gp"), b"broken").unwrap();
            snapshot = None;
        }
        let least = (base.then_some(entries)).max(snapshot);
        let told = format!(
            "round {round}: {} of {} entries left, base {base}, snapshot {snapshot:?}",
            entries,
            history.len() - 1
        );

        let found = find_sessions(&root);
        if let Some(session) = found.first() {
            match (recover(session), least) {
                (Ok(recovered), Some(least)) => {
                    let same = |song: &Song| differences(song, recovered.editor.song()).is_empty();
                    assert!(
                        history[least..].iter().any(same),
                        "{told}: older or unknown"
                    );
                }
                (Ok(_), None) => panic!("{told}: recovered out of nothing"),
                (Err(error), Some(_)) => panic!("{told}: {error}"),
                (Err(_), None) => assert!(dir.exists(), "{told}: the folder is gone"),
            }
        } else {
            assert_eq!(least.unwrap_or(0), 0, "{told}: not offered");
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}

/// A program started at the moment a lock is given up inherits it for an instant: closing
/// the file alone would leave the folder "in use" until then.
#[test]
fn a_folder_is_free_at_once_while_other_programs_start() {
    let root = temp_dir("free");
    let done = std::sync::atomic::AtomicBool::new(false);
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                while !done.load(std::sync::atomic::Ordering::Relaxed) {
                    let mut child = Process::new(std::env::current_exe().unwrap())
                        .args(["--exact", "no such test"])
                        .stdout(Stdio::null())
                        .spawn()
                        .unwrap();
                    let _ = child.wait();
                }
            });
        }
        let mut journal = Journal::start(&root, None, &base_bytes()).unwrap();
        let mut editor = TabEditor::new(base_song(), TrackIndex::new(0));
        edit(&mut editor, &mut journal, 1);
        drop(journal);
        let session = find_sessions(&root).into_iter().next();
        let refused = (0..300)
            .filter(|_| session.as_ref().is_none_or(|own| recover(own).is_err()))
            .count();
        done.store(true, std::sync::atomic::Ordering::Relaxed);
        assert_eq!(refused, 0, "times the folder was in use");
    });
}
